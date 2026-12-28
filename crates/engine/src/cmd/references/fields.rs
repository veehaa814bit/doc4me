//! Field results: numbering (SEQ), cross-references, dates, document information and formulas.

use super::numbers::{body_bookmark_paths, para_numbers, ref_number};
use super::properties::{
    bookmark_ends_in_its_paragraph, bookmark_holds_equation, bookmark_text_at, count_text, date_picture, doc_property, doc_property_arg,
    new_property_value, set_summary_property, summary_property, text_result,
};
use super::{
    CmdError, FieldCode, InlineObject, NumFormat, Paragraph, Path, Pos, Session, StoryRef, bookmark_page_pos, has_switch, heading_style_level,
    page_at, page_formats, update_toc,
};
use crate::cmd::table_formula::{FormulaBookmarks, evaluate_field_with_bookmarks};
use doc4me_doc::PartKind;

/// Renumber the body's SEQ fields in document order, honouring `\* format`, `\s level` (restart
/// after each heading of that level), `\r n` (reset to n), `\c` (repeat) and `\h` (hide), and
/// fill body STYLEREF fields ([`doc4me_layout::styleref`]): chapter numbers (`STYLEREF n \s`,
/// the last level-n heading's number, or its count when the heading isn't numbered) and the
/// text or number of the nearest paragraph of a style.
pub fn update_seq(s: &mut Session) -> Result<(), CmdError> {
    update_seq_in(&mut s.doc)
}

pub(super) fn update_seq_in(doc: &mut doc4me_doc::Document) -> Result<(), CmdError> {
    // Numbers first: a STYLEREF to a heading that holds a SEQ field shows its new number.
    let numbers = seq_results(doc);
    apply_results(doc, numbers)?;
    let refs = styleref_results(doc);
    apply_results(doc, refs)
}

/// A field's fresh result: its story and paragraph, its object index there and the text.
type FieldResult = (StoryRef, Path, usize, String);

/// The SEQ numbering so far while the document is walked in order.
#[derive(Default)]
struct SeqCount {
    /// How many headings of each level there have been (for `\s`).
    headings: [u32; 9],
    /// Per sequence: its number, and the heading count it was last restarted at.
    seq: std::collections::HashMap<String, (u32, u32)>,
    /// Text boxes already counted: a story shown twice, or inside itself, counts once.
    boxes: std::collections::HashSet<u32>,
    out: Vec<FieldResult>,
}

/// The fresh results of the unlocked SEQ fields in the body and in the text boxes anchored there
/// ([`update_seq`]). A text box's fields count where the box is anchored, before the fields after
/// the anchor in its paragraph and after those before it (measured in Word for Windows). A locked
/// SEQ keeps its result but still counts, `\r` included; a SEQ in a tracked deletion keeps its
/// result and doesn't count, with markup shown or not (measured in Word for Windows, exporting).
fn seq_results(doc: &doc4me_doc::Document) -> Vec<FieldResult> {
    let mut count = SeqCount::default();
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
        if let Some(l) = heading_style_level(p)
            && let Some(k) = (l as usize).checked_sub(1)
            && let Some(n) = count.headings.get_mut(k)
        {
            *n = n.saturating_add(1);
        }
        count_seq(doc, StoryRef::Body, &path, p, &mut count);
    }
    count.out
}

/// Number the SEQ fields of paragraph `p` (at `path` in `story`) and of the text boxes anchored in it.
fn count_seq(doc: &doc4me_doc::Document, story: StoryRef, path: &Path, p: &Paragraph, count: &mut SeqCount) {
    // The runs come in order and the objects by offset, so one cursor walks the deleted ranges.
    let mut deleted = p.deleted_ranges().into_iter().peekable();
    for (k, (off, o)) in p.objects_with_offsets().enumerate() {
        while deleted.next_if(|r| r.end <= off).is_some() {}
        let in_deletion = deleted.peek().is_some_and(|r| r.contains(&off));
        for id in o.text_boxes() {
            if count.boxes.insert(id) {
                let part = StoryRef::Part(id);
                for bp in doc.para_paths(part) {
                    if let Some(boxed) = doc.para(part, &bp) {
                        count_seq(doc, part, &bp, boxed, count);
                    }
                }
            }
        }
        let InlineObject::Field { instr, locked, .. } = o else { continue };
        let f = FieldCode::parse(instr);
        if f.name != "SEQ" || in_deletion {
            continue;
        }
        let Some(id) = f.args.first() else { continue };
        let restart = f.arg('s').and_then(|l| l.parse::<usize>().ok()).and_then(|l| l.checked_sub(1)).and_then(|l| count.headings.get(l)).copied();
        let n = count.seq.entry(id.clone()).or_insert((0, 0));
        if let Some(epoch) = restart
            && n.1 != epoch
        {
            *n = (0, epoch);
        }
        if let Some(r) = f.arg('r').and_then(|r| r.parse::<u32>().ok()) {
            n.0 = r;
        } else if !f.has('c') {
            n.0 = n.0.saturating_add(1);
        }
        if *locked {
            continue;
        }
        let fmt = doc4me_layout::fields::format_switch(instr).unwrap_or_default();
        let r = if f.has('h') { String::new() } else { doc4me_layout::fields::field_number(instr, fmt, n.0) };
        count.out.push((story, path.clone(), k, r));
    }
}

/// The fresh results of the body's unlocked STYLEREF fields ([`update_seq`]), from the text
/// `doc` holds: the SEQ fields in the headings they find should already show their numbers.
fn styleref_results(doc: &doc4me_doc::Document) -> Vec<FieldResult> {
    let mut out = Vec::new();
    // Built on the first STYLEREF.
    let mut styles: Option<doc4me_layout::styleref::StyleIndex> = None;
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Field { instr, locked: false, .. } = o else { continue };
            if FieldCode::parse(instr).name != "STYLEREF" {
                continue;
            }
            let ix = styles.get_or_insert_with(|| doc4me_layout::styleref::StyleIndex::build(doc));
            if let Some(i) = ix.index_of(&path) {
                out.push((StoryRef::Body, path.clone(), k, text_result(instr, ix.eval(instr, doc4me_layout::styleref::At::Body(i)))));
            }
        }
    }
    out
}

/// What Word prints for a `REF` to a bookmark the document doesn't have.
pub const REFERENCE_NOT_FOUND: &str = "Error! Reference source not found.";

/// What Word prints for a `PAGEREF` to a bookmark the document doesn't have.
pub const BOOKMARK_NOT_DEFINED: &str = "Error! Bookmark not defined.";

/// The fresh results of the body's unlocked REF fields as output shows them: the bookmark's
/// text, or Word's error when the document lacks the bookmark (measured in Word for Windows);
/// `\p` ("above" or "below") and the paragraph number switches `\r`, `\n` and `\w` keep the
/// stored result, and so does a REF to a bookmark that ends in a later paragraph: Word shows such
/// a bookmark's paragraphs as paragraphs of the result, which a field's one-paragraph result
/// can't hold (measured in Word for Windows). A REF to a bookmark holding an equation keeps it too:
/// a plain text result can't show the equation, only its linear source. A bookmark in a header,
/// footer, footnote, endnote, comment or text box is found too, and a REF to it shows that text as `stored` holds it, its
/// own fields not yet refreshed, as Word's output does (measured in Word for Windows). The
/// document's bookmarks are looked up once, and each bookmark's text read once, however many
/// fields refer to it. `error` is what a REF to a missing bookmark shows ([`REFERENCE_NOT_FOUND`]
/// in English).
fn ref_results(doc: &doc4me_doc::Document, stored: &doc4me_doc::Document, error: &str) -> Vec<FieldResult> {
    let mut out = Vec::new();
    let mut starts: std::collections::HashMap<String, Pos> = std::collections::HashMap::new();
    for (name, start) in doc.bookmarks().into_iter().chain(part_bookmarks(doc)) {
        // The first of two bookmarks with one name, as `bookmark_text` takes.
        starts.entry(name).or_insert(start);
    }
    // A bookmark's text, `None` when it ends in a later paragraph.
    let mut texts: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Field { instr, locked: false, .. } = o else { continue };
            // `\r`, `\n` and `\w` show the bookmarked paragraph's number, which isn't computed
            // here: those keep their stored result rather than print the paragraph's text.
            if doc4me_layout::fields::field_name(instr) != "REF" || ['p', 'r', 'n', 'w'].iter().any(|&sw| has_switch(instr, sw)) {
                continue;
            }
            let f = FieldCode::parse(instr);
            let target = f.args.first().map(|s| s.split('\\').next().unwrap_or("").trim_matches('"')).unwrap_or("");
            let Some(start) = starts.get(target) else {
                out.push((StoryRef::Body, path.clone(), k, error.to_string()));
                continue;
            };
            let text = texts.entry(target.to_string()).or_insert_with(|| {
                let source = if start.story == StoryRef::Body { doc } else { stored };
                (bookmark_ends_in_its_paragraph(source, target, start) && !bookmark_holds_equation(source, target, start))
                    .then(|| bookmark_text_at(source, target, start))
                    .flatten()
            });
            if let Some(r) = text.clone() {
                out.push((StoryRef::Body, path.clone(), k, text_result(instr, r)));
            }
        }
    }
    out
}

/// What a REF to `target` showing `result` shows after an update: the bookmark's text, else the
/// value a SET field gave the name (the first of `sets` that has it). `None` keeps `result`: one to
/// a bookmark holding an equation does, as a plain text result can't hold the equation, only its
/// linear source.
fn updated_ref(doc: &doc4me_doc::Document, target: &str, result: &str, sets: [&std::collections::HashMap<String, String>; 2]) -> Option<String> {
    let Some((_, start)) = doc.bookmarks().into_iter().find(|(n, _)| n == target) else {
        let key = target.to_lowercase();
        return sets.iter().find_map(|set| set.get(&key)).cloned();
    };
    if !result.is_empty() && bookmark_holds_equation(doc, target, &start) {
        return None;
    }
    bookmark_text_at(doc, target, &start)
}

/// The bookmarks outside the body (headers, footers, notes, comments and text boxes), in story
/// order.
fn part_bookmarks(doc: &doc4me_doc::Document) -> Vec<(String, Pos)> {
    let mut out = Vec::new();
    for id in doc.parts.keys() {
        let story = StoryRef::Part(*id);
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            for (off, o) in p.objects_with_offsets() {
                if let InlineObject::BookmarkStart { name } = o {
                    out.push((name.clone(), Pos { story, path: path.clone(), off }));
                }
            }
        }
    }
    out
}

/// Put `results` into their fields, clearing `w:dirty` (a computed result is no longer stale:
/// Word's F9 clears it too).
fn apply_results(doc: &mut doc4me_doc::Document, results: Vec<FieldResult>) -> Result<(), CmdError> {
    for (story, path, k, r) in results {
        let para = doc.para_mut(story, &path)?;
        if let Some(InlineObject::Field { result, dirty, .. }) = para.objects.get_mut(k) {
            *result = r;
            *dirty = false;
        }
        para.touch();
    }
    Ok(())
}

/// `results` less those its fields already show.
fn changed(doc: &doc4me_doc::Document, mut results: Vec<FieldResult>) -> Vec<FieldResult> {
    results.retain(|(story, path, k, r)| {
        !matches!(doc.para(*story, path).and_then(|p| p.objects.get(*k)), Some(InlineObject::Field { result, .. }) if result == r)
    });
    results
}

/// The document as Word prints and exports it (PDF, print jobs, page images). Laying a document
/// out for output, Word fills in the body's unlocked SEQ, STYLEREF and REF fields, even with
/// "Update fields before printing" off, while NUMWORDS, FILENAME, the summary properties and
/// formulas keep their stored results (measured with Word for Windows, printing and exporting
/// fields whose stored results were wrong). The document itself keeps its stored results.
/// `None` when every such field already shows its fresh result, so nothing is copied then.
/// A `REF` or `PAGEREF` to a missing bookmark shows Word's error in the interface language
/// ([`crate::set_reference_error`], [`crate::set_bookmark_error`]).
pub fn output_fields(doc: &doc4me_doc::Document) -> Option<doc4me_doc::Document> {
    let error = crate::locale::reference_error();
    let page_error = crate::locale::bookmark_error();
    output_fields_with(doc, error.as_deref().unwrap_or(REFERENCE_NOT_FOUND), page_error.as_deref().unwrap_or(BOOKMARK_NOT_DEFINED))
}

/// [`output_fields`], with `ref_error` for a `REF` and `page_error` for a `PAGEREF` to a missing
/// bookmark.
pub(crate) fn output_fields_with(doc: &doc4me_doc::Document, ref_error: &str, page_error: &str) -> Option<doc4me_doc::Document> {
    // Numbers first, then the fields that read them: a STYLEREF to a heading holding a SEQ field,
    // and a REF to a bookmarked caption, show the new number.
    let seq = changed(doc, seq_results(doc));
    let mut out = (!seq.is_empty()).then(|| doc.clone());
    if let Some(d) = out.as_mut() {
        apply_results(d, seq).ok()?;
    }
    let styles = changed(out.as_ref().unwrap_or(doc), styleref_results(out.as_ref().unwrap_or(doc)));
    if !styles.is_empty() {
        apply_results(out.get_or_insert_with(|| doc.clone()), styles).ok()?;
    }
    let refs = changed(out.as_ref().unwrap_or(doc), ref_results(out.as_ref().unwrap_or(doc), doc, ref_error));
    if !refs.is_empty() {
        apply_results(out.get_or_insert_with(|| doc.clone()), refs).ok()?;
    }
    // Page references last: they read the pages the output itself has. New numbers can move the
    // text (`9` to `10`), so the pages are looked up again until nothing changes.
    for _ in 0..MAX_PAGE_REF_PASSES {
        let pages = changed(out.as_ref().unwrap_or(doc), page_ref_results(out.as_ref().unwrap_or(doc), page_error));
        if pages.is_empty() {
            break;
        }
        apply_results(out.get_or_insert_with(|| doc.clone()), pages).ok()?;
    }
    out
}

/// Most times output looks up the pages its page references show.
const MAX_PAGE_REF_PASSES: usize = 3;

/// The fresh results of the unlocked PAGEREF fields (a table of contents' page numbers among them)
/// in the body, notes and text boxes, from the printed layout of `doc`, as Word prints them. One
/// to a bookmark that no story of the document has shows `error` ([`BOOKMARK_NOT_DEFINED`] in
/// English; measured in Word for Windows), in headers and footers too. A reference to a bookmark
/// that is on no page (in a header, say), and one with `\p` ("above", "on page 3"), keep their
/// stored result. (Layout itself fills in the page references of headers and footers.)
fn page_ref_results(doc: &doc4me_doc::Document, error: &str) -> Vec<FieldResult> {
    let mut found = Vec::new();
    let parts = doc.parts.iter().filter(|(_, p)| p.kind != PartKind::Comment).map(|(id, p)| (StoryRef::Part(*id), p.kind));
    for (story, kind) in std::iter::once((StoryRef::Body, None)).chain(parts.map(|(s, k)| (s, Some(k)))) {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            for (k, o) in p.objects.iter().enumerate() {
                let InlineObject::Field { instr, locked: false, .. } = o else { continue };
                if doc4me_layout::fields::field_name(instr) != "PAGEREF" || has_switch(instr, 'p') {
                    continue;
                }
                let f = FieldCode::parse(instr);
                let target = f.args.first().map(|s| s.split('\\').next().unwrap_or("").trim_matches('"')).unwrap_or("");
                found.push((story, kind, path.clone(), k, instr.clone(), target.to_string()));
            }
        }
    }
    if found.is_empty() {
        return Vec::new();
    }
    let mut starts: std::collections::HashMap<String, Pos> = std::collections::HashMap::new();
    for (name, start) in doc.bookmarks().into_iter().chain(part_bookmarks(doc)) {
        starts.entry(name).or_insert(start);
    }
    let mut out = Vec::new();
    found.retain(|(story, kind, path, k, _, target)| {
        let known = starts.contains_key(target);
        if !known {
            out.push((*story, path.clone(), *k, error.to_string()));
        }
        known && !matches!(kind, Some(PartKind::Header | PartKind::Footer))
    });
    if found.is_empty() {
        return out;
    }
    let layout = doc4me_layout::layout(doc, &mut doc4me_layout::LayoutCache::new(), &Default::default());
    let formats: Vec<_> = doc.sections().into_iter().map(|(_, sec)| sec.page_num_format).collect();
    // One lookup per bookmark, however many entries refer to it.
    let mut pages = std::collections::HashMap::new();
    for (story, _, path, k, instr, target) in found {
        let page = *pages.entry(target).or_insert_with_key(|target| {
            let start = starts.get(target)?;
            // A header or a footer is on many pages, and a comment on none.
            if let StoryRef::Part(id) = start.story
                && doc.parts.get(&id).is_none_or(|p| matches!(p.kind, PartKind::Header | PartKind::Footer | PartKind::Comment))
            {
                return None;
            }
            let pos = bookmark_page_pos(doc, target, start.clone());
            page_at(&layout, &formats, &pos).map(|(_, number, format)| (number, format))
        });
        if let Some((number, format)) = page {
            let format = doc4me_layout::fields::format_switch(&instr).unwrap_or(format);
            out.push((story, path, k, doc4me_layout::fields::field_number(&instr, format, number)));
        }
    }
    out
}

fn current_date_text(doc: &doc4me_doc::Document, p: &Paragraph, k: usize, instr: &str, name: &str) -> String {
    let lang = field_lang(doc, p, k);
    let pic = date_picture(instr).unwrap_or_else(|| default_picture(name, lang.as_deref()));
    crate::cmd::insert::format_date_in(&pic, lang.as_deref())
}

/// Resolve a field object's language through the paragraph and document defaults.
fn field_lang(doc: &doc4me_doc::Document, p: &doc4me_doc::Paragraph, k: usize) -> Option<String> {
    let off = p.object_offsets().get(k).copied()?;
    doc.styles.resolve_char(p.props.style.as_deref(), p.props_of_char(off)).lang
}

/// A core-properties creation date as seconds since the epoch and the UTC offset to show it at:
/// an instant (`2019-05-05T12:00:00Z`, any offset or fraction, or without the seconds,
/// `2019-05-05T12:00Z`, as W3CDTF allows) at the local offset, or a calendar date (`2019-05-05`)
/// at its own midnight, whatever the time zone. `None` for another form or a date before 1970.
fn created_at(stamp: &str) -> Option<(u64, i64)> {
    // A calendar date must exist: `days_from_civil` carries 30 February over to March.
    let (y, m, d) = (stamp.get(0..4)?, stamp.get(5..7)?, stamp.get(8..10)?);
    let days = crate::cmd::days_from_civil(y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if crate::cmd::civil_from_days(days) != (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?) {
        return None;
    }
    if stamp.len() == 10 {
        let midnight = crate::cmd::parse_iso(&format!("{stamp}T00:00Z"))?;
        return Some((midnight, 0));
    }
    // A time says which zone it is in; one without names no instant.
    let zoned = stamp.get(16..).is_some_and(|rest| rest.contains(['Z', 'z', '+', '-']));
    let unix = crate::cmd::parse_iso(stamp).filter(|_| zoned)?;
    Some((unix, crate::cmd::local_offset_secs_at(unix)))
}

/// Word's default date or time picture when a field instruction carries no `\@` picture switch.
fn default_picture(name: &str, lang: Option<&str>) -> String {
    let us_english = lang.is_none_or(|tag| matches!(tag.trim().to_ascii_lowercase().as_str(), "" | "en" | "en-us" | "en_us"));
    match name {
        "TIME" => crate::cmd::insert::default_time_picture(lang).into(),
        "CREATEDATE" | "SAVEDATE" if us_english => "M/d/yy h:mm:ss am/pm".into(),
        _ => crate::cmd::insert::default_date_picture(lang).into(),
    }
}

/// Most names SET fields give values.
const MAX_SET: usize = 10_000;

/// A SET field's name (lower case: names are a bookmark's, which ignore case) and value.
fn set_args(instr: &str) -> Option<(String, String)> {
    let f = FieldCode::parse(instr);
    let name = f.args.first().map(|n| n.trim()).filter(|n| !n.is_empty() && n.chars().count() <= 40)?;
    let value: String = f.args.get(1..).map(|v| v.join(" ")).unwrap_or_default().chars().take(MAX_SET).collect();
    Some((name.to_lowercase(), value))
}

/// The value each name has after the last SET giving it one, in the stories at `paths`.
fn set_values(s: &Session, paths: &[(StoryRef, Path)]) -> std::collections::HashMap<String, String> {
    let mut out = std::collections::HashMap::new();
    for (story, path) in paths {
        let Some(p) = s.doc.para(*story, path) else { continue };
        for o in &p.objects {
            if let InlineObject::Field { instr, .. } = o
                && doc4me_layout::fields::field_name(instr) == "SET"
                && let Some((n, v)) = set_args(instr)
                && out.len() < MAX_SET
            {
                out.insert(n, v);
            }
        }
    }
    out
}

/// Update the fields of `stories`: dates, REF/PAGEREF, formulas, the document information fields
/// (TITLE, SUBJECT, AUTHOR, KEYWORDS, COMMENTS, LASTSAVEDBY, REVNUM, NUMWORDS, NUMCHARS, FILENAME,
/// DOCPROPERTY). With the body among them, SEQ numbering, citations and tables of contents too.
pub fn update_fields_in(s: &mut Session, stories: &[StoryRef]) -> Result<(), CmdError> {
    let in_body = stories.contains(&StoryRef::Body);
    if in_body {
        update_seq(s)?;
    }
    // The pages below are laid out with what changed so far (the new numbers, the field just
    // inserted), and as a revision of their own: a refused command must not leave them cached.
    s.touch();
    let mut pages: std::collections::HashMap<String, (u32, NumFormat)> = Default::default();
    let formats = page_formats(s);
    let marks = s.doc.bookmarks();
    let l = s.page_layout();
    for (name, pos) in marks {
        let pos = bookmark_page_pos(&s.doc, &name, pos);
        let page_info = page_at(&l, &formats, &pos).map_or((1, NumFormat::Decimal), |(_, n, fmt)| (n, fmt));
        pages.entry(name).or_insert(page_info);
    }
    // The document properties as the fields read and set them (`SUBJECT "New subject"`): a field
    // after one that sets a property shows the new value.
    let mut core = s.doc.core.clone();
    // Build each body lookup once, only when a supported numeric REF needs it.
    let mut numbers = None;
    let mut bookmark_paths = None;
    let formula_bookmarks = FormulaBookmarks::default();
    let paths: Vec<(StoryRef, Path)> = stories.iter().flat_map(|st| s.doc.para_paths(*st).into_iter().map(move |p| (*st, p))).collect();
    // SET <name> "<text>" (ECMA-376 §17.16.5.58): the values it gives, which REF <name> shows; a
    // REF before the SET shows the last value set, as Word's bookmark does after an update.
    let last_set = set_values(s, &paths);
    let mut set: std::collections::HashMap<String, String> = Default::default();
    for (story, path) in paths {
        let Some(p) = s.doc.para(story, &path) else { continue };
        if !p.objects.iter().any(|o| matches!(o, InlineObject::Field { .. })) {
            continue;
        }
        let mut updates: Vec<(usize, String)> = Vec::new();
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Field { instr, result, locked: false, .. } = o else { continue };
            // A table formula reads the cells around its own cell again.
            if instr.trim_start().starts_with('=') {
                if let Some((tp, r, c)) = path.cell()
                    && let Some(t) = s.doc.table(story, &tp)
                {
                    let default_lang = crate::cmd::default_lang(s);
                    let text = match evaluate_field_with_bookmarks(t, Some(&s.doc), default_lang.as_deref(), r, c, instr, &formula_bookmarks) {
                        Ok(text) => text,
                        Err(e) => format!("!{e}"),
                    };
                    updates.push((k, text));
                }
                continue;
            }
            let name = doc4me_layout::fields::field_name(instr);
            match name.as_str() {
                "DATE" | "TIME" | "CREATEDATE" | "SAVEDATE" | "PRINTDATE" => {
                    let lang = field_lang(&s.doc, p, k);
                    let pic = date_picture(instr).unwrap_or_else(|| default_picture(&name, lang.as_deref()));
                    let created = s.doc.core.created.trim();
                    // CREATEDATE shows when the document was created (ECMA-376 §17.16.5.11). A new
                    // document, never saved, has no creation date yet and saving stamps now. A
                    // file opened without one, or with one that can't be read, keeps any result
                    // it already has; when inserted with none, it shows today's date (the date
                    // a save would stamp).
                    let text = if name == "CREATEDATE"
                        && let Some((unix, offset)) = created_at(created)
                    {
                        crate::cmd::insert::format_date_at_in(&pic, lang.as_deref(), unix, offset)
                    } else if name != "CREATEDATE" || result.is_empty() || (created.is_empty() && s.path.is_none()) {
                        crate::cmd::insert::format_date_in(&pic, lang.as_deref())
                    } else {
                        continue;
                    };
                    updates.push((k, text_result(instr, text)));
                }
                "REF" | "PAGEREF" => {
                    let f = FieldCode::parse(instr);
                    let target = f.args.first().map(|s| s.split('\\').next().unwrap_or("").trim_matches('"')).unwrap_or("");
                    let r = if name == "REF" {
                        if has_switch(instr, 'p') {
                            None
                        } else if let Some(sw) = ['w', 'r', 'n'].into_iter().find(|c| has_switch(instr, *c)) {
                            if has_switch(instr, 'd') || has_switch(instr, 't') {
                                continue; // Preserve cached results for unsupported delimiter/text switches.
                            }
                            let numbers = numbers.get_or_insert_with(|| para_numbers(&s.doc));
                            let from = (story == StoryRef::Body).then_some(&path);
                            let paths = bookmark_paths.get_or_insert_with(|| body_bookmark_paths(&s.doc));
                            paths.get(target).and_then(|tp| ref_number(numbers, tp, from, sw))
                        } else {
                            updated_ref(&s.doc, target, result, [&set, &last_set])
                        }
                    } else if !has_switch(instr, 'p') {
                        pages.get(target).map(|(num, page_fmt)| {
                            let fmt = doc4me_layout::fields::format_switch(instr).unwrap_or(*page_fmt);
                            doc4me_layout::fields::field_number(instr, fmt, *num)
                        })
                    } else {
                        None
                    };
                    if let Some(r) = r {
                        updates.push((k, if name == "REF" { text_result(instr, r) } else { r }));
                    }
                }
                // A value given a name (the layout draws nothing for it; its result stays).
                "SET" => {
                    if let Some((n, v)) = set_args(instr)
                        && set.len() < MAX_SET
                    {
                        set.insert(n, v);
                    }
                }
                // The summary properties; a quoted text after the name replaces the property.
                "TITLE" | "SUBJECT" | "AUTHOR" | "KEYWORDS" | "COMMENTS" => {
                    if let Some(v) = new_property_value(instr) {
                        set_summary_property(&mut core, &name, v);
                    }
                    updates.push((k, text_result(instr, summary_property(&core, &name).to_string())));
                }
                "LASTSAVEDBY" => updates.push((k, text_result(instr, core.last_modified_by.clone()))),
                // The user's name and initials (File › Options › General); a quoted text after
                // the name is shown instead.
                "USERNAME" | "USERINITIALS" => {
                    let v = match new_property_value(instr) {
                        Some(v) => v.to_string(),
                        None if name == "USERNAME" => s.author.clone(),
                        None => s.user_initials(),
                    };
                    updates.push((k, text_result(instr, v)));
                }
                "NUMWORDS" => updates.push((k, count_text(instr, s.doc.word_count()))),
                "NUMCHARS" => {
                    let chars = s.doc.plain_text(StoryRef::Body).chars().filter(|c| !c.is_whitespace()).count();
                    updates.push((k, count_text(instr, chars)));
                }
                "REVNUM" => updates.push((k, count_text(instr, core.revision as usize))),
                // DOCPROPERTY <name>: a custom property first, then a built-in one.
                "DOCPROPERTY" => {
                    if let Some(name) = doc_property_arg(instr)
                        && let Some(v) = doc_property(&s.doc, &core, &name)
                    {
                        updates.push((k, text_result(instr, v)));
                    }
                }
                "FILENAME" => {
                    let (fn_name, fn_path) = s.resolved_filenames();
                    let text = if has_switch(instr, 'p') { fn_path } else { fn_name };
                    updates.push((k, text_result(instr, text)));
                }
                _ => {}
            }
        }
        if core != s.doc.core {
            s.doc.core.clone_from(&core);
        }
        if updates.is_empty() {
            continue;
        }
        let para = s.doc.para_mut(story, &path)?;
        for (k, r) in updates {
            if let Some(InlineObject::Field { result, dirty, .. }) = para.objects.get_mut(k) {
                // A computed result is no longer stale: Word's F9 clears `w:dirty` too.
                *result = r;
                *dirty = false;
            }
        }
        para.touch();
    }
    if !in_body {
        return Ok(());
    }
    // The contents table first, so the generated lists read their pages with it at its new
    // length, and again after them, for the headings that new citations and lists move.
    update_toc(s)?;
    crate::cmd::citations::update_citations(s)?;
    update_toc(s)
}

/// Refresh every unlocked `DATE` and `TIME` field to now, as Word does whenever it shows,
/// prints or exports a document: a letter written from a template carries today's date, not the
/// date the template was last saved.
///
/// Only those two. `CREATEDATE`, `SAVEDATE` and `PRINTDATE` record when something happened and
/// are not "now"; `REF`, `PAGEREF`, `TOC` and citations are refreshed on an explicit update
/// (`fields.updateAll`) and not on open, again as Word does. A field carrying `w:fldLock` keeps
/// its stored result, which is what the lock is for.
pub fn refresh_date_fields(doc: &mut doc4me_doc::Document) {
    refresh_stored_fields(doc, false);
}

/// A new document has no creation stamp yet. Show the date that saving it would stamp, as
/// Update Field does. Read existing summary values without executing fields that set them.
/// The template reader has already refreshed DATE and TIME.
pub(crate) fn refresh_template_fields(doc: &mut doc4me_doc::Document) {
    refresh_stored_fields(doc, true);
}

fn refresh_stored_fields(doc: &mut doc4me_doc::Document, from_template: bool) {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(doc.parts.keys().copied().map(StoryRef::Part)).collect();
    for story in stories {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            let mut updates: Vec<(usize, String)> = Vec::new();
            for (k, o) in p.objects.iter().enumerate() {
                let InlineObject::Field { instr, locked: false, .. } = o else { continue };
                let name = doc4me_layout::fields::field_name(instr);
                let text = match name.as_str() {
                    "DATE" | "TIME" if !from_template => current_date_text(doc, p, k, instr, &name),
                    "CREATEDATE" if from_template => current_date_text(doc, p, k, instr, &name),
                    "DOCPROPERTY" if from_template => {
                        let Some(property) = doc_property_arg(instr) else { continue };
                        if !matches!(
                            property.to_ascii_lowercase().as_str(),
                            "author" | "creator" | "title" | "subject" | "keywords" | "comments" | "description"
                        ) {
                            continue;
                        }
                        let Some(value) = doc_property(doc, &doc.core, &property).filter(|v| !v.is_empty()) else { continue };
                        value
                    }
                    "TITLE" | "SUBJECT" | "AUTHOR" | "KEYWORDS" | "COMMENTS" if from_template => {
                        let value = summary_property(&doc.core, &name);
                        if value.is_empty() || new_property_value(instr).is_some() {
                            continue;
                        }
                        value.to_owned()
                    }
                    _ => continue,
                };
                updates.push((k, text_result(instr, text)));
            }
            if updates.is_empty() {
                continue;
            }
            let Ok(para) = doc.para_mut(story, &path) else { continue };
            for (k, r) in updates {
                if let Some(InlineObject::Field { result, dirty, .. }) = para.objects.get_mut(k) {
                    *result = r;
                    *dirty = false;
                }
            }
            para.touch();
        }
    }
}

#[cfg(test)]
mod picture_tests {
    use super::default_picture;

    #[test]
    fn us_timestamp_defaults_include_seconds() {
        for field in ["SAVEDATE", "CREATEDATE"] {
            let picture = default_picture(field, Some("en-US"));
            let shown = crate::cmd::insert::format_date_parts(&picture, 2026, 12, 20, (5, 0, 0), 0);
            assert_eq!(shown, "12/20/26 5:00:00 AM", "{field}");
        }
        assert_eq!(default_picture("DATE", Some("en-US")), "M/d/yyyy");
        assert_eq!(default_picture("TIME", Some("en-US")), "h:mm am/pm");
        assert_eq!(default_picture("CREATEDATE", Some("de-DE")), "dd.MM.yyyy");
    }
}
