//! Command implementations, one module per area. Each module exposes `specs()`.

pub mod accessibility;
pub mod addins;
pub mod asian_layout;
pub mod autoformat;
pub mod canvas;
pub mod caret;
mod cell_borders;
pub mod chart;
pub mod chinese;
pub mod citations;
pub mod column;
pub mod connectors;
pub mod consistency;
mod continued;
pub mod controls;
pub mod defaults;
pub mod design;
pub mod draw;
pub mod edit;
pub mod embedded;
pub mod equation;
pub mod fields;
pub mod file;
pub mod file_tools;
pub mod find_pattern;
pub mod fmt_revisions;
pub mod font;
pub mod format;
pub mod forms;
pub mod frames;
pub mod frameset;
pub mod hanja;
pub mod help;
pub mod hf;
pub mod index;
pub mod ink_shape;
pub mod insert;
mod inspect_doc;
pub mod inspector;
mod kept_revisions;
pub mod lists;
pub mod mailings;
pub mod md_source;
pub mod moves;
pub mod object_sets;
pub mod objects;
pub mod options;
pub mod outline;
mod packs;
pub mod page;
pub mod page_number;
pub mod para;
pub mod paste;
mod paste_cells;
mod paste_contrast;
pub mod phonetic;
pub mod protect;
pub mod ref_lists;
pub mod references;
pub mod review;
pub mod rotate_page;
mod shape_fill;
pub mod smart_art;
pub mod speech;
pub mod stamps;
pub mod summarize;
pub mod table;
pub mod table_draw;
pub mod table_formula;
pub mod table_mouse;
pub mod table_resize;
pub mod table_style;
pub mod templates;
pub mod text;
pub mod tools;
pub mod translate;
pub mod typography;
pub mod user_templates;
pub mod view;
pub mod wordart;
mod wrapped_lists;
pub mod xml;

use doc4me_doc::props::CharProps;
use doc4me_doc::{Pos, Revision, RevisionKind, StoryRef};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, Registry, Session};

/// The language used for text with no explicit run language.
pub fn default_lang(s: &Session) -> Option<String> {
    s.doc.styles.resolve_char(None, &doc4me_doc::props::CharProps::default()).lang.or_else(|| s.editing_lang.clone())
}

/// The effective language of a paragraph's first run with text, or its paragraph mark.
pub fn para_lang(doc: &doc4me_doc::Document, para: &doc4me_doc::Paragraph) -> Option<String> {
    let run = para.runs.iter().find(|run| run.len > 0).map(|run| &run.props).unwrap_or(&para.mark);
    doc.styles.resolve_char(para.props.style.as_deref(), run).lang
}

/// The full registry.
pub fn registry() -> Registry {
    let mut v = Vec::new();
    v.extend(text::specs());
    v.extend(caret::specs());
    v.extend(column::specs());
    v.extend(edit::specs());
    v.extend(paste::specs());
    v.extend(format::specs());
    v.extend(font::specs());
    v.extend(phonetic::specs());
    v.extend(asian_layout::specs());
    v.extend(consistency::specs());
    v.extend(file_tools::specs());
    v.extend(hanja::specs());
    v.extend(typography::specs());
    v.extend(para::specs());
    v.extend(lists::specs());
    v.extend(inspector::specs());
    v.extend(view::specs());
    v.extend(outline::specs());
    v.extend(insert::specs());
    v.extend(equation::specs());
    v.extend(page::specs());
    v.extend(page_number::specs());
    v.extend(object_sets::specs());
    v.extend(rotate_page::specs());
    v.extend(hf::specs());
    v.extend(table::specs());
    v.extend(table_style::specs());
    v.extend(table_draw::specs());
    v.extend(table_mouse::specs());
    v.extend(table_resize::specs());
    v.extend(review::specs());
    v.extend(defaults::specs());
    v.extend(file::specs());
    v.extend(options::specs());
    v.extend(design::specs());
    v.extend(references::specs());
    v.extend(ref_lists::specs());
    v.extend(fields::specs());
    v.extend(mailings::specs());
    v.extend(md_source::specs());
    v.extend(citations::specs());
    v.extend(index::specs());
    v.extend(objects::specs());
    v.extend(smart_art::specs());
    v.extend(chart::specs());
    v.extend(draw::specs());
    v.extend(canvas::specs());
    v.extend(wordart::specs());
    v.extend(connectors::specs());
    v.extend(tools::specs());
    v.extend(autoformat::specs());
    v.extend(templates::specs());
    v.extend(user_templates::specs());
    v.extend(packs::specs());
    v.extend(protect::specs());
    v.extend(translate::specs());
    v.extend(addins::specs());
    v.extend(speech::specs());
    v.extend(stamps::specs());
    v.extend(controls::specs());
    v.extend(forms::specs());
    v.extend(chinese::specs());
    v.extend(frames::specs());
    v.extend(frameset::specs());
    v.extend(help::specs());
    v.extend(xml::specs());
    v.extend(summarize::specs());
    Registry::new(v)
}

/// A shortcut that differs on macOS, where Word for Mac moves it (⌘Q quits, ⌘Space is
/// Spotlight, ⌘⌥H hides other apps…): `mac` there, `other` everywhere else.
pub const fn mac_or(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

/// A shortcut with no macOS equivalent (Option+letter types the character there).
pub const fn non_mac(k: &'static str) -> &'static str {
    mac_or("", k)
}

/// Parse a position from JSON (`{"story":"body","path":[0],"off":3}` or `{"block":0,"off":3}`).
pub fn parse_pos(v: &Value) -> Option<Pos> {
    if let Ok(p) = serde_json::from_value::<Pos>(v.clone()) {
        return Some(p);
    }
    let block = v.get("block")?.as_u64()? as usize;
    let off = v.get("off").and_then(Value::as_u64).unwrap_or(0) as usize;
    Some(Pos::body(block, off))
}

pub fn pos_json(p: &Pos) -> Value {
    serde_json::to_value(p).unwrap_or(Value::Null)
}

/// The standard result: the selection after the command.
pub fn sel_result(s: &Session) -> CmdResult {
    Ok(json!({"anchor": pos_json(&s.sel.anchor), "focus": pos_json(&s.sel.focus)}))
}

/// The text boxes command `id` started from (`doc` before it), when it may have deleted linked
/// ones for good. A cut's box may be pasted back linked, a tracked deletion's may come back, and
/// a command that brings in another document has ids that mean something else.
pub(crate) fn boxes_before(id: &str, doc: &doc4me_doc::Document) -> Option<std::collections::BTreeSet<u32>> {
    let edits = ["text.", "edit.", "para.", "table.", "insert.", "shape.", "arrange.", "picture.", "object.", "list.", "format."];
    if doc.settings.track_changes
        || matches!(id, "edit.cut" | "edit.undo" | "edit.undoTo" | "edit.redo" | "edit.spike" | "insert.textFromFile")
        || !edits.iter().any(|p| id.starts_with(p))
        || !doc.parts.values().any(|p| p.kind == doc4me_doc::PartKind::TextBox && p.body.next.is_some())
    {
        return None;
    }
    Some(doc.shown_text_boxes())
}

/// Promote surviving followers when a chain's head is removed, and reconnect surviving anchors
/// across newly removed followers. Existing hidden links and aliases of still-anchored boxes
/// remain untouched.
pub(crate) fn repair_deleted_text_boxes(s: &mut Session, before: &std::collections::BTreeSet<u32>) {
    let after = s.doc.shown_text_boxes();
    // A moved box keeps its links under a new number: what a box still shown links to is taken.
    let linked: std::collections::BTreeSet<u32> = after.iter().filter_map(|id| s.doc.parts.get(id).and_then(|p| p.body.next)).collect();
    for chain in s.doc.text_box_chains() {
        let Some(&head) = chain.first() else { continue };
        if !before.contains(&head) || after.contains(&head) {
            continue;
        }
        let Some(&succ) = chain.iter().skip(1).find(|id| after.contains(id)) else { continue };
        if linked.contains(&succ) {
            continue;
        }
        let blocks = s.doc.parts.get_mut(&head).map(|p| std::mem::take(&mut p.blocks)).unwrap_or_default();
        if let Some(p) = s.doc.parts.get_mut(&head) {
            p.body.next = None;
        }
        if let Some(p) = s.doc.parts.get_mut(&succ) {
            p.blocks = blocks;
        }
    }
    for id in before.intersection(&after) {
        let next = s.doc.parts.get(id).and_then(|p| p.body.next);
        if let Some(next) = next.filter(|n| before.contains(n) && !after.contains(n)) {
            let mut cursor = Some(next);
            let mut visited = std::collections::BTreeSet::new();
            while let Some(n) = cursor {
                if !before.contains(&n) || after.contains(&n) || !visited.insert(n) {
                    break;
                }
                cursor = s.doc.parts.get(&n).and_then(|p| p.body.next);
            }
            let successor = cursor.filter(|n| n != id && !visited.contains(n) && !linked.contains(n));
            if let Some(part) = s.doc.parts.get_mut(id) {
                part.body.next = successor;
            }
        }
    }
}

/// Delete the selection (respecting track changes); returns the collapsed position.
pub fn delete_selection(s: &mut Session) -> Result<Pos, CmdError> {
    if let Some(at) = table::clear_selection(s)? {
        return Ok(at);
    }
    controls::take_whole_check_box(s);
    let (a, b) = s.sel.ordered();
    if a == b {
        return Ok(a);
    }
    controls::check_delete(s, &a, &b)?;
    let at = if s.doc.settings.track_changes { track_delete(s, &a, &b)? } else { s.doc.delete_range(&a, &b)? };
    s.sel = crate::Selection::caret(at.clone());
    Ok(at)
}

/// A new inline run takes the surrounding formatting, but never its revision
/// history. Track the insertion itself, as for typed text (#11824).
fn mark_inline_insertion(s: &mut Session, props: &mut CharProps) {
    props.del = None;
    props.fmt_change = None;
    props.ins = s.doc.settings.track_changes.then(|| new_revision(s, RevisionKind::Insert));
}

/// A revision record for the current author.
pub fn new_revision(s: &mut Session, kind: RevisionKind) -> u32 {
    let utc = now_iso();
    let date = word_date_of(&utc);
    // Never one end of a move, nor the deletion a cut may still turn into one.
    let held = s.pending_move.as_ref().map(|m| m.rev);
    if let Some((i, _)) = s
        .doc
        .revisions
        .iter()
        .enumerate()
        .rev()
        .find(|(i, r)| r.kind == kind && r.author == s.author && r.instant() == utc && r.move_name.is_none() && held != Some(*i as u32))
    {
        return i as u32;
    }
    s.doc.revisions.push(Revision { kind, author: s.author.clone(), date, date_utc: utc, move_name: None });
    (s.doc.revisions.len() - 1) as u32
}

/// Whether the paragraph at `path` is followed by another paragraph in the same container (so
/// its paragraph mark can be removed by joining the two).
pub fn has_next_para(s: &Session, story: StoryRef, path: &doc4me_doc::Path) -> bool {
    matches!(s.doc.block(story, &path.with_last(path.last().saturating_add(1))), Some(doc4me_doc::Block::Para(_)))
}

/// Remove the paragraph mark of the paragraph at `path`: the next paragraph in the same container
/// joins it. The joined paragraph keeps this paragraph's properties and ends with the next one's
/// mark (and that mark's revisions). Returns `false`, changing nothing, when no paragraph follows
/// in the container (a story's or cell's last mark can't be removed).
pub fn join_next_para(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path) -> Result<bool, CmdError> {
    let next = path.with_last(path.last().saturating_add(1));
    // The first mark goes away, including its formatting change. The surviving mark's current
    // formatting and its revision snapshot belong together, even when both marks had one.
    let Some(mark) = s.doc.para(story, &next).map(|p| p.mark.clone()) else { return Ok(false) };
    let len = s.doc.para(story, path).map(|p| p.len()).unwrap_or(0);
    s.doc.delete_range(&Pos { story, path: path.clone(), off: len }, &Pos { story, path: next, off: 0 })?;
    let p = s.doc.para_mut(story, path)?;
    p.mark = mark;
    p.touch();
    Ok(true)
}

/// Remove the paragraph at `path` when it is empty, carries no section break and another
/// paragraph follows in the same container: the next paragraph keeps its own properties. Returns
/// `false`, changing nothing, otherwise.
pub fn remove_empty_para(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path) -> Result<bool, CmdError> {
    let empty = s.doc.para(story, path).is_some_and(|p| p.is_empty() && p.section.is_none());
    if !empty || !has_next_para(s, story, path) {
        return Ok(false);
    }
    s.doc.remove_block(story, path)?;
    Ok(true)
}

/// Tracked deletion: own insertions are removed, other text is marked deleted.
pub(crate) fn track_delete(s: &mut Session, a: &Pos, b: &Pos) -> Result<Pos, CmdError> {
    let rid = new_revision(s, RevisionKind::Delete);
    track_delete_as(s, a, b, rid)
}

/// [`track_delete`] marking the deleted text with revision `rid`.
pub(crate) fn track_delete_as(s: &mut Session, a: &Pos, b: &Pos, rid: u32) -> Result<Pos, CmdError> {
    let author = s.author.clone();
    // Remove text this author inserted (it never existed for the reader); mark the rest.
    let paths = s.doc.paths_between(a, b);
    for path in paths.iter().rev() {
        let Some(p) = s.doc.para(a.story, path) else { continue };
        let from = if *path == a.path { a.off } else { 0 };
        let to = if *path == b.path { b.off } else { p.len() };
        // Text already deleted keeps its deletion (and its author), like Word.
        let ranges: Vec<(usize, usize, bool)> = p
            .run_ranges()
            .filter(|(r, c)| r.end > from && r.start < to && c.del.is_none())
            .map(|(r, c)| {
                let own = c.ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == author);
                (r.start.max(from), r.end.min(to), own)
            })
            .collect();
        let para = s.doc.para_mut(a.story, path)?;
        for (x, y, own) in ranges.into_iter().rev() {
            if own {
                para.delete(x, y)?;
            } else {
                para.format(x, y, &|c| c.del = Some(rid))?;
            }
        }
        // The paragraph mark is inside the range unless this is its last paragraph. Like text,
        // a mark this author inserted is removed (the paragraphs join again), any other is
        // marked deleted; one already deleted keeps its deletion. Done after the text so a join
        // can't pull the next paragraph's text into this one's range.
        if *path != b.path && has_next_para(s, a.story, path) {
            let (ins, del) = s.doc.para(a.story, path).map(|p| (p.mark.ins, p.mark.del)).unwrap_or_default();
            if del.is_none() {
                let own = ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == author);
                if own {
                    join_next_para(s, a.story, path)?;
                } else {
                    let p = s.doc.para_mut(a.story, path)?;
                    p.mark.del = Some(rid);
                    p.touch();
                }
            }
        }
    }
    Ok(a.clone())
}

/// Insert typed text at the caret (replacing the selection), with pending formatting and track changes.
pub fn type_text(s: &mut Session, text: &str) -> Result<(), CmdError> {
    insert_text(s, text, true, Pasting::default())
}

/// Insert pasted plain text like [`type_text`], except that its paragraph separators are text
/// being transferred, not Enter key presses: an empty list item between them stays (Enter on
/// one would end the list).
pub fn paste_text(s: &mut Session, text: &str) -> Result<(), CmdError> {
    insert_text(s, text, false, Pasting::default())
}

/// [`paste_text`] for a paste that may need the space after sentence punctuation: once a control's
/// placeholder is gone and the selection deleted, the text gets the same space a pasted fragment
/// does (see `paste::wants_space`), in the same revision and undo step.
pub(crate) fn paste_text_spaced(s: &mut Session, text: &str) -> Result<(), CmdError> {
    insert_text(s, text, false, Pasting { smart_space: true, rev: None })
}

/// [`paste_text`] in the given insertion revision (tracked changes on), for text that belongs to
/// another paste, such as the space in front of a tracked move.
pub(crate) fn paste_text_in(s: &mut Session, text: &str, rev: Option<u32>) -> Result<(), CmdError> {
    insert_text(s, text, false, Pasting { smart_space: false, rev })
}

/// How [`insert_text`] treats pasted text.
#[derive(Clone, Copy, Default)]
struct Pasting {
    /// Put a space first when the text lands right after sentence punctuation.
    smart_space: bool,
    /// The revision of the insertion, instead of a new one.
    rev: Option<u32>,
}

/// Inserts typed or pasted text at the caret: resolves field ends and content-control placeholders,
/// deletes the selection, applies tracked-change insertions, and splits paragraphs at every typed
/// line break or pasted paragraph separator. A pasted separator keeps the list semantics of pasted
/// text; a one-line control suppresses typed breaks only. It gives an otherwise undirected paragraph
/// right-to-left direction when its first strong letter is RTL, and returns whether content or state
/// changed.
fn insert_text(s: &mut Session, text: &str, enter: bool, pasting: Pasting) -> Result<(), CmdError> {
    // Formatting Backspace carried over is for typing at the place it was deleted.
    if enter {
        s.drop_stale_carried();
    } else {
        s.forget_carried();
    }
    let mut props = s.caret_props();
    if s.sel.is_collapsed() {
        s.sel = crate::Selection::caret(s.doc.past_field_ends(&s.sel.focus));
    }
    // Content controls: a placeholder is replaced, locked ones refuse.
    let prepared = controls::prepare_edit(s)?;
    if let Some(p) = prepared {
        props = p;
    }
    // Pasted text is text: pending properties left by AutoCorrect don't give it a symbol's font.
    if !enter {
        props = props.without_symbol();
    }
    // The space is judged with the placeholder gone from the text before the caret and the
    // selection still there to read, and goes in once it is deleted.
    let space = pasting.smart_space && paste::wants_space(s, text.chars().next());
    delete_selection(s)?;
    // Typed text is new: never deleted, and not a formatting change of the text around it.
    props.fmt_change = None;
    // Its direction comes from its own letters, as on screen, not from the run it's typed into:
    // Latin typed into reopened Hebrew must not be saved as right-to-left. The DOCX
    // writer marks the right-to-left pieces itself. Combining marks alone (a haraka, a Hebrew
    // point) have no direction of their own: they take the run they are typed into, their
    // letter's, so the font places them on it; in a run of their own they were shaped
    // apart, beside the letter.
    props.rtl = if !text.is_empty() && text.chars().all(doc4me_doc::bidi::attaches_to_previous) { props.rtl } else { None };
    if s.doc.settings.track_changes && !text.is_empty() {
        props.ins = Some(pasting.rev.unwrap_or_else(|| new_revision(s, RevisionKind::Insert)));
        props.del = None;
    } else {
        props.ins = None;
        props.del = None;
    }
    let spaced;
    let text = if space {
        spaced = format!(" {text}");
        &spaced
    } else {
        text
    };
    let mut at = s.sel.focus.clone();
    let mut first = true;
    // Typed line breaks are the Enter key between the lines: in a one-line control it does
    // nothing, so the lines run together and the control stays one paragraph (pasted text keeps
    // its breaks, as before).
    let no_breaks = enter && controls::refuses_paragraph(s);
    for part in text.split(['\r', '\u{2029}']) {
        if !first && !no_breaks {
            let next = split_para_as(s, &at, enter)?;
            // A pasted paragraph separator ends the link for the new text. Preserve the
            // destination's other character formatting and the runs split from the old text.
            if next.path != at.path && props.link.is_some() {
                props = props.unlinked();
            }
            at = next;
        }
        first = false;
        let part = part.replace('\u{000B}', "\n");
        if !part.is_empty() {
            let starts_para = direction_unset(s, &at);
            at = s.doc.insert_text(&at, &part, &props)?;
            // Typing Arabic, Hebrew… as the first letters of a paragraph whose direction nothing
            // sets makes it a right-to-left paragraph, so the caret and text start at the right
            // margin. Paragraphs that already have letters, or a direction, keep theirs.
            if starts_para
                && let Ok(p) = s.doc.para_mut(at.story, &at.path)
                && doc4me_doc::bidi::first_strong_is_rtl(&p.text)
            {
                p.props.bidi = Some(true);
                p.touch();
            }
        }
    }
    // Formatting Backspace carried over goes on applying to the text typed after this.
    if s.pending_at.is_some() {
        s.pending_at = Some(at.clone());
    }
    s.sel = crate::Selection::caret(at);
    s.goal_x = None;
    Ok(())
}

/// Is the paragraph at `at` still without letters (empty, or only spaces, digits and
/// punctuation), with no direction set on it, its style chain or the document defaults?
fn direction_unset(s: &Session, at: &Pos) -> bool {
    s.doc.para_at(at).is_some_and(|p| !p.text.chars().any(char::is_alphabetic) && no_direction_set(s, p))
}

/// Do `p` itself, its style chain and the document defaults all leave its direction open?
fn no_direction_set(s: &Session, p: &doc4me_doc::Paragraph) -> bool {
    if p.props.bidi.is_some() || s.doc.styles.default_para.bidi.is_some() {
        return false;
    }
    let style = p.props.style.as_deref().unwrap_or("Normal");
    !s.doc.styles.chain(style).iter().any(|st| st.para.bidi.is_some())
}

/// Take a paragraph out of its list like Word does when Enter or Backspace ends a list: a
/// "List Paragraph" goes back to Normal; any other style keeps itself with numbering switched off.
pub fn leave_list(para: &mut doc4me_doc::Paragraph) {
    if para.props.style.as_deref() == Some("ListParagraph") {
        para.props.style = None;
        para.props.numbering = None;
    } else {
        // `num: 0` overrides numbering a style may carry.
        para.props.numbering = Some(doc4me_doc::props::NumRef { num: 0, level: 0 });
    }
    para.props.indent_left = None;
    para.props.indent_first = None;
    para.props.indent_left_chars = None;
    para.props.indent_first_chars = None;
    para.touch();
}

/// Split the paragraph at `at` like Enter does: an empty list paragraph leaves the list, the
/// next paragraph gets the style's "next" style when Enter is at the end.
pub fn split_para(s: &mut Session, at: &Pos) -> Result<Pos, CmdError> {
    split_para_as(s, at, true)
}

/// [`split_para`]; without `enter` an empty list item is split like any other paragraph.
fn split_para_as(s: &mut Session, at: &Pos, enter: bool) -> Result<Pos, CmdError> {
    // `num: 0` means "explicitly not in a list", so it isn't a list item. The list may come from
    // the paragraph's style (List Number 2 in a Word file) rather than the paragraph itself.
    let (at_end, style, empty_list) = match s.doc.para_at(at) {
        Some(p) => (
            at.off >= p.len(),
            p.props.style.clone(),
            p.props.numbering.or_else(|| s.doc.styles.resolve_para(&p.props).numbering).filter(|n| enter && n.num != 0 && p.is_empty()),
        ),
        None => return Err(CmdError::Failed("no paragraph at caret".into())),
    };
    if let Some(n) = empty_list {
        // Enter on an empty list item: a nested item moves up a level, a top-level one ends
        // the list (Word behaviour).
        let para = s.doc.para_mut(at.story, &at.path)?;
        if n.level > 0 {
            para.props.numbering = Some(doc4me_doc::props::NumRef { num: n.num, level: n.level - 1 });
            para::drop_direct_indents(&mut para.props);
            para.touch();
        } else {
            leave_list(para);
        }
        return Ok(at.clone());
    }
    let mark_revs = s.doc.para_at(at).map(|p| (p.mark.ins, p.mark.del)).unwrap_or_default();
    let new = s.doc.split_paragraph(at)?;
    // Pending formatting can have been set inside a hyperlink. An actual paragraph break
    // ends that link for future typing, just as it does for the new paragraph's mark.
    if let Some(pending) = s.pending.as_mut().filter(|p| p.link.is_some()) {
        *pending = pending.unlinked();
    }
    if at_end && let Some(st) = style.as_deref() {
        let next = s.doc.styles.get(st).and_then(|x| x.next.clone());
        if let Some(n) = next
            && n != st
        {
            let p = s.doc.para_mut(new.story, &new.path)?;
            p.props.style = Some(n);
            p.props.numbering = None;
            // A heading's character formatting doesn't carry into body text.
            p.mark = CharProps::default();
        }
    }
    if s.doc.settings.track_changes {
        let rid = new_revision(s, RevisionKind::Insert);
        let p = s.doc.para_mut(at.story, &at.path)?;
        // The split adds a new mark, not the deletion of the original mark it copied.
        (p.mark.ins, p.mark.del) = (Some(rid), None);
        // The paragraph after the split ends with the original mark: it keeps that mark's
        // revisions, never those of the text at the split point (which would credit the split
        // to the author who inserted that text).
        let t = s.doc.para_mut(new.story, &new.path)?;
        (t.mark.ins, t.mark.del) = mark_revs;
    }
    Ok(new)
}

/// ISO-8601 timestamp (UTC, seconds) for `secs` since the Unix epoch.
pub fn iso_from_unix_secs(secs: u64) -> String {
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    let t = secs % 86_400;
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, t / 60 % 60, t % 60)
}

/// Seconds since the Unix epoch (UTC): the system clock, or the browser's on the web.
pub fn now_unix() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
    }
    // `SystemTime::now()` panics on wasm32-unknown-unknown, so ask the browser's clock.
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        // Clamp a NaN or pre-epoch clock to 0 rather than fail.
        if ms.is_finite() && ms > 0.0 { (ms / 1000.0) as u64 } else { 0 }
    }
}

/// ISO-8601 timestamp (UTC, seconds): for what is stored (revision and comment dates, versions). Dates and times people read use [`now_local`].
pub fn now_iso() -> String {
    iso_from_unix_secs(now_unix())
}

pub use doc4me_pdf::source_date_problem;

/// The time a saved file records as its own (`core.modified`): `SOURCE_DATE_EPOCH` when it is set,
/// else the clock. A comment or a tracked change keeps the time it was made ([`now_iso`]).
pub fn saved_iso() -> String {
    doc4me_pdf::source_date().map_or_else(now_iso, iso_from_unix_secs)
}

/// The computer's offset from UTC now, in seconds (east positive): the system time zone, or the
/// browser's on the web. 0 when it can't be read.
pub fn local_offset_secs() -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        i64::from(chrono::Local::now().offset().local_minus_utc())
    }
    // `getTimezoneOffset` is UTC minus local time, in minutes.
    #[cfg(target_arch = "wasm32")]
    {
        let m = js_sys::Date::new_0().get_timezone_offset();
        if m.is_finite() && m.abs() <= 1440.0 { (-m * 60.0) as i64 } else { 0 }
    }
}

/// The computer's offset from UTC at the instant `unix`, in seconds: daylight saving time counts
/// when it was in effect then, not now.
pub fn local_offset_secs_at(unix: u64) -> i64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use chrono::Offset;
        i64::try_from(unix)
            .ok()
            .and_then(|t| chrono::DateTime::from_timestamp(t, 0))
            .map_or(0, |t| i64::from(t.with_timezone(&chrono::Local).offset().fix().local_minus_utc()))
    }
    #[cfg(target_arch = "wasm32")]
    {
        let m = js_sys::Date::new(&((unix as f64) * 1000.0).into()).get_timezone_offset();
        if m.is_finite() && m.abs() <= 1440.0 { (-m * 60.0) as i64 } else { 0 }
    }
}

/// `secs` since the Unix epoch moved by `offset` seconds, clamped at the epoch.
pub fn shift_secs(secs: u64, offset: i64) -> u64 {
    let t = i64::try_from(secs).unwrap_or(i64::MAX).saturating_add(offset);
    u64::try_from(t).unwrap_or(0)
}

/// The local wall-clock time as seconds since 1970-01-01 00:00 (the Unix time moved by the
/// computer's offset from UTC), for the dates and times people see: Insert › Date and Time, DATE
/// fields, a date picker's today, the Home greeting. [`iso_from_unix_secs`] and
/// [`civil_from_days`] read it like a Unix time; its `Z` then means nothing.
pub fn now_local() -> u64 {
    shift_secs(now_unix(), local_offset_secs())
}

/// The `w:date` Word writes on comments and tracked changes: the local wall-clock time, marked
/// `Z` all the same (newer Word keeps the UTC time apart, in `dateUtc`).
pub fn now_word_date() -> String {
    iso_from_unix_secs(now_local())
}

/// [`now_word_date`] for the UTC time `utc`: the wall clock at that moment. A time that can't be
/// read stays as it is.
pub fn word_date_of(utc: &str) -> String {
    parse_iso(utc).map_or_else(|| utc.to_string(), |t| iso_from_unix_secs(shift_secs(t, local_offset_secs_at(t))))
}

/// Seconds since the Unix epoch of an ISO-8601 time `YYYY-MM-DDTHH:MM[:SS[.fff]]` followed by
/// `Z`, a `±HH:MM` offset or nothing (taken as UTC); `None` when it isn't one.
pub fn parse_iso(s: &str) -> Option<u64> {
    let s = s.trim();
    let b = s.as_bytes();
    let num = |r: std::ops::Range<usize>| s.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit())).and_then(|t| t.parse::<i64>().ok());
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') || !matches!(b.get(10), Some(b'T' | b't' | b' ')) || b.get(13) != Some(&b':') {
        return None;
    }
    let (y, mo, d, h, mi) = (num(0..4)?, num(5..7)?, num(8..10)?, num(11..13)?, num(14..16)?);
    let mut rest = s.get(16..)?;
    let mut sec = 0;
    if let Some(r) = rest.strip_prefix(':') {
        sec = num(17..19)?;
        rest = r.get(2..)?;
        if let Some(r) = rest.strip_prefix('.') {
            rest = r.trim_start_matches(|c: char| c.is_ascii_digit());
        }
    }
    let offset = match rest {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = match rest.as_bytes().first() {
                Some(b'+') => 1,
                Some(b'-') => -1,
                _ => return None,
            };
            let hm = rest.get(1..)?;
            let (oh, om) = hm.split_once(':').unwrap_or((hm.get(..2)?, hm.get(2..)?));
            let all_digits = |t: &str| !t.is_empty() && t.len() <= 2 && t.bytes().all(|c| c.is_ascii_digit());
            if !all_digits(oh) || !all_digits(om) {
                return None;
            }
            sign * (oh.parse::<i64>().ok()? * 3600 + om.parse::<i64>().ok()? * 60)
        }
    };
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 60 {
        return None;
    }
    let t = days_from_civil(y, mo as u32, d as u32) * 86_400 + h * 3600 + mi * 60 + sec - offset;
    u64::try_from(t).ok()
}

/// (year, month, day) → days since 1970-01-01, the inverse of [`civil_from_days`].
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// When a comment was written, as the person reading it sees it (`YYYY-MM-DD HH:MM`): its UTC
/// time in this computer's time zone when known, else `w:date` as written (the author's local
/// time, which is what Word shows then too).
pub fn comment_local_date(c: &doc4me_doc::Comment) -> String {
    let iso = match parse_iso(&c.date_utc) {
        Some(t) => iso_from_unix_secs(shift_secs(t, local_offset_secs_at(t))),
        None => c.date.clone(),
    };
    shown_minutes(&iso)
}

/// When a tracked change was made, as the person reading it sees it: read as
/// [`comment_local_date`] reads a comment. Empty when the file gives no date.
pub fn revision_local_date(r: &Revision) -> String {
    shown_minutes(&if r.date_utc.is_empty() { r.date.clone() } else { word_date_of(&r.date_utc) })
}

/// The instant `unix` (seconds since the epoch) on this computer's clock: `YYYY-MM-DD HH:MM`.
pub fn local_minutes(unix: u64) -> String {
    shown_minutes(&iso_from_unix_secs(shift_secs(unix, local_offset_secs_at(unix))))
}

/// The date and time of day of an ISO-8601 time, to the minute: `YYYY-MM-DD HH:MM`.
fn shown_minutes(iso: &str) -> String {
    let iso: String = iso.chars().take(16).collect();
    iso.replacen('T', " ", 1)
}

/// Days since 1970-01-01 → (year, month, day) (Howard Hinnant's algorithm).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Story given in params (`"story": "body"` / `{"part": 3}`), else the caret's.
pub fn story_param(s: &Session, v: &Value) -> StoryRef {
    v.get("story").and_then(|x| serde_json::from_value(x.clone()).ok()).unwrap_or(s.sel.focus.story)
}

#[cfg(test)]
mod iso_tests {
    use super::iso_from_unix_secs;

    #[test]
    fn formats_epoch_and_known_timestamps() {
        assert_eq!(iso_from_unix_secs(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_from_unix_secs(1_760_082_785), "2025-10-10T07:53:05Z");
    }

    #[test]
    fn formats_leap_day_and_year_end() {
        assert_eq!(iso_from_unix_secs(1_709_164_800), "2024-02-29T00:00:00Z");
        assert_eq!(iso_from_unix_secs(951_782_400), "2000-02-29T00:00:00Z");
        assert_eq!(iso_from_unix_secs(1_735_689_599), "2024-12-31T23:59:59Z");
    }

    #[test]
    fn iso_times_parse_back_to_unix_seconds() {
        use super::{civil_from_days, days_from_civil, parse_iso};
        for t in [0, 951_782_400, 1_709_164_800, 1_735_689_599, 1_760_082_785] {
            assert_eq!(parse_iso(&iso_from_unix_secs(t)), Some(t));
        }
        for z in [-800_000, -1, 0, 59, 11_016, 20_000, 2_000_000] {
            let (y, m, d) = civil_from_days(z);
            assert_eq!(days_from_civil(y, m, d), z);
        }
        assert_eq!(parse_iso("2025-10-10T14:53:05+07:00"), Some(1_760_082_785));
        assert_eq!(parse_iso("2025-10-10T03:53:05.123-04:00"), Some(1_760_082_785));
        assert_eq!(parse_iso("2025-10-10T07:53"), Some(1_760_082_780));
        for bad in ["", "yesterday", "2025-13-01T00:00:00Z", "2025-10-10T07:53:05+0x:00", "２０２５-10-10T07:53:05Z", "2025-10-10T07:53:05Q"] {
            assert_eq!(parse_iso(bad), None, "{bad}");
        }
    }

    #[test]
    fn comments_show_their_utc_time_in_the_local_time_zone() {
        use super::{comment_local_date, local_offset_secs_at, shift_secs};
        let c = doc4me_doc::Comment { date: "2025-10-10T14:53:05Z".into(), date_utc: "2025-10-10T07:53:05Z".into(), ..Default::default() };
        let want = iso_from_unix_secs(shift_secs(1_760_082_785, local_offset_secs_at(1_760_082_785)))
            .chars()
            .take(16)
            .collect::<String>()
            .replacen('T', " ", 1);
        assert_eq!(comment_local_date(&c), want);
        // Without the UTC time, `w:date` as written: the author's local time.
        let c = doc4me_doc::Comment { date: "2025-10-10T14:53:05Z".into(), ..Default::default() };
        assert_eq!(comment_local_date(&c), "2025-10-10 14:53");
        assert_eq!(comment_local_date(&doc4me_doc::Comment::default()), "");
    }

    #[test]
    fn local_time_is_the_unix_time_moved_by_the_offset() {
        use super::{local_offset_secs, now_local, now_unix, shift_secs};
        // 2025-10-10 00:30 UTC is 07:30 in Bangkok (UTC+7) and still the 9th in New York (UTC-4).
        assert_eq!(iso_from_unix_secs(shift_secs(1_760_056_200, 7 * 3600)), "2025-10-10T07:30:00Z");
        assert_eq!(iso_from_unix_secs(shift_secs(1_760_056_200, -4 * 3600)), "2025-10-09T20:30:00Z");
        assert_eq!(shift_secs(10, -3600), 0);
        assert_eq!(shift_secs(u64::MAX, 3600), i64::MAX as u64);
        // Real time zones are between UTC-12 and UTC+14.
        let off = local_offset_secs();
        assert!((-12 * 3600..=14 * 3600).contains(&off), "{off}");
        let (before, local) = (now_unix(), now_local());
        assert!(local.abs_diff(shift_secs(before, off)) <= 2, "{local} {before} {off}");
    }
}
