//! Undo, clipboard, find & replace, Go To, Format Painter.

use doc4me_doc::edit::Fragment;
use doc4me_doc::{Block, Document, Paragraph, Pos, StoryRef};
use serde_json::{Value, json};

use super::{delete_selection, find_pattern, pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p, thai_find};

/// Undo several steps at once: the Undo button's list.
fn undo_to(s: &mut Session, v: &Value) -> CmdResult {
    let n = p::u64(v, "count").ok_or_else(|| CmdError::Params("`count` (whole number, 1 or more) is required".into()))?;
    if n == 0 {
        return Err(CmdError::Params("`count` must be 1 or more".into()));
    }
    let n = usize::try_from(n).unwrap_or(usize::MAX).min(s.undo_depth());
    if s.step_lifts_protection(false) {
        return Err(CmdError::Disabled("edit.undoTo: use Stop Protection to lift the document's protection".into()));
    }
    let undone = s.undo_steps(n);
    let mut result = sel_result(s)?;
    if let Some(result) = result.as_object_mut() {
        result.insert("undone".into(), json!(undone));
        result.insert("depth".into(), json!(s.undo_depth()));
    }
    Ok(result)
}

fn has_sel(s: &Session) -> Option<&'static str> {
    if s.sel.is_collapsed() && s.selected_table_cells().is_none() { Some("nothing is selected") } else { None }
}

/// Text after `pos` in its story, measured from the end so the place remains findable after a move.
fn distance_to_end(s: &Session, pos: &Pos) -> Option<usize> {
    let paths = s.doc.para_paths(pos.story);
    let i = paths.iter().position(|p| *p == pos.path)?;
    let len = |p: &doc4me_doc::Path| s.doc.para(pos.story, p).map_or(0, Paragraph::len);
    let after: usize = paths.iter().skip(i + 1).map(|p| len(p) + 1).sum();
    Some(after + len(&pos.path).saturating_sub(pos.off))
}

/// The place `distance` characters from the end of `story`.
fn at_distance_to_end(s: &Session, story: StoryRef, mut distance: usize) -> Option<Pos> {
    for path in s.doc.para_paths(story).into_iter().rev() {
        let len = s.doc.para(story, &path).map_or(0, Paragraph::len);
        if distance <= len {
            return Some(Pos { story, path, off: len - distance });
        }
        distance -= len + 1;
    }
    None
}

/// Drag and drop selected text in the document without going through the system clipboard.
fn drop_text(s: &mut Session, v: &Value) -> CmdResult {
    let page =
        p::u64(v, "page").map(|n| usize::try_from(n).unwrap_or(usize::MAX)).ok_or_else(|| CmdError::Params("`page` (number) is required".into()))?;
    let (x, y) = (p::req_f32(v, "x")?, p::req_f32(v, "y")?);
    let copy = p::bool(v, "copy").unwrap_or(false);
    if s.selected_table_cells().is_some() || s.column_segments().is_some() {
        return Err(CmdError::Disabled("whole cells or a column of text can't be dragged".into()));
    }
    let (start, end) = s.sel.ordered();
    if start == end {
        return Err(CmdError::Disabled("select the text to drag first".into()));
    }
    let story = start.story;
    let layout = s.layout();
    let to = layout.hit_drawn(page, x, y, story).ok_or_else(|| CmdError::Failed("there's no text there to drop into".into()))?;
    let inside = to > start && to < end;
    if inside || (!copy && (to == start || to == end)) {
        return Err(CmdError::Disabled("dropped onto the selection itself: nothing moves".into()));
    }
    // A comment goes with its text when all of that is dragged.
    let (start, end) = s.doc.widen_to_comments(&start, &end);
    s.sel = Selection { anchor: start.clone(), focus: end.clone() };
    let fragment = s.doc.copy_range(&start, &end);
    let after = to >= end;
    let keep = if after { distance_to_end(s, &to) } else { None };
    if !copy {
        delete_selection(s)?;
    }
    let to = match keep {
        Some(distance) => at_distance_to_end(s, story, distance).ok_or_else(|| CmdError::Failed("the drop point moved".into()))?,
        None => to,
    };
    s.sel = Selection::caret(to.clone());
    super::paste::insert(s, fragment)?;
    let end = s.sel.focus.clone();
    s.sel = Selection { anchor: to, focus: end };
    sel_result(s)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.undo", "Undo", "Quick Access Toolbar", |s, _| {
            if s.step_lifts_protection(false) {
                return Err(CmdError::Disabled("edit.undo: use Stop Protection to lift the document's protection".into()));
            }
            s.undo();
            sel_result(s)
        })
        .key("Mod+Z")
        .pure(),
        CommandSpec::new("edit.undoTo", "Undo Actions", "Quick Access Toolbar", undo_to)
            .params(r#"{"count": n (1 = newest step; n undoes the newest n steps, at most the undo depth)}"#)
            .when(|s| if s.can_undo() { None } else { Some("there is nothing to undo") })
            .pure(),
        CommandSpec::new("edit.undoHistory", "Undo History", "Quick Access Toolbar", |s, _| {
            Ok(json!({"undo": s.undo_history(), "depth": s.undo_depth(), "redo": s.redo_label()}))
        })
        .pure(),
        CommandSpec::new("edit.redo", "Redo", "Quick Access Toolbar", |s, _| {
            if s.step_lifts_protection(true) {
                return Err(CmdError::Disabled("edit.redo: use Stop Protection to lift the document's protection".into()));
            }
            s.redo();
            sel_result(s)
        })
        .key("Mod+Y / Mod+Shift+Z")
        .pure(),
        CommandSpec::new("edit.cut", "Cut", "Home › Clipboard", cut).key("Mod+X").when(has_sel),
        CommandSpec::new("edit.dropText", "Drag Selected Text", "Home › Clipboard", drop_text)
            .params(r#"{"page": n, "x": pt, "y": pt, "copy"?: bool} (move or copy the selection to a page point; the clipboard is untouched; the dropped text stays selected)"#)
            .when(has_sel),
        // F2 / Shift+F2: the selection waits while the caret goes where it should go; Enter
        // moves (or copies) it there, Esc or any edit forgets it.
        CommandSpec::new("edit.moveText", "Move Text", "Editing", |s, _| move_text(s, false)).key("F2").when(has_sel).pure(),
        CommandSpec::new("edit.copyText", "Copy Text", "Editing", |s, _| move_text(s, true)).key("Shift+F2").when(has_sel).pure(),
        // Word's Spike: cuts collected one after another (each ending its paragraph), pasted
        // together. It is the AutoText entry "Spike", so Quick Parts lists and inserts it too.
        CommandSpec::new("edit.spike", "Spike", "Editing", spike).key("Mod+F3").when(has_sel),
        CommandSpec::new("edit.pasteSpike", "Paste Spike", "Editing", paste_spike)
            .key("Mod+Shift+F3")
            .when(|s| if s.building_blocks.contains_key(SPIKE) { None } else { Some("the Spike is empty") }),
        CommandSpec::new("edit.insertSpike", "Insert Spike", "Editing", paste_spike)
            .when(|s| if s.building_blocks.contains_key(SPIKE) { None } else { Some("the Spike is empty") }),
        CommandSpec::new("edit.copy", "Copy", "Home › Clipboard", copy)
            .key("Mod+C / Mod+Insert")
            .params(r#"{"formats"?: bool} → {"text", "copied", "mathml"? (one equation alone)}; `formats` adds "html" and "rtf", as other programs read the copy"#)
            .when(|s| if super::objects::picked_objects(s).is_empty() { has_sel(s) } else { None })
            .pure(),
        CommandSpec::new("edit.paste", "Paste", "Home › Clipboard", paste)
            .key("Mod+V / Shift+Insert")
            .params(r#"{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool (false: another program owns the clipboard, so never paste this session's own copy)}"#),
        CommandSpec::new("edit.pasteIntoCells", "Paste into Every Selected Cell", "Home › Clipboard › Paste", paste_into_cells)
            .params(r#"{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool} (each selected cell's contents are replaced by the copy, as one undo step; edit.paste fills the first cell)"#)
            .when(|s| if s.selected_table_cells().is_some_and(|t| t.cells.len() > 1) { None } else { Some("select the cells first") }),
        CommandSpec::new("edit.pasteNestedTable", "Paste as Nested Table", "Home › Clipboard › Paste", paste_nested)
            .params(r#"{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool} (a copied table is inserted inside the destination cell)"#),
        CommandSpec::new("edit.pasteText", "Paste: Keep Text Only", "Home › Clipboard › Paste", paste_text)
            .params(r#"{"text"?: string}"#)
            // Word for Windows (Microsoft 365): Ctrl+Shift+V pastes text only.
            .key(super::mac_or("Mod+Shift+Alt+V", "Mod+Shift+V / Mod+Shift+Alt+V")),
        CommandSpec::new("edit.pasteMerge", "Paste: Merge Formatting", "Home › Clipboard › Paste", paste_merge)
            .params(r#"{"text"?: string, "html"?: string, "rtf"?: string, "privateClipboard"?: bool} (the text takes the formatting where it lands and keeps its bold, italic, underline and strikethrough)"#),
        CommandSpec::new("edit.clipboardPane", "Clipboard Pane", "Home › Clipboard", |s, v| {
            let on = p::bool(v, "value").unwrap_or(!s.view.clipboard_pane);
            s.view.clipboard_pane = on;
            Ok(json!({"value": on, "count": s.clip_history.len()}))
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.clipboardItems", "Clipboard Items", "Home › Clipboard › Clipboard Pane", |s, _| Ok(s.clip_history.describe())).pure(),
        CommandSpec::new("edit.pasteClipboardItem", "Paste Clipboard Item", "Home › Clipboard › Clipboard Pane", paste_clip_item)
            .params(r#"{"index": n (0 = newest)}"#)
            .when(has_clips),
        CommandSpec::new("edit.pasteAllClipboard", "Paste All", "Home › Clipboard › Clipboard Pane", paste_all_clips).when(has_clips),
        CommandSpec::new("edit.deleteClipboardItem", "Delete Clipboard Item", "Home › Clipboard › Clipboard Pane", |s, v| {
            let i = clip_index(s, v)?;
            s.clip_history.items.remove(i);
            Ok(s.clip_history.describe())
        })
        .params(r#"{"index": n (0 = newest)}"#)
        .when(has_clips)
        .pure(),
        CommandSpec::new("edit.clearClipboard", "Clear All", "Home › Clipboard › Clipboard Pane", |s, _| {
            s.clip_history.items.clear();
            Ok(s.clip_history.describe())
        })
        .pure(),
        CommandSpec::new("edit.find", "Find", "Home › Editing", find)
            .key("Mod+F")
            .params(r#"{"text"?: string (omit to open Navigation), "matchCase"?: bool, "wholeWord"?: bool, "matchPrefix"?: bool, "matchSuffix"?: bool, "ignorePunct"?: bool, "ignoreSpace"?: bool, "fuzzy"?: bool (Sounds like (Japanese)), "wildcards"?: bool, "special"?: bool (^p ^t ^# … codes, default true), "regex"?: bool, "except"?: [string] | string (words separated by commas or spaces: matches inside them are skipped; null clears), "thaiWords"?: bool (matches start and end at Thai dictionary word boundaries; default false)}"#)
            .pure(),
        CommandSpec::new("edit.containingWords", "Words Containing Find What", "Home › Editing › Replace", containing_words)
            .params(r#"{"text"?: string (default the last Find what), "matchCase"?: bool, "limit"?: n (default 20, at most 200)} → {"words": [{"word", "count"}]}: the body's words that contain the text but aren't it, to choose exception words from"#)
            .pure(),
        CommandSpec::new("edit.fuzzyOptions", "Japanese Find Options", "Home › Editing › Find", fuzzy_options)
            .params(r#"{"width"?: bool, "kana"?: bool, "smallKana"?: bool, "longVowel"?: bool} — what Sounds like (Japanese) matches (full/half width, hiragana/katakana, small kana, prolonged sound marks and dashes); without settings it opens Advanced Find at its search options. Returns them."#)
            .pure(),
        CommandSpec::new("edit.advancedFind", "Advanced Find", "Home › Editing › Find", advanced_find)
            .params(r#"{"text"?: string, …options of edit.find, "in"?: "main|selection", "highlight"?: bool}"#)
            .pure(),
        CommandSpec::new("edit.findNext", "Find Next", "Home › Editing › Find", |s, v| {
            read_opts(s, v);
            step(s, 1)
        })
        // Word for Windows: Ctrl+G is Go To and Ctrl+Page Down the top of the next page.
        // Shift+F4 repeats the last Find (Word: or Go To).
        .key(super::mac_or("Mod+G / F3 / Shift+F4", "F3 / Shift+F4"))
        .params(r#"{"text"?: string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.findPrevious", "Find Previous", "Home › Editing › Find", |s, v| {
            read_opts(s, v);
            step(s, -1)
        })
        // Elsewhere Ctrl+Shift+G is Word Count.
        .key(super::mac_or("Mod+Shift+G", ""))
        .params(r#"{"text"?: string, "matchCase"?: bool, "wholeWord"?: bool, "regex"?: bool}"#)
        .pure(),
        CommandSpec::new("edit.replace", "Replace", "Home › Editing", replace)
            .params(r#"{"text": string, "with": string, …options of edit.replaceAll} — replaces the match only when it is already selected, then selects the next one; a first call on a caret replaces nothing. → {"replaced": 0 | 1, "remaining": n, "selected": {start, end} | null}"#),
        // Ctrl+H opens the dialog on its Replace tab. (`edit.replace` had the key: it failed before any
        // search and after one replaced the text at once.)
        CommandSpec::new("edit.findReplace", "Find and Replace", "Home › Editing", |s, v| {
            let tab = match p::str(v, "tab").unwrap_or("replace") {
                t @ ("find" | "replace" | "goto") => t,
                other => return Err(CmdError::Params(format!("`tab` is find, replace or goto, not `{other}`"))),
            };
            s.push_ui_request(json!({"open": tab}));
            Ok(json!({"open": tab}))
        })
        // Word for Mac's own key is ⌃H.
        .key(super::mac_or("Mod+H / Ctrl+H", "Mod+H"))
        .params(r#"{"tab"?: "find|replace|goto" (default replace)}"#)
        .pure(),
        CommandSpec::new("edit.replaceAll", "Replace All", "Home › Editing › Replace", replace_all)
            .params(r#"{"text": string, "with": string (^p ^t ^& ^c …; \\1 with wildcards; with regex also $1 ${n} ${name} $0 $$ \\1 \\n (paragraph mark) \\t), …options of edit.find} (with AutoFormat's smart quotes on, a " or ' typed in `with` goes in curly, except with regex or special: false; ^034 and ^039 stay straight; a match that already reads so is left and not counted); replaces in the main text, headers, footers, footnotes, endnotes and text boxes, wherever the caret is. If any one story needs more than 100,000 replacements, nothing is changed."#),
        CommandSpec::new("edit.goto", "Go To", "Home › Editing › Find", goto)
            .key(super::mac_or("Mod+Alt+G / F5", "Mod+G / Mod+Alt+G / F5"))
            .params(r#"{"page"?: n, "pageBy"?: integer, "bookmark"?: string, "paragraph"?: n, "to"?: "p3" | "s2" | "l10" | "s2p3" | "p3l4" | "+2" | "-1" | "%50" (Word's Go To destinations; a bare number is a page)}"#)
            .pure(),
        CommandSpec::new("edit.goBack", "Go Back", "Navigation", |s, _| {
            let p = s.go_back().ok_or_else(|| CmdError::Failed("no edits to go back to yet".into()))?;
            s.sel = Selection::caret(p);
            s.goal_x = None;
            sel_result(s)
        })
        .key("Shift+F5 / Mod+Alt+Z")
        .pure(),
        // Hyperlinks within the document: following one remembers where it was, and Back and
        // Forward (Alt+Left, Alt+Right, Word's Web toolbar) step through those places.
        CommandSpec::new("web.follow", "Open Hyperlink", "Navigation", follow_link)
            .params(r#"{"link"?: string (a URL, or # and a bookmark name; default: the link at the caret)} → {"followed": bookmark} | {"url": string (for the interface to open)}"#)
            .pure(),
        CommandSpec::new("web.refresh", "Refresh", "Navigation", refresh_web)
            .params(r#"{}: refresh the current Web Layout view by updating fields and rebuilding its layout"#)
            .pure(),
        CommandSpec::new("web.back", "Back", "Navigation", |s, _| {
            s.link_step(true).ok_or_else(|| CmdError::Failed("no followed hyperlink to go back from".into()))?;
            sel_result(s)
        })
        .key(super::non_mac("Alt+Left"))
        .pure(),
        CommandSpec::new("web.forward", "Forward", "Navigation", |s, _| {
            s.link_step(false).ok_or_else(|| CmdError::Failed("nothing to go forward to".into()))?;
            sel_result(s)
        })
        .key(super::non_mac("Alt+Right"))
        .pure(),
        CommandSpec::new("edit.formatPainter", "Format Painter", "Home › Clipboard", painter).params(r#"{"sticky"?: bool}"#).pure(),
        CommandSpec::new("edit.copyFormat", "Copy Formatting", "Home › Clipboard", |s, _| {
            s.copied_format = Some(picked_format(s));
            // One format buffer, as in Word: an armed Format Painter is put down.
            s.painter = None;
            sel_result(s)
        })
        // Word for Windows (Microsoft 365): Ctrl+Alt+C and Ctrl+Alt+V, since Ctrl+Shift+V pastes text.
        .key(super::mac_or("Mod+Shift+C", "Mod+Alt+C / Mod+Shift+C"))
        .pure(),
        CommandSpec::new("edit.pasteFormat", "Paste Formatting", "Home › Clipboard", paste_format).key(super::mac_or("Mod+Shift+V", "Mod+Alt+V")),
    ]
}

fn copy(s: &mut Session, v: &Value) -> CmdResult {
    let (a, b) = s.sel.ordered();
    let mut picked = super::objects::picked_objects(s);
    picked.sort();
    picked.dedup();
    let f = if let Some(f) = super::table::copy_selection(s)? {
        f
    } else if !picked.is_empty() {
        let mut blocks = Vec::new();
        let mut previous = None;
        for pos in picked {
            let end = Pos { off: pos.off.saturating_add(doc4me_doc::para::OBJ.len_utf8()), ..pos.clone() };
            let f = s.doc.copy_range(&pos, &end);
            for block in f.blocks {
                let Block::Para(mut p) = block else { continue };
                p.section = None;
                if previous.as_ref() == Some(&(pos.story, pos.path.clone()))
                    && let Some(Block::Para(last)) = blocks.last_mut()
                {
                    last.append(p);
                } else {
                    blocks.push(Block::Para(p));
                }
                previous = Some((pos.story, pos.path.clone()));
            }
        }
        s.doc.blocks_fragment(blocks)
    } else {
        if a == b {
            return Ok(json!({"text": ""}));
        }
        // A comment's whole text selected copies the comment too, its anchors just outside or not.
        let (a, b) = s.doc.widen_to_comments(&a, &b);
        s.doc.copy_range(&a, &b)
    };
    let mut r = store_copy(s, f)?;
    if p::bool(v, "formats") == Some(true)
        && let Some(f) = &s.clipboard
    {
        let (html, rtf) = crate::clip_transfer::shared_formats(f);
        r["html"] = json!(html);
        r["rtf"] = json!(rtf);
    }
    Ok(r)
}

pub(super) fn store_copy(s: &mut Session, mut f: doc4me_doc::edit::Fragment) -> CmdResult {
    f.radio_source = Some(s.document_id());
    s.clipboard_text = f.clipboard_text();
    let mathml = f.sole_equation().map(|(linear, display)| doc4me_formats::mathml::linear_to_mathml(linear, display));
    s.clip_history.push(&f, &s.clipboard_text);
    s.clipboard = Some(f);
    s.clipboard_doc = Some(s.document_id());
    // A new copy: the token of the last one handed to the system clipboard no longer names it.
    s.clipboard_token = None;
    let mut r = json!({"text": s.clipboard_text, "copied": true});
    // A copy of one equation alone, as equation editors read it.
    if let Some(mathml) = mathml {
        r["mathml"] = json!(mathml);
    }
    Ok(r)
}

fn cut(s: &mut Session, v: &Value) -> CmdResult {
    // What the deletion takes goes to the clipboard too.
    super::controls::take_whole_check_box(s);
    let mut picked = super::objects::picked_objects(s);
    picked.sort();
    picked.dedup();
    // A comment goes with its text when all of that is cut.
    if picked.is_empty() && s.selected_table_cells().is_none() {
        let (a, b) = s.sel.ordered();
        if s.doc.whole_table(&a, &b).is_none() {
            let (anchor, focus) = s.doc.widen_to_comments(&a, &b);
            s.sel = Selection { anchor, focus };
        }
    }
    let r = copy(s, v)?;
    if !picked.is_empty() {
        for pos in &picked {
            let end = Pos { off: pos.off.saturating_add(doc4me_doc::para::OBJ.len_utf8()), ..pos.clone() };
            super::controls::check_delete(s, pos, &end)?;
        }
        for pos in picked.iter().rev() {
            let end = Pos { off: pos.off.saturating_add(doc4me_doc::para::OBJ.len_utf8()), ..pos.clone() };
            if s.doc.settings.track_changes {
                super::track_delete(s, pos, &end)?;
            } else {
                s.doc.delete_range(pos, &end)?;
            }
        }
        if let Some(first) = picked.first() {
            s.sel = Selection::caret(s.doc.clamp(first));
        }
        super::controls::restore_placeholder(s)?;
        return Ok(r);
    }
    if super::table::remove_selected_table(s)?.is_some() {
        super::controls::restore_placeholder(s)?;
        return Ok(r);
    }
    // A text selection over exactly a whole table: the copy is the table, so the table goes, as
    // Delete Table takes it.
    let (a, b) = s.sel.ordered();
    if s.selected_table_cells().is_none()
        && let Some(tp) = s.doc.whole_table(&a, &b)
    {
        super::controls::check_delete(s, &a, &b)?;
        super::table::take_table(s, a.story, &tp)?;
        super::controls::restore_placeholder(s)?;
        return Ok(r);
    }
    // A tracked cut of a paragraph or sentence may become a move when pasted.
    if !super::moves::cut_tracked(s)? {
        delete_selection(s)?;
    }
    super::controls::restore_placeholder(s)?;
    Ok(r)
}

/// Move Text / Copy Text waiting for Enter: the text (start, end) and whether to copy it.
#[derive(Clone, Debug, PartialEq)]
pub struct MoveText {
    pub from: (Pos, Pos),
    pub copy: bool,
}

fn move_text(s: &mut Session, copy: bool) -> CmdResult {
    if s.selected_table_cells().is_some() {
        return Err(CmdError::Disabled("whole cells can't be moved this way; use Cut or Copy, then Paste".into()));
    }
    let (a, b) = s.sel.ordered();
    s.move_text = Some(MoveText { from: (a, b), copy });
    Ok(json!({ if copy { "copyTo" } else { "moveTo" }: true }))
}

/// Enter after Move Text / Copy Text: the text goes to the caret (Word's "Move to where?").
/// `None` when it can't (the caret is in the text itself, or the text is gone): Enter is Enter.
pub(crate) fn finish_move(s: &mut Session, m: MoveText) -> Option<CmdResult> {
    let (a, b) = m.from;
    let c = s.sel.ordered().0;
    let fits = |p: &Pos| s.doc.para_at(p).is_some_and(|x| p.off <= x.len() && x.text.is_char_boundary(p.off));
    if a >= b || !fits(&a) || !fits(&b) || (c.story == a.story && c >= a && c <= b) {
        return None;
    }
    Some(place_moved(s, a, b, c, m.copy))
}

/// The bookmark that keeps the destination while the moved text comes out before it.
const MOVE_MARK: &str = "_Doc4MeMoveTo";

fn place_moved(s: &mut Session, a: Pos, b: Pos, c: Pos, copy: bool) -> CmdResult {
    let frag = s.doc.copy_range(&a, &b);
    let mut at = c.clone();
    if !copy {
        // Text before the destination: mark the destination, so taking the text out keeps it.
        let after = c.story == a.story && c > b;
        if after {
            s.doc.para_mut(c.story, &c.path)?.insert_object(
                c.off,
                doc4me_doc::para::InlineObject::BookmarkStart { name: MOVE_MARK.into() },
                &Default::default(),
            )?;
        }
        s.sel = Selection { anchor: a, focus: b };
        delete_selection(s)?;
        if after {
            let mark = s.doc.para_paths(c.story).into_iter().find_map(|path| {
                let p = s.doc.para(c.story, &path)?;
                p.object_offsets()
                    .into_iter()
                    .find(|off| matches!(p.object_at(*off), Some(doc4me_doc::para::InlineObject::BookmarkStart { name }) if name == MOVE_MARK))
                    .map(|off| Pos { story: c.story, path: path.clone(), off })
            });
            let mark = mark.ok_or_else(|| CmdError::Failed("the place to move to is gone".into()))?;
            s.doc.para_mut(mark.story, &mark.path)?.delete(mark.off, mark.off + doc4me_doc::para::OBJ.len_utf8())?;
            at = mark;
        }
    }
    s.sel = Selection::caret(at);
    super::paste::insert(s, frag)?;
    sel_result(s)
}

/// The AutoText entry the Spike collects into (Word's name).
pub const SPIKE: &str = "Spike";

/// Ctrl+F3: cut the selection onto the end of the Spike, with a paragraph mark after it.
fn spike(s: &mut Session, _: &Value) -> CmdResult {
    super::controls::take_whole_check_box(s);
    let (a, b) = s.sel.ordered();
    if a == b {
        // An empty cell: there is nothing to collect.
        return Err(CmdError::Disabled("edit.spike: nothing is selected".into()));
    }
    // What is deleted next: of a column of cells, not the cells beside it.
    let mut item = match super::table::copy_selection(s)? {
        Some(cells) => cells,
        None => s.doc.copy_range(&a, &b),
    };
    delete_selection(s)?;
    super::controls::restore_placeholder(s)?;
    let mut all = s.building_blocks.remove(SPIKE).unwrap_or_default();
    // The pieces can come from several documents: one list of who changed what for all of them.
    let mut changes = Document::new();
    changes.adopt_revisions(&mut all);
    changes.adopt_revisions(&mut item);
    all.revisions = (0u32..).zip(changes.revisions).collect();
    // A Spike ends with the empty paragraph after its last paragraph mark; the item takes its
    // place and ends with a paragraph mark of its own (a whole paragraph has one already).
    let ends_with_mark = |f: &Fragment| f.blocks.last().is_some_and(|b| b.as_para().is_some_and(|p| p.is_empty()));
    if ends_with_mark(&all) {
        all.blocks.pop();
    }
    all.blocks.extend(item.blocks);
    if !ends_with_mark(&all) {
        all.blocks.push(Block::Para(Paragraph::new()));
    }
    all.parts.extend(item.parts);
    all.media.extend(item.media);
    all.passthrough.extend(item.passthrough);
    let text = all.plain_text();
    s.building_blocks.insert(SPIKE.into(), all);
    Ok(json!({"spike": text}))
}

/// Ctrl+Shift+F3: paste the Spike and empty it.
fn paste_spike(s: &mut Session, _: &Value) -> CmdResult {
    let frag = s.building_blocks.get(SPIKE).cloned().ok_or_else(|| CmdError::Disabled("the Spike is empty".into()))?;
    super::paste::insert(s, frag)?;
    s.building_blocks.remove(SPIKE);
    sel_result(s)
}

/// The system clipboard's `text` is what copying `f` put there: its characters, or their Unicode
/// ones when it has symbol font characters.
pub(super) fn copied_text(s: &Session, f: &doc4me_doc::edit::Fragment, text: &str) -> bool {
    let text = text.replace("\r\n", "\n");
    f.plain_text() == text || (!text.is_empty() && s.clipboard_text == text)
}

fn paste(s: &mut Session, v: &Value) -> CmdResult {
    paste_with(s, v, true)
}

/// [`paste`]; without `cells` a copied table goes inside the caret's cell as it is.
fn paste_with(s: &mut Session, v: &Value, cells: bool) -> CmdResult {
    // File › Options › Advanced › Cut, copy, and paste: our own copy from this document or
    // another one, or another program's.
    let ours = if s.clipboard_doc == Some(s.document_id()) { s.prefs.paste_same } else { s.prefs.paste_between };
    // Plain text keeps no limit of its own here (as before); HTML and RTF are parsed.
    super::paste::check_sizes(v, &["html", "rtf"])?;
    // The system clipboard's HTML or RTF (from a front end): our own copy, another Doc4Me
    // window's, or another program's. An explicit text param (from the system clipboard) wins
    // over our own copy unless it matches it.
    let system = super::paste::from_system(s, v);
    let external = matches!(system, Some((_, super::paste::Origin::Other)));
    let (frag, mode) = match system {
        Some((f, super::paste::Origin::Ours)) => (f, ours),
        Some((f, super::paste::Origin::Doc4Me)) => (f, s.prefs.paste_between),
        Some((f, super::paste::Origin::Other)) => (f, s.prefs.paste_other),
        None => match (p::str(v, "text"), super::paste::own_copy(s, v)) {
            (Some(t), Some(f)) if copied_text(s, f, t) => (f.clone(), ours),
            // Text without formatting takes the formatting it lands in, line by line, as Keep
            // Text Only does.
            (Some(t), _) => return paste_text(s, &json!({"text": t})),
            (None, Some(f)) => (f.clone(), ours),
            (None, None) => return Err(CmdError::Failed("the clipboard is empty".into())),
        },
    };
    if mode != crate::session::PasteMode::Keep {
        // Text only: the system clipboard's own text when it has some (another program's text
        // is what it meant), else the copy's.
        let text = p::str(v, "text").filter(|t| !t.is_empty()).map(str::to_string).unwrap_or_else(|| frag.plain_text());
        return paste_text(s, &json!({"text": text}));
    }
    if cells {
        super::paste::insert_spaced(s, frag, external)?;
    } else {
        super::paste::insert_nested(s, frag, external)?;
    }
    sel_result(s)
}

/// Paste the copy into each of the selected cells, in place of what they hold.
fn paste_into_cells(s: &mut Session, v: &Value) -> CmdResult {
    let Some(picked) = s.selected_table_cells().cloned().filter(|t| t.cells.len() > 1) else {
        return Err(CmdError::Disabled("select the cells first".into()));
    };
    let before = s.sel.clone();
    // Last first: a paste changes only what is in its own cell, and no cell before it.
    for (row, col) in picked.cells.iter().rev() {
        let (Ok(row), Ok(col)) = (u32::try_from(*row), u32::try_from(*col)) else { continue };
        let mut cell = picked.table.0.clone();
        cell.extend([row, col]);
        let ends = s.table_text_ranges_in(picked.story, &cell).and_then(|ranges| Some((ranges.first()?.0.clone(), ranges.last()?.1.clone())));
        let Some((anchor, focus)) = ends else { continue };
        s.table_selection = None;
        s.sel = Selection { anchor, focus };
        paste(s, v)?;
    }
    s.table_selection = None;
    s.sel = Selection::caret(s.doc.clamp(&before.ordered().0));
    sel_result(s)
}

/// Paste without replacing the destination cell contents with a table's rows.
fn paste_nested(s: &mut Session, v: &Value) -> CmdResult {
    super::paste::check_sizes(v, &["html", "rtf"])?;
    let system = super::paste::from_system(s, v);
    let external = matches!(system, Some((_, super::paste::Origin::Other)));
    let frag = match system {
        Some((frag, _)) => frag,
        None => match (p::str(v, "text"), super::paste::own_copy(s, v)) {
            (Some(text), Some(frag)) if copied_text(s, frag, text) => frag.clone(),
            (Some(text), _) => return paste_text(s, &json!({"text": text})),
            (None, Some(frag)) => frag.clone(),
            (None, None) => return Err(CmdError::Failed("the clipboard is empty".into())),
        },
    };
    super::paste::insert_nested(s, frag, external)?;
    sel_result(s)
}

/// Paste › Merge Formatting: the pasted text takes the paragraph's and the caret's formatting and
/// keeps only its emphasis and links.
fn paste_merge(s: &mut Session, v: &Value) -> CmdResult {
    super::paste::check_sizes(v, &["html", "rtf"])?;
    let mut frag = match super::paste::from_system(s, v) {
        Some((frag, _)) => frag,
        None => match (p::str(v, "text"), super::paste::own_copy(s, v)) {
            (Some(text), Some(frag)) if copied_text(s, frag, text) => frag.clone(),
            // Text without formatting has none to merge: the same as Keep Text Only.
            (Some(text), _) => return paste_text(s, &json!({"text": text})),
            (None, Some(frag)) => frag.clone(),
            (None, None) => return Err(CmdError::Failed("the clipboard is empty".into())),
        },
    };
    super::paste::merge_formatting(s, &mut frag);
    super::paste::insert_merged(s, frag)?;
    sel_result(s)
}

/// Most items the Clipboard pane keeps.
pub const CLIP_MAX_ITEMS: usize = 24;
/// A copy bigger than this (estimated) is not collected (it still reaches the clipboard).
const CLIP_ITEM_BYTES: usize = 4 << 20;
/// All collected items together stay under this; the oldest go first.
const CLIP_TOTAL_BYTES: usize = 24 << 20;
/// Characters of preview per item.
const CLIP_PREVIEW_CHARS: usize = 120;

/// One item collected by Copy or Cut.
#[derive(Clone, Debug)]
pub struct ClipItem {
    pub fragment: Fragment,
    /// Its plain text.
    pub text: String,
    /// Rough memory use.
    bytes: usize,
}

impl ClipItem {
    /// One line of the item's text for a list: whitespace runs become one space, objects drop out.
    pub fn preview(&self) -> String {
        let words = self.text.split(|c: char| c.is_whitespace() || c == doc4me_doc::para::OBJ).filter(|w| !w.is_empty());
        let mut out = String::new();
        let mut n = 0;
        for w in words {
            if !out.is_empty() {
                out.push(' ');
                n += 1;
            }
            for c in w.chars() {
                if n >= CLIP_PREVIEW_CHARS {
                    out.push('…');
                    return out;
                }
                out.push(c);
                n += 1;
            }
        }
        out
    }
}

/// Items collected by Copy and Cut during the session, newest first: the Clipboard pane
/// (Home › Clipboard). At most [`CLIP_MAX_ITEMS`]; oversized copies are skipped.
#[derive(Clone, Debug, Default)]
pub struct ClipHistory {
    items: Vec<ClipItem>,
}

impl ClipHistory {
    pub fn items(&self) -> &[ClipItem] {
        &self.items
    }
    pub fn len(&self) -> usize {
        self.items.len()
    }
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub(crate) fn push(&mut self, f: &Fragment, text: &str) {
        let bytes = f.retained_bytes(CLIP_ITEM_BYTES).saturating_add(text.len().saturating_mul(2));
        if bytes > CLIP_ITEM_BYTES || f.blocks.is_empty() {
            return;
        }
        // Copying the same thing again doesn't add a second item.
        if self.items.first().is_some_and(|i| i.text == text && i.fragment == *f) {
            return;
        }
        self.items.insert(0, ClipItem { fragment: f.clone(), text: text.to_string(), bytes });
        self.items.truncate(CLIP_MAX_ITEMS);
        while self.items.len() > 1 && self.items.iter().map(|i| i.bytes).sum::<usize>() > CLIP_TOTAL_BYTES {
            self.items.pop();
        }
    }

    /// The items for agents and the pane, newest first.
    fn describe(&self) -> Value {
        Value::Array(
            self.items
                .iter()
                .enumerate()
                .map(|(i, it)| {
                    json!({
                        "index": i,
                        "preview": it.preview(),
                        "chars": it.text.chars().count(),
                        "objects": it.text.matches(doc4me_doc::para::OBJ).count(),
                    })
                })
                .collect(),
        )
    }
}

fn has_clips(s: &Session) -> Option<&'static str> {
    if s.clip_history.is_empty() { Some("the Clipboard pane is empty") } else { None }
}

fn clip_index(s: &Session, v: &Value) -> Result<usize, CmdError> {
    let i = p::u64(v, "index").ok_or_else(|| CmdError::Params("`index` (number, 0 = newest) is required".into()))?;
    usize::try_from(i)
        .ok()
        .filter(|i| *i < s.clip_history.len())
        .ok_or_else(|| CmdError::Params(format!("no clipboard item {i} (there are {})", s.clip_history.len())))
}

/// Paste a collected item through the normal paste path. The clipboard itself stays as it was.
fn paste_clip(s: &mut Session, mut f: Fragment, cells: bool) -> CmdResult {
    // The copy this item stands in for may hold radio groups cut from this document.
    if let Some(own) = s.clipboard.as_ref().filter(|c| c.radio_source == Some(s.document_id())) {
        f.radio_reserved = own.radio_forms();
    }
    let saved = s.clipboard.replace(f);
    let r = paste_with(s, &json!({}), cells);
    s.clipboard = saved;
    r
}

fn paste_clip_item(s: &mut Session, v: &Value) -> CmdResult {
    let i = clip_index(s, v)?;
    let f = s.clip_history.items.get(i).map(|x| x.fragment.clone()).ok_or_else(|| CmdError::Params("no such clipboard item".into()))?;
    paste_clip(s, f, true)
}

/// Every collected item, in the order they were copied (one undo step).
fn paste_all_clips(s: &mut Session, _: &Value) -> CmdResult {
    let all: Vec<Fragment> = s.clip_history.items.iter().rev().map(|x| x.fragment.clone()).collect();
    let mut r = sel_result(s)?;
    // Each item goes in at the end of the last one: laid over cells, a table could overwrite the
    // item before it or go in ahead of it.
    let single = all.len() == 1;
    for f in all {
        r = paste_clip(s, f, single)?;
    }
    Ok(r)
}

fn paste_text(s: &mut Session, v: &Value) -> CmdResult {
    let text = match p::str(v, "text") {
        Some(t) => t.to_string(),
        None => super::paste::own_copy(s, v).map(Fragment::plain_text).unwrap_or_default(),
    };
    // Nothing to paste must not delete the selection.
    if text.is_empty() {
        return Err(CmdError::Failed("the clipboard is empty".into()));
    }
    super::paste_text_spaced(s, &text.replace("\r\n", "\r").replace('\n', "\r"))?;
    sel_result(s)
}

/// One match: its range and, when asked for, the Replace with text filled in for it.
pub(crate) struct Found {
    pub a: Pos,
    pub b: Pos,
    pub rep: Option<String>,
    /// The match already is its replacement with the quotes curled: Replace leaves it.
    pub keep: bool,
}

/// A stretch of searched text: `len` bytes from `hay` are paragraph `para`'s bytes from `raw`.
/// A paragraph mark is a one-byte stretch at the paragraph's end (`mark`).
struct Seg {
    hay: usize,
    para: usize,
    raw: usize,
    len: usize,
    mark: bool,
}

/// All matches of the find state in the current story. Text marked deleted by
/// Track Changes is no longer part of the document, so the search reads each
/// paragraph without it: a match lies within one stretch of live text, and word
/// boundaries and anchors see the neighbouring live text, not the deleted text.
/// Otherwise Replace would find its own deleted text again.
pub(crate) fn search(s: &Session, story: StoryRef) -> Result<Vec<(Pos, Pos)>, CmdError> {
    Ok(search_full(s, story, false)?.into_iter().map(|f| (f.a, f.b)).collect())
}

/// Restore paragraph separators in a regex capture; real newlines in the text stay soft breaks.
fn regex_capture<'a>(hay: &'a str, segs: &[Seg], range: std::ops::Range<usize>) -> std::borrow::Cow<'a, str> {
    use std::borrow::Cow;
    let text = hay.get(range.clone()).unwrap_or("");
    if !text.contains('\n') {
        return Cow::Borrowed(text);
    }
    let first = segs.partition_point(|seg| seg.hay < range.start);
    let mut marks = segs[first..].iter().take_while(|seg| seg.hay < range.end).filter(|seg| seg.mark).peekable();
    if marks.peek().is_none() {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut start = range.start;
    for mark in marks {
        out.push_str(&hay[start..mark.hay]);
        out.push('\r');
        start = mark.hay + 1;
    }
    out.push_str(&hay[start..range.end]);
    Cow::Owned(out)
}

fn find_opts(f: &crate::session::FindState) -> find_pattern::Opts {
    find_pattern::Opts {
        match_case: f.match_case,
        whole_word: f.whole_word,
        prefix: f.match_prefix,
        suffix: f.match_suffix,
        ignore_punct: f.ignore_punct,
        ignore_space: f.ignore_space,
        wildcards: f.wildcards,
        regex: f.regex,
        literal: f.literal,
        fuzzy: f.fuzzy,
    }
}

/// [`search`], with the Replace with text of each match when `with_rep` (special codes, `^&`,
/// wildcard groups). A pattern that can match a paragraph mark (`^p`) reads runs of sibling
/// paragraphs as one text with a mark between them; otherwise each paragraph is read alone.
pub(crate) fn search_full(s: &Session, story: StoryRef, with_rep: bool) -> Result<Vec<Found>, CmdError> {
    Ok(search_matches(s, story, if with_rep { SearchMode::Replace } else { SearchMode::Find })?.0)
}

const MAX_MATCHES: usize = 100_000;

enum SearchMode<'a> {
    Find,
    Replace,
    ReplaceAll { editable: Option<&'a [(Pos, Pos)]>, limit: usize },
}

/// Matches advance in document order. Once a region ends too early, it cannot contain
/// any later match. Of the remaining regions, the first starts earliest, even with nesting.
fn in_editable_region(ranges: &mut std::iter::Peekable<std::slice::Iter<'_, (Pos, Pos)>>, a: &Pos, b: &Pos) -> bool {
    while ranges.next_if(|(_, end)| end < b).is_some() {}
    ranges.peek().is_some_and(|(start, _)| start <= a)
}

/// Replace All curls a typed quote by the previous replacement when two matches touch.
/// Single Replace uses the text as it is, since it changes only the selected match.
/// Also gives how many matches were skipped inside exception words.
fn search_matches(s: &Session, story: StoryRef, mode: SearchMode<'_>) -> Result<(Vec<Found>, usize), CmdError> {
    use regex_automata::{Input, meta, util::syntax};
    let with_rep = !matches!(mode, SearchMode::Find);
    let f = &s.find;
    if f.query.is_empty() {
        return Ok((Vec::new(), 0));
    }
    let rules =
        thai_find::Rules { except: f.except.clone(), match_case: f.match_case, thai_whole_word: f.thai_words && thai_find::has_thai(&f.query) };
    let mut skipped = 0usize;
    let opts = find_opts(f);
    let c = find_pattern::compile(&f.query, &opts).map_err(CmdError::Params)?;
    let re = meta::Regex::builder()
        .syntax(syntax::Config::new().case_insensitive(c.case_insensitive).multi_line(opts.regex))
        .configure(meta::Config::new().nfa_size_limit(Some(1 << 20)))
        .build(&c.pattern)
        .map_err(|e| CmdError::Params(format!("bad pattern: {e}")))?;
    let pieces = with_rep.then(|| {
        let index = |name: &str| re.group_info().to_index(regex_automata::PatternID::ZERO, name);
        find_pattern::resolve_names(find_pattern::parse_replace(&f.replace, &opts), &index)
    });
    // "Straight quotes with smart quotes" curls a quote typed in Replace with.
    let ac = &s.prefs.autocorrect;
    let smart = ac.enabled && ac.smart_quotes && pieces.as_deref().is_some_and(find_pattern::has_typed_quote);
    let paths = s.doc.para_paths(story);
    // Paragraphs read as one text: consecutive siblings when the pattern spans paragraphs.
    let mut chunks: Vec<std::ops::Range<usize>> = Vec::new();
    for i in 0..paths.len() {
        let joins = c.spans_paras
            && i > 0
            && paths.get(i - 1).zip(paths.get(i)).is_some_and(|(x, y)| {
                x.parent() == y.parent()
                    && x.last() + 1 == y.last()
                    && (!opts.regex || s.doc.para(story, x).is_some_and(|p| p.section.is_none() && p.mark.del.is_none()))
            });
        match chunks.last_mut() {
            Some(r) if joins => r.end = i + 1,
            _ => chunks.push(i..i + 1),
        }
    }
    let mut out = Vec::new();
    let mut caps = re.create_captures();
    let mut regions = match mode {
        SearchMode::ReplaceAll { editable, .. } => editable.map(|ranges| ranges.iter().peekable()),
        _ => None,
    };
    for chunk in chunks {
        let mut hay = String::new();
        let mut segs: Vec<Seg> = Vec::new();
        // Where the live text breaks (tracked-deleted text, or a paragraph edge when not spanning).
        let mut cuts: Vec<usize> = Vec::new();
        let last = chunk.end.saturating_sub(1);
        for i in chunk {
            let Some(p) = paths.get(i).and_then(|path| s.doc.para(story, path)) else {
                cuts.push(hay.len());
                continue;
            };
            let mut expect = 0;
            for (r, ch) in p.run_ranges() {
                let Some(t) = p.text.get(r.clone()).filter(|_| ch.del.is_none()) else { continue };
                if t.is_empty() {
                    continue;
                }
                if r.start != expect {
                    cuts.push(hay.len());
                }
                match segs.last_mut() {
                    Some(sg) if !sg.mark && sg.para == i && sg.raw + sg.len == r.start => sg.len += t.len(),
                    _ => segs.push(Seg { hay: hay.len(), para: i, raw: r.start, len: t.len(), mark: false }),
                }
                hay.push_str(t);
                expect = r.end;
            }
            if i < last {
                if expect != p.text.len() {
                    cuts.push(hay.len());
                }
                segs.push(Seg { hay: hay.len(), para: i, raw: p.text.len(), len: 1, mark: true });
                hay.push(if opts.regex {
                    '\n'
                } else if p.section.is_some() {
                    find_pattern::SECT_MARK
                } else {
                    find_pattern::PARA_MARK
                });
            }
        }
        let pos_of = |x: usize, end: bool| -> Option<Pos> {
            let k = segs.partition_point(|sg| if end { sg.hay + sg.len < x } else { sg.hay + sg.len <= x });
            let sg = segs.get(k)?;
            if (end && sg.hay >= x) || (!end && sg.hay > x) {
                return None;
            }
            if sg.mark && x > sg.hay {
                let path = paths.get(sg.para)?;
                return Some(Pos { story, path: path.with_last(path.last() + 1), off: 0 });
            }
            Some(Pos { story, path: paths.get(sg.para)?.clone(), off: sg.raw + (x - sg.hay) })
        };
        cuts.push(hay.len());
        let checker = rules.active().then(|| thai_find::Checker::new(&hay, &rules));
        let mut from = 0;
        // Where the last match ends and the character that stands there once it is replaced.
        let mut last: Option<(usize, Option<char>)> = None;
        for cut in cuts {
            if cut <= from {
                continue;
            }
            let mut input = Input::new(&hay).range(from..cut);
            from = cut;
            loop {
                re.search_captures(&input, &mut caps);
                let Some(m) = caps.get_match() else { break };
                // Step past an empty match so the search moves on.
                let next = if m.is_empty() {
                    hay.get(m.end()..).and_then(|t| t.chars().next()).map_or(m.end() + 1, |c| m.end() + c.len_utf8())
                } else {
                    m.end()
                };
                if next > input.end() {
                    break;
                }
                input.set_start(next);
                if m.is_empty() {
                    continue;
                }
                let (Some(a), Some(b)) = (pos_of(m.start(), false), pos_of(m.end(), true)) else { continue };
                match checker.as_ref().map(|c| c.verdict(m.range())) {
                    Some(thai_find::Verdict::Except) => {
                        skipped = skipped.saturating_add(1);
                        continue;
                    }
                    Some(thai_find::Verdict::NotWord) => continue,
                    _ => {}
                }
                // A protected match neither uses a replacement slot nor changes the text
                // that determines the curl of the next quote.
                if regions.as_mut().is_some_and(|ranges| !in_editable_region(ranges, &a, &b)) {
                    continue;
                }
                let found = hay.get(m.range()).unwrap_or("");
                // A quote curls by the character in front of the match as it will read.
                // A section mark starts a paragraph.
                let before = match last {
                    Some((end, c)) if end == m.start() => c,
                    _ => hay.get(..m.start()).and_then(|t| t.chars().next_back()),
                }
                .filter(|c| *c != find_pattern::SECT_MARK);
                let quotes = if smart { find_pattern::Quotes::Smart { before } } else { find_pattern::Quotes::Straight };
                let rep = pieces.as_ref().map(|pc| {
                    let captured = |range| {
                        if opts.regex { regex_capture(&hay, &segs, range) } else { std::borrow::Cow::Borrowed(hay.get(range).unwrap_or("")) }
                    };
                    let group = |n: usize| caps.get_group(n).map(|g| captured(g.range()).into_owned());
                    find_pattern::expand(pc, &captured(m.range()), &group, &s.clipboard_text, quotes)
                });
                let keep = smart && rep.as_deref().is_some_and(|r| find_pattern::already_curled(found, r));
                if let SearchMode::ReplaceAll { limit, .. } = mode {
                    if keep {
                        continue;
                    }
                    // Reject only the first excess edit. Every story is checked before any edits.
                    if out.len() >= limit {
                        return Err(CmdError::Failed(format!("Replace All exceeded {limit} replacements per story. No text was changed.")));
                    }
                    last = Some((m.end(), rep.as_deref().and_then(|r| r.chars().next_back()).or(before)));
                }
                out.push(Found { a, b, rep, keep });
                if !matches!(mode, SearchMode::ReplaceAll { .. }) && out.len() >= MAX_MATCHES {
                    return Ok((out, skipped));
                }
            }
        }
    }
    Ok((out, skipped))
}

const SEARCH_STR_PARAMS: &[&str] = &["text", "with"];
const EXCEPT_PARAM: &str = "except";
const SEARCH_BOOL_PARAMS: &[&str] =
    &["matchCase", "wholeWord", "regex", "wildcards", "fuzzy", "special", "matchPrefix", "matchSuffix", "ignorePunct", "ignoreSpace", "thaiWords"];

/// Validate search options before mutating retained search state or the document. `null`
/// parameters or values count as absent, matching `p::props` and `read_opts`.
fn validate_search_params(s: &Session, v: &Value, requires_query: bool) -> Result<(), CmdError> {
    let empty = serde_json::Map::new();
    let params = if v.is_null() { &empty } else { v.as_object().ok_or_else(|| CmdError::Params("parameters must be an object".into()))? };
    for (key, value) in params {
        if value.is_null() {
            continue;
        }
        if SEARCH_STR_PARAMS.contains(&key.as_str()) {
            if !value.is_string() {
                return Err(CmdError::Params(format!("`{key}` must be a string")));
            }
        } else if key == EXCEPT_PARAM {
            if !value.is_string() && !value.as_array().is_some_and(|a| a.iter().all(Value::is_string)) {
                return Err(CmdError::Params(format!("`{key}` must be a string or a list of strings")));
            }
        } else if SEARCH_BOOL_PARAMS.contains(&key.as_str()) && !value.is_boolean() {
            return Err(CmdError::Params(format!("`{key}` must be a boolean")));
        }
    }
    // Both replacement commands need a query (given or retained). Keep the established error
    // for a missing query even when the caller supplied a misspelled field instead.
    if requires_query {
        need_query(s, v)?;
    }
    if let Some(key) = params.keys().find(|key| {
        let k = key.as_str();
        !SEARCH_STR_PARAMS.contains(&k) && !SEARCH_BOOL_PARAMS.contains(&k) && k != EXCEPT_PARAM
    }) {
        return Err(CmdError::Params(format!("unknown parameter `{key}`")));
    }
    Ok(())
}

fn read_opts(s: &mut Session, v: &Value) {
    // A new search changes what Reading Highlight marks.
    s.find.highlights = None;
    if let Some(t) = p::str(v, "text") {
        s.find.query = t.to_string();
    }
    if let Some(b) = p::bool(v, "matchCase") {
        s.find.match_case = b;
    }
    if let Some(b) = p::bool(v, "wholeWord") {
        s.find.whole_word = b;
    }
    if let Some(b) = p::bool(v, "regex") {
        s.find.regex = b;
    }
    if let Some(b) = p::bool(v, "wildcards") {
        s.find.wildcards = b;
    }
    if let Some(b) = p::bool(v, "special") {
        s.find.literal = !b;
    }
    if let Some(b) = p::bool(v, "matchPrefix") {
        s.find.match_prefix = b;
    }
    if let Some(b) = p::bool(v, "matchSuffix") {
        s.find.match_suffix = b;
    }
    if let Some(b) = p::bool(v, "ignorePunct") {
        s.find.ignore_punct = b;
    }
    if let Some(b) = p::bool(v, "ignoreSpace") {
        s.find.ignore_space = b;
    }
    if let Some(b) = p::bool(v, "fuzzy") {
        s.find.fuzzy.on = b;
    }
    if let Some(t) = p::str(v, "with") {
        s.find.replace = t.to_string();
    }
    if let Some(b) = p::bool(v, "thaiWords") {
        s.find.thai_words = b;
    }
    match v.get(EXCEPT_PARAM) {
        Some(Value::Array(a)) => s.find.except = thai_find::parse_list(&a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n")),
        Some(Value::String(t)) => s.find.except = thai_find::parse_list(t),
        Some(Value::Null) => s.find.except.clear(),
        _ => {}
    }
}

/// The body's words that contain Find what but aren't it (ข้าพเจ้า and ข้าว for ข้า), the most
/// frequent first: what a Replace All would change the inside of.
fn containing_words(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::str(v, "text").unwrap_or(&s.find.query);
    let match_case = p::bool(v, "matchCase").unwrap_or(s.find.match_case);
    let limit = p::u64(v, "limit").unwrap_or(20).min(200) as usize;
    let paths = s.doc.para_paths(StoryRef::Body);
    let texts = paths.iter().filter_map(|path| s.doc.para(StoryRef::Body, path)).map(|p| p.text.as_str());
    let words = thai_find::containing_words(texts, text, match_case, limit);
    Ok(json!({"words": words.iter().map(|c| json!({"word": c.word, "count": c.count})).collect::<Vec<_>>()}))
}

/// Find Options (Japanese): which characters Sounds like (Japanese) lets match.
fn fuzzy_options(s: &mut Session, v: &Value) -> CmdResult {
    let keys = ["width", "kana", "smallKana", "longVowel"];
    if !keys.iter().any(|k| v.get(*k).is_some_and(|x| !x.is_null())) {
        s.push_ui_request(json!({"open": "fuzzyOptions"}));
    }
    let f = &mut s.find.fuzzy;
    for (k, slot) in keys.into_iter().zip([&mut f.width, &mut f.kana, &mut f.small_kana, &mut f.long_vowel]) {
        if let Some(b) = p::bool(v, k) {
            *slot = b;
        }
    }
    let f = s.find.fuzzy;
    Ok(json!({"fuzzy": f.on, "width": f.width, "kana": f.kana, "smallKana": f.small_kana, "longVowel": f.long_vowel}))
}

fn find(s: &mut Session, v: &Value) -> CmdResult {
    validate_search_params(s, v, false)?;
    read_opts(s, v);
    if p::str(v, "text").is_none() {
        s.view.nav_pane = true;
        s.push_ui_request(json!({"focus": "navSearch"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    let story = s.sel.focus.story;
    let found = search(s, story)?;
    s.set_find_results(found, story, None);
    // Select the first match after the caret.
    let caret = s.sel.focus.clone();
    let idx = s.find.results.iter().position(|(a, _)| *a >= caret).unwrap_or(0);
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection { anchor: a, focus: b };
        s.pending = None;
    }
    Ok(json!({
        "count": s.find.results.len(),
        "matches": s.find.results.iter().take(200).map(|(a, b)| json!({"start": pos_json(a), "end": pos_json(b)})).collect::<Vec<_>>(),
    }))
}

/// Find in the classic dialog: every match in the body or the selection, optionally highlighted while you read.
fn advanced_find(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "text").is_none() && v.get("highlight").is_none() {
        s.push_ui_request(json!({"open": "find"}));
        return Ok(json!({"count": s.find.results.len()}));
    }
    read_opts(s, v);
    let within = match p::str(v, "in").unwrap_or("main") {
        "main" => None,
        "selection" if !s.sel.is_collapsed() => Some(s.sel.ordered()),
        "selection" => return Err(CmdError::Params("`in: selection` needs a selection".into())),
        other => return Err(CmdError::Params(format!("`in` is main or selection, not `{other}`"))),
    };
    let story = within.as_ref().map(|(a, _)| a.story).unwrap_or(StoryRef::Body);
    let mut found = search(s, story)?;
    if within.is_some() {
        let pieces = s.selected_pieces();
        found.retain(|(x, y)| pieces.iter().any(|(a, b)| x >= a && y <= b));
    }
    if let Some(h) = p::bool(v, "highlight") {
        s.find.highlight = h;
        s.find.highlights = None;
    }
    let n = found.len();
    let matches: Vec<Value> = found.iter().take(200).map(|(a, b)| json!({"start": pos_json(a), "end": pos_json(b)})).collect();
    s.find.current = 0;
    s.set_find_results(found, story, within);
    Ok(json!({"count": n, "matches": matches, "highlight": s.find.highlight}))
}

fn step(s: &mut Session, dir: i64) -> CmdResult {
    let story = s.sel.focus.story;
    let found = search(s, story)?;
    s.set_find_results(found, story, None);
    let n = s.find.results.len();
    if n == 0 {
        return Err(CmdError::Failed("no matches".into()));
    }
    let caret = if dir > 0 { s.sel.ordered().1 } else { s.sel.ordered().0 };
    let idx = if dir > 0 {
        s.find.results.iter().position(|(a, _)| *a >= caret).unwrap_or(0)
    } else {
        s.find.results.iter().rposition(|(_, b)| *b <= caret).unwrap_or(n - 1)
    };
    s.find.current = idx;
    if let Some((a, b)) = s.find.results.get(idx).cloned() {
        s.sel = Selection { anchor: a, focus: b };
        s.pending = None;
    }
    Ok(json!({"index": idx, "count": n}))
}

/// A replace with no `text` and no search before it is a mistake, not "0 matches".
fn need_query(s: &Session, v: &Value) -> Result<(), CmdError> {
    if s.find.query.is_empty() && v.get("text").and_then(Value::as_str).is_none() {
        Err(CmdError::Params("`text` (string) is required".into()))
    } else {
        Ok(())
    }
}

fn replace(s: &mut Session, v: &Value) -> CmdResult {
    validate_search_params(s, v, true)?;
    read_opts(s, v);
    let story = s.sel.focus.story;
    let results = search_full(s, story, true)?;
    let kept = (s.find.results.clone(), s.find.found_in.clone());
    let (a, b) = s.sel.ordered();
    // Replace the current match if selected, then move to the next. The result says which
    // happened: a first call that only selects a match reads as `replaced: 0`.
    let mut replaced = 0;
    if let Some(f) = results.into_iter().find(|f| f.a == a && f.b == b && !f.keep) {
        let rep = f.rep.unwrap_or_default();
        let spanned = if !s.doc.settings.track_changes { capture_spanned_para_state(&s.doc, &f.a, &f.b) } else { Vec::new() };
        let parts_count = rep.split(['\r', '\u{2029}']).count();
        super::paste_text(s, &rep)?;
        restore_spanned_para_state(&mut s.doc, &f.a, parts_count, &spanned);
        if parts_count > 1 && spanned.len() > 1 {
            direct_new_paras(s, &f.a);
        }
        replaced = 1;
    }
    let selected = match step(s, 1) {
        Ok(_) if !s.sel.is_collapsed() => {
            let (start, end) = s.sel.ordered();
            json!({"start": pos_json(&start), "end": pos_json(&end)})
        }
        _ => Value::Null,
    };
    // Results found in a selection only stay limited to it.
    s.keep_find_scope(kept);
    Ok(json!({"replaced": replaced, "remaining": search(s, story)?.len(), "selected": selected}))
}

/// Every match replaced in every story the document shows, wherever the caret is, last first so
/// earlier positions stay valid (one undo step). A `\r` in the replacement (`^p`) splits the
/// paragraph. Locked content or too many matches in any story stop it before anything changes.
fn replace_all(s: &mut Session, v: &Value) -> CmdResult {
    validate_search_params(s, v, true)?;
    read_opts(s, v);
    let here = s.sel.focus.story;
    let mut stories = s.doc.shown_stories();
    // A story nothing shows (a comment being edited) is searched too when the caret is in it.
    if !stories.contains(&here) {
        stories.push(here);
    }
    let mut found = Vec::new();
    let mut skipped = 0usize;
    // A protected document only lets its editable regions change: matches elsewhere stay as they
    // are instead of failing the whole command.
    let mut editable = super::protect::editable_ranges(s);
    if let Some(ranges) = &mut editable {
        // Form controls arrive in closing order. Check each region once, in opening order.
        ranges.sort_unstable();
    }
    for story in stories {
        let regions = editable.as_deref().map(|ranges| ranges.get(ranges.partition_point(|(start, _)| start.story < story)..).unwrap_or_default());
        let (results, inside) = search_matches(s, story, SearchMode::ReplaceAll { editable: regions, limit: MAX_MATCHES })?;
        skipped = skipped.saturating_add(inside);
        let edits: Vec<(Pos, Pos, String)> = results.into_iter().map(|Found { a, b, rep, .. }| (a, b, rep.unwrap_or_default())).collect();
        super::controls::check_deletions(s, story, edits.iter().map(|(a, b, _)| (a, b)))?;
        if !edits.is_empty() {
            found.push((story, edits));
        }
    }
    let n: usize = found.iter().map(|(_, edits)| edits.len()).sum();
    // Formatting that waits at the caret is for typing there: the replacements go in without it.
    let waiting = (s.pending.take(), s.pending_at.take());
    let mut sel = s.sel.clone();
    let replaced_here = found.iter().any(|(story, _)| *story == here);
    let cells = s.selected_table_cells().cloned();
    for (story, edits) in found {
        replace_each(s, edits)?;
        // Under Track Changes each replacement moves the selection: keep the caret's story's.
        if story == here {
            sel = s.sel.clone();
        }
    }
    // It waits on unless the caret has gone to a replacement, even one that ends at its old offset.
    if !(s.doc.settings.track_changes && replaced_here) {
        (s.pending, s.pending_at) = waiting;
    }
    s.sel = sel;
    // Selected cells stay selected, also when text put in above moved their table.
    if let Some(mut cells) = cells
        && let Some(table) = s.sel.focus.path.0.get(..cells.table.0.len()).map(|p| doc4me_doc::Path(p.to_vec()))
        && !(s.doc.settings.track_changes && replaced_here)
        && s.doc.table(cells.story, &table).is_some_and(|t| cells.cells.iter().all(|&(r, c)| t.rows.get(r).is_some_and(|row| c < row.cells.len())))
    {
        cells.table = table;
        cells.sel = s.sel.clone();
        s.table_selection = Some(std::sync::Arc::new(cells));
    }
    if s.pending_at.is_some() {
        s.pending_at = Some(s.sel.focus.clone());
    }
    s.status = format!("All done. We made {n} replacements.");
    let mut r = json!({"replaced": n});
    if !s.find.except.is_empty() {
        r["skipped"] = json!(skipped);
    }
    Ok(r)
}

/// Captures `(props, mark)` for every paragraph in the same container from `a` through `b`
/// when `a` and `b` span multiple paragraphs.
fn capture_spanned_para_state(doc: &doc4me_doc::Document, a: &Pos, b: &Pos) -> Vec<(doc4me_doc::ParaProps, doc4me_doc::CharProps)> {
    if a.story != b.story || a.path == b.path || a.path.0.len() != b.path.0.len() {
        return Vec::new();
    }
    let Some((&i0, prefix_a)) = a.path.0.split_last() else { return Vec::new() };
    let Some((&im, prefix_b)) = b.path.0.split_last() else { return Vec::new() };
    if prefix_a != prefix_b || im <= i0 {
        return Vec::new();
    }
    (i0..=im)
        .filter_map(|idx| {
            let mut path = prefix_a.to_vec();
            path.push(idx);
            let p = doc.para_at(&Pos { story: a.story, path: doc4me_doc::Path(path), off: 0 })?;
            Some((p.props.clone(), p.mark.clone()))
        })
        .collect()
}

/// Reapplies captured `(props, mark)` from `spanned` to the `parts_count` paragraphs created
/// starting at `start` when a cross-paragraph match is replaced with `parts_count > 1` parts.
fn restore_spanned_para_state(
    doc: &mut doc4me_doc::Document,
    start: &Pos,
    parts_count: usize,
    spanned: &[(doc4me_doc::ParaProps, doc4me_doc::CharProps)],
) {
    if parts_count <= 1 || spanned.len() <= 1 {
        return;
    }
    let Some((&i0, prefix)) = start.path.0.split_last() else { return };
    for k in 0..parts_count {
        let src = if k == parts_count - 1 { &spanned[spanned.len() - 1] } else { spanned.get(k).unwrap_or(&spanned[spanned.len() - 1]) };
        let mut path = prefix.to_vec();
        path.push(i0.saturating_add(k as u32));
        if let Ok(p) = doc.para_mut(start.story, &doc4me_doc::Path(path)) {
            p.props = src.0.clone();
            p.mark = src.1.clone();
            p.touch();
        }
    }
}

/// The properties put back over a replacement from `start` to the caret also undo the direction
/// [`super::paste_text`] took from its letters (#12279). Give it again to the paragraphs that have
/// no other letters and no direction of their own.
fn direct_new_paras(s: &mut Session, start: &Pos) {
    let end = s.sel.focus.clone();
    let letters = |text: Option<&str>| text.is_some_and(|t| t.chars().any(char::is_alphabetic));
    for i in start.path.last()..=end.path.last() {
        let path = start.path.with_last(i);
        let Some(p) = s.doc.para(start.story, &path) else { continue };
        let kept = (path == start.path && letters(p.text.get(..start.off))) || (path == end.path && letters(p.text.get(end.off..)));
        if !kept
            && super::no_direction_set(s, p)
            && doc4me_doc::bidi::first_strong_is_rtl(&p.text)
            && let Ok(p) = s.doc.para_mut(start.story, &path)
        {
            p.props.bidi = Some(true);
            p.touch();
        }
    }
}

/// Replaces each range (in document order, not overlapping) with its text, last first so earlier
/// positions stay valid. A `\r` in the text splits the paragraph; with Track Changes on, each
/// replacement is a reviewable revision.
pub(super) fn replace_each(s: &mut Session, edits: Vec<(Pos, Pos, String)>) -> Result<(), CmdError> {
    for (a, b, with) in edits.into_iter().rev() {
        if s.doc.settings.track_changes {
            // Same path as a single replace, so the change is a reviewable revision.
            s.sel = Selection { anchor: a, focus: b };
            super::paste_text(s, &with)?;
            continue;
        }
        let spanned = capture_spanned_para_state(&s.doc, &a, &b);
        // Replacing a symbol gives the new text the symbol's formatting, not its own font.
        let props = s.doc.para_at(&a).map(|p| p.props_of_char(a.off).clone().without_symbol()).unwrap_or_default();
        let len = s.doc.para_at(&b).map_or(0, |p| p.len());
        let mut at = s.doc.delete_range(&a, &b)?;
        let parts: Vec<&str> = with.split(['\r', '\u{2029}']).collect();
        let parts_count = parts.len();
        for (k, part) in parts.into_iter().enumerate() {
            if k > 0 {
                at = s.doc.split_paragraph(&at)?;
            }
            if !part.is_empty() {
                at = s.doc.insert_text(&at, part, &props)?;
            }
        }
        restore_spanned_para_state(&mut s.doc, &a, parts_count, &spanned);
        keep_place(s, &a, &b, len, &at);
    }
    Ok(())
}

/// One part of a Go To destination.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dest {
    Page(u64),
    Section(u64),
    Line(u64),
    /// Pages on (+) or back (−) from the caret's page.
    Relative(i64),
    /// Percent through the document.
    Percent(u64),
}

/// Word's Go To destinations: `p3` (page 3), `s2` (section 2), `l10` (line 10), together
/// (`s2p3`: page 3 of section 2, `p3l4`: line 4 of page 3), `+2` / `-1` (pages on or back),
/// `%50` (halfway); a bare number is a page. Letters in either case, Thai digits as well as
/// ASCII ones; spaces are ignored.
fn parse_destination(t: &str) -> Option<Vec<Dest>> {
    let t: String = t
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| match c {
            '๐'..='๙' => char::from(b'0' + (c as u32 - '๐' as u32) as u8),
            // A typographic minus, as some keyboards and autocorrections type it.
            '\u{2212}' => '-',
            c => c.to_ascii_lowercase(),
        })
        .collect();
    if t.is_empty() || t.len() > 64 {
        return None;
    }
    let mut out = Vec::new();
    let mut chars = t.chars().peekable();
    while let Some(&c) = chars.peek() {
        let kind = if c.is_ascii_digit() {
            None
        } else {
            chars.next();
            Some(c)
        };
        let mut digits = String::new();
        while let Some(&d) = chars.peek() {
            if !d.is_ascii_digit() {
                break;
            }
            digits.push(d);
            chars.next();
        }
        let n: Option<u64> = digits.parse().ok().filter(|n| *n <= 1_000_000);
        out.push(match (kind, n) {
            (None | Some('p'), Some(n)) => Dest::Page(n.max(1)),
            (Some('s'), Some(n)) => Dest::Section(n.max(1)),
            (Some('l'), Some(n)) => Dest::Line(n.max(1)),
            (Some('%'), Some(n)) => Dest::Percent(n.min(100)),
            (Some('+'), n) => Dest::Relative(n.unwrap_or(1) as i64),
            (Some('-'), n) => Dest::Relative(-(n.unwrap_or(1) as i64)),
            _ => return None,
        });
    }
    (!out.is_empty()).then_some(out)
}

/// Where a destination is: the start of the line it names (the first line of the page or
/// section it names), with that line's page.
fn destination(s: &mut Session, to: &[Dest], print: bool) -> Option<(Pos, usize)> {
    let l = if print { s.export_layout() } else { s.layout() };
    // Every body line in order: (page, start).
    let mut lines: Vec<(usize, Pos)> = Vec::new();
    for (pi, page) in l.pages.iter().enumerate() {
        for it in &page.items {
            if let doc4me_layout::Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } = it {
                for li in *l0..*l1 {
                    if let Some(ln) = para.lines.get(li) {
                        lines.push((pi, Pos { story: StoryRef::Body, path: path.clone(), off: ln.start }));
                    }
                }
            }
        }
    }
    if lines.is_empty() {
        return None;
    }
    let pages = l.pages.len();
    let hint = s.page_hint.min(pages.saturating_sub(1));
    let current = if print { l.caret_on(&s.sel.focus, hint).map_or(hint, |caret| caret.page) } else { hint };
    // The pages the destination narrows to, then the line within them.
    let (mut first, mut last) = (0usize, pages.saturating_sub(1));
    let mut line = None;
    for d in to {
        match *d {
            Dest::Section(n) => {
                let in_section: Vec<usize> =
                    (0..pages).filter(|i| u64::try_from(l.pages[*i].section).is_ok_and(|s| s.saturating_add(1) == n)).collect();
                let (a, b) = match (in_section.first(), in_section.last()) {
                    (Some(a), Some(b)) => (*a, *b),
                    // Past the last section: the last one.
                    _ => {
                        let sec = l.pages.last().map(|p| p.section).unwrap_or(0);
                        let v: Vec<usize> = (0..pages).filter(|i| l.pages[*i].section == sec).collect();
                        (v.first().copied().unwrap_or(0), v.last().copied().unwrap_or(0))
                    }
                };
                (first, last) = (a, b);
            }
            Dest::Page(n) => {
                let p = first.saturating_add(crate::p::page_index(n)).min(last);
                (first, last) = (p, p);
            }
            Dest::Relative(n) => {
                let p = (current as i64).saturating_add(n).clamp(0, pages as i64 - 1) as usize;
                (first, last) = (p, p);
            }
            Dest::Percent(pc) => {
                let i = ((lines.len() as u64 * pc) / 100).min(lines.len() as u64 - 1) as usize;
                return lines.get(i).map(|(pg, pos)| (pos.clone(), *pg));
            }
            Dest::Line(n) => line = Some(n as usize),
        }
    }
    let within: Vec<&(usize, Pos)> = lines.iter().filter(|(pg, _)| (first..=last).contains(pg)).collect();
    let pick = match line {
        Some(n) => within.get(n - 1).or(within.last()),
        None => within.first(),
    };
    pick.map(|(pg, pos)| (pos.clone(), *pg))
}

/// Keep the caret and the other end of a selection at their text (#11901), now that the text from `a` to
/// `b` has given way to new text that ends at `at`. An end that was inside it goes behind the new text.
/// One that was behind it stays as far from the end of its paragraph, which was `len` long: counted from
/// `at`, it would miss the marks of a content control that can remain there.
fn keep_place(s: &mut Session, a: &Pos, b: &Pos, len: usize, at: &Pos) {
    let new_len = s.doc.para_at(at).map_or(0, |p| p.len());
    let container = b.path.parent();
    for end in [&mut s.sel.anchor, &mut s.sel.focus] {
        if end.story != a.story || *end <= *a {
            continue;
        }
        if *end < *b {
            *end = at.clone();
        } else if end.path == b.path {
            *end = Pos { off: (end.off + new_len).saturating_sub(len), ..at.clone() };
        } else if end.path.0.starts_with(container)
            && let Some(block) = end.path.0.get_mut(container.len())
        {
            // In a later block: the new text can have more or fewer paragraphs than the old.
            *block = (*block as usize + at.path.last()).saturating_sub(b.path.last()) as u32;
        }
    }
}

fn goto(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(t) = p::str(v, "to") {
        let to = parse_destination(t).ok_or_else(|| CmdError::Params(format!("\"{t}\" isn't a destination (p3, s2, l10, s2p3, +2, -1, %50)")))?;
        if let Some((at, page)) = destination(s, &to, false) {
            s.sel = Selection::caret(at);
            s.page_hint = page;
            s.goal_x = None;
        }
        s.push_ui_request(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    if let Some(relative) = v.get("pageBy") {
        let offset = relative.as_i64().ok_or_else(|| CmdError::Params("pageBy must be an integer".into()))?;
        if let Some((at, page)) = destination(s, &[Dest::Relative(offset)], true) {
            s.sel = Selection::caret(at);
            s.page_hint = page;
            s.goal_x = None;
        }
        s.push_ui_request(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    if let Some(pg) = p::u64(v, "page") {
        let l = s.layout();
        let idx = crate::p::page_index(pg).min(l.pages.len().saturating_sub(1));
        let target = l.pages.get(idx).and_then(|page| {
            page.items.iter().find_map(|it| match it {
                doc4me_layout::Placed::Lines { story, path, para, l0, .. } if *story == StoryRef::Body => {
                    para.lines.get(*l0).map(|ln| Pos { story: *story, path: path.clone(), off: ln.start })
                }
                _ => None,
            })
        });
        if let Some(t) = target {
            s.sel = Selection::caret(t);
            s.page_hint = idx;
        }
        s.push_ui_request(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    if let Some(name) = p::str(v, "bookmark") {
        // The built-in bookmark: the top of the document.
        if name == "_top" {
            s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
            return sel_result(s);
        }
        // As in Word, the bookmark's text is selected (a caret for an empty bookmark).
        let (from, to) = super::insert::bookmark_range(&s.doc, name).ok_or_else(|| CmdError::Failed(format!("no bookmark `{name}`")))?;
        s.sel = Selection { anchor: from, focus: to };
        return sel_result(s);
    }
    if let Some(n) = p::u64(v, "paragraph") {
        let paths = s.doc.para_paths(StoryRef::Body);
        if let Some(path) = paths.get((n.max(1) - 1) as usize) {
            s.sel = Selection::caret(Pos { story: StoryRef::Body, path: path.clone(), off: 0 });
        }
        return sel_result(s);
    }
    s.push_ui_request(json!({"open": "goto"}));
    sel_result(s)
}

/// A caret, whole paragraph, or cross-paragraph selection qualifies for paragraph formatting.
/// Word for Mac 16.114.4 leaves paragraph properties alone when only part is selected.
fn paragraph_format_selection(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    a == b || a.path != b.path || (a.off == 0 && s.doc.para_at(&b).is_some_and(|p| b.off == p.len()))
}

/// The character formatting and any paragraph formatting at the start of the selection.
fn picked_format(s: &Session) -> (doc4me_doc::props::CharProps, Option<doc4me_doc::props::ParaProps>) {
    let f = s.sel.ordered().0;
    // A symbol's own font isn't formatting to paint onto text.
    // Formatting only: not the source's hyperlink or revision marks.
    let mut chr = s.doc.para_at(&f).map(|p| p.props_of_char(f.off).clone().without_symbol().formatting()).unwrap_or_default();
    if chr.font.as_deref().is_some_and(doc4me_doc::symbol_fonts::is_symbol_font) {
        chr.set_font(None);
    }
    let para = paragraph_format_selection(s).then(|| s.doc.para_at(&f).map(|p| p.props.formatting()).unwrap_or_default());
    (chr, para)
}

fn painter_pick(s: &mut Session) {
    let (chr, para) = picked_format(s);
    // One format buffer, as in Word: the pick is also what the next Paste Formatting applies,
    // and stays after the brush is used up or cancelled.
    s.copied_format = Some((chr.clone(), para.clone()));
    s.painter = Some((chr, para, false));
}

fn painter(s: &mut Session, v: &Value) -> CmdResult {
    if s.painter.is_some() {
        s.painter = None;
        return Ok(json!({"active": false}));
    }
    painter_pick(s);
    if let Some((_, _, sticky)) = s.painter.as_mut() {
        *sticky = p::bool(v, "sticky").unwrap_or(false);
    }
    Ok(json!({"active": true}))
}

/// Apply the format painter's formatting to the selection, or else what Copy Formatting picked
/// up (which stays for the next Paste Formatting).
fn paste_format(s: &mut Session, _: &Value) -> CmdResult {
    let brush = s.painter.is_some();
    let (chr, para, sticky) = match (s.painter.clone(), s.copied_format.clone()) {
        (Some(brush), _) => brush,
        (None, Some((chr, para))) => (chr, para, true),
        (None, None) => return Err(CmdError::Failed("no formatting copied".into())),
    };
    let (a, b) = s.sel.ordered();
    if a == b {
        // At a caret, character formatting applies to the word.
        let f = s.sel.focus.clone();
        if let Some(pp) = s.doc.para_at(&f) {
            let (x, y) = pp.word_at(f.off);
            // Word selection includes trailing spaces; a painter click formats just the word,
            // matching the ordinary collapsed-caret formatting target.
            let word_end = pp.text.get(x..y).map(|word| x + word.trim_end().len()).unwrap_or(y);
            s.doc.format_range(&Pos { off: x, ..f.clone() }, &Pos { off: word_end, ..f.clone() }, &|c| {
                let link = (c.link.clone(), c.link_info.clone());
                *c = c.cleared().overlaid(&chr);
                (c.link, c.link_info) = link;
            })?;
        }
    } else {
        for (a, b) in s.selected_pieces() {
            s.doc.format_range(&a, &b, &|c| {
                let link = (c.link.clone(), c.link_info.clone());
                *c = c.cleared().overlaid(&chr);
                (c.link, c.link_info) = link;
            })?;
        }
    }
    // The armed brush paints captured paragraph properties even onto a partial selection.
    if let Some(para) = para.filter(|_| brush || paragraph_format_selection(s)) {
        for (a, b) in s.selected_pieces() {
            s.doc.format_paragraphs(&a, &b, &|p| *p = para.clone())?;
        }
    }
    if !sticky {
        s.painter = None;
    }
    sel_result(s)
}

/// `web.follow`: a link to a bookmark in this document moves the caret there (Back returns);
/// any other link comes back as `url`, and the interface opens it if it's a web or email address.
fn follow_link(s: &mut Session, v: &Value) -> CmdResult {
    let link = match p::str(v, "link") {
        Some(l) => l.to_string(),
        None => {
            let at = s.sel.focus.clone();
            let para = s.doc.para_at(&at).ok_or_else(|| CmdError::Failed("the caret isn't in text".into()))?;
            let mut offs = vec![at.off];
            if at.off > 0 {
                offs.push(para.prev_boundary(at.off));
            }
            offs.into_iter()
                .filter(|o| *o < para.len())
                .find_map(|o| para.props_of_char(o).link.clone())
                .ok_or_else(|| CmdError::Failed("there is no hyperlink at the caret".into()))?
        }
    };
    let Some(name) = link.strip_prefix('#') else {
        // The interface opens web and email addresses only.
        s.push_ui_request(json!({"openUrl": link}));
        return Ok(json!({"url": link}));
    };
    if name == "_top" {
        s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
        s.push_ui_request(json!({"scrollTo": "caret"}));
        return sel_result(s);
    }
    let at = s
        .doc
        .bookmarks()
        .into_iter()
        .find(|(n, _)| n == name)
        .map(|(_, p)| p)
        .ok_or_else(|| CmdError::Failed(format!("there is no bookmark named `{name}`")))?;
    s.follow_to(at);
    Ok(json!({"followed": name}))
}

/// F9 while Word's Web Layout is active: update the document fields and rebuild the flowing
/// layout. Outside that view the same key keeps its normal Update Field behavior. Doc4Me does not
/// embed remote web pages, so this refreshes the document view rather than fetching a URL.
fn refresh_web(s: &mut Session, _: &Value) -> CmdResult {
    if s.view.mode != doc4me_layout::ViewMode::Web {
        return Err(CmdError::Failed("switch to Web Layout before refreshing the page".into()));
    }
    s.run("references.updateFields", &json!({}))?;
    s.relayout();
    Ok(json!({"refreshed": true, "view": "web"}))
}
