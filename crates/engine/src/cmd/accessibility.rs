//! The accessibility checker (Review › Check Accessibility): what makes the document hard to use with
//! a screen reader or hard to read, as `{"kind": "error|warning|tip", "rule", "issue", "where",
//! "pos"?, "select"?, "fix"?, "action"?}` items.
//!
//! `where` is the paragraph (or table) path; `pos` a place to put the caret there; `select` the
//! range that selects the object an issue is about; `action` a command (`{"label", "command",
//! "params"}`) that fixes it, run with the caret at `pos` (or the object selected). The rules and
//! their wording are our own; the contrast rule uses the WCAG 2 contrast ratio.

use std::collections::BTreeMap;

use doc4me_doc::para::{COLUMN_BREAK, InlineObject, OBJ, PAGE_BREAK, ShapeKind};
use doc4me_doc::props::{Rgb, TextColor, VMerge};
use doc4me_doc::table::Table;
use doc4me_doc::{Block, Document, Paragraph, PartKind, Path, Pos, StoryRef};
use serde_json::{Value, json};

/// Most issues reported (a hostile document can't make the report huge).
const MAX_ISSUES: usize = 500;
/// This many empty paragraphs in a row look like spacing made with Enter.
const BLANK_RUN: usize = 3;

/// The checker's findings for `doc`, errors first, then warnings, then tips.
pub fn check(doc: &Document) -> Vec<Value> {
    let mut c = Checker { doc, issues: [Vec::new(), Vec::new(), Vec::new()] };
    c.document_language();
    c.run();
    c.visual_headings();
    let mut issues: Vec<Value> = c.issues.into_iter().flatten().collect();
    issues.truncate(MAX_ISSUES);
    issues
}

struct Checker<'a> {
    doc: &'a Document,
    /// Findings by severity: errors, warnings, tips.
    issues: [Vec<Value>; 3],
}

fn at(story: StoryRef, path: &Path, off: usize) -> Pos {
    Pos { story, path: path.clone(), off }
}

/// Follow visible drawing members in document order, without traversing a hidden group's children.
/// Only a uniform opaque rectangle can provide a single contrast background.
fn visible_text_boxes(object: &InlineObject) -> impl Iterator<Item = (u32, Option<Rgb>)> {
    let mut root = Some(object);
    let mut pending = Vec::new();
    std::iter::from_fn(move || {
        loop {
            let object = root.take().or_else(|| pending.pop())?;
            if object.is_hidden() {
                continue;
            }
            if let InlineObject::Group { children, .. } = object {
                pending.extend(children.iter().rev().map(|child| &child.obj));
                continue;
            }
            let InlineObject::Shape { story: Some(id), kind, fill, effects, freeform, extra, .. } = object else { continue };
            let plain = extra.fill_transparency == 0.0
                && extra.gradient.is_none()
                && matches!(kind, ShapeKind::TextBox | ShapeKind::Rectangle)
                && effects.soft_edge.is_none()
                && freeform.is_none();
            return Some((*id, fill.filter(|_| plain)));
        }
    })
}

impl Checker<'_> {
    fn document_language(&mut self) {
        let (_, defaults) = self.doc.styles.para_style_props("Normal");
        // OOXML can give the default separately for Latin, complex-script and East Asian text.
        if [defaults.lang.as_deref(), defaults.lang_bidi.as_deref(), defaults.lang_ea.as_deref()]
            .into_iter()
            .all(|tag| tag.is_none_or(|tag| tag.trim().is_empty()))
        {
            self.push(json!({
                "kind": "warning", "rule": "documentLanguage", "issue": "Document has no default proofing language",
                "fix": "Choose a default proofing language in Review > Language",
            }));
        }
    }

    /// Keep `v` unless the buffer is full of findings at least as severe: a more severe finding
    /// displaces the latest of the least severe ones.
    fn push(&mut self, v: Value) {
        let rank = match v["kind"].as_str() {
            Some("error") => 0,
            Some("warning") => 1,
            _ => 2,
        };
        if self.issues.iter().map(Vec::len).sum::<usize>() >= MAX_ISSUES * 2 {
            let Some(worst) = self.issues.iter().rposition(|bucket| !bucket.is_empty()).filter(|&w| w > rank) else { return };
            self.issues.get_mut(worst).and_then(Vec::pop);
        }
        if let Some(bucket) = self.issues.get_mut(rank) {
            bucket.push(v);
        }
    }

    fn run(&mut self) {
        // Every visible box's fill; none when its anchors disagree.
        let fills = std::cell::RefCell::new(BTreeMap::<u32, Option<Rgb>>::new());
        let stories = self.doc.shown_stories_with_text_boxes(&|object| {
            let mut fills = fills.borrow_mut();
            visible_text_boxes(object)
                .map(|(id, fill)| {
                    let known = fills.entry(id).or_insert(fill);
                    if *known != fill {
                        *known = None;
                    }
                    id
                })
                .collect()
        });
        let fills = fills.into_inner();
        let page = self.doc.settings.page_color.unwrap_or(Rgb::WHITE);
        for story in stories {
            // Linked text can span boxes with different fills. Use a shared story's fill only
            // if every visible anchor agrees and it has no continuation frame.
            let background = match story {
                StoryRef::Part(id) if self.doc.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox && p.body.next.is_none()) => {
                    fills.get(&id).copied().flatten()
                }
                _ => None,
            };
            self.story(story, background.unwrap_or(page));
        }
        if self.doc.core.title.trim().is_empty() {
            self.push(json!({"kind": "tip", "rule": "docTitle", "issue": "Document has no title", "fix": "file.properties {title}"}));
        }
    }

    fn story(&mut self, story: StoryRef, background: Rgb) {
        let doc = self.doc;
        let mut last_level = None;
        let mut tables = Vec::new();
        let mut blank = Vec::new();
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            if let Some((tp, _, _)) = path.cell()
                && !tables.contains(&tp)
            {
                tables.push(tp);
            }
            self.objects(story, &path, p);
            let rp = doc.styles.resolve_para(&p.props);
            if story == StoryRef::Body {
                self.body_structure(&path, p, rp.outline_level, &mut last_level, &mut blank);
            }
            self.links(story, &path, p);
            self.contrast(story, &path, p, rp.shading, background);
        }
        self.blank_run(&blank);
        for tp in tables {
            if let Some(t) = doc.table(story, &tp) {
                self.table(story, &tp, t);
            }
        }
    }

    fn body_structure(&mut self, path: &Path, p: &Paragraph, level: Option<u8>, last_level: &mut Option<u8>, blank: &mut Vec<Path>) {
        // Empty paragraphs in a row (top level, no section break): spacing made with Enter.
        let empty = path.0.len() == 1 && p.text.trim().is_empty() && p.section.is_none();
        let consecutive = blank.last().is_none_or(|b| b.last() + 1 == path.last());
        if !empty || !consecutive {
            self.blank_run(blank);
            blank.clear();
        }
        if empty {
            blank.push(path.clone());
        }
        if let Some(l) = level.filter(|_| !p.plain_text().trim().is_empty()) {
            if let Some(prev) = *last_level
                && l > prev + 1
            {
                self.push(json!({"kind": "warning", "rule": "headingOrder", "issue": format!("Heading level skipped (Heading {} after Heading {})", l + 1, prev + 1), "where": path.0, "pos": at(StoryRef::Body, path, 0), "fix": "Use the next heading level down, so the outline has no gaps"}));
            }
            *last_level = Some(l);
        }
    }

    fn blank_run(&mut self, blank: &[Path]) {
        if blank.len() >= BLANK_RUN
            && let Some(first) = blank.first()
        {
            self.push(json!({"kind": "tip", "rule": "blankParagraphs", "issue": format!("{} empty paragraphs in a row", blank.len()), "where": first.0, "pos": at(StoryRef::Body, first, 0), "fix": "Use Space Before/After (Layout › Paragraph) or a page break instead of empty paragraphs"}));
        }
    }

    /// Alt text and reading order of the drawings in paragraph `p`.
    fn objects(&mut self, story: StoryRef, path: &Path, p: &Paragraph) {
        for off in p.object_offsets() {
            let Some(o) = p.object_at(off).filter(|o| o.is_drawing()) else { continue };
            let pos = at(story, path, off);
            let select = json!({"anchor": pos, "focus": at(story, path, off + OBJ.len_utf8())});
            // Ink: every stroke is its own object, so asking about each would bury the report. A
            // hidden drawing isn't shown, so nobody reads it.
            if o.is_decorative() || o.ink().is_some() || o.is_hidden() {
                continue;
            }
            let titled = o.frame().is_some_and(|(_, _, f)| !f.alt.title.trim().is_empty());
            let description = o.alt_text().trim();
            let issue = if matches!(o, InlineObject::Image { ole: None, .. }) && looks_like_image_filename(description) {
                Some("Alternative text is a file name")
            } else if description.is_empty() && !titled && !self.speaks_for_itself(o) {
                Some(match o {
                    InlineObject::Graphic { .. } => "Chart or diagram has no alternative text",
                    _ => "Missing alternative text",
                })
            } else {
                None
            };
            if let Some(issue) = issue {
                self.push(json!({
                    "kind": "error", "rule": "altText", "issue": issue, "what": kind_of(o), "where": path.0, "pos": pos, "select": select,
                    "fix": "Describe it in the Alt Text pane (object.altText), or mark it decorative",
                    "action": {"label": "Mark as decorative", "command": "object.altText", "params": {"decorative": true}},
                }));
            }
            if o.is_floating() {
                let mut v = json!({"kind": "tip", "rule": "floating", "issue": "Object isn't in line with text, so its reading order is unclear", "what": kind_of(o), "where": path.0, "pos": pos, "select": select, "fix": "Place it in line with text (Layout › Wrap Text)"});
                // Charts and diagrams keep their imported placement (see objects.rs).
                if !matches!(o, InlineObject::Graphic { .. }) {
                    v["action"] = json!({"label": "In Line with Text", "command": "arrange.wrap", "params": {"wrap": "inline"}});
                }
                self.push(v);
            }
        }
    }

    /// A text box with text in it is read out as that text.
    fn speaks_for_itself(&self, o: &InlineObject) -> bool {
        o.text_box().and_then(|id| self.doc.parts.get(&id)).is_some_and(|part| {
            part.blocks.iter().any(|b| match &**b {
                Block::Para(p) => !p.plain_text().trim().is_empty(),
                _ => true,
            })
        })
    }

    /// Text whose colour is too close to what it's drawn on (WCAG 2: 4.5:1, 3:1 for large text).
    fn contrast(&mut self, story: StoryRef, path: &Path, p: &Paragraph, para_shading: Option<Rgb>, background: Rgb) {
        let doc = self.doc;
        let cell = path.cell().and_then(|(tp, r, c)| {
            let t = doc.table(story, &tp)?;
            t.rows.get(r).and_then(|row| row.cells.get(c)).and_then(|c| c.props.shading).or(t.props.shading)
        });
        let mut start = 0usize;
        for r in &p.runs {
            let text = p.text.get(start..start.saturating_add(r.len)).unwrap_or("");
            start = start.saturating_add(r.len);
            if text.trim().is_empty() || r.props.hidden == Some(true) {
                continue;
            }
            let rc = doc.styles.resolve_char(p.props.style.as_deref(), &r.props);
            let TextColor::Rgb(fg) = rc.color else { continue };
            let bg = rc.highlight.or(rc.shading).or(para_shading).or(cell).unwrap_or(background);
            let ratio = contrast_ratio(fg, bg);
            let large = rc.size >= 18.0 || (rc.bold && rc.size >= 14.0);
            let need = if large { 3.0 } else { 4.5 };
            if ratio < need {
                let kind = if ratio < 3.0 { "warning" } else { "tip" };
                self.push(json!({"kind": kind, "rule": "contrast", "issue": format!("Text is hard to read: contrast {:.1}:1, {need}:1 needed", ratio), "where": path.0, "pos": at(story, path, 0), "fix": "Use a darker or lighter text colour, or change the shading behind it"}));
                return;
            }
        }
    }

    fn table(&mut self, story: StoryRef, tp: &Path, t: &Table) {
        let cell_pos = |r: usize, c: usize| {
            let mut v = tp.0.clone();
            v.extend([r as u32, c as u32, 0]);
            at(story, &Path(v), 0)
        };
        if t.props.caption.as_deref().is_none_or(|s| s.trim().is_empty()) && t.props.description.as_deref().is_none_or(|s| s.trim().is_empty()) {
            self.push(json!({"kind": "warning", "rule": "tableAltText", "issue": "Table has no alternative text", "where": tp.0, "pos": cell_pos(0, 0), "fix": "Give it a title or description (table.altText)"}));
        }
        if t.rows.len() >= 2 && !t.rows.first().is_some_and(|r| r.props.header) {
            self.push(json!({
                "kind": "warning", "rule": "tableHeader", "issue": "Table has no header row", "where": tp.0, "pos": cell_pos(0, 0),
                "fix": "Repeat the first row as a header row (table.repeatHeader)",
                "action": {"label": "Repeat Header Rows", "command": "table.repeatHeader", "params": {"value": true}},
            }));
        }
        let empty = |c: &doc4me_doc::table::Cell| {
            c.blocks.iter().all(|b| match &**b {
                Block::Para(p) => p.text.trim().is_empty(),
                _ => false,
            })
        };
        // A table with nothing in it yet is being filled in, not used for spacing.
        let filled = !t.rows.iter().flat_map(|r| &r.cells).all(empty);
        if t.rows.len() >= 2 && filled {
            for (r, row) in t.rows.iter().enumerate() {
                if !row.cells.is_empty() && row.cells.iter().all(empty) {
                    self.push(json!({"kind": "warning", "rule": "blankRow", "issue": format!("Row {} of a table is empty: it looks like spacing", r + 1), "where": tp.0, "pos": cell_pos(r, 0), "fix": "Delete the row and use cell margins or spacing instead"}));
                }
            }
        }
        let cols = t.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
        if cols >= 2 && t.rows.len() >= 2 && filled {
            for c in 0..cols.min(63) {
                if t.rows.iter().all(|row| row.cells.get(c).is_none_or(empty)) {
                    self.push(json!({"kind": "warning", "rule": "blankColumn", "issue": format!("Column {} of a table is empty: it looks like spacing", c + 1), "where": tp.0, "pos": cell_pos(0, c), "fix": "Delete the column and use cell margins instead"}));
                }
            }
        }
        if t.rows.iter().flat_map(|r| &r.cells).any(|c| c.span() > 1 || c.props.vmerge != VMerge::None) {
            self.push(json!({"kind": "tip", "rule": "mergedCells", "issue": "Table has merged cells, which screen readers can lose track of", "where": tp.0, "pos": cell_pos(0, 0), "fix": "Split the merged cells (Table Layout › Merge)"}));
        }
    }
}

/// Flag a bare image file name, while allowing descriptions that mention one.
fn looks_like_image_filename(description: &str) -> bool {
    let Some((stem, extension)) = description.rsplit_once('.') else { return false };
    stem.trim_start_matches('_').chars().next().is_some_and(char::is_alphanumeric)
        && stem.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        && matches!(
            extension.to_ascii_lowercase().as_str(),
            "avif" | "bmp" | "emf" | "gif" | "heic" | "heif" | "ico" | "jpeg" | "jpg" | "png" | "svg" | "tif" | "tiff" | "webp" | "wmf"
        )
}

fn kind_of(o: &InlineObject) -> &'static str {
    match o {
        InlineObject::Image { ole: Some(_), .. } => "object",
        InlineObject::Image { .. } => "picture",
        InlineObject::Graphic { .. } => "chart",
        InlineObject::Shape { story: Some(_), .. } => "textBox",
        InlineObject::Shape { .. } => "shape",
        InlineObject::Group { .. } => "group",
        _ => "object",
    }
}

impl Checker<'_> {
    /// A hyperlink can cross character-format runs, but a change of target ends it.
    fn links(&mut self, story: StoryRef, path: &Path, para: &Paragraph) {
        let mut end = 0;
        for runs in para.runs.chunk_by(|a, b| a.props.link == b.props.link) {
            let start = end;
            end += runs.iter().map(|run| run.len).sum::<usize>();
            if runs.first().is_none_or(|r| r.props.link.is_none())
                || para.text.get(start..end).is_none_or(|text| !text.trim().eq_ignore_ascii_case("click here"))
            {
                continue;
            }
            if runs.iter().any(|r| r.props.del.is_some() || self.doc.styles.resolve_char(para.props.style.as_deref(), &r.props).hidden) {
                continue;
            }
            let anchor = Pos::new(story, path.clone(), start);
            let focus = Pos::new(story, path.clone(), end);
            self.push(json!({
                "kind": "tip", "rule": "linkText", "issue": "Link text \"click here\" isn't descriptive",
                "where": path.0, "pos": anchor, "select": {"anchor": anchor, "focus": focus},
            }));
        }
    }
}

/// WCAG 2 relative luminance of an sRGB colour.
fn luminance(c: Rgb) -> f64 {
    let ch = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(c.0) + 0.7152 * ch(c.1) + 0.0722 * ch(c.2)
}

/// WCAG 2 contrast ratio of two colours, 1 to 21.
pub fn contrast_ratio(a: Rgb, b: Rgb) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

/// The longest label, and the length (in visible characters) a paragraph must pass to count as
/// prose; the warning itself needs a repeated label/prose pattern whose labels are bold and at
/// least 1.25 times as large as the prose that follows.
const VISUAL_HEADING_LENGTH: usize = 80;
/// Characters that end a sentence, in the scripts the checker knows.
const SENTENCE_END: [char; 10] = ['.', '!', '?', '\u{3002}', '\u{FF01}', '\u{FF1F}', '\u{FF0E}', '\u{061F}', '\u{06D4}', '\u{0964}'];
/// Characters that end a clause and so a label that is a sentence part, not a heading.
const CLAUSE_END: [char; 4] = [':', ';', '\u{FF1A}', '\u{FF1B}'];

fn is_visual_heading_label(text: &str) -> bool {
    text.chars().next().is_some_and(|c| c.is_alphabetic() || (c.is_numeric() && text.chars().any(char::is_alphabetic)))
        && text.chars().take(VISUAL_HEADING_LENGTH + 1).count() <= VISUAL_HEADING_LENGTH
        && !text.contains(['\n', '\r', '\t', PAGE_BREAK, COLUMN_BREAK])
        && !text.ends_with(|c| SENTENCE_END.contains(&c) || CLAUSE_END.contains(&c))
}

enum VisualParagraph {
    Label(f32),
    Prose { size: f32, substantial: bool },
}

fn visual_heading_paragraph(doc: &Document, paragraph: &Paragraph) -> Option<VisualParagraph> {
    let para = doc.styles.resolve_para(&paragraph.props);
    // A localized file keeps its own style ids, so the name identifies Title and Subtitle too.
    let is_title = |style: &doc4me_doc::styles::Style| {
        matches!(style.id.as_str(), "Title" | "Subtitle") || ["Title", "Subtitle"].iter().any(|name| style.name.trim().eq_ignore_ascii_case(name))
    };
    let title_style =
        paragraph.props.style.as_deref().is_some_and(|id| matches!(id, "Title" | "Subtitle") || doc.styles.chain(id).into_iter().any(is_title));
    if title_style || para.outline_level.is_some() {
        return None;
    }
    let label_excluded = para.numbering.is_some_and(|list| list.num != 0)
        || paragraph.props.list_item.is_some()
        || paragraph.objects.iter().any(|object| !object.is_marker() && !matches!(object, InlineObject::NoteRef { .. }));
    // Measure visible text and formatting without zero-width markers or tracked deletions.
    let mut label = String::new();
    let mut chars = 0;
    let mut visible_chars = 0;
    let mut smallest = f32::INFINITY;
    let mut largest = 0.0_f32;
    let mut bold = true;
    for (range, props) in paragraph.run_ranges() {
        let style = doc.styles.resolve_char(paragraph.props.style.as_deref(), props);
        if style.hidden || props.del.is_some() {
            continue;
        }
        let text = paragraph.text.get(range)?;
        let complex = style.complex();
        // Only a possible short label needs its text retained.
        for ch in text.chars() {
            if ch == OBJ || (chars == 0 && ch.is_whitespace()) {
                continue;
            }
            if chars <= VISUAL_HEADING_LENGTH {
                chars += 1;
                label.push(ch);
            }
            if !ch.is_whitespace() {
                visible_chars = chars;
                // Measure what layout draws: complex-script text has its own size and weight, and
                // superscript and subscript text is smaller than its nominal size.
                let drawn = if style.uses_complex(ch) { &complex } else { &style };
                let size = drawn.draw_size();
                smallest = smallest.min(size);
                largest = largest.max(size);
                bold &= drawn.bold;
            }
        }
    }
    let substantial = visible_chars > VISUAL_HEADING_LENGTH;
    let label = label.trim();
    let short_prose = label.ends_with(SENTENCE_END) && label.split_whitespace().nth(1).is_some();
    if largest > 0.0 && (substantial || short_prose) {
        Some(VisualParagraph::Prose { size: largest, substantial })
    } else if !label_excluded && bold && smallest.is_finite() && is_visual_heading_label(label) {
        Some(VisualParagraph::Label(smallest))
    } else {
        None
    }
}

impl Checker<'_> {
    /// A repeated label/prose pattern provides stronger evidence than a single prominent line.
    fn visual_headings(&mut self) {
        let doc = self.doc;
        let mut pending = None;
        let mut previous: Option<(usize, f32, bool)> = None;
        for (index, block) in doc.body.iter().enumerate() {
            match block.as_para().and_then(|para| visual_heading_paragraph(doc, para)) {
                Some(VisualParagraph::Label(size)) => {
                    if pending.replace((index, size)).is_some() {
                        previous = None;
                    }
                }
                Some(VisualParagraph::Prose { size: prose_size, substantial }) => {
                    if !substantial {
                        continue;
                    }
                    let Some((at, size)) = pending.take() else { continue };
                    if size < prose_size * 1.25 {
                        previous = None;
                        continue;
                    }
                    let matched = previous.filter(|&(_, last_size, _)| (size - last_size).abs() < 0.1);
                    if let Some((last, _, reported)) = matched {
                        if !reported {
                            self.visual_heading_at(last);
                        }
                        self.visual_heading_at(at);
                    }
                    previous = Some((at, size, matched.is_some()));
                }
                None => {
                    pending = None;
                    previous = None;
                }
            }
        }
    }

    fn visual_heading_at(&mut self, index: usize) {
        let pos = Pos::body(index, 0);
        self.push(json!({
            "kind": "warning", "rule": "visualHeading",
            "issue": "This line looks like a heading but is not in the document outline",
            "where": pos.path.0, "pos": pos,
            "fix": "Choose the appropriate heading level in Home › Styles",
        }));
    }
}

#[cfg(test)]
mod tests {
    use doc4me_doc::Document;
    use doc4me_doc::props::Rgb;
    use serde_json::json;

    use crate::Session;

    fn rules(s: &mut Session) -> Vec<(String, String)> {
        let v = s.run("file.accessibility", &json!({})).unwrap();
        v["issues"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| (i["kind"].as_str().unwrap().to_string(), i["rule"].as_str().unwrap_or("").to_string()))
            .collect()
    }

    #[test]
    fn contrast_ratio_matches_wcag() {
        assert!((super::contrast_ratio(Rgb::BLACK, Rgb::WHITE) - 21.0).abs() < 0.01);
        assert!((super::contrast_ratio(Rgb(0x77, 0x77, 0x77), Rgb::WHITE) - 4.48).abs() < 0.01);
    }

    #[test]
    fn shapes_need_alt_text_unless_decorative_and_the_fix_marks_them() {
        let mut s = Session::new(Document::from_text("Title"));
        s.doc.core.title = "T".into();
        s.run("insert.shape", &json!({"kind": "ellipse"})).unwrap();
        assert!(rules(&mut s).contains(&("error".into(), "altText".into())));
        // The issue says how to fix it: select the object, run the action.
        let v = s.run("file.accessibility", &json!({})).unwrap();
        let i = v["issues"].as_array().unwrap().iter().find(|i| i["rule"] == "altText").unwrap().clone();
        s.run("select.range", &i["select"]).unwrap();
        s.run(i["action"]["command"].as_str().unwrap(), &i["action"]["params"]).unwrap();
        assert!(!rules(&mut s).iter().any(|(_, r)| r == "altText"));
    }

    #[test]
    fn tables_blank_paragraphs_and_contrast_are_reported() {
        let mut s = Session::new(Document::from_text("Intro"));
        s.doc.core.title = "T".into();
        // Light grey text on white.
        s.run("select.all", &json!({})).unwrap();
        s.run("format.color", &json!({"color": "BBBBBB"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        for _ in 0..4 {
            s.run("text.newParagraph", &json!({})).unwrap();
        }
        s.run("insert.table", &json!({"rows": 3, "cols": 2})).unwrap();
        s.run("text.insert", &json!({"text": "Year"})).unwrap();
        let r = rules(&mut s);
        for want in
            [("warning", "contrast"), ("tip", "blankParagraphs"), ("warning", "tableHeader"), ("warning", "tableAltText"), ("warning", "blankRow")]
        {
            assert!(r.contains(&(want.0.into(), want.1.into())), "{want:?} in {r:?}");
        }
        // Fix the header row from the issue's action, with the caret where it says.
        let v = s.run("file.accessibility", &json!({})).unwrap();
        let i = v["issues"].as_array().unwrap().iter().find(|i| i["rule"] == "tableHeader").unwrap().clone();
        s.run("caret.set", &json!({"pos": i["pos"]})).unwrap();
        s.run(i["action"]["command"].as_str().unwrap(), &i["action"]["params"]).unwrap();
        assert!(!rules(&mut s).iter().any(|(_, r)| r == "tableHeader"));
    }
}
