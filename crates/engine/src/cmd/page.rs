//! Layout tab: page setup (margins, orientation, size, columns), breaks, line numbers, hyphenation.

use doc4me_doc::props::{Border, Borders};
use doc4me_doc::section::{
    Columns, DocGrid, DocGridType, LineNumbering, MAX_CHAR_SPACE, MAX_GRID_PITCH, MAX_NOTE_START, MIN_GRID_PITCH, SectionProps, SectionStart,
};
use doc4me_doc::{Block, Pos, StoryRef};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// A page's shortest and longest side (0.1 and 22 inches), as Word takes them.
const MIN_PAGE_SIDE: f32 = 7.2;
const MAX_PAGE_SIDE: f32 = 1584.0;
/// Least width and height margins leave for text.
const MIN_TEXT_ROOM: f32 = 36.0;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("layout.margins", "Margins", "Layout › Page Setup", margins).params(
            r#"{"preset"?: "normal|narrow|moderate|wide|mirrored|office2003", "top"?: pt, "bottom"?: pt, "left"?: pt, "right"?: pt, "gutter"?: pt, "mirror"?: bool}"#,
        ),
        CommandSpec::new("layout.orientation", "Orientation", "Layout › Page Setup", |s, v| {
            let land = match p::str(v, "value") {
                Some("landscape") => true,
                Some("portrait") => false,
                _ => !sect(s).landscape,
            };
            with_sect(s, |x| x.set_landscape(land))
        })
        .params(r#"{"value": "portrait|landscape"}"#),
        CommandSpec::new("layout.bookFold", "Book Fold", "Layout › Page Setup", |s, v| {
            let on = p::bool(v, "on").unwrap_or(!s.doc.settings.book_fold);
            let sheets = p::u64(v, "sheets")
                .map(|n| n.min(u64::from(doc4me_doc::MAX_BOOK_FOLD_SHEETS)) as u32)
                .unwrap_or(s.doc.settings.book_fold_sheets);
            s.doc.set_book_fold(on, sheets);
            Ok(json!({"on": s.doc.settings.book_fold, "sheets": s.doc.settings.book_fold_sheets}))
        })
        .params(r#"{"on"?: bool, "sheets"?: 0-15 (0 = all sheets)}"#),
        CommandSpec::new("layout.fitOnePage", "Fit One Page", "Layout › Page Setup", fit_one_page)
            .params(r#"{"maxDeltaPt"?: points (0–10), "stepPt"?: positive points, "adjustSpacing"?: bool} — reduce the print page count by one"#),
        CommandSpec::new("layout.size", "Size", "Layout › Page Setup", size).params(r#"{"name"?: "Letter|Legal|A4|…", "width"?: pt, "height"?: pt} (each side is kept within 7.2–1584 pt, 0.1–22 in; the section keeps its orientation)"#),
        CommandSpec::new("layout.columns", "Columns", "Layout › Page Setup", columns)
            .params(
                r#"{"count": 1-12, "space"?: pt, "separator"?: bool, "preset"?: "left|right", "widths"?: [[width pt, space after pt], …] (unequal columns; sets the count), "apply"?: "section|document|forward|selection"}"#,
            ),
        // Align › Grid Settings…: Word's Drawing Grid dialog (the spacing the gridlines are drawn
        // at, saved in the document as w:drawingGridHorizontalSpacing / VerticalSpacing).
        CommandSpec::new("layout.drawingGrid", "Grid Settings", "Layout › Arrange › Align", |s, v| {
            let spacing = |k: &str| -> Result<Option<f32>, CmdError> {
                match p::f32(v, k) {
                    Some(x) if (0.5..=100.0).contains(&x) => Ok(Some(x)),
                    Some(_) => Err(CmdError::Params(format!("`{k}` is 0.5 to 100 pt"))),
                    None => Ok(None),
                }
            };
            let (h, vert) = (spacing("horizontal")?, spacing("vertical")?);
            if let Some(x) = h {
                s.doc.settings.grid_h = x;
            }
            if let Some(x) = vert {
                s.doc.settings.grid_v = x;
            }
            if let Some(on) = p::bool(v, "show") {
                s.view.gridlines = on;
            }
            Ok(json!({"horizontal": s.doc.settings.grid_h, "vertical": s.doc.settings.grid_v, "show": s.view.gridlines}))
        })
        .params(r#"{"horizontal"?: pt, "vertical"?: pt (0.5-100), "show"?: bool (gridlines on screen, as view.gridlines)} → the settings"#),
        CommandSpec::new("layout.break", "Breaks", "Layout › Page Setup", breaks)
            .params(r#"{"kind": "page|column|textWrapping|nextPage|continuous|evenPage|oddPage"}"#),
        CommandSpec::new("layout.lineNumbers", "Line Numbers", "Layout › Page Setup", line_numbers).params(
            r#"{"value"?: "none|continuous|restartPage|restartSection", "start"?: 1-32767, "countBy"?: 1-100, "distance"?: pt (0 = auto)}"#,
        ),
        CommandSpec::new("layout.hyphenation", "Hyphenation", "Layout › Page Setup", hyphenation)
            .params(r#"{"value"?: bool (automatic; toggles when nothing is given), "zone"?: pt, "caps"?: bool (hyphenate words in capitals), "limit"?: n (consecutive hyphens, 0 = no limit)}"#),
        CommandSpec::new("layout.manualHyphenation", "Manual Hyphenation", "Layout › Page Setup › Hyphenation", manual_hyphenation)
            .params(r#"{"from"?: Pos (default: the caret)} → the next word at a line end that could be hyphenated: {"word", "pos", "points": [char index], "suggest": char index} or {"done": true}"#)
            .pure(),
        CommandSpec::new("layout.pageSetup", "Page Setup", "Layout › Page Setup", |s, v| {
            if let Some(props) = v.get("section") {
                let mut new: SectionProps = serde_json::from_value(props.clone()).map_err(|e| CmdError::Params(e.to_string()))?;
                validate_section(&mut new)?;
                return with_sect(s, |x| *x = new.clone());
            }
            s.push_ui_request(json!({"open": "pageSetup"}));
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        })
        .params(r#"{"section"?: SectionProps} (replaces the whole section, headers and footers included; checked as Size, Margins, Columns, Line Numbers and Page Borders are: numbers that aren't finite and margins that leave no room for text are refused, the rest is clamped to those commands' ranges; negative top and bottom margins stay, as exact margins)"#),
        CommandSpec::new("layout.verticalAlign", "Vertical Alignment", "Layout › Page Setup › Layout", |s, v| {
            let va = match p::str(v, "value") {
                Some("center") => doc4me_doc::props::VAlign::Center,
                Some("bottom") => doc4me_doc::props::VAlign::Bottom,
                _ => doc4me_doc::props::VAlign::Top,
            };
            with_sect(s, |x| x.valign = va)
        })
        .params(r#"{"value": "top|center|bottom"}"#),
        CommandSpec::new("layout.sectionRtl", "Right-to-Left Section", "Layout › Page Setup", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!sect(s).rtl);
            with_sect(s, |x| x.rtl = on)
        })
        .params(r#"{"value"?: bool} (true: the section's columns run right to left; without a value it toggles)"#),
        CommandSpec::new("layout.textDirection", "Text Direction", "Layout › Page Setup", text_direction).params(
            r#"{"value"?: "horizontal|down|up"} (also lrTb|tbRl|btLr; down: rotate all text 90°, lines top to bottom stacking right to left; up: 270°; default: the next after the current). In a table cell it turns the selected cells, in a text box the box; anywhere else the section(s) of the selection"#,
        ),
        CommandSpec::new("layout.differentFirstPage", "Different First Page", "Header & Footer › Options", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!sect_here(s).title_page);
            let page = super::hf::context(s);
            let result = with_sect(s, |x| x.title_page = on)?;
            super::hf::follow_page(s, page);
            Ok(result)
        })
        .params(r#"{"value"?: bool (default: toggle)} — the section being edited (or the caret's)"#),
        CommandSpec::new("layout.differentOddEven", "Different Odd & Even Pages", "Header & Footer › Options", |s, v| {
            s.doc.settings.even_odd_headers = p::bool(v, "value").unwrap_or(!s.doc.settings.even_odd_headers);
            let page = super::hf::context(s);
            super::hf::follow_page(s, page);
            sel_result(s)
        })
        .params(r#"{"value"?: bool (default: toggle)} — the whole document"#),
        CommandSpec::new("layout.pageNumberFormat", "Format Page Numbers", "Insert › Header & Footer › Page Number", |s, v| {
            let fmt = p::str(v, "format").map(doc4me_doc::section::NumFormat::from_ooxml);
            let start = match v.get("start") {
                _ if p::bool(v, "continue") == Some(true) => Some(None),
                Some(Value::Null) => Some(None),
                Some(_) => Some(Some(
                    p::u64(v, "start")
                        .ok_or_else(|| CmdError::Params("`start` must be a whole number from 0".into()))?
                        .min(100_000) as u32,
                )),
                None => None,
            };
            if fmt.is_none() && start.is_none() {
                return Ok(serde_json::to_value(sect_here(s)).unwrap_or(Value::Null));
            }
            with_sect(s, |x| {
                if let Some(f) = fmt {
                    x.page_num_format = f;
                }
                if let Some(start) = start {
                    x.page_num_start = start;
                }
            })
        })
        .params(r#"{"format"?: "decimal|lowerRoman|upperRoman|lowerLetter|upperLetter|thaiNumbers|thaiLetters|…", "start"?: n|null (null: continue from previous section), "continue"?: bool} — left out stays; no parameters returns the section being edited"#),
        CommandSpec::new("layout.documentGrid", "Document Grid", "Layout › Page Setup › Document Grid", document_grid).params(
            r#"{"type"?: "none|lines|linesAndChars|snapToChars", "linesPerPage"?: n (sets the line pitch from the text height), "charsPerLine"?: n (sets the character pitch from the text width), "linePitch"?: pt, "charSpace"?: n (4096ths of a point added to the default font size: the character pitch)} — left out stays as it is; returns the grid with its lines per page and characters per line"#,
        ),
        CommandSpec::new("layout.section", "Section Properties", "Layout › Page Setup", |s, _| {
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        })
        .pure(),
    ]
}

/// Line Numbers: on with a restart mode (`value`), or off (`none`). `start`, `countBy` and
/// `distance` change the numbering's options and turn it on (keeping its restart mode).
fn line_numbers(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::section::LineNumberRestart as R;
    let mode = p::str(v, "value");
    if mode == Some("none") {
        return with_sect(s, |x| x.line_numbers = None);
    }
    let restart = match mode {
        Some("restartPage") => Some(R::Page),
        Some("restartSection") => Some(R::Section),
        Some("continuous") => Some(R::Continuous),
        Some(x) => return Err(CmdError::Params(format!("unknown value `{x}`"))),
        None => None,
    };
    let start = p::u64(v, "start").map(|n| n.clamp(1, 32_767) as u32);
    let count_by = p::u64(v, "countBy").map(|n| n.clamp(1, 100) as u32);
    let distance = p::f32(v, "distance").map(|d| d.clamp(0.0, 1584.0));
    let options = start.is_some() || count_by.is_some() || distance.is_some();
    with_sect(s, |x| {
        // Options alone keep the current numbering's other settings; a new mode alone starts over.
        let mut l = match (&x.line_numbers, options) {
            (Some(cur), true) => cur.clone(),
            (None, true) => LineNumbering { restart: R::Continuous, ..Default::default() },
            _ => LineNumbering::default(),
        };
        if let Some(r) = restart.or(if options { None } else { Some(R::Continuous) }) {
            l.restart = r;
        }
        if let Some(n) = start {
            l.start = n;
        }
        if let Some(n) = count_by {
            l.count_by = n;
        }
        if let Some(d) = distance {
            l.distance = d;
        }
        x.line_numbers = Some(l);
    })
}

/// Hyphenation: automatic on or off, and its options (Hyphenation Options).
fn hyphenation(s: &mut Session, v: &Value) -> CmdResult {
    let st = &mut s.doc.settings;
    let options = ["zone", "caps", "limit"].iter().any(|k| v.get(*k).is_some_and(|x| !x.is_null()));
    match p::bool(v, "value") {
        Some(on) => st.auto_hyphenation = on,
        None if !options => st.auto_hyphenation = !st.auto_hyphenation,
        None => {}
    }
    if let Some(z) = p::f32(v, "zone") {
        st.hyphenation_zone = z.clamp(0.0, 1584.0);
    }
    if let Some(c) = p::bool(v, "caps") {
        st.hyphenate_caps = c;
    }
    if let Some(n) = p::u64(v, "limit") {
        st.consecutive_hyphen_limit = n.min(32_767) as u32;
    }
    Ok(json!({"value": st.auto_hyphenation, "zone": st.hyphenation_zone, "caps": st.hyphenate_caps, "limit": st.consecutive_hyphen_limit}))
}

/// Manual hyphenation: the next word after `from` that starts a line after a line wrapped at a
/// space, and could end the line before it if hyphenated. `points` are where a hyphen may go
/// (char indices into `word`); `suggest` is the last one whose first part fits on that line.
/// Accepting is `caret.set` to `pos` plus the chosen point, then `text.optionalHyphen`.
fn manual_hyphenation(s: &mut Session, v: &Value) -> CmdResult {
    let from = match v.get("from") {
        Some(f) if !f.is_null() => super::parse_pos(f).ok_or_else(|| CmdError::Params("bad `from`".into()))?,
        _ => s.sel.ordered().0,
    };
    let lim = doc4me_proof::hyphen::Limits::default();
    let caps = s.doc.settings.hyphenate_caps;
    let layout = s.layout();
    let mut best: Option<(Pos, Value)> = None;
    for page in &layout.pages {
        for it in &page.items {
            let doc4me_layout::Placed::Lines { story, path, para, l0, l1, .. } = it else { continue };
            if *story != StoryRef::Body {
                continue;
            }
            let Some(text) = s.doc.para_at(&Pos { story: *story, path: path.clone(), off: 0 }).map(|p| p.text.clone()) else { continue };
            for li in (*l0).max(1)..*l1 {
                let (Some(prev), Some(line)) = (para.lines.get(li - 1), para.lines.get(li)) else { continue };
                if prev.end != doc4me_layout::LineEnd::Wrap || prev.hyphen.is_some() {
                    continue;
                }
                let at = Pos { story: *story, path: path.clone(), off: line.start };
                if at < from || best.as_ref().is_some_and(|(b, _)| *b <= at) {
                    continue;
                }
                let Some(rest) = text.get(line.start..) else { continue };
                let len = rest.char_indices().find(|(_, c)| !(c.is_alphabetic() || *c == '\'' || *c == '\u{2019}')).map_or(rest.len(), |(i, _)| i);
                let Some(word) = rest.get(..len) else { continue };
                // A word with an optional hyphen already breaks where its author said.
                if rest.get(len..).is_some_and(|r| r.starts_with('\u{ad}'))
                    || word.chars().count() < lim.min_word
                    || (!caps && word.chars().all(char::is_uppercase))
                {
                    continue;
                }
                let points = doc4me_proof::hyphen::hyphen_points(word, &lim);
                // The room left at the end of the line above, and the width of each first part.
                let room = prev.right - prev.end_x();
                let hyphen_w = para
                    .x_of(li, line.start)
                    .zip(para.x_of(li, line.start + word.chars().next().map_or(0, char::len_utf8)))
                    .map_or(6.0, |(a, b)| (b - a) * 0.6);
                let fits = |pt: usize| {
                    let bytes = word.char_indices().nth(pt).map_or(word.len(), |(i, _)| i);
                    match (para.x_of(li, line.start), para.x_of(li, line.start + bytes)) {
                        (Some(a), Some(b)) => (b - a) + hyphen_w <= room,
                        _ => false,
                    }
                };
                let Some(suggest) = points.iter().copied().filter(|pt| fits(*pt)).max() else { continue };
                best = Some((at.clone(), json!({"word": word, "pos": super::pos_json(&at), "points": points, "suggest": suggest})));
            }
        }
    }
    Ok(best.map(|(_, v)| v).unwrap_or_else(|| json!({"done": true})))
}

fn block_of(s: &Session) -> usize {
    s.sel.focus.path.0.first().copied().unwrap_or(0) as usize
}

pub fn sect(s: &Session) -> SectionProps {
    let i = s.doc.section_index_of(block_of(s));
    s.doc.sections().get(i).map(|(_, x)| (*x).clone()).unwrap_or_default()
}

/// The section commands act on: while editing a header/footer, its page's section; else the caret's.
pub fn sect_here(s: &mut Session) -> SectionProps {
    match super::hf::editing_section_end(s) {
        Some(end) => {
            s.doc.sections().into_iter().find(|(section_end, _)| *section_end == end).map(|(_, section)| section.clone()).unwrap_or_default()
        }
        None => sect(s),
    }
}

fn selected_section_ends(s: &Session) -> Vec<usize> {
    let (anchor, focus) = s.sel.ordered();
    let (first_block, last_block) = (anchor.path.0.first().copied().unwrap_or(0) as usize, focus.path.0.first().copied().unwrap_or(0) as usize);
    let ends: Vec<usize> = s.doc.sections().iter().map(|(end, _)| *end).collect();
    let first = ends.iter().position(|end| first_block <= *end).unwrap_or(0);
    let last = ends.iter().position(|end| last_block <= *end).unwrap_or(first);
    (first..=last).map(|index| ends.get(index).copied().unwrap_or(0)).collect()
}

/// Apply to the selected sections, or the section of a header/footer being edited.
pub(crate) fn with_sect(s: &mut Session, f: impl Fn(&mut SectionProps)) -> CmdResult {
    if let Some(end) = super::hf::editing_section_end(s) {
        f(s.doc.section_mut(end));
        return Ok(serde_json::to_value(sect_here(s)).unwrap_or(Value::Null));
    }
    for block in selected_section_ends(s) {
        f(s.doc.section_mut(block));
    }
    Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
}

/// The text direction Layout › Text Direction would change: the caret cell's, the text box's,
/// or the section's.
pub fn text_direction_at(s: &Session) -> doc4me_doc::props::TextDirection {
    if let Some((tp, r, c)) = s.sel.focus.path.cell() {
        return s.doc.table(s.sel.focus.story, &tp).and_then(|t| t.rows.get(r)?.cells.get(c).map(|cl| cl.props.text_direction)).unwrap_or_default();
    }
    if let Some((_, id)) = super::objects::text_box_target(s) {
        return s.doc.parts.get(&id).map(|p| p.body.vert.turn()).unwrap_or_default();
    }
    sect(s).text_direction
}

/// Layout › Text Direction: like Word's button it works on what the caret is in — the selected
/// table cells, the text box, or else the section.
fn text_direction(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::props::{TextDirection, TextVert};
    let dir = match p::str(v, "value") {
        Some("horizontal" | "lrTb" | "horz") => Some(TextDirection::Horizontal),
        Some("down" | "tbRl" | "vert" | "rotate90") => Some(TextDirection::Down),
        Some("up" | "btLr" | "vert270" | "rotate270") => Some(TextDirection::Up),
        Some(x) => return Err(CmdError::Params(format!("unknown text direction `{x}`"))),
        None => None,
    };
    let dir = dir.unwrap_or(text_direction_at(s).next());
    if s.sel.focus.path.cell().is_some() {
        return super::table::text_direction(s, &json!({"value": dir.ooxml()}));
    }
    if super::objects::text_box_target(s).is_some() {
        let vert = match dir {
            TextDirection::Horizontal => TextVert::Horz,
            TextDirection::Down => TextVert::Vert,
            TextDirection::Up => TextVert::Vert270,
        };
        return super::objects::set_text_body(s, |b| b.vert = vert);
    }
    with_sect(s, |x| x.text_direction = dir)
}

/// The default font size (Normal style), which the character pitch is based on.
fn grid_font_size(s: &Session) -> f32 {
    let size = s.doc.styles.resolve_char(Some("Normal"), &doc4me_doc::CharProps::default()).size;
    if size.is_finite() { size.clamp(1.0, 1584.0) } else { 10.5 }
}

fn grid_result(x: &SectionProps, font_size: f32) -> Value {
    let g = x.doc_grid.unwrap_or_default();
    json!({
        "type": if g.kind == DocGridType::Default { "none" } else { g.kind.ooxml() },
        "linePitch": g.line_pitch(),
        "charSpace": g.char_space,
        "charPitch": g.char_pitch(font_size),
        "linesPerPage": x.grid_lines_per_page(),
        "charsPerLine": x.grid_chars_per_line(font_size),
    })
}

/// Layout › Page Setup › Document Grid: the grid type, lines per page and characters per line.
fn document_grid(s: &mut Session, v: &Value) -> CmdResult {
    let kind = match p::str(v, "type") {
        None => None,
        Some("none" | "default") => Some(DocGridType::Default),
        Some(t) => Some(DocGridType::from_ooxml(t).ok_or_else(|| CmdError::Params(format!("unknown grid type `{t}`")))?),
    };
    let lines = p::u64(v, "linesPerPage").map(|n| n.clamp(1, 1000) as f32);
    let chars = p::u64(v, "charsPerLine").map(|n| n.clamp(1, 1000) as f32);
    let line_pitch = p::f32(v, "linePitch").map(|x| x.clamp(MIN_GRID_PITCH, MAX_GRID_PITCH));
    let char_space =
        v.get("charSpace").and_then(Value::as_f64).filter(|x| x.is_finite()).map(|x| x.clamp(-(MAX_CHAR_SPACE as f64), MAX_CHAR_SPACE as f64) as i32);
    let size = grid_font_size(s);
    if kind.is_none() && lines.is_none() && chars.is_none() && line_pitch.is_none() && char_space.is_none() {
        return Ok(grid_result(&sect(s), size));
    }
    with_sect(s, |x| {
        let mut g = x.doc_grid.unwrap_or_default();
        if let Some(k) = kind {
            g.kind = k;
        }
        if let Some(n) = lines {
            g.line_pitch = (x.text_height() / n).clamp(MIN_GRID_PITCH, MAX_GRID_PITCH);
        }
        if let Some(pt) = line_pitch {
            g.line_pitch = pt;
        }
        if let Some(n) = chars {
            g.char_space = DocGrid::char_space_for(x.text_width() / n, size);
        }
        if let Some(cs) = char_space {
            g.char_space = cs;
        }
        x.doc_grid = Some(g);
    })?;
    Ok(grid_result(&sect(s), size))
}

fn margins(s: &mut Session, v: &Value) -> CmdResult {
    let preset = p::str(v, "preset");
    let (t, b, l, r) = match preset {
        Some("normal") => (72.0, 72.0, 72.0, 72.0),
        Some("narrow") => (36.0, 36.0, 36.0, 36.0),
        Some("moderate") => (72.0, 72.0, 54.0, 54.0),
        Some("wide") => (72.0, 72.0, 144.0, 144.0),
        Some("mirrored") => (72.0, 72.0, 90.0, 72.0),
        Some("office2003") => (72.0, 72.0, 90.0, 90.0),
        Some(x) => return Err(CmdError::Params(format!("unknown preset `{x}`"))),
        None => {
            let c = sect(s);
            (
                p::f32(v, "top").unwrap_or(c.margin_top),
                p::f32(v, "bottom").unwrap_or(c.margin_bottom),
                p::f32(v, "left").unwrap_or(c.margin_left),
                p::f32(v, "right").unwrap_or(c.margin_right),
            )
        }
    };
    let gutter = p::f32(v, "gutter");
    let cur = sect(s);
    if l + r + gutter.unwrap_or(cur.gutter) > cur.page_w - 36.0 || t + b > cur.page_h - 36.0 {
        return Err(CmdError::Params("margins leave no room for text".into()));
    }
    // A preset picks mirrored or not; plain numbers (a ruler drag, an agent) keep the setting.
    if preset.is_some() {
        s.doc.settings.mirror_margins = preset == Some("mirrored");
    }
    if let Some(mirror) = p::bool(v, "mirror") {
        s.doc.settings.mirror_margins = mirror;
    }
    with_sect(s, |x| {
        x.margin_top = t.max(0.0);
        x.margin_bottom = b.max(0.0);
        x.margin_left = l.max(0.0);
        x.margin_right = r.max(0.0);
        if let Some(g) = gutter {
            x.gutter = g.max(0.0);
        }
    })
}

/// Checks a whole section handed to `layout.pageSetup` by the rules of Size, Margins, Columns,
/// Line Numbers, Footnotes and Page Borders: a non-finite number or margins that leave no room
/// for text is an error; the rest is clamped to the ranges those commands use.
fn validate_section(x: &mut SectionProps) -> Result<(), CmdError> {
    let bad = |what: &str| CmdError::Params(format!("section: {what} must be a finite number"));
    let finite = [x.page_w, x.page_h, x.margin_top, x.margin_bottom, x.margin_left, x.margin_right, x.header, x.footer, x.gutter, x.columns.space];
    if finite.iter().any(|n| !n.is_finite()) {
        return Err(bad("sizes, margins, distances and column gaps"));
    }
    if x.columns.widths.iter().any(|(w, sp)| !w.is_finite() || !sp.is_finite()) {
        return Err(bad("column widths"));
    }
    if x.line_numbers.as_ref().is_some_and(|l| !l.distance.is_finite()) {
        return Err(bad("the line number distance"));
    }
    if x.doc_grid.as_ref().is_some_and(|g| !g.line_pitch.is_finite()) {
        return Err(bad("the grid pitch"));
    }
    if x.page_borders.as_ref().is_some_and(|b| border_sides(b).any(|d| !d.width.is_finite() || !d.space.is_finite())) {
        return Err(bad("page border widths and distances"));
    }
    x.page_w = x.page_w.clamp(MIN_PAGE_SIDE, MAX_PAGE_SIDE);
    x.page_h = x.page_h.clamp(MIN_PAGE_SIDE, MAX_PAGE_SIDE);
    // Like Size, the orientation follows the sides.
    if x.page_w != x.page_h {
        x.landscape = x.page_w > x.page_h;
    }
    // Negative top/bottom margins encode Word's exact (fixed) margins and must survive round-trips.
    x.margin_left = x.margin_left.max(0.0);
    x.margin_right = x.margin_right.max(0.0);
    x.header = x.header.clamp(0.0, x.page_h);
    x.footer = x.footer.clamp(0.0, x.page_h);
    x.gutter = x.gutter.clamp(0.0, MAX_PAGE_SIDE);
    // A page narrower than the usual text room (the smallest is 0.1") needs only margins that
    // leave the whole of it: zero margins, gutter included.
    let room = |side: f32| MIN_TEXT_ROOM.min(side);
    if x.margin_left + x.margin_right + x.gutter > x.page_w - room(x.page_w) || x.margin_top.abs() + x.margin_bottom.abs() > x.page_h - room(x.page_h)
    {
        return Err(CmdError::Params("margins leave no room for text".into()));
    }
    x.columns.space = x.columns.space.clamp(0.0, 300.0);
    x.columns.widths.truncate(12);
    for (w, sp) in &mut x.columns.widths {
        *w = w.clamp(18.0, MAX_PAGE_SIDE);
        *sp = sp.clamp(0.0, 300.0);
    }
    // As in Columns: custom widths set the count; a single width is no custom layout.
    if x.columns.widths.len() > 1 {
        x.columns.count = x.columns.widths.len() as u32;
    } else {
        x.columns.widths.clear();
        x.columns.count = x.columns.count.clamp(1, 12);
    }
    if let Some(l) = &mut x.line_numbers {
        l.start = l.start.clamp(1, 32_767);
        l.count_by = l.count_by.clamp(1, 100);
        l.distance = l.distance.clamp(0.0, 1584.0);
    }
    if let Some(g) = &mut x.doc_grid {
        g.line_pitch = g.line_pitch.clamp(MIN_GRID_PITCH, MAX_GRID_PITCH);
        g.char_space = g.char_space.clamp(-MAX_CHAR_SPACE, MAX_CHAR_SPACE);
    }
    x.page_num_start = x.page_num_start.map(|n| n.min(100_000));
    for n in [&mut x.footnote_pr, &mut x.endnote_pr] {
        n.num_start = n.num_start.map(|v| v.clamp(1, MAX_NOTE_START));
    }
    // Page Borders: width 0.25–6 pt, distance from the text 0–31 pt.
    if let Some(b) = &mut x.page_borders {
        for d in border_sides_mut(b) {
            d.width = d.width.clamp(0.25, 6.0);
            d.space = d.space.clamp(0.0, 31.0);
        }
    }
    Ok(())
}

fn border_sides(b: &Borders) -> impl Iterator<Item = &Border> {
    [&b.top, &b.left, &b.bottom, &b.right, &b.between, &b.inside_v].into_iter().flatten()
}

fn border_sides_mut(b: &mut Borders) -> impl Iterator<Item = &mut Border> {
    [&mut b.top, &mut b.left, &mut b.bottom, &mut b.right, &mut b.between, &mut b.inside_v].into_iter().flatten()
}

fn size(s: &mut Session, v: &Value) -> CmdResult {
    let (w, h) = if let Some(n) = p::str(v, "name") {
        let (_, w, h) = doc4me_geom::PAPER_SIZES
            .iter()
            .find(|(name, _, _)| name.eq_ignore_ascii_case(n))
            .ok_or_else(|| CmdError::Params(format!("unknown paper `{n}`")))?;
        (*w, *h)
    } else {
        (p::req_f32(v, "width")?, p::req_f32(v, "height")?)
    };
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return Err(CmdError::Params("a page's sides are positive numbers of points".into()));
    }
    let (w, h) = (w.clamp(MIN_PAGE_SIDE, MAX_PAGE_SIDE), h.clamp(MIN_PAGE_SIDE, MAX_PAGE_SIDE));
    with_sect(s, |x| {
        let (pw, ph) = if x.landscape { (w.max(h), w.min(h)) } else { (w.min(h), w.max(h)) };
        x.page_w = pw;
        x.page_h = ph;
    })
}

fn columns(s: &mut Session, v: &Value) -> CmdResult {
    let preset = p::str(v, "preset");
    let space = p::f32(v, "space").unwrap_or(36.0).clamp(0.0, 300.0);
    let sep = p::bool(v, "separator").unwrap_or(false);
    let tw = sect(s).text_width();
    // Unequal columns: (width, space after) each, as the Columns dialog sends them.
    let custom = match v.get("widths").filter(|w| !w.is_null()) {
        Some(w) => Some(column_widths(w, tw)?),
        None => None,
    };
    let count = match &custom {
        Some(c) => c.len() as u64,
        None => p::u64(v, "count").unwrap_or(match preset {
            Some("left") | Some("right") => 2,
            _ => 1,
        }),
    };
    if !(1..=12).contains(&count) {
        return Err(CmdError::Params("columns must be 1–12".into()));
    }
    let widths = match (custom, preset) {
        (Some(c), _) if c.len() > 1 => c,
        (Some(_), _) => Vec::new(),
        (None, Some("left")) => vec![((tw - space) / 3.0, space), ((tw - space) * 2.0 / 3.0, 0.0)],
        (None, Some("right")) => vec![((tw - space) * 2.0 / 3.0, space), ((tw - space) / 3.0, 0.0)],
        _ => Vec::new(),
    };
    // Equal columns keep one spacing; unequal ones remember the first gap for a later switch back.
    let space = widths.first().map(|w| w.1).unwrap_or(space);
    let cols = Columns { count: count as u32, space, separator: sep, widths };
    let default = if selection_sectionable(s) { "selection" } else { "section" };
    match p::str(v, "apply").unwrap_or(default) {
        "section" => with_sect(s, |x| x.columns = cols.clone()),
        "document" => {
            let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
            for e in ends {
                s.doc.section_mut(e).columns = cols.clone();
            }
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        }
        // From the caret on: a continuous section break first, then the new section's columns.
        "forward" => {
            let start = s.sel.ordered().0;
            s.sel = Selection::caret(start);
            breaks(s, &json!({"kind": "continuous"}))?;
            with_sect(s, |x| x.columns = cols.clone())
        }
        "selection" => {
            let (first, last) = section_selected_text(s)?;
            let ends: Vec<_> = s.doc.sections().into_iter().map(|(end, _)| end).filter(|end| *end >= first && *end <= last).collect();
            for end in ends {
                let section = s.doc.section_mut(end);
                let width: f32 = cols.widths.iter().map(|(w, gap)| w + gap).sum();
                if width > section.text_width() + 1.0
                    || cols.widths.is_empty() && cols.count > 1 && cols.space * (cols.count - 1) as f32 >= section.text_width()
                {
                    return Err(CmdError::Params("the columns are wider than the selected section".into()));
                }
                section.columns = cols.clone();
            }
            Ok(serde_json::to_value(sect(s)).unwrap_or(Value::Null))
        }
        x => Err(CmdError::Params(format!("unknown apply `{x}` (section, document, forward or selection)"))),
    }
}

/// The Columns gallery can isolate a selection with continuous section breaks.
pub fn selection_sectionable(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    a != b && [&a, &b].into_iter().all(|p| p.story == StoryRef::Body && p.path.depth() == 0 && s.doc.para_at(p).is_some())
}

fn section_selected_text(s: &mut Session) -> Result<(usize, usize), CmdError> {
    if !selection_sectionable(s) {
        return Err(CmdError::Params("select text in the main story outside tables".into()));
    }
    let forward = s.sel.anchor <= s.sel.focus;
    let (a, mut b) = s.sel.ordered();
    let ends_with_break = |s: &Session, i: usize| s.doc.body.get(i).and_then(|block| block.as_para()).is_some_and(|p| p.section.is_some());
    if b.off == 0 && b.path.last() > a.path.last() && ends_with_break(s, b.path.last() - 1) {
        b.path = b.path.with_last(b.path.last() - 1);
        b.off = s.doc.para_at(&b).map_or(0, |p| p.len());
    }
    if a == b {
        return Err(CmdError::Params("select text to format with columns".into()));
    }
    let at_end = s.doc.para_at(&b).is_some_and(|p| p.len() == b.off);
    if !(at_end && (ends_with_break(s, b.path.last()) || b.path.last() + 1 == s.doc.body.len())) {
        s.sel = Selection::caret(b.clone());
        breaks(s, &json!({"kind": "continuous"}))?;
    }
    let (first, last) = if a.off == 0 && (a.path.last() == 0 || ends_with_break(s, a.path.last() - 1)) {
        (a, b)
    } else {
        s.sel = Selection::caret(a.clone());
        breaks(s, &json!({"kind": "continuous"}))?;
        let start = s.sel.focus.clone();
        let end = shifted_by_split(&b, &a, &start);
        (start, end)
    };
    let blocks = (first.path.last(), last.path.last());
    s.sel = if forward { Selection { anchor: first, focus: last } } else { Selection { anchor: last, focus: first } };
    Ok(blocks)
}

/// `[[width, space after], …]` in points: 1–12 columns, each at least 0.25", that fit the text
/// width (`tw`).
fn column_widths(v: &Value, tw: f32) -> Result<Vec<(f32, f32)>, CmdError> {
    let bad = || CmdError::Params("widths: [[width, space after], …] in points, 1–12 columns".into());
    let a = v.as_array().filter(|a| (1..=12).contains(&a.len())).ok_or_else(bad)?;
    let mut out = Vec::with_capacity(a.len());
    for (i, c) in a.iter().enumerate() {
        let num = |k: usize| c.get(k).and_then(Value::as_f64).map(|x| x as f32).filter(|x| x.is_finite());
        let w = num(0).ok_or_else(bad)?;
        // The last column has no space after it.
        let sp = if i + 1 == a.len() { 0.0 } else { num(1).unwrap_or(0.0) };
        if w < 18.0 || !(0.0..=300.0).contains(&sp) {
            return Err(CmdError::Params("each column must be at least 0.25\" wide, with 0–300 pt after it".into()));
        }
        out.push((w, sp));
    }
    let total: f32 = out.iter().map(|(w, sp)| w + sp).sum();
    if total > tw + 1.0 {
        return Err(CmdError::Params(format!("the columns ({total:.0} pt) are wider than the text ({tw:.0} pt)")));
    }
    Ok(out)
}

fn breaks(s: &mut Session, v: &Value) -> CmdResult {
    let kind = p::str(v, "kind").unwrap_or("page");
    let start = match kind {
        "page" => return super::text::specs().iter().find(|c| c.id == "text.pageBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s)),
        "column" => return super::text::specs().iter().find(|c| c.id == "text.columnBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s)),
        "textWrapping" => {
            return super::text::specs().iter().find(|c| c.id == "text.lineBreak").map(|c| (c.run)(s, v)).unwrap_or_else(|| sel_result(s));
        }
        "nextPage" => SectionStart::NextPage,
        "continuous" => SectionStart::Continuous,
        "evenPage" => SectionStart::EvenPage,
        "oddPage" => SectionStart::OddPage,
        x => return Err(CmdError::Params(format!("unknown break `{x}`"))),
    };
    // A section break goes just before the selection and never replaces it, as in Word (#852:
    // selected text was deleted, so the first section lost its text).
    let old = s.sel.clone();
    let (at, end) = old.ordered();
    if at.story != doc4me_doc::StoryRef::Body || at.path.depth() > 0 {
        return Err(CmdError::Failed("section breaks go in the main text".into()));
    }
    // Section break: the paragraph before the caret ends a section with the current props; the
    // new section (after) takes them too and starts as requested.
    s.sel = Selection::caret(at.clone());
    let cur = sect(s);
    let new = match s.doc.split_paragraph(&at) {
        Ok(p) => p,
        Err(e) => {
            s.sel = old;
            return Err(e.into());
        }
    };
    let ended = at.path.clone();
    let para = s.doc.para_mut(at.story, &ended)?;
    let mut props = cur;
    // The start type belongs to the section that begins after the break.
    let next_block = new.path.last();
    para.section = Some(Box::new(props.clone()));
    props.start = start;
    *s.doc.section_mut(next_block) = props;
    // The selection keeps its text, which now starts the new section.
    let first = Pos { off: 0, ..new };
    let last = shifted_by_split(&end, &at, &first);
    s.sel = if old.anchor <= old.focus { Selection { anchor: first, focus: last } } else { Selection { anchor: last, focus: first } };
    let _ = Block::Para;
    sel_result(s)
}

/// Where `p` lands after the top-level body paragraph at `at` was split there, the second half
/// starting at `new`: later text in that paragraph moves into the new one, later blocks move down.
fn shifted_by_split(p: &Pos, at: &Pos, new: &Pos) -> Pos {
    if p.story != at.story {
        return p.clone();
    }
    if p.path == at.path {
        return if p.off >= at.off { Pos { off: p.off.saturating_sub(at.off), ..new.clone() } } else { p.clone() };
    }
    let mut q = p.clone();
    if let (Some(first), Some(i)) = (q.path.0.first_mut(), at.path.0.first())
        && *first > *i
    {
        *first = first.saturating_add(1);
    }
    q
}

const FIT_BUDGET_PROPERTY: &str = "Doc4Me.FitOnePageBudget.v1";
const FIT_BASELINE_PROPERTY: &str = "Doc4Me.FitOnePageTypography.v1";
const FIT_BASELINE_MAX_BYTES: usize = 1024 * 1024;

/// Resolved typography uses the units DOCX stores, so save and reopen preserves matching.
/// Paragraph contents identify the same formatting across a reorder without storing the text
/// in the metadata. If document edits prevent matching, leave the corresponding budget charged.
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct FitTypography {
    fonts: Option<Vec<FitParagraphFont>>,
    spacing: Option<Vec<(u64, [i32; 4])>>,
}

#[derive(PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
struct FitParagraphFont {
    text_key: u64,
    sizes: Vec<(usize, [i32; 2])>,
}

impl FitTypography {
    fn read(doc: &doc4me_doc::Document) -> Self {
        doc.custom_prop(FIT_BASELINE_PROPERTY)
            .filter(|value| value.len() <= FIT_BASELINE_MAX_BYTES)
            .and_then(|value| serde_json::from_str(value).ok())
            .unwrap_or_default()
    }

    fn collect(doc: &doc4me_doc::Document, paths: &[(StoryRef, doc4me_doc::Path)]) -> Self {
        use doc4me_doc::props::LineSpacing;
        use std::hash::BuildHasher;
        let mut fonts = Vec::new();
        let mut spacing = Vec::new();
        let mut remaining_runs = 40_000usize;
        let units = |n: f32, scale: f32| (n * scale).round() as i32;
        let hash = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default();
        for (story, path) in paths {
            let Some(para) = doc.para(*story, path) else { continue };
            let text_key = hash.hash_one(&para.text);
            let props = doc.styles.resolve_para(&para.props);
            let (rule, line) = match props.line_spacing {
                LineSpacing::Multiple(m) => (0, units(m, 240.0)),
                LineSpacing::AtLeast(p) => (1, units(p, 20.0)),
                LineSpacing::Exactly(p) => (2, units(p, 20.0)),
            };
            spacing.push((text_key, [units(props.space_before, 20.0), units(props.space_after, 20.0), rule, line]));
            let mut end = 0;
            let mut sizes: Vec<(usize, [i32; 2])> = Vec::new();
            if let Some(remaining) = remaining_runs.checked_sub(para.runs.len() + 1) {
                remaining_runs = remaining;
                let style = para.props.style.as_deref();
                let font = |c| {
                    let resolved = doc.styles.resolve_char(style, c);
                    [units(resolved.size, 2.0), units(resolved.size_cs, 2.0)]
                };
                for run in &para.runs {
                    end += run.len;
                    let size = font(&run.props);
                    if let Some((prev, before)) = sizes.last_mut()
                        && *before == size
                    {
                        *prev = end;
                    } else {
                        sizes.push((end, size));
                    }
                }
                sizes.push((para.len().saturating_add(1), font(&para.mark)));
                fonts.push(FitParagraphFont { text_key, sizes });
            } else {
                remaining_runs = 0;
            }
        }
        fonts.sort_unstable();
        spacing.sort_unstable();
        Self { fonts: (remaining_runs > 0).then_some(fonts), spacing: Some(spacing) }
    }

    fn active_budget(&self, current: &Self, (delta, spacing): (f32, f32)) -> (f32, f32) {
        let fonts_restored = self.fonts.is_some() && self.fonts == current.fonts;
        let spacing_restored = self.spacing.is_some() && self.spacing == current.spacing;
        (if fonts_restored { 0.0 } else { delta }, if spacing_restored { 1.0 } else { spacing })
    }
}

fn fit_budget(doc: &doc4me_doc::Document) -> (f32, f32) {
    doc.custom_prop(FIT_BUDGET_PROPERTY)
        .and_then(|value| {
            let (delta, spacing) = value.split_once(',')?;
            let delta = delta.parse().ok()?;
            let spacing = spacing.parse().ok()?;
            ((0.0..=10.0).contains(&delta) && (0.90..=1.0).contains(&spacing)).then_some((delta, spacing))
        })
        .unwrap_or((0.0, 1.0))
}

fn fit_one_page(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_layout::{LayoutCache, LayoutOptions, layout};
    if s.doc.settings.protect_formatting {
        return Err(CmdError::Disabled("Fit One Page is unavailable when formatting is restricted".into()));
    }
    if s.doc.settings.track_changes {
        return Err(CmdError::Disabled("Fit One Page is unavailable while tracking changes".into()));
    }
    let max = p::f32(v, "maxDeltaPt").unwrap_or(2.0);
    let step = p::f32(v, "stepPt").unwrap_or(0.5);
    if !(0.0..=10.0).contains(&max) || !step.is_finite() || step <= 0.0 {
        return Err(CmdError::Params("maxDeltaPt must be 0–10 and stepPt must be positive".into()));
    }
    let spacing = p::bool(v, "adjustSpacing").unwrap_or(true);
    let mut paths = Vec::new();
    for story in s.doc.counted_stories() {
        for path in s.doc.para_paths(story) {
            if paths.len() >= 10_000 {
                return Err(CmdError::Failed("this document has too many paragraphs to fit in one operation".into()));
            }
            if story == StoryRef::Body
                && s.doc.para(story, &path).is_some_and(|para| {
                    para.text.contains(doc4me_doc::para::PAGE_BREAK)
                        || s.doc.styles.resolve_para(&para.props).page_break_before
                        || para.section.as_ref().is_some_and(|section| section.start != SectionStart::Continuous)
                })
            {
                return Err(CmdError::Failed("explicit page or section breaks prevent fitting".into()));
            }
            paths.push((story, path));
        }
    }
    let pages = s.export_layout().pages.len();
    if pages <= 1 {
        return Err(CmdError::Failed("the document already fits on one page".into()));
    }
    let options = LayoutOptions::default();
    let mut candidates = Vec::new();
    if spacing {
        candidates.extend([(0.0, 0.94), (0.0, 0.90)]);
    }
    let steps = (max / step).floor().min(24.0) as u32;
    let fine = (1..=steps).map(|n| n as f32 * step);
    let coarse_start = if max / step > 24.0 { ((steps as f32 * step * 2.0).floor() as u32) + 1 } else { 21 };
    let coarse = (coarse_start..=(max * 2.0).floor() as u32).map(|n| n as f32 * 0.5);
    for delta in fine.chain(coarse).filter(|d| *d <= max) {
        candidates.push((delta, 1.0));
        if spacing {
            candidates.push((delta, 0.90));
        }
    }
    let mut baseline = FitTypography::read(&s.doc);
    let current = FitTypography::collect(&s.doc, &paths);
    let (previous_delta, previous_spacing) = baseline.active_budget(&current, fit_budget(&s.doc));
    if previous_delta == 0.0 {
        baseline.fonts = current.fonts;
    }
    if previous_spacing == 1.0 {
        baseline.spacing = current.spacing;
    }
    for (delta, factor) in candidates {
        if (delta > 0.0 && previous_delta > 0.0 && previous_delta + delta > 1.0)
            || (factor < 1.0 && previous_spacing < 1.0 && previous_spacing * factor < 0.94)
        {
            continue;
        }
        let mut candidate = s.doc.clone();
        let scale = |size: f32| (size - delta).max(size.min(8.5));
        if delta > 0.0 {
            super::design::scale_style_fonts(&mut candidate, scale);
        }
        if factor < 1.0 {
            let styles = std::sync::Arc::make_mut(&mut candidate.styles);
            shrink_spacing(&mut styles.default_para, factor);
            for style in &mut styles.styles {
                shrink_spacing(&mut style.para, factor);
            }
        }
        for (story, path) in &paths {
            let para = candidate.para_mut(*story, path)?;
            if delta > 0.0 {
                for props in para.runs.iter_mut().map(|run| &mut run.props).chain(std::iter::once(&mut para.mark)) {
                    if props.vert_align.is_none() {
                        props.size = props.size.map(scale);
                        props.size_cs = props.size_cs.map(scale);
                    }
                }
            }
            shrink_spacing(&mut para.props, factor);
            para.touch();
        }
        let after = layout(&candidate, &mut LayoutCache::new(), &options).pages.len();
        if after == pages - 1 {
            candidate.set_custom_prop(FIT_BUDGET_PROPERTY, &format!("{},{}", previous_delta + delta, previous_spacing * factor));
            if let Ok(value) = serde_json::to_string(&baseline) {
                candidate.set_custom_prop(FIT_BASELINE_PROPERTY, if value.len() <= FIT_BASELINE_MAX_BYTES { &value } else { "{}" });
            }
            s.doc = candidate;
            return Ok(json!({"before": pages, "after": after, "delta": delta, "spacing": factor}));
        }
    }
    Err(CmdError::Failed("the document does not fit on one fewer page within the formatting limits".into()))
}

fn shrink_spacing(props: &mut doc4me_doc::props::ParaProps, factor: f32) {
    use doc4me_doc::props::LineSpacing;
    if factor >= 1.0 {
        return;
    }
    props.space_before = props.space_before.map(|pts| pts * factor);
    props.space_after = props.space_after.map(|pts| pts * factor);
    if let Some(LineSpacing::Multiple(multiple)) = props.line_spacing {
        props.line_spacing = Some(LineSpacing::Multiple((multiple * factor).max(multiple.min(0.94))));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn fit_budget_follows_undo_redo_and_the_saved_document() {
        let mut doc = doc4me_doc::Document::from_text(&"A line of text\n".repeat(16));
        let (mut too_short, mut fits) = (220.0, 720.0);
        for _ in 0..12 {
            let height = (too_short + fits) / 2.0;
            doc.last_section.page_h = height;
            if Session::new(doc.clone()).export_layout().pages.len() == 1 {
                fits = height;
            } else {
                too_short = height;
            }
        }
        doc.last_section.page_h = too_short;
        let mut session = Session::new(doc);
        let result = session.run("layout.fitOnePage", &json!({})).unwrap();
        assert_eq!(result["after"], 1);
        let budget = fit_budget(&session.doc);
        assert_ne!(budget, (0.0, 1.0));
        assert!(session.undo());
        assert_eq!(fit_budget(&session.doc), (0.0, 1.0));
        assert!(session.redo());
        assert_eq!(fit_budget(&session.doc), budget);
        let bytes = doc4me_docx::write(&session.doc).unwrap();
        session.set_document(doc4me_docx::read(&bytes).unwrap());
        assert_eq!(fit_budget(&session.doc), budget);
        session.set_document(doc4me_doc::Document::new());
        assert_eq!(fit_budget(&session.doc), (0.0, 1.0));
        session.doc.set_custom_prop(FIT_BUDGET_PROPERTY, "NaN,0");
        assert_eq!(fit_budget(&session.doc), (0.0, 1.0));
    }

    #[test]
    fn fit_budget_restores_font_and_spacing_independently_after_reopen_and_reorder() {
        let mut doc = doc4me_doc::Document::from_text("First\nSecond");
        let paths: Vec<_> = doc.para_paths(StoryRef::Body).into_iter().map(|path| (StoryRef::Body, path)).collect();
        let original_styles = doc.styles.clone();
        let baseline = FitTypography::collect(&doc, &paths);
        doc.set_custom_prop(FIT_BASELINE_PROPERTY, &serde_json::to_string(&baseline).unwrap());
        doc.set_custom_prop(FIT_BUDGET_PROPERTY, "1,0.94");
        super::super::design::scale_style_fonts(&mut doc, |n| n - 1.0);
        std::sync::Arc::make_mut(&mut doc.styles).default_para.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(0.94));
        doc.body.swap(0, 1);
        let doc = doc4me_docx::read(&doc4me_docx::write(&doc).unwrap()).unwrap();
        let active = |doc: &doc4me_doc::Document| FitTypography::read(doc).active_budget(&FitTypography::collect(doc, &paths), fit_budget(doc));
        assert_eq!(active(&doc), (1.0, 0.94));
        let mut fonts = doc.clone();
        let reduced_spacing = fonts.styles.default_para.line_spacing;
        fonts.styles = original_styles.clone();
        std::sync::Arc::make_mut(&mut fonts.styles).default_para.line_spacing = reduced_spacing;
        assert_eq!(active(&fonts), (0.0, 0.94));
        let mut spacing = doc;
        std::sync::Arc::make_mut(&mut spacing.styles).default_para.line_spacing = original_styles.default_para.line_spacing;
        assert_eq!(active(&spacing), (1.0, 1.0));
    }

    use super::*;

    fn doc() -> Session {
        Session::new(doc4me_doc::Document::from_text("one\ntwo\nthree"))
    }

    /// Layout › Text Direction turns the section, or the table cell the caret is in; one undo step.
    #[test]
    fn text_direction_turns_the_section_or_the_cell() {
        use doc4me_doc::props::TextDirection;
        let mut s = doc();
        s.run("layout.textDirection", &json!({"value": "down"})).unwrap();
        assert_eq!(sect(&s).text_direction, TextDirection::Down);
        assert_eq!(text_direction_at(&s), TextDirection::Down);
        // Without a value: the next one, like Word's button.
        s.run("layout.textDirection", &json!({})).unwrap();
        assert_eq!(sect(&s).text_direction, TextDirection::Up);
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(sect(&s).text_direction, TextDirection::Down);
        assert!(s.run("layout.textDirection", &json!({"value": "diagonal"})).is_err());
        assert_eq!(sect(&s).text_direction, TextDirection::Down);
        // In a table cell it turns the cell, not the section.
        s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
        assert!(s.sel.focus.path.cell().is_some());
        s.run("layout.textDirection", &json!({"value": "btLr"})).unwrap();
        assert_eq!(text_direction_at(&s), TextDirection::Up);
        assert_eq!(sect(&s).text_direction, TextDirection::Down);
    }

    /// #852: a continuous section break with text selected goes before the selection and keeps
    /// it, as in Word; it used to delete the text, so the first section came out empty. Saved and
    /// opened again, both sections' text lays out on page 1, the second below the first.
    #[test]
    fn section_break_keeps_the_selected_text() {
        let mut s = Session::new(doc4me_doc::Document::from_text("one\ntwo"));
        s.run("select.text", &json!({"text": "one"})).unwrap();
        s.run("layout.break", &json!({"kind": "continuous"})).unwrap();
        assert_eq!(s.selected_text(), "one");
        assert_eq!(s.doc.sections().len(), 2);
        let texts = |d: &doc4me_doc::Document| -> Vec<String> {
            d.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.plain_text().to_string()) } else { None }).collect()
        };
        assert_eq!(texts(&s.doc), ["", "one", "two"]);
        // A backward selection in the middle of a paragraph keeps its text and direction too.
        let mut s = Session::new(doc4me_doc::Document::from_text("alpha beta\ngamma"));
        let p = |off| Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off };
        s.sel = Selection { anchor: p(10), focus: p(6) };
        s.run("layout.break", &json!({"kind": "continuous"})).unwrap();
        assert_eq!(s.selected_text(), "beta");
        assert!(s.sel.anchor > s.sel.focus);
        assert_eq!(texts(&s.doc), ["alpha ", "beta", "gamma"]);

        // The issue's document: "one", a continuous break, "two" — both on page 1 after a round trip.
        let mut s = Session::new(doc4me_doc::Document::from_text("one\ntwo"));
        s.run("select.text", &json!({"text": "one"})).unwrap();
        s.run("caret.end", &json!({})).unwrap();
        s.run("layout.break", &json!({"kind": "continuous"})).unwrap();
        let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(back.sections().len(), 2);
        assert_eq!(back.last_section.start, SectionStart::Continuous);
        let mut s = Session::new(back);
        let l = s.layout();
        assert_eq!(l.pages.len(), 1);
        let mut lines: Vec<(String, f32)> = l.pages[0]
            .items
            .iter()
            .filter_map(|it| match it {
                crate::layout::Placed::Lines { path, y, .. } => {
                    let Some(Block::Para(p)) = s.doc.body.get(path.last()).map(|b| &**b) else { return None };
                    (!p.plain_text().is_empty()).then(|| (p.plain_text().to_string(), *y))
                }
                _ => None,
            })
            .collect();
        lines.sort_by(|a, b| a.1.total_cmp(&b.1));
        let order: Vec<&str> = lines.iter().map(|(t, _)| t.as_str()).collect();
        assert_eq!(order, ["one", "two"]);
    }

    /// More Columns: unequal widths with a line between, as one undo step.
    #[test]
    fn unequal_columns_with_a_line_between() {
        let mut s = doc();
        let tw = sect(&s).text_width();
        s.run("layout.columns", &json!({"widths": [[150.0, 24.0], [tw - 174.0, 0.0]], "separator": true})).unwrap();
        let c = sect(&s).columns;
        assert_eq!((c.count, c.separator, c.widths.len()), (2, true, 2));
        assert_eq!(c.widths.first(), Some(&(150.0, 24.0)));
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(sect(&s).columns, Columns::default());
        // Too wide, too narrow, too many, or nonsense: refused.
        for bad in [json!([[tw, 36.0], [100.0, 0.0]]), json!([[5.0, 0.0], [100.0, 0.0]]), json!(vec![[40.0, 0.0]; 13]), json!("x")] {
            assert!(s.run("layout.columns", &json!({"widths": bad})).is_err(), "{bad}");
        }
    }

    /// Apply to: the whole document, or from the caret on (a continuous section break first).
    #[test]
    fn columns_apply_to_the_document_or_from_the_caret_on() {
        let mut s = doc();
        s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
        s.run("layout.columns", &json!({"count": 3, "apply": "document"})).unwrap();
        assert!(s.doc.sections().iter().all(|(_, x)| x.columns.count == 3));
        let mut s = doc();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("layout.columns", &json!({"count": 2, "apply": "forward"})).unwrap();
        let counts: Vec<u32> = s.doc.sections().iter().map(|(_, x)| x.columns.count).collect();
        assert_eq!(counts, vec![1, 2]);
        assert_eq!(s.doc.last_section.start, SectionStart::Continuous);
        assert!(s.run("layout.columns", &json!({"count": 2, "apply": "elsewhere"})).is_err());
    }

    #[test]
    fn columns_apply_to_selected_text_and_survive_reopening() {
        let mut s = Session::new(doc4me_doc::Document::from_text("Before Selected After"));
        let pos = |off| json!({"story": "body", "path": [0], "off": off});
        s.run("select.range", &json!({"anchor": pos(15), "focus": pos(7)})).unwrap();
        s.run("layout.columns", &json!({"count": 2})).unwrap();
        assert_eq!(s.selected_text(), "Selected");
        assert!(s.sel.anchor > s.sel.focus);
        let counts = |doc: &doc4me_doc::Document| doc.sections().into_iter().map(|(_, sp)| sp.columns.count).collect::<Vec<_>>();
        assert_eq!(counts(&s.doc), vec![1, 2, 1]);
        let doc = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(counts(&doc), vec![1, 2, 1]);
        assert!(s.undo());
        assert_eq!(s.doc.body[0].as_para().unwrap().text, "Before Selected After");
        assert_eq!(counts(&s.doc), vec![1]);
    }

    /// #407 Line Numbers options: start, count by, distance and restart; options alone keep the
    /// restart mode, `none` turns numbering off.
    #[test]
    fn line_numbering_options() {
        use doc4me_doc::section::LineNumberRestart;
        let mut s = Session::new(doc4me_doc::Document::from_text("One\nTwo"));
        s.run("layout.lineNumbers", &json!({"value": "restartSection", "start": 5, "countBy": 2, "distance": 18})).unwrap();
        let l = s.doc.last_section.line_numbers.clone().unwrap();
        assert_eq!((l.start, l.count_by, l.distance, l.restart), (5, 2, 18.0, LineNumberRestart::Section));
        s.run("layout.lineNumbers", &json!({"countBy": 1e9, "start": -3})).unwrap();
        let l = s.doc.last_section.line_numbers.clone().unwrap();
        assert_eq!((l.start, l.count_by, l.restart), (5, 100, LineNumberRestart::Section), "clamped, mode kept");
        s.run("layout.lineNumbers", &json!({"value": "none"})).unwrap();
        assert!(s.doc.last_section.line_numbers.is_none());
        assert!(s.run("layout.lineNumbers", &json!({"value": "sometimes"})).is_err());
    }

    /// #407 Hyphenation Options: options don't toggle automatic hyphenation; Manual finds a
    /// word at a line start that would fit hyphenated on the line above, and an optional hyphen
    /// there breaks the word.
    #[test]
    fn hyphenation_options_and_manual_hyphenation() {
        let mut s = Session::new(doc4me_doc::Document::from_text(
            &"a extraordinarily be uncharacteristic of responsibilities the considerations ".repeat(12),
        ));
        let r = s.run("layout.hyphenation", &json!({"zone": 36, "caps": false, "limit": 3})).unwrap();
        assert_eq!(r, json!({"value": false, "zone": 36.0, "caps": false, "limit": 3}));
        s.run("layout.hyphenation", &json!({})).unwrap();
        assert!(s.doc.settings.auto_hyphenation, "nothing given toggles");
        s.run("layout.hyphenation", &json!({"value": false})).unwrap();
        // Accept every candidate (which words they are depends on the fonts).
        let mut found = 0;
        let mut from = json!(null);
        while found < 5 {
            let c = s.run("layout.manualHyphenation", &json!({"from": from})).unwrap();
            if c["done"] == true {
                break;
            }
            let word = c["word"].as_str().unwrap().to_string();
            let pts = c["points"].as_array().unwrap();
            assert!(!pts.is_empty() && pts.contains(&c["suggest"]), "{c}");
            let at = c["suggest"].as_u64().unwrap() as usize;
            let mut pos = c["pos"].clone();
            let off = pos["off"].as_u64().unwrap() as usize + word.char_indices().nth(at).unwrap().0;
            pos["off"] = json!(off);
            s.run("caret.set", &json!({"pos": pos})).unwrap();
            s.run("text.optionalHyphen", &json!({})).unwrap();
            pos["off"] = json!(off + word.len());
            from = pos;
            found += 1;
        }
        // Some line of thirty or so starts with a long word that fits hyphenated above, whatever the font.
        assert!(found > 0, "no candidates");
        assert_eq!(s.doc.plain_text(doc4me_doc::StoryRef::Body).matches('\u{ad}').count(), found);
        assert!(s.run("layout.manualHyphenation", &json!({"from": {"block": 999, "off": 0}})).unwrap()["done"] == true);
    }
}
