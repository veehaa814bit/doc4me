//! Behaviour pinned while matching the reference word processor: each test is a gap that was closed.

use doc4me_doc::{Pos, StoryRef};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::{Session, cmd};

mod bidi;
mod canvas_members;
mod carried_formats;
mod clear_formatting;
mod connectors;
mod cut_cells;
mod documents;
mod find_apostrophes;
mod find_paragraphs;
mod find_picked_formatting;
mod font_sizes;
mod fonts;
mod format_painter;
mod home_borders;
mod items_and_frames;
mod language_on_blocks;
mod line_breaks_in_fields;
mod linked_styles;
mod next_citations;
mod next_controls;
mod next_insert;
mod next_lists;
mod next_objects;
mod next_references;
mod next_tests;
mod next_tests_documents;
mod next_tests_para_tools;
mod next_tests_typing;
mod next_tools;
mod next_user_templates;
mod normal_template;
mod objects_arc;
mod page_number_formats_in_lists;
mod para_tools;
mod paragraph_sort;
mod paste_contrast;
mod paste_line_breaks;
mod paste_table_in_cell;
mod ported_commands;
mod pushed_line;
mod read_line_breaks;
mod relative_size;
mod replace_all_caret;
mod revision_checks;
mod similar;
mod small_gaps;
mod symbols;
mod table_sort;
mod theme_slots;
mod tracked_structure;
mod typing;
mod window_views;

fn s() -> Session {
    Session::new(doc4me_doc::Document::new())
}

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

/// A command that changes nothing is not an edit: no undo step, no unsaved changes
/// and no relayout.
#[test]
fn a_command_that_changes_nothing_is_not_an_edit() {
    let mut s = s();
    let rev = s.rev();
    // Backspace at the start of the document: there is nothing to delete.
    run(&mut s, "text.backspace", json!({}));
    assert_eq!(s.undo_depth(), 0, "no undo step");
    assert!(!s.dirty, "no unsaved changes");
    assert_eq!(s.rev(), rev, "no relayout");
    // Typing nothing is the same.
    run(&mut s, "text.insert", json!({"text": ""}));
    assert_eq!(s.undo_depth(), 0, "no undo step");
    assert!(!s.dirty, "no unsaved changes");
    // A command that changes something is an edit.
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    assert_eq!(s.undo_depth(), 1, "one undo step");
    assert!(s.dirty, "the document is edited");
    // Setting the alignment a paragraph already has changes nothing.
    let depth = s.undo_depth();
    run(&mut s, "para.align", json!({"value": "center"}));
    assert_eq!(s.undo_depth(), depth + 1, "one undo step");
    let depth = s.undo_depth();
    run(&mut s, "para.align", json!({"value": "center"}));
    assert_eq!(s.undo_depth(), depth, "no undo step");
    // A command that changes nothing leaves the unsaved-changes flag and the layout revision as
    // they were, even when it calls `touch` itself: a saved document is not marked edited for
    // nothing, and its layout is not laid out again.
    let mut clean = Session::new(doc4me_doc::Document::new());
    run(&mut clean, "para.align", json!({"value": "left"}));
    clean.dirty = false;
    let rev = clean.rev();
    run(&mut clean, "para.align", json!({"value": "left"}));
    assert!(!clean.dirty, "no unsaved changes");
    assert_eq!(clean.rev(), rev, "no relayout");
    assert_eq!(clean.undo_depth(), 1, "only the first align is a step");
}

/// Five hundred commands that change nothing used to fill the whole undo stack and push the
/// user's own edits out of it, so they could never be undone again.
#[test]
fn no_op_commands_do_not_evict_the_undo_history() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    run(&mut s, "caret.docStart", json!({}));
    for _ in 0..600 {
        run(&mut s, "text.backspace", json!({}));
    }
    assert_eq!(s.undo_depth(), 1, "the typing step is still there");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(text(&s), "", "the typed text is still undoable");
}

/// A command that changes nothing does not throw the redo stack away.
#[test]
fn a_no_op_command_keeps_the_redo_stack() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    run(&mut s, "edit.undo", json!({}));
    assert!(s.can_redo());
    run(&mut s, "text.backspace", json!({}));
    assert!(s.can_redo(), "the redo stack survives a command that changed nothing");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(text(&s), "Hello");
}

/// Commands that run as one undo step (`join_next_undo`: a dialog's OK, the frames of a drag):
/// a group whose first command changes nothing has no step to merge into, so the next command
/// in it starts the group's step instead of merging into an older edit (#23 follow-up).
#[test]
fn a_joined_command_starts_its_group_when_the_first_changed_nothing() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    let (depth, margins) = (s.undo_depth(), (s.doc.last_section.margin_left, s.doc.last_section.margin_top));
    // Portrait on a portrait page changes nothing.
    run(&mut s, "layout.orientation", json!({"value": "portrait"}));
    assert_eq!(s.undo_depth(), depth, "the first command of the group is no edit");
    // The next command of the group starts the step the group needs.
    s.join_next_undo();
    run(&mut s, "layout.margins", json!({"left": 100.0}));
    assert_eq!(s.doc.last_section.margin_left, 100.0);
    assert_eq!(s.undo_depth(), depth + 1, "the group's one step");
    // A command that changes nothing in the middle of the group leaves that step alone, and
    // the next one merges into it.
    s.join_next_undo();
    run(&mut s, "layout.orientation", json!({"value": "portrait"}));
    s.join_next_undo();
    run(&mut s, "layout.margins", json!({"top": 60.0}));
    assert_eq!(s.undo_depth(), depth + 1, "still the group's one step");
    // Undo takes the whole group back and no more: the typing is still there.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!((s.doc.last_section.margin_left, s.doc.last_section.margin_top), margins, "the margins the group started from");
    assert_eq!(text(&s), "Hello");
}

/// A partly formatted selection toggles by its first character, as Word does.
#[test]
fn toggles_on_mixed_selection_follow_first_character() {
    // `Abc abc` with `fmt` set by `cmd`, then `cmd` with `v` on the selection `from` → `to`.
    let toggled = |cmd: &str, fmt: (usize, usize), from: usize, to: usize, v: serde_json::Value| -> String {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": "Abc abc"}));
        let sel = |s: &mut Session, a: usize, b: usize| {
            run(s, "select.range", json!({"anchor": {"block": 0, "off": a}, "focus": {"block": 0, "off": b}}));
        };
        sel(&mut s, fmt.0, fmt.1);
        run(&mut s, cmd, json!({"value": true}));
        sel(&mut s, from, to);
        run(&mut s, cmd, v);
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        (0..7)
            .map(|i| {
                let c = p.props_of_char(i);
                match cmd {
                    "format.italic" => c.italic == Some(true),
                    "format.underline" => c.underline.is_some_and(|u| u != doc4me_doc::props::Underline::None),
                    _ => c.bold == Some(true),
                }
            })
            .map(|on| if on { 'F' } else { '.' })
            .collect()
    };
    let t = || json!({});
    for cmd in ["format.bold", "format.italic", "format.underline"] {
        // `FFF....`: a selection starting on formatted text removes the format from all of it.
        assert_eq!(toggled(cmd, (0, 3), 2, 5, t()), "FF.....", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 0, 7, t()), ".......", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 1, 7, t()), "F......", "{cmd}");
        // Made right to left: still the first character in document order.
        assert_eq!(toggled(cmd, (0, 3), 5, 2, t()), "FF.....", "{cmd}");
        assert_eq!(toggled(cmd, (0, 3), 7, 0, t()), ".......", "{cmd}");
        // `....FFF`: a selection starting on plain text applies it to all of it.
        assert_eq!(toggled(cmd, (4, 7), 0, 7, t()), "FFFFFFF", "{cmd}");
        // An explicit value still sets.
        assert_eq!(toggled(cmd, (0, 3), 0, 7, json!({"value": true})), "FFFFFFF", "{cmd}");
        assert_eq!(toggled(cmd, (4, 7), 0, 7, json!({"value": false})), ".......", "{cmd}");
    }
}

/// Toggling a format on a selected text box follows the first character of its text.
#[test]
fn toggle_on_a_selected_text_box_follows_first_character() {
    let toggled = |first_bold: bool, second_bold: bool, leading_empty_bold: Option<bool>| -> String {
        let mut s = s();
        let id = run(&mut s, "insert.textBox", json!({}))["story"].as_u64().unwrap() as u32;
        let boxed = StoryRef::Part(id);
        if let Some(mark_bold) = leading_empty_bold {
            s.doc.para_mut(boxed, &doc4me_doc::Path::top(0)).unwrap().mark.bold = Some(mark_bold);
            run(&mut s, "text.newParagraph", json!({}));
        }
        let text_block = usize::from(leading_empty_bold.is_some());
        run(&mut s, "text.insert", json!({"text": "ab"}));
        let box_pos = |off| Pos { story: boxed, path: doc4me_doc::Path::top(text_block), off };
        run(&mut s, "select.range", json!({"anchor": box_pos(0), "focus": box_pos(1)}));
        run(&mut s, "format.bold", json!({"value": first_bold}));
        run(&mut s, "select.range", json!({"anchor": box_pos(1), "focus": box_pos(2)}));
        run(&mut s, "format.bold", json!({"value": second_bold}));
        let anchor = s.doc.text_box_anchor(id).unwrap();
        run(&mut s, "select.range", json!({"anchor": Pos { off: anchor.off - "\u{FFFC}".len(), ..anchor.clone() }, "focus": anchor}));
        run(&mut s, "format.bold", json!({}));
        let p = s.doc.para(boxed, &doc4me_doc::Path::top(text_block)).unwrap();
        (0..2).map(|i| if p.props_of_char(i).bold == Some(true) { 'B' } else { '.' }).collect()
    };
    // First character bold, second plain: Bold turns off across the box.
    assert_eq!(toggled(true, false, None), "..");
    // First character plain, second bold: Bold turns on across the box.
    assert_eq!(toggled(false, true, None), "BB");
    // A bold empty paragraph at the top of the box does not override plain text after it.
    assert_eq!(toggled(false, true, Some(true)), "BB");
}

/// Toggling a format on a column block follows the first character in document order.
#[test]
fn toggle_on_a_column_block_follows_first_character() {
    let toggled = |bold_row: usize, top_to_bottom: bool| -> Vec<bool> {
        let mut s = column_doc();
        run(&mut s, "select.range", json!({"anchor": {"block": bold_row, "off": 2}, "focus": {"block": bold_row, "off": 4}}));
        run(&mut s, "format.bold", json!({"value": true}));
        let (a, f) = if top_to_bottom { (Pos::body(0, 2), Pos::body(2, 4)) } else { (Pos::body(2, 4), Pos::body(0, 2)) };
        run(&mut s, "select.column", json!({"anchor": a, "focus": f}));
        run(&mut s, "format.bold", json!({}));
        (0..3).map(|i| s.doc.para_at(&Pos::body(i, 0)).unwrap().props_of_char(2).bold == Some(true)).collect()
    };
    // Row 0 bold, rows 1-2 plain: Bold turns off across the block even when selected bottom-to-top.
    assert_eq!(toggled(0, true), vec![false, false, false]);
    assert_eq!(toggled(0, false), vec![false, false, false]);
    // Row 0 plain, row 1 bold: Bold turns on across the block even when selected bottom-to-top.
    assert_eq!(toggled(1, true), vec![true, true, true]);
    assert_eq!(toggled(1, false), vec![true, true, true]);
}

#[test]
fn bold_at_a_caret_takes_a_word_with_a_typographic_apostrophe() {
    // Word bolds `don’t` and `dogs’` whole: `’` is part of the word like `'`.
    let bold_word = |text: &str, caret: usize| {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": text}));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": caret}}));
        run(&mut s, "format.bold", json!({}));
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap().clone();
        p.text.char_indices().filter(|&(i, _)| p.props_of_char(i).bold == Some(true)).map(|(_, c)| c).collect::<String>()
    };
    assert_eq!(bold_word("don’t stop", 1), "don’t");
    assert_eq!(bold_word("the dogs’ bone", 5), "dogs’");
    assert_eq!(bold_word("’tis here", 3), "’tis");
}

#[test]
fn select_word_takes_a_typographic_apostrophe() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "don’t stop"}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 1}}));
    run(&mut s, "select.word", json!({}));
    let (a, b) = s.sel.ordered();
    assert_eq!((a.off, b.off), (0, 8), "`don’t ` with its trailing space, as Word selects it");
}

/// Make the first `upto` bytes of body paragraph `block` 20 pt, red and bold.
fn formatted_words(s: &mut Session, block: usize, upto: usize) {
    select(s, (block, 0), (block, upto));
    run(s, "format.size", json!({"size": 20}));
    run(s, "format.color", json!({"color": "FF0000"}));
    run(s, "format.bold", json!({"value": true}));
}

/// 39 characters, 40 with the paragraph mark.
const WORDS: &str = "keep this text and some more words here";

fn select(s: &mut Session, from: (usize, usize), to: (usize, usize)) {
    run(s, "select.range", json!({"anchor": {"block": from.0, "off": from.1}, "focus": {"block": to.0, "off": to.1}}));
}

/// Size, colour and bold set directly on the character at `off` of body paragraph `block`.
fn direct(s: &Session, block: usize, off: usize) -> (Option<f32>, bool, Option<bool>) {
    let c = s.doc.para_at(&Pos::body(block, 0)).unwrap().props_of_char(off);
    (c.size, c.color.is_some(), c.bold)
}

const KEPT: (Option<f32>, bool, Option<bool>) = (Some(20.0), true, Some(true));
const RESET: (Option<f32>, bool, Option<bool>) = (None, false, None);

#[test]
fn a_paragraph_style_keeps_direct_formatting_on_less_than_half_the_paragraph() {
    // #5947, as in Word: "keep" is 4 of 40 characters (the paragraph mark counts), so Heading 1
    // keeps its size, colour and bold with the caret or the whole paragraph selected. Its size and
    // colour used to go.
    for (case, from, to) in [("caret", 37, 37), ("whole paragraph", 0, 39)] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, 4);
        select(&mut s, (0, from), (0, to));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(para_style(&s, 0).as_deref(), Some("Heading1"), "{case}");
        assert_eq!(direct(&s, 0, 0), KEPT, "{case}");
        let doc = crate::io::open_bytes("k.docx", &crate::io::save_bytes("k.docx", &s.doc).unwrap()).unwrap();
        let back = doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0);
        assert_eq!((back.size, back.bold), (Some(20.0), Some(true)), "{case}: saved and reopened");
    }
    // Characters, not bytes: 6 of 16 characters, but 12 of 22 bytes.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9} abcdefgh"}));
    formatted_words(&mut s, 0, 12);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 20}}));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!(direct(&s, 0, 0), KEPT);
}

#[test]
fn a_paragraph_style_resets_direct_formatting_on_half_the_paragraph_or_more() {
    // As in Word: "keep this text and some more" is 28 of 40 characters, so Heading 1 resets its
    // size, colour and bold everywhere in the paragraph, wherever the caret is. Each property
    // counts on its own: italic on "keep" alone stays, and highlight always stays.
    {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, 28);
        run(&mut s, "format.highlight", json!({"color": "yellow"}));
        select(&mut s, (0, 0), (0, 4));
        run(&mut s, "format.italic", json!({"value": true}));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 37}}));
        run(&mut s, "para.heading1", json!({}));
        for off in [0, 10, 27] {
            assert_eq!(direct(&s, 0, off), RESET, "offset {off}");
        }
        let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
        assert_eq!(p.props_of_char(0).italic, Some(true), "italic on 4 characters stays");
        assert!(p.props_of_char(10).highlight.is_some(), "highlight stays");
    }
    // Exactly half resets: 11 of 22. 10 of 21 doesn't, but a formatted paragraph mark makes the
    // size 11 of 21.
    for (text, upto, mark, want) in [
        ("aaaa bbbb cccc ddddd.", 11, false, RESET),
        ("aaaa bbbb cccc dddd.", 10, false, KEPT),
        ("aaaa bbbb cccc dddd.", 10, true, (None, true, Some(true))),
    ] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": text}));
        formatted_words(&mut s, 0, upto);
        if mark {
            s.doc.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().mark.size = Some(20.0);
        }
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 18}}));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(direct(&s, 0, 0), want, "{upto} of {}, mark formatted: {mark}", text.len() + 1);
    }
}

#[test]
fn a_paragraph_style_on_part_of_a_paragraph_resets_only_the_selection() {
    // As in Word: with part of one paragraph selected, the selection loses its direct formatting
    // and nothing outside it changes, however much of the paragraph it covers. First the #5947
    // case: "keep" formatted, "this" selected. Then 28 of 40 formatted: "words" selected keeps it
    // all, "this" selected loses only its own. Checked at "keep", "this" and "more".
    for (upto, from, to, want) in [(4, 5, 9, (KEPT, RESET, RESET)), (28, 29, 34, (KEPT, KEPT, KEPT)), (28, 5, 9, (KEPT, RESET, KEPT))] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": WORDS}));
        formatted_words(&mut s, 0, upto);
        select(&mut s, (0, from), (0, to));
        run(&mut s, "para.heading1", json!({}));
        assert_eq!(para_style(&s, 0).as_deref(), Some("Heading1"));
        assert_eq!((direct(&s, 0, 0), direct(&s, 0, 6), direct(&s, 0, 24)), want, "{upto} formatted, {from}..{to} selected");
    }
}

#[test]
fn a_paragraph_style_on_several_paragraphs_follows_the_first() {
    // As in Word: the selection from its start to the end of its first paragraph decides, and
    // what it resets goes from every selected paragraph. Nothing was reset across paragraphs
    // before. One undo takes it all back.
    let two = |first: usize, second: usize| {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": format!("{WORDS}\n{WORDS}")}));
        formatted_words(&mut s, 0, first);
        formatted_words(&mut s, 1, second);
        s
    };
    // 4 of 40 in the first: both keep theirs, the second's 28 of 40 too.
    let mut s = two(4, 28);
    select(&mut s, (0, 0), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((para_style(&s, 0).as_deref(), para_style(&s, 1).as_deref()), (Some("Heading1"), Some("Heading1")));
    assert_eq!((direct(&s, 0, 0), direct(&s, 1, 0), direct(&s, 1, 10)), (KEPT, KEPT, KEPT));
    // 28 of 40 in the first: both lose it, the second's 4 of 40 too.
    let mut s = two(28, 4);
    let before = s.doc.body.clone();
    select(&mut s, (0, 0), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((direct(&s, 0, 0), direct(&s, 0, 10), direct(&s, 1, 0)), (RESET, RESET, RESET));
    let after = s.doc.body.clone();
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.body, before, "one undo");
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(s.doc.body, after, "redo");
    // From "here" (unformatted, 5 characters with the mark) in the first: nothing is reset.
    let mut s = two(28, 28);
    select(&mut s, (0, 35), (1, 2));
    run(&mut s, "para.heading1", json!({}));
    assert_eq!((direct(&s, 0, 0), direct(&s, 1, 0)), (KEPT, KEPT));
}

#[test]
fn a_style_created_from_formatted_text_carries_its_formatting() {
    // New Style from the selection: the style takes the paragraph's look, so its direct
    // formatting (all of the paragraph) goes and the text looks the same.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": WORDS}));
    formatted_words(&mut s, 0, 39);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 6}}));
    let id = run(&mut s, "styles.create", json!({"name": "Loud"}))["id"].as_str().unwrap().to_string();
    let st = s.doc.styles.get(&id).unwrap();
    assert_eq!((st.chr.size, st.chr.color.is_some(), st.chr.bold), KEPT);
    assert_eq!(para_style(&s, 0).as_deref(), Some(id.as_str()));
    assert_eq!(direct(&s, 0, 6), RESET, "the style carries it now");
}

/// Equations in the paragraphs of a session's body, as linear text.
fn equations(s: &Session) -> Vec<String> {
    let mut out = Vec::new();
    for b in &s.doc.body {
        if let doc4me_doc::Block::Para(p) = &**b {
            for o in &p.objects {
                if let doc4me_doc::para::InlineObject::Equation { linear, .. } = o {
                    out.push(linear.clone());
                }
            }
        }
    }
    out
}

/// Whether `xml` is one element whose tags all nest and close (enough to check a clipboard
/// payload without an XML parser in the engine's tests).
fn one_balanced_element(xml: &str) -> bool {
    let mut stack: Vec<String> = Vec::new();
    let mut closed_root = false;
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        if closed_root || (stack.is_empty() && !rest[..lt].trim().is_empty()) {
            return false;
        }
        let Some(gt) = rest[lt..].find('>') else { return false };
        let tag = &rest[lt + 1..lt + gt];
        rest = &rest[lt + gt + 1..];
        if let Some(name) = tag.strip_prefix('/') {
            if stack.pop().as_deref() != Some(name.trim()) {
                return false;
            }
            closed_root = stack.is_empty();
        } else if !tag.ends_with('/') {
            stack.push(tag.split_whitespace().next().unwrap_or_default().to_string());
        } else if stack.is_empty() {
            closed_root = true;
        }
    }
    closed_root && stack.is_empty() && rest.trim().is_empty()
}

#[test]
fn copying_one_equation_gives_its_mathml_for_the_math_clipboard_formats() {
    // #1297: Word reads a pasted equation first from the clipboard's "MathML" formats; a copy of
    // one equation alone carries its MathML for the host to put there.
    let cases = [
        ("y=(a+b)/(c-d)", "<mfrac>"),
        ("x_i^2+e^(-t)", "<msubsup>"),
        ("√(x^2+1)+∛8", "<msqrt>"),
        ("∑_(k=1)^n k^2", "<munderover>"),
        ("∫_0^1 f(x)dx", "∫"),
        ("■(1&0@0&1)", "<mtable>"),
    ];
    for (linear, element) in cases {
        let mut s = s();
        run(&mut s, "insert.equation", json!({"linear": linear, "edit": false}));
        run(&mut s, "select.all", json!({}));
        let r = run(&mut s, "edit.copy", json!({}));
        let mathml = r["mathml"].as_str().unwrap_or_default().to_string();
        assert!(mathml.starts_with("<math xmlns=\"http://www.w3.org/1998/Math/MathML\""), "{linear}: {mathml}");
        assert!(mathml.contains(element), "{linear}: {mathml}");
        // Alone on its line, it is a display equation.
        assert!(mathml.contains("display=\"block\""), "{linear}: {mathml}");
        assert!(one_balanced_element(&mathml), "{linear}: not one well-formed element: {mathml}");
        // No XML prolog: the W3C transfer rules want `<math` first, so readers that sniff the
        // start of the text recognise it.
        assert!(!mathml.contains("<?xml"), "{mathml}");
        // Pasting it back (as a MathML reader would get it) gives the same equation.
        let mut t = s_with_paste(&mathml);
        assert_eq!(equations(&t), equations(&s), "{mathml}");
        // Its presentation elements alone, without our linear-format annotation (which Word
        // ignores), still read as an equation of the same shape.
        let bare = match (mathml.find("<annotation"), mathml.find("</annotation>")) {
            (Some(a), Some(b)) => format!("{}{}", &mathml[..a], &mathml[b + "</annotation>".len()..]),
            _ => mathml.clone(),
        };
        t = s_with_paste(&bare);
        assert_eq!(equations(&t).len(), 1, "{linear}: {bare}");
    }
}

fn s_with_paste(html: &str) -> Session {
    let mut t = s();
    run(&mut t, "edit.paste", json!({"text": "", "html": html}));
    t
}

#[test]
fn copying_symbol_font_text_puts_the_unicode_symbols_on_the_clipboard() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ok J\u{F0FC}"}));
    s.doc.format_range(&Pos::body(0, 3), &Pos::body(0, 7), &|c| c.font = Some("Wingdings".into())).unwrap();
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    assert_eq!(s.clipboard_text, "ok \u{263A}\u{2713}");
    // Pasting our own copy back (the system clipboard holds the mapped text) keeps the stored
    // Wingdings characters, not the Unicode ones.
    run(&mut s, "caret.docEnd", json!({}));
    let clip = s.clipboard_text.clone();
    run(&mut s, "edit.paste", json!({"text": clip}));
    assert_eq!(text(&s), "ok J\u{F0FC}ok J\u{F0FC}");
}

/// The text drawn on the first page.
fn drawn_text(s: &mut Session) -> String {
    let layout = s.layout();
    let draws = doc4me_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
    draws.iter().filter_map(|d| if let doc4me_layout::display::Draw::Glyphs { text, .. } = d { Some(text.as_str()) } else { None }).collect()
}

#[test]
fn format_painter_does_not_carry_a_symbol_font_to_text() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ok "}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.symbol", json!({"char": "\u{F0FC}", "font": "Wingdings"}));
    run(&mut s, "text.insert", json!({"text": " J"}));
    // Pick up the symbol's formatting and paint it on "J".
    run(&mut s, "select.text", json!({"text": "\u{F0FC}"}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "select.text", json!({"text": "J"}));
    run(&mut s, "edit.pasteFormat", json!({}));
    let shown = drawn_text(&mut s);
    assert!(shown.ends_with('J'), "{shown}");
}

#[test]
fn pasted_rtf_tracked_changes_point_at_their_own_revisions() {
    // Gap 19: RTF tracked changes come with revisions of their own; pasted into a document that
    // already has revisions, they must not point at the document's (index 0 here is "Zed").
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    s.doc.revisions.push(doc4me_doc::Revision::new(doc4me_doc::RevisionKind::Delete, "Zed", ""));
    run(&mut s, "caret.docEnd", json!({}));
    let rtf = r"{\rtf1{\*\revtbl {Unknown;}{Alice;}}{\revised\revauth1 added}\par}";
    run(&mut s, "edit.pasteSpecial", json!({"as": "rtf", "rtf": rtf}));
    let pos = Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off: 2 };
    let ins = s.doc.para_at(&pos).and_then(|p| p.props_of_char(2).ins);
    let rev = ins.and_then(|i| s.doc.revisions.get(i as usize));
    assert_eq!(rev.map(|r| (r.kind, r.author.as_str())), Some((doc4me_doc::RevisionKind::Insert, "Alice")), "{:?}", s.doc.revisions);
}

/// Insertion and deletion revision kinds at body paragraph 0, offset `off`.
fn rev_kinds_at(s: &Session, off: usize) -> (Option<doc4me_doc::RevisionKind>, Option<doc4me_doc::RevisionKind>) {
    let pos = Pos { story: StoryRef::Body, path: doc4me_doc::Path::top(0), off };
    let cp = s.doc.para_at(&pos).map(|p| p.props_of_char(off).clone()).unwrap_or_default();
    let kind = |i: Option<u32>| i.and_then(|i| s.doc.revisions.get(i as usize)).map(|r| r.kind);
    (kind(cp.ins), kind(cp.del))
}

const RTF_WITH_DELETION: &str = r"{\rtf1{\*\revtbl {Unknown;}{Bob;}}kept{\deleted\revauthdel1 gone}\par}";

#[test]
fn pasted_rtf_deletions_stay_deleted_under_track_changes() {
    // Gap 19: with Track Changes on the paste is an insertion, and text deleted in the source is
    // inserted-then-deleted (struck), never live text.
    use doc4me_doc::RevisionKind::{Delete, Insert};
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "edit.pasteSpecial", json!({"as": "rtf", "rtf": RTF_WITH_DELETION}));
    assert_eq!(rev_kinds_at(&s, 1), (Some(Insert), None), "kept");
    assert_eq!(rev_kinds_at(&s, 5), (Some(Insert), Some(Delete)), "gone");
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(text(&s), "xkept");
}

#[test]
fn paste_merge_formatting_keeps_rtf_deletions() {
    use doc4me_doc::RevisionKind::Delete;
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.pasteMerge", json!({"rtf": RTF_WITH_DELETION}));
    assert_eq!(rev_kinds_at(&s, 1), (None, None), "kept");
    assert_eq!(rev_kinds_at(&s, 5), (None, Some(Delete)), "gone");
    run(&mut s, "review.acceptAll", json!({}));
    assert_eq!(text(&s), "xkept");
}

#[test]
fn paste_merge_formatting_keeps_bold_and_italic_in_a_complex_script_run() {
    // #4852 review: with the caret in a run marked `w:cs` (Thai from a WPS or Word file), the
    // pasted text takes `cs` too, so its bold and italic must be the complex-script ones as well.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "ภาษาไทย"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.set", json!({"props": {"cs": true}}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.pasteMerge", json!({"rtf": r"{\rtf1{\b bold}{\i slant}\par}"}));
    let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let at = |word: &str| p.props_of_char(p.text.find(word).unwrap() + 1).clone();
    let (b, i) = (at("bold"), at("slant"));
    assert_eq!((b.cs, b.bold, b.bold_cs), (Some(true), Some(true), Some(true)), "{b:?}");
    assert_eq!((i.cs, i.italic, i.italic_cs), (Some(true), Some(true), Some(true)), "{i:?}");
    assert_ne!(b.italic, Some(true));
    let r = s.doc.styles.resolve_char(None, &b);
    assert!(r.bold_cs, "drawn bold as complex script");
}

#[test]
fn paste_merge_formatting_leaves_plain_what_the_source_draws_plain() {
    // #4852 review: a run marked `w:cs` is bold and italic only by `w:bCs` and `w:iCs`, so one
    // with `w:b` and `w:i` alone is drawn plain and pastes plain; one with `w:bCs` pastes bold.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    run(&mut s, "caret.docEnd", json!({}));
    let pasted = |s: &Session, props: doc4me_doc::CharProps| {
        let mut frag = doc4me_doc::edit::Fragment::from_text("ไทย");
        for b in &mut frag.blocks {
            crate::cmd::paste::each_para(b, 0, &mut |p| p.runs.iter_mut().for_each(|r| r.props = props.clone()));
        }
        crate::cmd::paste::merge_formatting(s, &mut frag);
        let mut out = Vec::new();
        for b in &mut frag.blocks {
            crate::cmd::paste::each_para(b, 0, &mut |p| out.extend(p.runs.iter().map(|r| s.doc.styles.resolve_char(None, &r.props))));
        }
        out
    };
    let cs = doc4me_doc::CharProps { cs: Some(true), bold: Some(true), italic: Some(true), ..Default::default() };
    for r in pasted(&s, cs.clone()) {
        assert!(!r.bold && !r.bold_cs && !r.italic && !r.italic_cs, "{r:?}");
    }
    for r in pasted(&s, doc4me_doc::CharProps { bold_cs: Some(true), ..cs }) {
        assert!(r.bold && r.bold_cs && !r.italic_cs, "{r:?}");
    }
    // An unmarked run shows `w:b` in both scripts.
    for r in pasted(&s, doc4me_doc::CharProps { bold: Some(true), ..Default::default() }) {
        assert!(r.bold && r.bold_cs, "{r:?}");
    }
}

#[test]
fn paste_merge_keeps_emphasis_only_in_scripts_the_source_shows() {
    use doc4me_doc::styles::{Style, StyleKind};
    use doc4me_doc::{CharProps, Document, Path};

    let latin = CharProps { bold: Some(true), italic: Some(true), ..Default::default() };
    let split = CharProps { bold_cs: Some(false), italic_cs: Some(false), ..latin.clone() };
    let complex = CharProps { bold: Some(false), italic: Some(false), bold_cs: Some(true), italic_cs: Some(true), ..Default::default() };
    let inherited = CharProps { bold_cs: Some(true), italic_cs: Some(true), ..latin.clone() };
    for (label, source_style, direct, expected) in [
        ("marked complex", CharProps { cs: Some(true), ..Default::default() }, latin.clone(), (false, false)),
        ("marked rtl", CharProps { rtl: Some(true), ..Default::default() }, split.clone(), (false, false)),
        ("\u{e44}\u{e17}\u{e22} ", CharProps::default(), split.clone(), (false, false)),
        ("\u{e44}\u{e17}\u{e22} Latin", CharProps::default(), split, (true, true)),
        ("latin only", CharProps::default(), complex.clone(), (false, false)),
        ("\u{e2a}\u{e2d}\u{e07}", CharProps::default(), complex, (true, true)),
        ("explicit script off", CharProps { cs: Some(true), ..Default::default() }, CharProps { cs: Some(false), ..latin.clone() }, (true, true)),
        ("paragraph only", inherited.clone(), CharProps::default(), (false, false)),
        ("\u{e2a}\u{e32}\u{e21}", inherited.clone(), latin, (false, false)),
        ("off", inherited, CharProps { bold: Some(false), italic: Some(false), ..Default::default() }, (false, false)),
    ] {
        let mut doc = Document::from_text(&format!("{label}\nTarget "));
        Arc::make_mut(&mut doc.styles).upsert(Style { id: "Source".into(), kind: StyleKind::Paragraph, chr: source_style, ..Default::default() });
        Arc::make_mut(&mut doc.styles).upsert(Style { id: "Target".into(), kind: StyleKind::Paragraph, ..Default::default() });
        let source = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        source.props.style = Some("Source".into());
        source.runs[0].props = direct;
        doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.style = Some("Target".into());
        let before = doc.body.clone();

        let mut s = Session::new(doc);
        run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, label.len())}));
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        let depth = s.undo_depth();
        run(&mut s, "edit.pasteMerge", json!({}));
        let p = s.doc.para(StoryRef::Body, &Path::top(1)).unwrap();
        assert_eq!(p.text, format!("Target {label}"));
        assert_eq!(p.props.style.as_deref(), Some("Target"));
        let pasted = p.props_of_char("Target ".len());
        assert_eq!((pasted.bold == Some(true), pasted.italic == Some(true)), expected, "{label}");
        assert_eq!((pasted.bold_cs == Some(true), pasted.italic_cs == Some(true)), expected, "{label}");
        assert_eq!(s.undo_depth(), depth + 1);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body, before);
    }
}

#[test]
fn pasted_rtf_sections_link_their_headers_to_the_previous() {
    // #1378: the RTF's own header part ids mean nothing in this document; a pasted section
    // break keeps its page but links its headers and footers to the previous section.
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "x"}));
    let note = s.doc.add_part(doc4me_doc::PartKind::Footnote, Vec::new());
    let _comment = s.doc.add_part(doc4me_doc::PartKind::Comment, Vec::new());
    run(&mut s, "caret.docEnd", json!({}));
    let rtf = r"{\rtf1\ansi\sectd\lndscpsxn\titlepg{\header Head\par}{\footer Foot\par}{\headerf First\par} a\par\sect\sectd{\header Two\par} b\par}";
    run(&mut s, "edit.pasteSpecial", json!({"as": "rtf", "rtf": rtf}));
    let secs = s.doc.sections();
    assert_eq!(secs.len(), 2, "the pasted section break is kept");
    assert!(secs[0].1.landscape, "with its page settings");
    for (_, sp) in &secs {
        for (set, kind) in [(sp.headers, doc4me_doc::PartKind::Header), (sp.footers, doc4me_doc::PartKind::Footer)] {
            for id in [set.default, set.first, set.even].into_iter().flatten() {
                assert_eq!(s.doc.parts.get(&id).map(|p| p.kind), Some(kind), "section refers to part {id} (footnote is {note})");
            }
        }
    }
    assert_unlinked(&s);
}

/// Every section break in the body has no headers, footers or first-page setting of its own.
fn assert_unlinked(s: &Session) {
    for (i, sp) in s.doc.sections() {
        assert_eq!((sp.headers, sp.footers, sp.title_page), Default::default(), "section ending at block {i}");
    }
}

#[test]
fn text_from_file_unlinks_inserted_sections_headers() {
    // #1378: Insert › Text from File brings the file's section breaks with their pages, but
    // the file's header and footer ids are its own: they link to the previous section's.
    let dir = std::env::temp_dir().join(format!("doc4me-text-from-file-sections-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rtf = r"{\rtf1\ansi\sectd\lndscpsxn\titlepg{\header Head\par}{\footer Foot\par}{\headerf First\par} a\par\sect\sectd{\header Two\par} b\par}";
    let rtf_path = dir.join("sections.rtf");
    std::fs::write(&rtf_path, rtf).unwrap();
    // The same document as DOCX.
    let docx_path = dir.join("sections.docx");
    let src = crate::io::open_bytes("sections.rtf", rtf.as_bytes()).unwrap();
    std::fs::write(&docx_path, crate::io::save_bytes("sections.docx", &src).unwrap()).unwrap();
    for path in [&rtf_path, &docx_path] {
        let mut s = s();
        run(&mut s, "document.setText", json!({"text": "x"}));
        s.doc.add_part(doc4me_doc::PartKind::Footnote, Vec::new());
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "insert.textFromFile", json!({"path": path.to_str().unwrap()}));
        let secs = s.doc.sections();
        assert!(secs.len() >= 2, "{path:?}: the inserted section break is kept");
        assert!(secs[0].1.landscape, "{path:?}: with its page settings");
        assert_unlinked(&s);
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Verify that pasting syntax-highlighted code from VS Code retains syntax colors and font styling
/// without inheriting dark background shading strips from outer container elements.
#[test]
fn pasted_code_from_vscode_has_syntax_colors_and_no_character_shading() {
    // #6157: VS Code wraps copied code in an outer div with `background-color: #1e1e1e`.
    // In Word and per CSS (background-color does not inherit), pasting into a document keeps the
    // syntax colors and mono font without painting dark character shading strips over the runs.
    let mut s = s();
    let vscode_html = r#"<div style="color: #d4d4d4;background-color: #1e1e1e;font-family: Consolas, 'Courier New', monospace;font-weight: normal;font-size: 14px;line-height: 19px;white-space: pre;"><div><span style="color: #569cd6;">const</span><span style="color: #d4d4d4;"> x = </span><span style="color: #b5cea8;">1</span><span style="color: #d4d4d4;">;</span></div></div>"#;
    run(&mut s, "edit.paste", json!({"text": "const x = 1;", "html": vscode_html}));
    assert_eq!(text(&s), "const x = 1;");
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    for r in &p.runs {
        assert_eq!(r.props.shading, None, "character should have no shading from container div");
    }
    assert_eq!(p.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)), "container background is kept as paragraph shading");
    assert!(p.runs.iter().any(|r| r.props.color == Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb(0x56, 0x9c, 0xd6)))));
}

/// A multi-block paste keeps the first pasted paragraph's shading when the destination has its own properties.
#[test]
fn multi_block_paste_keeps_first_paragraph_shading() {
    let mut s = s();
    run(&mut s, "para.align", json!({"value": "center"}));
    let html = r#"<div style="background-color:#1e1e1e"><p>one</p><p>two</p></div>"#;
    run(&mut s, "edit.paste", json!({"text": "one\ntwo", "html": html}));
    assert_eq!(text(&s), "one\ntwo");
    let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)), "first pasted paragraph keeps its shading");
}

/// Under Track Changes, rejecting a paste restores the destination paragraph formatting.
#[test]
fn tracked_paste_reject_restores_destination_paragraph_shading() {
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "Call  now."}));
    run(&mut s, "review.trackChanges", json!({"enabled": true}));
    run(&mut s, "select.range", json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 5}}));
    let vscode_html = r#"<div style="color: #d4d4d4;background-color: #1e1e1e;font-family: Consolas, 'Courier New', monospace;font-size: 14px;white-space: pre;"><span style="color: #569cd6;">foo</span></div>"#;
    run(&mut s, "edit.paste", json!({"text": "foo", "html": vscode_html}));
    assert_eq!(text(&s), "Call foo now.");
    let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p.props.shading, None);
    run(&mut s, "review.rejectAll", json!({}));
    assert_eq!(text(&s), "Call  now.");
    let p_after = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p_after.props.shading, None, "rejecting paste leaves paragraph unshaded");

    // Also verify that pasting into an empty paragraph under Track Changes restores the empty
    // paragraph's unshaded state on Reject All.
    let mut s2 = self::s();
    run(&mut s2, "review.trackChanges", json!({"enabled": true}));
    run(&mut s2, "edit.paste", json!({"text": "foo", "html": vscode_html}));
    assert_eq!(text(&s2), "foo");
    let p2 = s2.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p2.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    run(&mut s2, "review.rejectAll", json!({}));
    assert_eq!(text(&s2), "");
    let p2_after = s2.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p2_after.props.shading, None, "rejecting paste into empty paragraph clears paragraph shading");
}

/// A CF_HTML ("HTML Format") clipboard payload around `html`, with the byte offsets Windows writes.
fn cf_html(html: &str) -> String {
    let n = "Version:1.0\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n".len();
    let a = html.find("<body>").map_or(0, |i| i + 6);
    let b = html.find("</body>").unwrap_or(html.len());
    format!(
        "Version:1.0\r\nStartHTML:{n:010}\r\nEndHTML:{:010}\r\nStartFragment:{:010}\r\nEndFragment:{:010}\r\n{html}",
        n + html.len(),
        n + a,
        n + b
    )
}

/// LibreOffice copies a paragraph indented on both sides as `<blockquote>`, its margins in the
/// page's stylesheet. Pasting it gives a Normal paragraph with those indents — not the
/// Quote style (centred, italic) — by Paste and by Paste Special > HTML alike.
#[test]
fn pasted_blockquote_is_an_indented_paragraph_not_a_quote() {
    let page = "<!DOCTYPE html><html><head><meta name=\"generator\" content=\"LibreOffice\"/><style type=\"text/css\">\
        blockquote { margin-left: 1cm; margin-right: 2cm; background: transparent }\
        p { line-height: 115%; margin-bottom: 0.25cm }</style></head>\
        <body><p>First plain.</p><blockquote lang=\"en-US\"><b>Bold indented.</b></blockquote><p>Last plain.</p></body></html>";
    let check = |s: &Session, left: f32, right: f32| {
        assert!(text(s).starts_with("First plain.\nBold indented.\nLast plain."), "{}", text(s));
        let q = s.doc.body.get(1).and_then(|b| b.as_para()).unwrap();
        assert_ne!(q.props.style.as_deref(), Some("Quote"), "not the Quote style");
        let rp = s.doc.styles.resolve_para(&q.props);
        assert_ne!(rp.align, doc4me_doc::props::Align::Center, "not centred");
        assert!((rp.indent_left - left).abs() < 0.1, "left {}", rp.indent_left);
        assert!((rp.indent_right - right).abs() < 0.1, "right {}", rp.indent_right);
        let rc = s.doc.styles.resolve_char(q.props.style.as_deref(), q.props_of_char(0));
        assert!(!rc.italic, "not italic");
        assert!(rc.bold, "keeps its bold");
    };
    let mut s = s();
    run(&mut s, "edit.paste", json!({"text": "First plain.\nBold indented.\nLast plain.", "html": cf_html(page)}));
    check(&s, 72.0 / 2.54, 144.0 / 2.54);
    let mut s2 = self::s();
    run(&mut s2, "edit.pasteSpecial", json!({"as": "html", "html": cf_html(page)}));
    check(&s2, 72.0 / 2.54, 144.0 / 2.54);
    // No margins given: half an inch each side.
    let mut s3 = self::s();
    run(&mut s3, "edit.paste", json!({"text": "a\nq", "html": "<p>a</p><blockquote>q</blockquote>"}));
    let q = s3.doc.body.get(1).and_then(|b| b.as_para()).unwrap();
    assert_ne!(q.props.style.as_deref(), Some("Quote"));
    assert_eq!((q.props.indent_left, q.props.indent_right), (Some(36.0), Some(36.0)));
}

fn spiked(s: &Session) -> Option<String> {
    s.building_blocks.get("Spike").map(|f| f.plain_text())
}

#[test]
fn spike_outside_the_editable_regions_changes_nothing() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Locked intro.\nFill in here.\n"));
    run(&mut s, "select.text", json!({"text": "Fill in here."}));
    run(&mut s, "review.restrict", json!({"exception": "add"}));
    run(&mut s, "review.restrict", json!({"mode": "readOnly"}));
    // Collected inside the exception: allowed.
    run(&mut s, "select.text", json!({"text": "here"}));
    run(&mut s, "edit.spike", json!({}));
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
    // Outside it: refused, and neither the document nor the Spike changes.
    let before = text(&s);
    run(&mut s, "select.text", json!({"text": "intro"}));
    assert!(s.run("edit.spike", &json!({})).is_err());
    assert_eq!(text(&s), before);
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
    // Inserting outside it: refused, and the Spike keeps what it holds.
    assert!(s.run("edit.insertSpike", &json!({})).is_err());
    assert_eq!(text(&s), before);
    assert_eq!(spiked(&s).as_deref(), Some("here\n"));
}

/// A 2×2 table "A1 B1 / A2 B2" after an "Intro" paragraph, the caret in its first cell.
fn table_doc() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Intro"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    for (i, t) in ["A1", "B1", "A2", "B2"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    s
}

/// #6326: text typed into a row added by Insert Above, Insert Below or Tab in the last cell gets
/// the font of the cells it was copied from, as in Word, not the default font.
#[test]
fn new_table_rows_type_in_the_rows_font() {
    let mut s = table_doc();
    for (text, font) in [("A1", "Courier New"), ("A2", "Courier New"), ("B1", "Georgia"), ("B2", "Georgia")] {
        run(&mut s, "select.text", json!({"text": text}));
        run(&mut s, "format.font", json!({"name": font}));
        run(&mut s, "format.size", json!({"size": 16}));
        run(&mut s, "format.bold", json!({}));
    }
    let typed = |s: &Session, r: usize, c: usize| {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        let p = t.rows[r].cells[c].blocks[0].as_para().unwrap();
        (p.plain_text(), p.props_at(0).font.clone(), p.props_at(0).size, p.props_at(0).bold)
    };
    let courier = |t: &str| (t.to_string(), Some("Courier New".to_string()), Some(16.0), Some(true));
    let georgia = |t: &str| (t.to_string(), Some("Georgia".to_string()), Some(16.0), Some(true));
    // (command, the caret's row, the new row)
    for (cmd, src, r) in [("table.insertRowBelow", 0, 1), ("table.insertRowAbove", 2, 2)] {
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, src, 0, 0], "off": 1}}));
        run(&mut s, cmd, json!({}));
        run(&mut s, "text.insert", json!({"text": "new"}));
        run(&mut s, "text.tab", json!({}));
        run(&mut s, "text.insert", json!({"text": "cell"}));
        assert_eq!((typed(&s, r, 0), typed(&s, r, 1)), (courier("new"), georgia("cell")), "{cmd}");
    }
    // Tab in the last cell adds a row like the last one.
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 3, 1, 0], "off": 2}}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "tab"}));
    assert_eq!(typed(&s, 4, 0), courier("tab"));
}

#[test]
fn a_rejected_version_restore_saves_nothing() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Original text."));
    s.run("review.restrict", &json!({"mode": "readOnly", "password": "pw"})).unwrap();
    s.run("file.versions", &json!({"save": "before"})).unwrap();
    // One command asking for both a save and a restore the protection refuses: the save must
    // not happen either.
    let e = s.run("file.versions", &json!({"save": "mid", "restore": 0})).unwrap_err().to_string();
    assert!(e.contains("stop protection"), "{e}");
    assert_eq!(s.versions.len(), 1, "the refused command saved a version anyway");
    // A bad index is refused before anything is saved, too.
    let e = s.run("file.versions", &json!({"save": "mid", "restore": 99})).unwrap_err().to_string();
    assert!(e.contains("no such version"), "{e}");
    assert_eq!(s.versions.len(), 1, "the refused command saved a version anyway");
    // A restore that is there but not a non-negative integer is refused, not read as absent:
    // {"save": "mid", "restore": -1} must not save quietly without restoring.
    let e = s.run("file.versions", &json!({"save": "mid", "restore": -1})).unwrap_err().to_string();
    assert!(e.contains("restore (non-negative integer)"), "{e}");
    assert_eq!(s.versions.len(), 1, "the refused command saved a version anyway");
    // An index too large for `usize` names no version: on a 32-bit target `as usize` would wrap
    // it to 0 and restore the first version instead.
    let e = s.run("file.versions", &json!({"save": "mid", "restore": 4294967296u64})).unwrap_err().to_string();
    assert!(e.contains("no such version"), "{e}");
    assert_eq!(s.versions.len(), 1, "the refused command saved a version anyway");
}

#[test]
fn delete_row_on_a_merge_start_promotes_the_cell_below() {
    use doc4me_doc::props::VMerge;
    let vm = |s: &Session, r: usize| {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        t.rows[r].cells[0].props.vmerge
    };
    // Merge of two rows: the cell below becomes an ordinary cell.
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 2}));
    run(&mut s, "caret.down", json!({}));
    run(&mut s, "caret.up", json!({"extend": true}));
    run(&mut s, "table.merge", json!({}));
    run(&mut s, "caret.up", json!({}));
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(vm(&s, 0), VMerge::None, "first row's cell continues a merge that no longer exists");
    // Merge of three rows: the cell below restarts the merge.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "insert.table", json!({"rows": 4, "cols": 2}));
    run(&mut s, "caret.down", json!({}));
    run(&mut s, "caret.down", json!({}));
    run(&mut s, "caret.up", json!({"extend": true}));
    run(&mut s, "caret.up", json!({"extend": true}));
    run(&mut s, "table.merge", json!({}));
    run(&mut s, "caret.up", json!({}));
    run(&mut s, "caret.up", json!({}));
    run(&mut s, "table.deleteRow", json!({}));
    assert_eq!(vm(&s, 0), VMerge::Restart);
    assert_eq!(vm(&s, 1), VMerge::Continue);
}

#[cfg(any())]
fn cells(s: &Session) -> Option<((usize, usize), (usize, usize))> {
    s.cell_range().map(|x| (x.rows, x.cols))
}

#[test]
fn tracked_table_changes_are_kept_as_formatting_changes() {
    // Word records a table property change made while Track Changes and Track Formatting are
    // on (`w:tblPrChange`): Reject All puts the properties back, Accept All keeps the change.
    // The model, OOXML I/O and both answers already existed; only the recording was missing.
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "review.trackingOptions", json!({"trackFormatting": true}));
    run(&mut s, "table.borders", json!({"kind": "all"}));
    let at = |s: &Session| -> (bool, bool) {
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        (t.props.borders.unwrap_or_default().top.is_some(), t.props.fmt_change.is_some())
    };
    let (b, ch) = at(&s);
    assert!(b, "the borders were set");
    assert!(ch, "the border change was recorded as a formatting change");
    run(&mut s, "review.rejectAll", json!({}));
    let (b, ch) = at(&s);
    assert!(!b, "Reject All restores the table's formatting before the change");
    assert!(!ch, "the change is answered");
    run(&mut s, "table.borders", json!({"kind": "all"}));
    assert!(at(&s).1, "the second change records again");
    run(&mut s, "review.acceptAll", json!({}));
    let (b, ch) = at(&s);
    assert!(b && !ch, "Accept All keeps it");
}

#[test]
fn select_all_keeps_the_whole_story_when_it_ends_in_a_table() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "text.insert", json!({"text": "A1"}));
    s.doc.body.pop();
    run(&mut s, "select.all", json!({"whole": false}));
    run(&mut s, "select.all", json!({"whole": false}));
    run(&mut s, "select.all", json!({"whole": false}));
    run(&mut s, "select.all", json!({"whole": false}));
    let whole = (s.doc.start_of(StoryRef::Body), s.doc.end_of(StoryRef::Body));
    assert!(s.doc.end_of(StoryRef::Body).path.cell().is_some());
    assert_eq!(s.sel.ordered(), whole);
    run(&mut s, "select.all", json!({"whole": false}));
    assert!(s.column.is_none());
    assert_eq!(s.sel.ordered(), whole);
}

/// #10209: a Word file may nest tables deeper than editing builds them (its reader keeps 24),
/// and a `.json` save of what it opened reads back whole.
#[test]
fn deep_tables_opened_from_a_word_file_reopen_from_a_json_save() {
    use doc4me_doc::{Block, CharProps, Document, Paragraph};
    let mut blk = Block::Para(Paragraph::with_text("innermost", CharProps::default()));
    for _ in 0..24 {
        let mut t = doc4me_doc::table::Table::new(1, 1, 200.0);
        t.rows[0].cells[0].blocks = vec![Arc::new(blk), Arc::new(Block::Para(Paragraph::new()))];
        blk = Block::Table(t);
    }
    let mut src = Document::new();
    src.body = vec![Arc::new(blk), Arc::new(Block::Para(Paragraph::new()))];
    let opened = crate::io::open_bytes("deep.docx", &crate::io::save_bytes("deep.docx", &src).unwrap()).unwrap();
    // How many tables deep the first cells go, and the text of the paragraph inside the last.
    let innermost = |d: &Document| {
        let (mut n, mut b) = (0, d.body.first().cloned());
        while let Some(t) = b.as_deref().and_then(Block::as_table) {
            n += 1;
            b = t.rows[0].cells[0].blocks.first().cloned();
        }
        (n, b.as_deref().and_then(Block::as_para).map(|p| p.plain_text()))
    };
    let (depth, text) = innermost(&opened);
    assert!(depth > doc4me_doc::table::MAX_TABLE_DEPTH, "the Word file opens deeper than editing nests");
    assert_eq!(text.as_deref(), Some("innermost"));
    let saved = crate::io::save_bytes("deep.json", &opened).unwrap();
    let back = crate::io::open_bytes("deep.json", &saved).unwrap();
    assert_eq!(innermost(&back), (depth, text));
    assert!(back == opened, "the reopened document is the one saved");
}

/// #5884: Table Properties supports text wrapping options: "none" (inline) and "around" (floating).
#[test]
fn table_properties_text_wrapping() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    let query0 = run(&mut s, "table.properties", json!({}));
    assert_eq!(query0["wrapping"], "none");
    assert_eq!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().props.float, None);

    // Set wrapping to around.
    run(&mut s, "table.properties", json!({"wrapping": "around"}));
    let query_around = run(&mut s, "table.properties", json!({}));
    assert_eq!(query_around["wrapping"], "around");
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert!(t.props.float.is_some());

    // Undo restores none.
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "none");
    assert_eq!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().props.float, None);

    // Redo restores around.
    run(&mut s, "edit.redo", json!({}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "around");
    assert!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().props.float.is_some());

    // Set wrapping back to none.
    run(&mut s, "table.properties", json!({"wrapping": "none"}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "none");
    assert_eq!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().props.float, None);

    // "wrap" alias also works.
    run(&mut s, "table.properties", json!({"wrap": "around"}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "around");
    run(&mut s, "table.properties", json!({"wrap": "none"}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "none");

    // Both "wrapping" and "wrap" matching succeeds.
    run(&mut s, "table.properties", json!({"wrapping": "around", "wrap": "around"}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "around");
    run(&mut s, "table.properties", json!({"wrapping": "none", "wrap": "none"}));
    assert_eq!(run(&mut s, "table.properties", json!({}))["wrapping"], "none");

    // Conflicting "wrapping" and "wrap" parameters return an error.
    assert!(s.run("table.properties", &json!({"wrapping": "around", "wrap": "none"})).is_err());
    assert!(s.run("table.properties", &json!({"wrapping": "none", "wrap": "around"})).is_err());

    // Invalid wrapping value returns error (unknown strings and non-string types).
    assert!(s.run("table.properties", &json!({"wrapping": "tight"})).is_err());
    assert!(s.run("table.properties", &json!({"wrap": "tight"})).is_err());
    assert!(s.run("table.properties", &json!({"wrapping": 123})).is_err());
    assert!(s.run("table.properties", &json!({"wrap": true})).is_err());
    assert!(s.run("table.properties", &json!({"wrapping": []})).is_err());
    assert!(s.run("table.properties", &json!({"wrap": {}})).is_err());

    // Nested tables cannot wrap text around.
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    let (nested_path, _, _) = s.sel.focus.path.cell().unwrap();
    assert_eq!(nested_path.0.len(), 4, "inside nested table");
    let err = s.run("table.properties", &json!({"wrapping": "around"}));
    assert!(matches!(err, Err(crate::CmdError::Disabled(_))), "nested table text wrapping around rejected");
    // Nested table setting wrapping to none is permitted.
    assert!(s.run("table.properties", &json!({"wrapping": "none"})).is_ok());

    // Non-body tables (e.g. in headers/footers) also cannot wrap text around.
    let hid = s.doc.add_part(
        doc4me_doc::PartKind::Header,
        vec![std::sync::Arc::new(doc4me_doc::Block::Para(doc4me_doc::Paragraph::with_text("header", Default::default())))],
    );
    s.doc.last_section.headers.default = Some(hid);
    s.sel = crate::Selection::caret(s.doc.start_of(doc4me_doc::StoryRef::Part(hid)));
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    let err_header = s.run("table.properties", &json!({"wrapping": "around"}));
    assert!(matches!(err_header, Err(crate::CmdError::Disabled(_))), "header table text wrapping around rejected");
    assert!(s.run("table.properties", &json!({"wrapping": "none"})).is_ok());
}

/// #1433: a custom page size (More Paper Sizes…) sets the section in its orientation, and
/// out-of-range sizes clamp to Word's 0.1"–22" instead of failing or reaching the layout.
#[test]
fn layout_size_takes_a_custom_size_and_clamps_it() {
    let mut s = s();
    let size = |s: &Session| (s.doc.last_section.page_w, s.doc.last_section.page_h);
    run(&mut s, "layout.size", json!({"width": 300.0, "height": 500.0}));
    assert_eq!(size(&s), (300.0, 500.0));
    run(&mut s, "layout.margins", json!({"top": 0.0, "bottom": 0.0, "left": 0.0, "right": 0.0}));
    run(&mut s, "layout.size", json!({"width": 40.0, "height": 5000.0}));
    assert_eq!(size(&s), (40.0, 1584.0), "clamped to 22\"");
    for junk in [
        json!({"width": 1e300, "height": 400.0}),
        json!({"width": "NaN", "height": 400.0}),
        json!({"width": null}),
        json!({}),
        // Clamped to 0.1", still less than the 36 pt of text room the margins need.
        json!({"width": -50.0, "height": 400.0}),
        json!({"width": 1.0, "height": 400.0}),
    ] {
        assert!(s.run("layout.size", &junk).is_err(), "{junk}");
        assert_eq!(size(&s), (40.0, 1584.0), "{junk} leaves the size alone");
    }
    // A landscape section keeps its orientation: the long side goes across.
    run(&mut s, "layout.orientation", json!({"value": "landscape"}));
    run(&mut s, "layout.size", json!({"width": 300.0, "height": 500.0}));
    assert_eq!(size(&s), (500.0, 300.0));
    assert!(s.doc.last_section.landscape);
}

/// #1433: `layout.size` refuses a page its margins don't fit, by the rule `layout.margins` uses
/// (36 pt of text room each way), and changes nothing.
#[test]
fn layout_size_refuses_a_page_its_margins_dont_fit() {
    let mut s = s();
    run(&mut s, "layout.margins", json!({"preset": "normal"}));
    let before = s.doc.last_section.clone();
    for (w, h) in [(100.0, 500.0), (500.0, 100.0), (179.0, 500.0)] {
        let e = s.run("layout.size", &json!({"width": w, "height": h})).unwrap_err().to_string();
        assert!(e.contains("margins don't fit"), "{w}×{h}: {e}");
        assert_eq!(s.doc.last_section, before, "{w}×{h} changes nothing");
    }
    run(&mut s, "layout.size", json!({"width": 180.0, "height": 180.0}));
    assert_eq!((s.doc.last_section.page_w, s.doc.last_section.page_h), (180.0, 180.0), "exactly 36 pt of room is enough");
}

/// A negative margin (or gutter) counts as zero, so it can't offset an oversized one past the
/// text-room check: `layout.margins` refuses and changes nothing.
#[test]
fn layout_margins_negative_cannot_hide_an_oversized_margin() {
    let mut s = s();
    run(&mut s, "layout.margins", json!({"preset": "normal"}));
    let before = s.doc.last_section.clone();
    for v in [json!({"top": 2000, "bottom": -2000}), json!({"left": 2000, "right": -2000}), json!({"left": 600, "right": 0, "gutter": -600})] {
        let e = s.run("layout.margins", &v).unwrap_err().to_string();
        assert!(e.contains("margins leave no room for text"), "{v}: {e}");
        assert_eq!(s.doc.last_section, before, "{v} changes nothing");
    }
}

/// #3639: with the caret in section 2's header, the header and footer commands change section 2.
/// The caret's block index counts the header's paragraphs, and block 0 of the body is in section 1.
#[test]
fn header_and_footer_commands_change_the_section_of_the_header_the_caret_is_in() {
    use doc4me_doc::{Block, Paragraph, PartKind, StoryRef};
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "section 1"}));
    run(&mut s, "layout.break", json!({"kind": "nextPage"}));
    run(&mut s, "text.insert", json!({"text": "section 2"}));
    assert_eq!(s.doc.sections().len(), 2);
    let header = |s: &mut Session, text: &str| {
        s.doc.add_part(PartKind::Header, vec![std::sync::Arc::new(Block::Para(Paragraph::with_text(text, Default::default())))])
    };
    let (h1, h2) = (header(&mut s, "H1"), header(&mut s, "H2"));
    let f1 = s.doc.add_part(PartKind::Footer, vec![std::sync::Arc::new(Block::Para(Paragraph::with_text("F1", Default::default())))]);
    s.doc.section_mut(0).headers.default = Some(h1);
    s.doc.section_mut(0).footers.default = Some(f1);
    s.doc.last_section.headers.default = Some(h2);
    let first = s.doc.sections()[0].1.clone();
    let in_h2 = |s: &mut Session| s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Part(h2)));

    in_h2(&mut s);
    run(&mut s, "hf.position", json!({"header": 50}));
    assert_eq!(s.doc.last_section.header, 50.0);
    in_h2(&mut s);
    run(&mut s, "design.pageBorders", json!({"kind": "box"}));
    assert!(s.doc.last_section.page_borders.is_some());
    // Section 2 has no footer of its own and shows section 1's: Edit Footer opens that one and
    // keeps the link.
    in_h2(&mut s);
    assert_eq!(run(&mut s, "insert.editFooter", json!({}))["story"], f1);
    assert_eq!(s.doc.last_section.footers.default, None, "section 2 stays linked");
    in_h2(&mut s);
    run(&mut s, "insert.footer", json!({"text": "F2"}));
    let f2 = s.doc.last_section.footers.default.expect("section 2 has the new footer");
    assert_eq!(s.doc.plain_text(StoryRef::Part(f2)), "F2");
    in_h2(&mut s);
    assert_eq!(run(&mut s, "insert.editFooter", json!({}))["story"], f2, "Edit Footer opens section 2's footer");
    in_h2(&mut s);
    run(&mut s, "layout.linkToPrevious", json!({}));
    assert_eq!(s.doc.last_section.headers.default, None, "section 2 is linked to section 1");

    assert_eq!(*s.doc.sections()[0].1, first, "section 1 is untouched");
    assert_eq!(s.doc.plain_text(StoryRef::Part(h1)), "H1");

    // Section 2 now shows section 1's header and has its own footer. With the caret in that
    // header on section 2's page, the commands change section 2, not section 1 that owns it.
    let page2 = s.layout().pages.iter().position(|pg| pg.section == 1).expect("section 2 has a page");
    assert_eq!(s.layout().pages[page2].header_story, Some(h1));
    let in_h1 = |s: &mut Session, page: usize| {
        s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Part(h1)));
        s.page_hint = page;
    };
    in_h1(&mut s, page2);
    assert_eq!(run(&mut s, "insert.editFooter", json!({}))["story"], f2, "Edit Footer opens the footer section 2 shows");
    in_h1(&mut s, page2);
    run(&mut s, "hf.position", json!({"header": 40}));
    assert_eq!(s.doc.last_section.header, 40.0);
    assert_eq!(*s.doc.sections()[0].1, first, "section 1 is untouched");
    // On section 1's own page the same header is section 1's.
    in_h1(&mut s, 0);
    assert_eq!(run(&mut s, "insert.editFooter", json!({}))["story"], f1);
    in_h1(&mut s, 0);
    run(&mut s, "hf.position", json!({"header": 30}));
    assert_eq!(s.doc.sections()[0].1.header, 30.0);
    assert_eq!(s.doc.last_section.header, 40.0);
}

#[test]
fn document_text_drops_tracked_deletions() {
    // #866: document.text (MCP get_text) omits tracked deletions; plain_text still includes them.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Signed by Alice Smith, Partner."}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "Alice Smith, Partner"}));
    run(&mut s, "text.insert", json!({"text": "Bob Jones, Director"}));
    assert_eq!(text(&s), "Signed by Bob Jones, DirectorAlice Smith, Partner.");
    assert_eq!(run(&mut s, "document.text", json!({}))["text"], "Signed by Bob Jones, Director.");
}

#[test]
fn tracked_forward_delete_steps_over_retained_characters() {
    let original = "Ha\u{301}rbór";
    for markup in ["allMarkup", "noMarkup"] {
        let mut s = Session::new(doc4me_doc::Document::from_text(original));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, "review.markup", json!({"value": markup}));
        run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 1}}));

        // The first Delete consumes the whole combining sequence, and each further Delete
        // proceeds to the next character even though the marked text stays in the document.
        for (before_caret, visible) in [("Ha\u{301}", "Hrbór"), ("Ha\u{301}r", "Hbór"), ("Ha\u{301}rb", "Hór")] {
            run(&mut s, "text.delete", json!({}));
            assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, before_caret.len())), "{markup}");
            assert_eq!(text(&s), original, "{markup}");
            assert_eq!(run(&mut s, "document.text", json!({}))["text"], visible, "{markup}");
        }

        let deleted = s.doc.clone();
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, "Ha\u{301}r".len())));
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], "Hbór");
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, "Ha\u{301}rb".len())));
        assert_eq!(s.doc, deleted);
    }
}

#[test]
fn tracked_forward_delete_advances_only_over_the_part_of_a_cluster_that_stays() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Hab"));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 2}}));
    run(&mut s, "text.insert", json!({"text": "\u{301}x"}));
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 1}}));

    // The inserted accent is part of the original a's cluster. Deleting that cluster marks a,
    // removes the current author's accent, and leaves the caret before the author's x.
    for (offset, stored, visible) in [(2, "Haxb", "Hxb"), (2, "Hab", "Hb"), (3, "Hab", "H")] {
        run(&mut s, "text.delete", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, offset)));
        assert_eq!(text(&s), stored);
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], visible);
    }
}

#[test]
fn tracked_forward_word_delete_advances_past_retained_words() {
    let original = "café beta gamma";
    for markup in ["allMarkup", "noMarkup"] {
        let mut s = Session::new(doc4me_doc::Document::from_text(original));
        run(&mut s, "review.trackChanges", json!({"value": true}));
        run(&mut s, "review.markup", json!({"value": markup}));

        // Ana already deleted the first word and its trailing space. Ben's first Ctrl+Delete
        // must step over that all-deleted range; his next one must reach and delete "beta".
        s.author = "Ana".into();
        let first_word_end = "café ".len();
        s.sel = crate::Selection { anchor: Pos::body(0, 0), focus: Pos::body(0, first_word_end) };
        run(&mut s, "text.delete", json!({}));
        s.author = "Ben".into();
        s.sel = crate::Selection::caret(Pos::body(0, 0));

        run(&mut s, "text.deleteWordForward", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, first_word_end)), "{markup}");
        assert_eq!(text(&s), original, "{markup}");
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], "beta gamma", "{markup}");

        let second_word_end = "café beta ".len();
        run(&mut s, "text.deleteWordForward", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, second_word_end)), "{markup}");
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], "gamma", "{markup}");

        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, first_word_end)), "{markup}");
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], "beta gamma", "{markup}");
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, second_word_end)), "{markup}");
        assert_eq!(run(&mut s, "document.text", json!({}))["text"], "gamma", "{markup}");
    }
}

#[test]
fn tracked_forward_word_delete_counts_retained_unicode_but_not_own_insertions() {
    let mut s = Session::new(doc4me_doc::Document::from_text("café next"));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    s.author = "Ana".into();
    run(&mut s, "caret.set", json!({"pos": {"block": 0, "off": 3}}));
    run(&mut s, "text.insert", json!({"text": "x"}));
    s.sel = crate::Selection::caret(Pos::body(0, 0));

    // The inserted x is removed, while the original Unicode word and its space remain marked.
    run(&mut s, "text.deleteWordForward", json!({}));
    assert_eq!(text(&s), "café next");
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, "café ".len())));
    assert_eq!(run(&mut s, "document.text", json!({}))["text"], "next");
    let para = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(para.text, "café next");
    assert!(para.run_ranges().any(|(range, props)| props.del.is_some() && para.text[range].contains("café")));

    run(&mut s, "text.deleteWordForward", json!({}));
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, "café next".len())));
    assert_eq!(run(&mut s, "document.text", json!({}))["text"], "");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.sel, crate::Selection::caret(Pos::body(0, "café ".len())));
    assert_eq!(run(&mut s, "document.text", json!({}))["text"], "next");
}

#[test]
fn horizontal_caret_skips_hidden_tracked_deletions() {
    let mut s = s();
    let text = "Aé🧪ZUVΩT";
    let before = Pos::body(0, "A".len());
    let between = Pos::body(0, "Aé".len());
    let after = Pos::body(0, "Aé🧪".len());
    let far_start = Pos::body(0, "Aé🧪ZUV".len());
    let far_end = Pos::body(0, "Aé🧪ZUVΩ".len());
    run(&mut s, "document.setText", json!({"text": text}));
    // Keep the adjacent deleted characters in separate formatting runs.
    s.doc.format_range(&before, &between, &|c| c.bold = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "é🧪"}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "Ω"}));
    run(&mut s, "text.delete", json!({}));
    assert_eq!(s.doc.para_at(&before).unwrap().deleted_ranges(), [before.off..between.off, between.off..after.off, far_start.off..far_end.off]);

    s.sel = crate::Selection::caret(before.clone());
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé".len()), "visible markup still has ordinary caret stops");

    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    s.sel = crate::Selection::caret(before.clone());
    run(&mut s, "caret.right", json!({"extend": true}));
    assert_eq!(s.sel.anchor, before);
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪Z".len()), "Right crosses the next visible character in one step");

    s.sel = crate::Selection::caret(after);
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Left crosses the previous visible character in one step");
    assert!(s.sel.is_collapsed());

    s.sel = crate::Selection::caret(Pos::body(0, "Aé🧪Z".len()));
    run(&mut s, "caret.right", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪ZU".len()), "a distant deletion does not change a visible stop");
    s.sel = crate::Selection::caret(far_end);
    run(&mut s, "caret.left", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "Aé🧪ZU".len()), "Left also skips the later deletion");
}

#[test]
fn word_caret_skips_hidden_tracked_deletions() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "one two three"}));
    let two_start = Pos::body(0, "one ".len());
    let two_mid = Pos::body(0, "one tw".len());
    let three_start = Pos::body(0, "one two ".len());
    let end = Pos::body(0, "one two three".len());
    // Keep the deleted word split across two formatting runs.
    s.doc.format_range(&two_start, &two_mid, &|c| c.bold = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "two "}));
    run(&mut s, "text.delete", json!({}));

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, two_start, "visible markup still stops at the deleted word");

    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({"extend": true}));
    assert_eq!(s.sel.anchor, Pos::body(0, 0));
    assert_eq!(s.sel.focus, three_start, "Ctrl+Right skips the hidden deleted word in one press");

    s.sel = crate::Selection::caret(two_start.clone());
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, end, "Ctrl+Right from the hidden start moves across the next visible word");

    s.sel = crate::Selection::caret(end.clone());
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, three_start);
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Ctrl+Left skips the hidden deleted word in one press");

    s.sel = crate::Selection::caret(two_start);
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0));

    // A deleted space between two visible word fragments joins them into one visible word.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "foot ball next"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": " "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));
    let next_start = Pos::body(0, "foot ball ".len());
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, next_start, "Ctrl+Right crosses a hidden deleted space inside a word");
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, 0), "Ctrl+Left crosses back over the joined word");

    // Trailing and leading hidden deletions step to the neighbouring paragraph once no visible text remains.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "alpha beta\ngamma delta"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "beta"}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "gamma "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "alpha ".len()));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, 0), "Ctrl+Right before a trailing deletion crosses to the next paragraph");

    s.sel = crate::Selection::caret(Pos::body(1, "gamma delta".len()));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, "gamma ".len()));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(0, "alpha beta".len()), "Ctrl+Left after a leading deletion crosses to the previous paragraph");

    // Multi-run paragraph with separately formatted words, a far-away deletion, and adjacent deleted runs.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "alpha beta gamma delta epsilon zeta"}));
    for word in ["alpha", "gamma", "epsilon"] {
        run(&mut s, "select.text", json!({"text": word}));
        run(&mut s, "format.bold", json!({}));
    }
    let beta_mid = Pos::body(0, "alpha be".len());
    let gamma_start = Pos::body(0, "alpha beta ".len());
    s.doc.format_range(&Pos::body(0, "alpha ".len()), &beta_mid, &|c| c.italic = Some(true)).unwrap();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.text", json!({"text": "beta "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "select.text", json!({"text": "epsilon "}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    let expected_right = [
        Pos::body(0, "alpha beta ".len()),
        Pos::body(0, "alpha beta gamma ".len()),
        Pos::body(0, "alpha beta gamma delta epsilon ".len()),
        Pos::body(0, "alpha beta gamma delta epsilon zeta".len()),
    ];
    s.sel = crate::Selection::caret(Pos::body(0, 0));
    for expected in &expected_right {
        run(&mut s, "caret.wordRight", json!({}));
        assert_eq!(s.sel.focus, *expected, "Ctrl+Right keeps the same visible word stops across formatted runs and far-away/adjacent deletions");
    }

    let expected_left =
        [Pos::body(0, "alpha beta gamma delta epsilon ".len()), Pos::body(0, "alpha beta gamma ".len()), gamma_start, Pos::body(0, 0)];
    for expected in &expected_left {
        run(&mut s, "caret.wordLeft", json!({}));
        assert_eq!(s.sel.focus, *expected, "Ctrl+Left keeps the same visible word stops across formatted runs and far-away/adjacent deletions");
    }

    // Word boundaries at paragraph edges preserve step_to_neighbor (do not skip a wholly deleted neighbor paragraph).
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "AB\nCD\nEF"}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 1), "focus": Pos::body(2, 1)}));
    run(&mut s, "text.delete", json!({}));
    run(&mut s, "review.markup", json!({"value": "noMarkup"}));

    s.sel = crate::Selection::caret(Pos::body(0, 1));
    run(&mut s, "caret.wordRight", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, 0), "Ctrl+Right at paragraph edge uses step_to_neighbor(skip_deleted=false)");
    s.sel = crate::Selection::caret(Pos::body(2, 1));
    run(&mut s, "caret.wordLeft", json!({}));
    assert_eq!(s.sel.focus, Pos::body(1, "CD".len()), "Ctrl+Left at paragraph edge uses step_to_neighbor(skip_deleted=false)");
}

/// Output (PDF, print) shows a table of contents' page numbers where the headings now are, as
/// Word fills its `PAGEREF`s in when it prints or exports; the editor shows them as stored until
/// the table is updated, and the document keeps them.
#[test]
fn output_shows_toc_page_numbers_where_the_headings_are() {
    let mut s = s();
    run(&mut s, "references.toc", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    for name in ["Alpha", "Bravo"] {
        run(&mut s, "text.pageBreak", json!({}));
        run(&mut s, "text.insert", json!({"text": name}));
        run(&mut s, "para.heading1", json!({}));
        run(&mut s, "text.newParagraph", json!({}));
    }
    run(&mut s, "references.updateToc", json!({}));
    // Another page before Alpha moves the headings to pages 3 and 4.
    let alpha = s
        .doc
        .body
        .iter()
        .position(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("Heading1") && p.text.contains("Alpha")))
        .unwrap();
    s.sel = crate::Selection::caret(Pos::body(alpha, 0));
    run(&mut s, "text.pageBreak", json!({}));
    let toc_numbers = |l: &doc4me_layout::DocLayout| -> Vec<String> {
        l.pages[0]
            .items
            .iter()
            .flat_map(|it| match it {
                doc4me_layout::Placed::Lines { para, .. } => para.shown.iter().map(|s| s.1.clone()).collect(),
                _ => vec![],
            })
            .collect()
    };
    assert_eq!(s.export_layout().pages.len(), 4);
    assert_eq!(toc_numbers(&s.layout()), ["2", "3"]);
    assert_eq!(toc_numbers(&s.export_layout()), ["3", "4"]);
    assert!(text(&s).contains("Alpha\t2"), "the document keeps the stored numbers");
    // A page image is laid out as the print job is: it shows the same numbers.
    let png = crate::io_ext::render_png(&s.doc, 0, 1.0, &Default::default()).unwrap();
    let printed = doc4me_render::render_page(&s.doc, &s.export_layout().pages[0], 1.0, &Default::default()).to_png();
    assert!(png == printed, "the page image and the printed page differ");
}

/// Headings numbered through a list carry their numbers, and the level's separator, into the
/// TOC entries.
#[test]
fn toc_entries_carry_heading_numbers() {
    let mut s = s();
    run(&mut s, "references.toc", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    for name in ["Alpha", "Bravo"] {
        run(&mut s, "text.pageBreak", json!({}));
        run(&mut s, "text.insert", json!({"text": name}));
        run(&mut s, "para.heading1", json!({}));
        run(&mut s, "text.newParagraph", json!({}));
    }
    let num = Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b)
            && p.props.style.as_deref() == Some("Heading1")
        {
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    let t = text(&s);
    assert!(t.contains("1.\tAlpha\t2") && t.contains("2.\tBravo\t3"), "{t}");
}

/// A TOC of numbered headings (`1.`…`10.`, `1.1`) builds and updates.
fn numbered_toc(styles: impl FnOnce(&mut doc4me_doc::StyleSheet)) -> Session {
    let mut s = s();
    styles(Arc::make_mut(&mut s.doc.styles));
    run(&mut s, "references.toc", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    for (k, name) in ["One", "Section", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten"].iter().enumerate() {
        run(&mut s, "text.insert", json!({"text": name}));
        run(&mut s, if k == 1 { "para.heading2" } else { "para.heading1" }, json!({}));
        run(&mut s, "text.newParagraph", json!({}));
    }
    let num = Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b) {
            let level = match p.props.style.as_deref() {
                Some("Heading1") => 0,
                Some("Heading2") => 1,
                _ => continue,
            };
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level });
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    s
}

/// The TOC entries (body index, paragraph) of a session.
fn toc_entries(s: &Session) -> Vec<(usize, doc4me_doc::Paragraph)> {
    s.doc
        .body
        .iter()
        .enumerate()
        .filter_map(|(i, b)| Some((i, b.as_para()?)))
        .filter(|(_, p)| p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading"))
        .map(|(i, p)| (i, p.clone()))
        .collect()
}

#[test]
fn toc_number_tab_follows_the_number() {
    use doc4me_doc::props::{TabAlign, TabLeader, TabStop};
    // Each entry's title starts 11 pt past its number (`exact`) or at least past it, and its page
    // number is on the title's line at the right margin.
    fn check(s: &mut Session, when: &str, exact: impl Fn(&str) -> bool) {
        let margin = s.doc.sections()[0].1.margin_left;
        let width = s.doc.sections()[0].1.text_width();
        let entries = toc_entries(s);
        assert_eq!(entries.len(), 11, "{}", text(s));
        assert!(entries.iter().any(|(_, p)| p.text.starts_with("10.\t")) && entries.iter().any(|(_, p)| p.props.style.as_deref() == Some("TOC2")));
        let l = s.layout();
        for (i, p) in entries {
            let tab = p.text.find('\t').unwrap();
            let number = l.caret(&Pos::body(i, tab)).unwrap();
            let title = l.caret(&Pos::body(i, tab + 1)).unwrap();
            let page = l.caret(&Pos::body(i, p.text.rfind('\t').unwrap() + 1)).unwrap();
            let gap = title.x - number.x;
            assert!(gap > 1.0 && gap < 11.5 && (!exact(&p.text) || gap > 10.5), "{when}, {:?}: title {gap} pt past the number", p.plain_text());
            assert!(page.top == title.top && page.x > margin + width - 30.0, "{when}, {:?}: page number at {page:?}", p.plain_text());
        }
    }
    let mut s = numbered_toc(|_| {});
    check(&mut s, "built", |_| true);
    // An update reuses the level's first stop, which a wider number ("2." in a font with
    // proportional digits, "10.") still fits: only that first entry, and the level-2 entries with
    // stops of their own, get the full 11 pt.
    let own_stop = |t: &str| t.starts_with("1.\t") || t.starts_with("a.\t");
    run(&mut s, "references.updateToc", json!({}));
    check(&mut s, "updated", own_stop);
    // A hanging indent the number ends past, and a style stop before the number's end, don't
    // serve the number's tab.
    let mut s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.para.indent_left = Some(4.0);
        toc1.para.indent_first = Some(-4.0);
        st.get_mut("TOC2").unwrap().para.tabs = Some(vec![TabStop { pos: 5.0, align: TabAlign::Left, leader: TabLeader::None }]);
    });
    check(&mut s, "short hanging indent, early style stop", |_| true);
    // The number measured at its character scale and spacing, as layout draws it.
    let mut s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.chr.scale = Some(200.0);
        toc1.chr.spacing = Some(3.0);
    });
    check(&mut s, "scaled and spaced number", |_| true);
    // A style stop a cached Clear removes doesn't serve the tab either.
    let mut s = numbered_toc(|_| {});
    let left = |pos| TabStop { pos, align: TabAlign::Left, leader: TabLeader::None };
    Arc::make_mut(&mut s.doc.styles).get_mut("TOC2").unwrap().para.tabs = Some(vec![left(60.0)]);
    for b in s.doc.body.iter_mut() {
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b)
            && p.props.style.as_deref() == Some("TOC2")
        {
            p.props.tabs = Some(vec![left(13.0), TabStop { pos: 60.0, align: TabAlign::Clear, leader: TabLeader::None }]);
        }
    }
    run(&mut s, "references.updateToc", json!({}));
    check(&mut s, "style stop cleared", own_stop);
    // A hanging indent past the number, and a style stop of its own, do: no stop is added.
    let own = TabStop { pos: 60.0, align: TabAlign::Left, leader: TabLeader::None };
    let s = numbered_toc(|st| {
        let toc1 = st.get_mut("TOC1").unwrap();
        toc1.para.indent_left = Some(30.0);
        toc1.para.indent_first = Some(-30.0);
        st.get_mut("TOC2").unwrap().para.tabs = Some(vec![own]);
    });
    for (_, p) in toc_entries(&s) {
        let lefts: Vec<f32> = p.props.tabs.iter().flatten().filter(|t| t.align == TabAlign::Left).map(|t| t.pos).collect();
        assert!(lefts.is_empty() || lefts == [own.pos], "{:?}: inferred left stops {lefts:?}", p.plain_text());
    }
}

/// Large parameters must return and lay out within a generous wall-clock budget, so a regression
/// that loops or allocates without a cap fails here with its command id.
#[test]
fn hostile_large_params_stay_bounded() {
    const BUDGET: Duration = Duration::from_secs(5);
    let reg = cmd::registry();
    // 1 MiB makes an uncapped copy or a quadratic scan visible without making the test itself
    // expensive; the counts are large enough that an uncapped loop takes seconds.
    let big = "x".repeat(1 << 20);
    let mut deep = json!([]);
    for _ in 0..64 {
        deep = json!([deep]);
    }
    let junk = [
        json!({
            "text": big, "name": big, "label": big, "find": big, "replace": big,
            "title": big, "author": big, "path": big,
        }),
        json!({
            "count": 1_000_000_000u64, "copies": 1_000_000_000u64, "times": 1_000_000_000u64,
            "cols": 1_000_000_000u64, "rows": 1_000_000_000u64, "level": 1_000_000_000u64,
            "page": 1_000_000_000u64, "from": 1_000_000_000u64, "to": 1_000_000_000u64,
            "id": 1_000_000_000u64,
        }),
        json!({"width": 3e38, "height": 3e38, "top": -3e38, "left": 3e38}),
        json!({"path": deep}),
    ];
    for spec in reg.all() {
        if spec.id.starts_with("file.") || spec.id == "insert.picture" || spec.id == "insert.textFromFile" {
            continue;
        }
        for j in &junk {
            let mut s = Session::new(crate::sample::sample_document());
            assert_ne!(s.read_aloud.backend, crate::speech::Backend::System, "tests must never start real speech");
            let start = Instant::now();
            let r = s.run(spec.id, j);
            let elapsed = start.elapsed();
            assert!(!caught_panic(&reg, &r), "{} panicked on large params: {r:?}", spec.id);
            assert_within_budget(spec.id, elapsed, BUDGET);
            // Laying the result out is not part of the command's budget; the layout tests
            // cover long text separately. It still runs so a bad parameter reaches the layout.
            s.clamp_selection();
            let _ = s.layout();
        }
    }
}

fn assert_within_budget(id: &str, elapsed: Duration, budget: Duration) {
    assert!(elapsed <= budget, "{id} took {elapsed:?} (budget {budget:?})");
}

/// A panic that `Session::run`'s guard turned into an error, in a command or one it ran: still a
/// crash path. Only the guard's own `"{id} panicked: "` counts, not an error that echoes
/// those words.
fn caught_panic(reg: &crate::Registry, r: &Result<serde_json::Value, crate::CmdError>) -> bool {
    matches!(r, Err(crate::CmdError::Failed(m)) if m.split_once(" panicked: ").is_some_and(|(id, _)| reg.get(id).is_some()))
}

/// #9928: the inspector's text leaves a paragraph's objects out, and positions count them. Each
/// object's offset says where the text between them is.
#[test]
fn inspect_gives_each_object_its_offset() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "An Intro here"}));
    run(&mut s, "select.text", json!({"text": "Intro"}));
    run(&mut s, "insert.bookmark", json!({"name": "mark"}));
    let r = run(&mut s, "document.inspect", json!({}));
    let para = &r["blocks"][0];
    assert_eq!(para["text"], "An Intro here");
    let offs: Vec<u64> = para["objects"].as_array().unwrap().iter().map(|o| o["off"].as_u64().unwrap()).collect();
    assert_eq!(offs.len(), 2, "{para}");
    assert_eq!(para["objects"][0]["type"], "bookmarkStart");
    // From the first object's end to the second object is the bookmarked text.
    let obj = doc4me_doc::para::OBJ.len_utf8() as u64;
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": offs[0] + obj}}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": offs[1]}, "extend": true}));
    assert_eq!(s.selected_text(), "Intro");
    assert!(para["len"].as_u64().unwrap() > "An Intro here".len() as u64);

    // #9936 review: `text` has what an object shows (a caption's number), and non-ASCII text
    // counts in bytes. `textAt`/`textLen` say where that is in `text`; `off` where it is to select.
    let mut c = Session::new(doc4me_doc::Document::new());
    run(&mut c, "document.setText", json!({"text": "Body"}));
    run(&mut c, "references.caption", json!({"label": "Table", "text": "été"}));
    let r = run(&mut c, "document.inspect", json!({}));
    let (i, para) = r["blocks"].as_array().unwrap().iter().enumerate().find(|(_, b)| b["style"] == "Caption").expect("the caption");
    let text = para["text"].as_str().unwrap();
    let field = para["objects"].as_array().unwrap().iter().find(|o| o["type"] == "field").expect("the number's field");
    let (off, at, len) = (field["off"].as_u64().unwrap(), field["textAt"].as_u64().unwrap() as usize, field["textLen"].as_u64().unwrap() as usize);
    assert_eq!(&text[at..at + len], field["result"].as_str().unwrap(), "{para}");
    assert!(len > 0);
    run(&mut c, "caret.set", json!({"pos": {"story": "body", "path": [i], "off": off + obj}}));
    run(&mut c, "caret.set", json!({"pos": {"story": "body", "path": [i], "off": para["len"]}, "extend": true}));
    assert_eq!(c.selected_text(), &text[at + len..], "the text after the field");
    assert!(text.ends_with("été"));
}

#[test]
fn case_and_clearing_commands_on_a_selected_text_box_work_on_its_text() {
    // Word, with a text box selected as an object: Change Case, Clear All Formatting and Reset
    // Character Formatting work on the box's text and leave the body text around it alone.
    let boxed = |s: &mut Session| {
        run(s, "text.insert", json!({"text": "Before "}));
        run(s, "format.bold", json!({"value": true}));
        run(s, "text.insert", json!({"text": "body"}));
        run(s, "caret.set", json!({"pos": Pos::body(0, "Before ".len())}));
        let id = run(s, "insert.textBox", json!({"text": "box text"}))["story"].as_u64().unwrap() as u32;
        run(s, "select.all", json!({}));
        run(s, "format.italic", json!({"value": true}));
        run(s, "select.range", json!({"anchor": Pos::body(0, "Before ".len()), "focus": Pos::body(0, "Before \u{FFFC}".len())}));
        StoryRef::Part(id)
    };
    let body_bold = |s: &Session| s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().run_ranges().any(|(_, c)| c.bold == Some(true));

    let mut cased = s();
    let id = boxed(&mut cased);
    run(&mut cased, "format.changeCase", json!({"mode": "upper"}));
    assert_eq!(cased.doc.plain_text(id), "BOX TEXT");
    assert_eq!(cased.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).map(|p| p.text.as_str()), Some("Before \u{FFFC}body"));
    assert!(crate::cmd::objects::object_selection(&cased).is_some(), "the box stays selected");

    for cmd in ["format.clear", "format.resetChar"] {
        let mut cleared = s();
        let id = boxed(&mut cleared);
        run(&mut cleared, cmd, json!({}));
        let p = cleared.doc.para(id, &doc4me_doc::Path::top(0)).unwrap();
        assert!(p.run_ranges().all(|(_, c)| c.italic.is_none()), "{cmd} clears the box's text");
        assert!(body_bold(&cleared), "{cmd} leaves the body text's formatting");
        assert!(crate::cmd::objects::object_selection(&cleared).is_some(), "the box stays selected");
    }

    // An empty box: Bold reads (and sets) its paragraph mark, not the anchor's run around it.
    let mut empty = s();
    run(&mut empty, "format.bold", json!({"value": true}));
    run(&mut empty, "text.insert", json!({"text": "Bold body "}));
    let id = run(&mut empty, "insert.textBox", json!({}))["story"].as_u64().unwrap() as u32;
    let anchor = empty.doc.text_box_anchor(id).unwrap();
    run(&mut empty, "select.range", json!({"anchor": Pos { off: anchor.off - "\u{FFFC}".len(), ..anchor.clone() }, "focus": anchor}));
    run(&mut empty, "format.bold", json!({}));
    let mark = &empty.doc.para(StoryRef::Part(id), &doc4me_doc::Path::top(0)).unwrap().mark;
    assert_eq!(mark.bold, Some(true), "the empty box wasn't bold, so Bold turns it on");
}

#[test]
fn a_selected_text_box_shows_its_own_paragraph_style() {
    // Word, with a text box selected as an object, shows the style of the box's text, not of the
    // body paragraph the box is anchored in, as it does for its font.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Body "}));
    let id = run(&mut s, "insert.textBox", json!({"text": "Title"}))["story"].as_u64().unwrap() as u32;
    run(&mut s, "para.style", json!({"style": "Heading 1"}));
    let inside = run(&mut s, "format.state", json!({}));
    let anchor = s.doc.text_box_anchor(id).unwrap();
    run(&mut s, "select.range", json!({"anchor": Pos { off: anchor.off - "\u{FFFC}".len(), ..anchor.clone() }, "focus": anchor}));
    let selected = run(&mut s, "format.state", json!({}));
    assert_ne!(inside["style"], json!("Normal"), "the box's paragraph has a style of its own: {inside}");
    assert_eq!((&selected["style"], &selected["styleName"]), (&inside["style"], &inside["styleName"]));
}

#[test]
fn commands_after_the_largest_ids_take_free_ones() {
    // A file can carry any ids, 0 and u32::MAX included: comments, notes, boxes and lists the
    // commands add take free ids, without overflowing or replacing what has the id they wrap to.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Some words here"}));
    for id in [0, u32::MAX] {
        let blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::new())];
        s.doc.parts.insert(id, doc4me_doc::Part { kind: doc4me_doc::PartKind::Comment, blocks, ..Default::default() });
        s.doc.comments.insert(id, doc4me_doc::Comment { part: id, ..Default::default() });
    }
    Arc::make_mut(&mut s.doc.numbering).add_list(doc4me_doc::ListKind::Bullet);
    Arc::make_mut(&mut s.doc.numbering).abstracts[0].id = u32::MAX;
    Arc::make_mut(&mut s.doc.numbering).nums[0].id = u32::MAX;
    Arc::make_mut(&mut s.doc.numbering).nums[0].abstract_id = u32::MAX;
    let before = s.doc.clone();
    assert_eq!(run(&mut s, "review.newComment", json!({"text": "new"})), json!({"id": 1, "story": 1}));
    assert_eq!(run(&mut s, "review.reply", json!({"id": 0, "text": "re"})), json!({"id": 2}));
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(run(&mut s, "list.define", json!({"levels": []}))["num"], 2);
    assert_eq!(run(&mut s, "references.footnote", json!({"text": "note"}))["id"], 3);
    for id in ["insert.wordArt", "insert.textBox"] {
        run(&mut s, "caret.set", json!({"pos": Pos::body(0, 0)}));
        run(&mut s, id, json!({"text": "Box"}));
    }
    assert_eq!((s.doc.parts.len(), s.doc.comments.len()), (before.parts.len() + 5, 4));
    assert!(before.parts.iter().all(|(k, p)| s.doc.parts.get(k) == Some(p)));
    assert!(before.comments.iter().all(|(k, c)| s.doc.comments.get(k) == Some(c)));
    let n = &s.doc.numbering;
    assert!(before.numbering.nums.iter().all(|x| n.nums.contains(x)) && before.numbering.abstracts.iter().all(|a| n.abstracts.contains(a)));
    let unique = |ids: Vec<u32>| ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len();
    assert!(unique(n.nums.iter().map(|x| x.id).collect()) && unique(n.abstracts.iter().map(|a| a.id).collect()), "{n:?}");
    assert_eq!(n.nums.len(), 3);
}

/// Copying and pasting a selected custom text box duplicates its dimensions, styling, and text
/// while giving the copy an independent story ID.
#[test]
fn copy_and_paste_selected_custom_text_box_duplicates_dimensions_styling_and_text() {
    let mut s = s();
    let id = run(
        &mut s,
        "insert.textBox",
        json!({
            "text": "Custom content",
            "width": 180.0,
            "height": 90.0
        }),
    )["story"]
        .as_u64()
        .unwrap() as u32;

    // Apply custom styling (fill and outline).
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)}));
    run(&mut s, "shape.fill", json!({"color": "FFEEDD"}));
    run(&mut s, "shape.outline", json!({"color": "112233", "width": 2.5}));

    let para = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let orig_obj = para.objects[0].clone();
    let doc4me_doc::InlineObject::Shape { w, h, stroke_width, fill, stroke, .. } = &orig_obj else { panic!("not a shape") };
    assert_eq!((*w, *h), (180.0, 90.0));
    assert_eq!(*stroke_width, 2.5);
    assert!(fill.is_some());
    assert!(stroke.is_some());

    // Copy selected custom text box (non-collapsed, object_selection, #5785, #5859).
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 0), "focus": Pos::body(0, 3)}));
    assert!(crate::cmd::objects::object_selection(&s).is_some());
    let copy_res = run(&mut s, "edit.copy", json!({}));
    assert_eq!(copy_res["text"], "Custom content");
    assert_eq!(s.clipboard_text, "Custom content");
    assert!(s.clipboard.is_some());

    // Move caret after original and paste.
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 3)}));
    run(&mut s, "edit.paste", json!({}));

    let para = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(para.objects.len(), 2);
    let pasted = &para.objects[1];

    let doc4me_doc::InlineObject::Shape { w: pw, h: ph, stroke_width: psw, fill: pfill, stroke: pstroke, story: pstory, .. } = pasted else {
        panic!("pasted not a shape");
    };

    assert_eq!((*pw, *ph), (180.0, 90.0), "dimensions duplicated");
    assert_eq!(*psw, 2.5, "stroke width duplicated");
    assert_eq!(pfill, fill, "fill duplicated");
    assert_eq!(pstroke, stroke, "stroke duplicated");
    assert!(pstory.is_some());
    assert_ne!(pstory.unwrap(), id, "independent story ID");
    assert_eq!(s.doc.plain_text(StoryRef::Part(pstory.unwrap())), "Custom content", "inner text duplicated");

    // Cut the pasted text box by selecting it (non-collapsed, object_selection).
    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 3), "focus": Pos::body(0, 6)}));
    assert!(crate::cmd::objects::object_selection(&s).is_some());
    let cut_res = run(&mut s, "edit.cut", json!({}));
    assert_eq!(cut_res["text"], "Custom content");

    let para = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(para.objects.len(), 1);
    assert_eq!(para.objects[0].text_box(), Some(id));

    // Paste it back.
    run(&mut s, "edit.paste", json!({}));
    let para = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(para.objects.len(), 2);

    // Copy and paste a shape without text.
    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 6)}));
    run(&mut s, "insert.shape", json!({"kind": "star", "width": 64.0, "height": 48.0}));
    run(&mut s, "shape.fill", json!({"color": "00FF00"}));

    run(&mut s, "select.range", json!({"anchor": Pos::body(0, 6), "focus": Pos::body(0, 9)}));
    run(&mut s, "edit.copy", json!({}));
    assert!(s.clipboard.is_some());

    run(&mut s, "caret.set", json!({"pos": Pos::body(0, 9)}));
    run(&mut s, "edit.paste", json!({}));

    let para = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(para.objects.len(), 4);
    let star_copy = &para.objects[3];
    let doc4me_doc::InlineObject::Shape { kind, w, h, fill, .. } = star_copy else { panic!("not a shape") };
    assert_eq!(*kind, doc4me_doc::para::ShapeKind::Star);
    assert_eq!((*w, *h), (64.0, 48.0));
    assert!(fill.is_some());
}

/// File › Info, the status bar and Word Count give one number for one document (#11941).
#[test]
fn file_info_counts_the_words_word_count_does() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "one two"}));
    run(&mut s, "references.footnote", json!({"text": "three four five"}));
    for (notes, words) in [(true, 5), (false, 2)] {
        let counted = run(&mut s, "review.wordCount", json!({"includeTextBoxes": notes}))["words"].as_u64();
        assert_eq!(counted, Some(words));
        for command in ["file.info", "document.inspect"] {
            assert_eq!(run(&mut s, command, json!({}))["words"].as_u64(), counted, "{command}, notes counted: {notes}");
        }
        assert_eq!(s.word_count() as u64, words);
    }
}

#[test]
fn word_count_includes_numbered_list_labels_in_words_but_not_characters() {
    let mut d = doc4me_doc::Document::new();
    let num_id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let mut p = doc4me_doc::Paragraph::with_text("Apple", doc4me_doc::CharProps::default());
    p.props.numbering = Some(doc4me_doc::props::NumRef { num: num_id, level: 0 });
    d.body = vec![std::sync::Arc::new(doc4me_doc::Block::Para(p))];
    let mut s = Session::new(d);

    let v = run(&mut s, "review.wordCount", json!({}));
    // Generated label "1." + "Apple" = 2 words.
    assert_eq!(v["words"].as_u64(), Some(2));
    assert_eq!(s.word_count(), 2);
    // Generated list label "1." is formatting metadata and not run characters,
    // so Word excludes it from character counts: "Apple" has 5 characters.
    assert_eq!(v["characters"].as_u64(), Some(5));
    assert_eq!(v["charactersWithSpaces"].as_u64(), Some(5));
}

/// #2376: a note.txt opened and saved stayed unsaved, so closing asked to save it forever. Saving
/// the document's own file is a save in any format; Save As to plain text elsewhere is a copy.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn saving_a_text_file_over_itself_saves_the_document() {
    let dir = std::env::temp_dir().join(format!("doc4me-engine-own-txt-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in ["note.txt", "note.md"] {
        let path = dir.join(name);
        std::fs::write(&path, b"").unwrap();
        let mut s = s();
        run(&mut s, "file.open", json!({"path": path.to_string_lossy()}));
        run(&mut s, "text.insert", json!({"text": "Hello"}));
        assert!(s.dirty);
        assert_eq!(run(&mut s, "file.save", json!({}))["saved"], true);
        assert!(!s.dirty, "{name}: saved over itself");
        assert!(std::fs::read_to_string(&path).unwrap().contains("Hello"), "{name}: written");

        // Saving the same file by name is the same save.
        run(&mut s, "text.insert", json!({"text": " again"}));
        run(&mut s, "file.save", json!({"path": path.to_string_lossy()}));
        assert!(!s.dirty, "{name}: saved by its own path");

        // Plain text somewhere else is still a copy: the document keeps its file and its changes.
        // (Markdown saved as Markdown moves there: see the test below.)
        run(&mut s, "text.insert", json!({"text": "!"}));
        let copy = dir.join(format!("copy-{name}"));
        run(&mut s, "file.saveAs", json!({"path": copy.to_string_lossy()}));
        assert!(copy.exists());
        if name == "note.txt" {
            assert!(s.dirty, "{name}: a copy elsewhere leaves it unsaved");
            assert_eq!(s.path.as_deref(), Some(path.as_path()));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Markdown file saved as another Markdown file is that file from now on: the next save goes
/// there and the first file stays as it was. Other formats keep the #2376 rule.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn markdown_saved_as_markdown_moves_to_the_new_file() {
    let dir = std::env::temp_dir().join(format!("doc4me-engine-md-save-as-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let first = dir.join("a.md");
    std::fs::write(&first, b"First\n").unwrap();
    for name in ["b.md", "c.markdown", "D.MD"] {
        let mut s = s();
        std::fs::write(&first, b"First\n").unwrap();
        let second = dir.join(name);
        run(&mut s, "file.open", json!({"path": first.to_string_lossy()}));
        run(&mut s, "text.insert", json!({"text": "Hello "}));
        run(&mut s, "file.saveAs", json!({"path": second.to_string_lossy()}));
        assert!(!s.dirty, "{name}: saved");
        assert_eq!(s.path.as_deref(), Some(second.as_path()), "{name}");

        run(&mut s, "text.insert", json!({"text": "Later "}));
        run(&mut s, "file.save", json!({}));
        assert!(!s.dirty, "{name}: saved again");
        assert!(std::fs::read_to_string(&second).unwrap().contains("Later"), "{name}: the next save goes to the new file");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "First\n", "{name}: the first file is left alone");
    }

    // Markdown to plain text is still a copy.
    let mut s = s();
    run(&mut s, "file.open", json!({"path": first.to_string_lossy()}));
    run(&mut s, "text.insert", json!({"text": "Hello "}));
    run(&mut s, "file.saveAs", json!({"path": dir.join("copy.txt").to_string_lossy()}));
    assert!(s.dirty, "a text copy leaves it unsaved");
    assert_eq!(s.path.as_deref(), Some(first.as_path()));

    // So is plain text to Markdown.
    let note = dir.join("note.txt");
    std::fs::write(&note, b"Note\n").unwrap();
    let mut text = self::s();
    run(&mut text, "file.open", json!({"path": note.to_string_lossy()}));
    run(&mut text, "text.insert", json!({"text": "Hello "}));
    run(&mut text, "file.saveAs", json!({"path": dir.join("copy.md").to_string_lossy()}));
    assert!(text.dirty, "a Markdown copy of a text file leaves it unsaved");
    assert_eq!(text.path.as_deref(), Some(note.as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A fresh, empty scratch folder for one test.
#[cfg(not(target_arch = "wasm32"))]
fn scratch_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("doc4me-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn para_style(s: &Session, i: usize) -> Option<String> {
    s.doc.para_at(&Pos::body(i, 0)).and_then(|p| p.props.style.clone())
}

/// #1756: the Styles pane docks on the right (the default), on the left, or floats.
#[test]
fn styles_pane_docks_left_right_or_floats() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    s.dirty = false;
    let undo = s.undo_labels();
    assert_eq!(run(&mut s, "view.state", json!({}))["stylesPaneDock"], "right");
    assert_eq!(run(&mut s, "view.stylesPaneDock", json!({})), json!({"dock": "right"}), "no dock reads it");
    for dock in ["left", "float", "right"] {
        assert_eq!(run(&mut s, "view.stylesPaneDock", json!({"dock": dock})), json!({"dock": dock}));
        assert_eq!(run(&mut s, "view.stylesPaneDock", json!({})), json!({"dock": dock}));
        assert_eq!(run(&mut s, "view.state", json!({}))["stylesPaneDock"], dock);
    }
    run(&mut s, "view.stylesPaneDock", json!({"dock": "left"}));
    for junk in [json!({"dock": "top"}), json!({"dock": 1}), json!({"dock": null}), json!({"dock": ["left"]}), json!({"dock": "LEFT "})] {
        assert!(s.run("view.stylesPaneDock", &junk).is_err(), "{junk} is an error");
        assert_eq!(run(&mut s, "view.stylesPaneDock", json!({})), json!({"dock": "left"}), "{junk} changes nothing");
    }
    // A view setting: no undo step, the document isn't changed, and the pane's visibility stays.
    assert_eq!(s.undo_labels(), undo);
    assert!(!s.dirty);
    assert!(!s.view.styles_pane);
}

/// #8350: character and paragraph params must not silently ignore a misspelled field.
#[test]
fn command_props_refuse_unknown_fields() {
    use doc4me_doc::props::Align;

    let mut s = s();
    let mark_bold = |s: &Session| s.doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).bold;

    // format.set: preset a value, then a bad key must fail before applying its new value.
    run(&mut s, "format.set", json!({"props": {"bold": false}}));
    assert_eq!(mark_bold(&s), Some(false));
    let r = s.run("format.set", &json!({"props": {"bold": true, "bogus": 1}}));
    assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("bogus")), "{r:?}");
    assert_eq!(mark_bold(&s), Some(false), "the bad command applied nothing");

    // para.set: the same, on a paragraph property.
    run(&mut s, "para.set", json!({"props": {"align": "left"}}));
    let align = |s: &Session| s.doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.align;
    assert_eq!(align(&s), Some(Align::Left));
    let r = s.run("para.set", &json!({"props": {"align": "center", "levle": 1}}));
    assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("levle")), "{r:?}");
    assert_eq!(align(&s), Some(Align::Left), "the bad command applied nothing");

    // Valid fields still work. A known null is accepted and leaves the current value alone.
    run(&mut s, "format.set", json!({"props": {"bold": true}}));
    assert_eq!(mark_bold(&s), Some(true));
    run(&mut s, "format.set", json!({"props": {"bold": null}}));
    assert_eq!(mark_bold(&s), Some(true), "null does not clear the direct bold");
    run(&mut s, "para.set", json!({"props": {"align": null}}));
    assert_eq!(align(&s), Some(Align::Left), "null does not clear the alignment");

    // `props` is still required where it was required.
    let r = s.run("format.set", &json!({}));
    assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("props")), "{r:?}");
}

/// #8350: style and table-style params must not silently ignore a misspelled field.
#[test]
fn style_props_refuse_unknown_fields() {
    use doc4me_doc::props::Align;

    let mut s = s();

    // styles.modify: both maps are checked, and a bad para after a valid chr leaves the style alone.
    let normal = s.doc.styles.get("Normal").cloned().expect("Normal");
    for params in [
        json!({"style": "Normal", "chr": {"bold": true, "bogus": 1}}),
        json!({"style": "Normal", "para": {"align": "center", "bogus": 1}}),
        json!({"style": "Normal", "chr": {"bold": true}, "para": {"align": "center", "bogus": 1}}),
    ] {
        let r = s.run("styles.modify", &params);
        assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("bogus")), "{params}: {r:?}");
    }
    let after = s.doc.styles.get("Normal").expect("Normal");
    assert_eq!((after.chr.bold, after.para.align), (normal.chr.bold, normal.para.align), "the failed calls changed nothing");

    // Table styles: table.newStyle and table.modifyStyle both parse `para` through the same edit.
    let r = s.run("table.newStyle", &json!({"name": "Bogus", "apply": false, "para": {"align": "center", "bogus": 1}}));
    assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("bogus")), "{r:?}");
    assert!(s.doc.styles.find("Bogus").is_none(), "the bad newStyle added nothing");
    let table = s.doc.styles.get("TableGrid").cloned().expect("the default Table Grid style");
    let r = s.run("table.modifyStyle", &json!({"style": "Table Grid", "para": {"align": "center", "bogus": 1}}));
    assert!(matches!(&r, Err(crate::CmdError::Params(e)) if e.contains("bogus")), "{r:?}");
    let after = s.doc.styles.get("TableGrid").expect("TableGrid");
    assert_eq!((after.chr.bold, after.para.align), (table.chr.bold, table.para.align), "the failed modifyStyle changed nothing");

    // A valid call still works.
    run(&mut s, "styles.modify", json!({"style": "Normal", "chr": {"bold": true}, "para": {"align": "center"}}));
    let normal = s.doc.styles.get("Normal").expect("Normal");
    assert_eq!((normal.chr.bold, normal.para.align), (Some(true), Some(Align::Center)));
}

#[test]
fn styles_create_refuses_an_unknown_parent_without_applying_a_new_style() {
    let mut s = s();
    let before = s.doc.clone();
    for parent in [json!("Heding 1"), json!(""), json!(42)] {
        let result = s.run("styles.create", &json!({"name":"Callout","basedOn":parent}));
        let Err(crate::CmdError::Params(message)) = result else { panic!("unexpected result for {parent}: {result:?}") };
        if let Some(name) = parent.as_str().filter(|n| !n.is_empty()) {
            assert!(message.contains(name), "{message}");
        }
        assert_eq!(s.doc, before);
        assert_eq!(s.undo_depth(), 0);
    }
    let result = s.run("styles.create", &json!({"name":"Callout","basedOn":"   "}));
    assert!(matches!(&result, Err(crate::CmdError::Params(m)) if m.contains("basedOn")), "{result:?}");
    assert_eq!(s.doc, before);
    assert_eq!(s.undo_depth(), 0);
    let result = s.run("styles.create", &json!({"name":"Callout","basedOn":""}));
    assert!(matches!(&result, Err(crate::CmdError::Params(m)) if m.contains("basedOn")), "{result:?}");
    run(&mut s, "styles.create", json!({"name":"Callout","basedOn":" heading 1 "}));
    assert_eq!(s.doc.styles.find("Callout").unwrap().based_on.as_deref(), Some("Heading1"));
}

#[test]
fn styles_create_finds_a_parent_whose_stored_name_has_padding_as_written() {
    use doc4me_doc::styles::{Style, StyleKind};
    let mut s = s();
    Arc::make_mut(&mut s.doc.styles).upsert(Style {
        id: "Padded".into(),
        name: " Heading 1 ".into(),
        kind: StyleKind::Paragraph,
        ..Default::default()
    });
    run(&mut s, "styles.create", json!({"name":"Callout","basedOn":" Heading 1 "}));
    assert_eq!(s.doc.styles.find("Callout").unwrap().based_on.as_deref(), Some("Padded"));
    // A stored style with a blank name is not a parent a blank `basedOn` can pick.
    Arc::make_mut(&mut s.doc.styles).upsert(Style { id: "Blank".into(), name: "  ".into(), kind: StyleKind::Paragraph, ..Default::default() });
    let before = s.doc.clone();
    let result = s.run("styles.create", &json!({"name":"Other","basedOn":"  "}));
    assert!(matches!(&result, Err(crate::CmdError::Params(m)) if m.contains("basedOn")), "{result:?}");
    assert_eq!(s.doc, before);
}

/// #12137: Enter follows the paragraph style ID, even when the command named it by its display name.
#[test]
fn styles_modify_resolves_the_next_paragraph_style_before_enter() {
    for next in ["No Spacing", "no spacing", "NoSpacing"] {
        let mut s = s();
        let original = s.doc.styles.get("Heading1").unwrap().next.clone();
        run(&mut s, "styles.modify", json!({"style": "Heading 1", "next": next}));
        assert_eq!(s.doc.styles.get("Heading1").unwrap().next.as_deref(), Some("NoSpacing"));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.styles.get("Heading1").unwrap().next, original);
        run(&mut s, "edit.redo", json!({}));
        run(&mut s, "para.style", json!({"style": "Heading 1"}));
        run(&mut s, "text.insert", json!({"text": "Title"}));
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": "Body"}));
        let reopened = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        for doc in [&s.doc, &reopened] {
            assert_eq!(doc.styles.get("Heading1").unwrap().next.as_deref(), Some("NoSpacing"));
            let body = doc.body[1].as_para().unwrap();
            assert_eq!(body.props.style.as_deref(), Some("NoSpacing"));
            assert_eq!(doc.styles.resolve_para(&body.props).space_after, 0.0);
        }
    }
}

#[test]
fn styles_modify_rejects_an_invalid_next_style_before_changing_formatting() {
    let mut s = s();
    let before = s.doc.clone();
    for next in [json!("Nonexistent"), json!("Strong"), json!("TableGrid"), json!(""), json!(42)] {
        let result = s.run("styles.modify", &json!({"style": "Heading1", "next": next, "chr": {"size": 37}, "name": "New title"}));
        assert!(matches!(result, Err(crate::CmdError::Params(_))), "{next}: {result:?}");
        assert_eq!(s.doc, before);
        assert_eq!(s.undo_depth(), 0);
    }
}

/// #9203: `styles.modify` rejects unknown keys in `para` and `chr` (such as snake_case names)
/// instead of silently dropping them, while applying camelCase `ParaProps` fields.
#[test]
fn styles_modify_rejects_unknown_para_and_chr_fields() {
    let mut s = s();
    let err = s
        .run("styles.modify", &json!({"style": "Heading1", "para": {"space_before": 123, "page_break_before": true}, "chr": {"size": 33}}))
        .unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(_)), "expected Params error, got {err:?}");
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_ne!(h1.chr.size, Some(33.0), "rejected para block must not partially apply chr");

    let err = s.run("styles.modify", &json!({"style": "Heading1", "chr": {"unknownKey": true}})).unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(_)), "expected Params error, got {err:?}");

    // #9291: unknown keys inside nested structs (such as Borders / Border) are rejected too,
    // naming the path and expected fields.
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"borders": {"Top": {"width": 1.0}}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.borders`") && msg.contains("`Top`") && msg.contains("`top`")),
        "{err:?}"
    );
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"borders": {"top": {"bogus": 1.0}}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.borders.top`") && msg.contains("`bogus`") && msg.contains("`width`")),
        "{err:?}"
    );
    let err = s.run("styles.modify", &json!({"style": "Heading1", "para": {"lineSpacing": {"Multiple": 1.5}}})).unwrap_err();
    assert!(
        matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`para.lineSpacing`") && msg.contains("`Multiple`") && msg.contains("expected `rule` or `value`")),
        "{err:?}"
    );
    // #9635: type/missing errors inside gradient stops keep the full `textEffects.fill.stops[i].field` path.
    let err = s
        .run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": {"type": "gradient", "stops": [{"pos": "bad"}]}}}}))
        .unwrap_err();
    assert!(matches!(err, crate::CmdError::Params(ref msg) if msg.contains("`chr.textEffects.fill.stops[0].pos`")), "{err:?}");

    s.run(
        "styles.modify",
        &json!({"style": "Heading1", "para": {"spaceBefore": 123.0, "pageBreakBefore": true, "borders": {"top": {"width": 1.5, "style": "single"}}}}),
    )
    .unwrap();
    let h1 = s.doc.styles.get("Heading1").unwrap();
    assert_eq!(h1.para.space_before, Some(123.0));
    assert_eq!(h1.para.page_break_before, Some(true));
    assert!(h1.para.borders.as_ref().and_then(|b| b.top).is_some_and(|t| (t.width - 1.5).abs() < 0.01));
}

#[test]
fn styles_modify_checks_tagged_text_fill_fields_before_changing_the_style() {
    use doc4me_doc::wordart::TextFill;

    let mut s = s();
    let before = s.doc.styles.get("Heading1").unwrap().clone();
    let gradient_stops = json!([{"pos": 0, "color": "112233"}, {"pos": 100, "color": "445566", "transparency": 25}]);
    for (fill, field) in [
        (json!({"type": "solid", "color": "FF0000", "bogus": 1}), "bogus"),
        (json!({"type": "none", "color": "FF0000"}), "color"),
        (json!({"type": "gradient", "stops": gradient_stops, "color": "FF0000"}), "color"),
        (json!({"type": "gradient", "stops": [{"pos": 0, "color": "112233", "bogus": 1}]}), "bogus"),
    ] {
        let err = s
            .run(
                "styles.modify",
                &json!({"style": "Heading1", "name": "Renamed", "para": {"spaceBefore": 123}, "chr": {"textEffects": {"fill": fill}}}),
            )
            .unwrap_err();
        assert!(matches!(err, crate::CmdError::Params(ref detail) if detail.contains(field)), "{err:?}");
        assert_eq!(s.doc.styles.get("Heading1"), Some(&before), "rejected fill must leave the style unchanged");
    }

    let fill = |s: &Session| s.doc.styles.get("Heading1").unwrap().chr.text_effects.as_ref().unwrap().fill.clone().unwrap();
    s.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": {"type": "solid", "color": "FF0000"}}}})).unwrap();
    assert_eq!(fill(&s), TextFill::Solid { color: doc4me_doc::Rgb(255, 0, 0), transparency: 0.0 });
    s.run(
        "styles.modify",
        &json!({"style": "Heading1", "chr": {"textEffects": {"fill": {"type": "gradient", "angle": 45, "stops": gradient_stops}}}}),
    )
    .unwrap();
    assert!(matches!(fill(&s), TextFill::Gradient { stops, angle } if angle == 45.0 && stops.len() == 2 && stops[1].transparency == 25.0));
    s.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": {"type": "none"}}}})).unwrap();
    assert_eq!(fill(&s), TextFill::None);
}

#[test]
fn styles_modify_checks_numeric_text_fill_tags() {
    let mut refused = s();
    let before = refused.doc.styles.get("Heading1").unwrap().clone();
    for fill in [
        json!({"type": 0, "bogus": 1}),
        json!({"type": 1, "color": "FF0000", "bogus": 1}),
        json!({"type": 2, "stops": [{"pos": 0, "color": "112233"}], "bogus": 1}),
        json!({"type": 2, "stops": [{"pos": 0, "color": "112233", "bogus": 1}]}),
        json!([2, [{"pos": 0, "color": "112233", "bogus": 1}], 45]),
    ] {
        let err = refused
            .run("styles.modify", &json!({"style": "Heading1", "name": "Renamed", "para": {"spaceBefore": 123}, "chr": {"textEffects": [fill]}}))
            .unwrap_err();
        assert!(matches!(err, crate::CmdError::Params(ref detail) if detail.contains("unknown field") && detail.contains("bogus")), "{err:?}");
        assert_eq!(refused.doc.styles.get("Heading1"), Some(&before));
    }

    let stops = json!([{"pos": 0, "color": "112233"}, [100, "445566", 25]]);
    for (fill, named) in [
        (json!({"type": 0}), json!({"type": "none"})),
        (json!([0]), json!({"type": "none"})),
        (json!({"type": 1, "color": "FF0000"}), json!({"type": "solid", "color": "FF0000", "transparency": 0.0})),
        (json!([1, "FF0000", 0]), json!({"type": "solid", "color": "FF0000", "transparency": 0.0})),
        (json!({"type": 2, "stops": stops, "angle": 45}), json!({"type": "gradient", "stops": stops, "angle": 45})),
        (json!([2, stops, 45]), json!({"type": "gradient", "stops": stops, "angle": 45})),
    ] {
        let set_fill = |fill| {
            let mut s = s();
            s.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": fill}}})).unwrap();
            s.doc.styles.get("Heading1").unwrap().chr.text_effects.as_ref().unwrap().fill.clone().unwrap()
        };
        assert_eq!(set_fill(fill), set_fill(named));
    }
}

#[test]
fn styles_modify_numeric_text_fill_tags_match_decoder_and_reject_unknown_fields() {
    use doc4me_doc::Rgb;
    use doc4me_doc::wordart::{GradStop, TextFill};

    let samples = [
        TextFill::None,
        TextFill::Solid { color: Rgb(10, 20, 30), transparency: 15.0 },
        TextFill::Gradient { stops: vec![GradStop { pos: 0.0, color: Rgb(1, 2, 3), transparency: 5.0 }], angle: 135.0 },
    ];

    let mut matched = Vec::new();
    for index in 0..samples.len() as u64 {
        let mut decoded_sample = None;
        for sample in &samples {
            let mut obj = serde_json::to_value(sample).unwrap().as_object().unwrap().clone();
            obj.insert("type".to_string(), json!(index));
            let mut s_ok = s();
            if s_ok.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": serde_json::Value::Object(obj)}}})).is_ok() {
                let got = s_ok.doc.styles.get("Heading1").unwrap().chr.text_effects.as_ref().unwrap().fill.clone().unwrap();
                if std::mem::discriminant(&got) == std::mem::discriminant(sample) {
                    assert_eq!(got, *sample);
                    decoded_sample = Some(sample);
                    break;
                }
            }
        }
        let sample = decoded_sample.unwrap_or_else(|| panic!("numeric tag {index} did not decode to any TextFill variant"));
        matched.push(std::mem::discriminant(sample));

        let mut obj = serde_json::to_value(sample).unwrap().as_object().unwrap().clone();
        obj.insert("type".to_string(), json!(index));
        obj.insert("bogus".to_string(), json!(1));
        let mut s_err = s();
        let before = s_err.doc.styles.get("Heading1").unwrap().clone();
        let err =
            s_err.run("styles.modify", &json!({"style": "Heading1", "chr": {"textEffects": {"fill": serde_json::Value::Object(obj)}}})).unwrap_err();
        assert!(matches!(err, crate::CmdError::Params(ref detail) if detail.contains("unknown field") && detail.contains("bogus")), "{err:?}");
        assert_eq!(s_err.doc.styles.get("Heading1"), Some(&before));
    }
    assert_eq!(matched.len(), samples.len());
}

/// #865: `styles.modify` takes a colour the way `format.color` does (`RRGGBB`, `#RRGGBB`, `auto`),
/// still reads the serialized forms, and rejects a bad colour without touching the style.
#[test]
fn modify_style_takes_hex_colours_like_format_color() {
    use doc4me_doc::{CharProps, Rgb, TextColor};
    let mut s = s();
    let color = |s: &Session| s.doc.styles.get("Heading1").and_then(|st| st.chr.color);
    let modify = |s: &mut Session, c: serde_json::Value| s.run("styles.modify", &json!({"style": "Heading1", "chr": {"color": c}}));

    modify(&mut s, json!("1B1611")).unwrap();
    assert_eq!(color(&s), Some(TextColor::Rgb(Rgb(0x1B, 0x16, 0x11))));
    modify(&mut s, json!("auto")).unwrap();
    assert_eq!(color(&s), Some(TextColor::Auto));
    modify(&mut s, json!("#1B1611")).unwrap();
    assert_eq!(color(&s), Some(TextColor::Rgb(Rgb(0x1B, 0x16, 0x11))));
    modify(&mut s, json!("Auto")).unwrap();
    assert_eq!(color(&s), Some(TextColor::Auto));
    modify(&mut s, json!({"Rgb": [192, 0, 0]})).unwrap();
    let red = TextColor::Rgb(Rgb(0xC0, 0, 0));
    assert_eq!(color(&s), Some(red));
    assert_eq!(s.doc.styles.resolve_char(Some("Heading1"), &CharProps::default()).color, red);

    for bad in [json!("1B16"), json!("not a colour"), json!({"Rgb": "1B16"}), json!(7)] {
        let r = modify(&mut s, bad.clone());
        assert!(matches!(r, Err(crate::CmdError::Params(_))), "{bad}: {r:?}");
        assert_eq!(color(&s), Some(red), "{bad} leaves the style alone");
    }
    modify(&mut s, json!({"Rgb": "1B1611"})).unwrap();
    assert_eq!(color(&s), Some(TextColor::Rgb(Rgb(0x1B, 0x16, 0x11))), "the hex string also reads inside {{\"Rgb\": …}}");
}

/// #865: the other colours in CharProps and ParaProps (`underlineColor`, `shading`, a border's
/// `color`) take `RRGGBB` / `#RRGGBB` like `para.borders` and `table.shading`, and still `[r, g, b]`.
#[test]
fn props_colours_take_hex_strings() {
    use doc4me_doc::{Pos, Rgb};
    let ink = Rgb(0x1B, 0x16, 0x11);
    let mut s = s();
    run(
        &mut s,
        "styles.modify",
        json!({"style": "Heading1",
            "chr": {"underlineColor": "1B1611", "shading": "#1b1611", "border": {"style": "single", "width": 1, "color": "1B1611"}},
            "para": {"shading": "1B1611", "borders": {"bottom": {"style": "single", "width": 1, "color": "#1B1611"}}}}),
    );
    let st = s.doc.styles.get("Heading1").unwrap();
    assert_eq!((st.chr.underline_color, st.chr.shading, st.chr.border.and_then(|b| b.color)), (Some(ink), Some(ink), Some(ink)));
    assert_eq!((st.para.shading, st.para.borders.and_then(|b| b.bottom).and_then(|b| b.color)), (Some(ink), Some(ink)));

    run(&mut s, "text.insert", json!({"text": "Hello"}));
    run(&mut s, "para.set", json!({"props": {"shading": "C00000"}}));
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props.shading, Some(Rgb(0xC0, 0, 0)));
    run(&mut s, "para.set", json!({"props": {"shading": [1, 2, 3]}}));
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props.shading, Some(Rgb(1, 2, 3)), "[r, g, b] still reads");

    for bad in [json!("C0000"), json!("auto"), json!([1, 2]), json!([1, 2, 300]), json!(7)] {
        let r = s.run("para.set", &json!({"props": {"shading": bad}}));
        assert!(matches!(r, Err(crate::CmdError::Params(_))), "{bad}: {r:?}");
        assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props.shading, Some(Rgb(1, 2, 3)), "{bad} changes nothing");
    }
}

/// The Paragraph dialog's indents in points win over indents in characters, as in Word: a
/// document from WPS with `w:firstLineChars="400" w:firstLine="1417"` set to a first line of
/// 2.5 cm keeps 2.5 cm, not four characters. The paragraph's own characters and its style's are
/// cancelled; a paragraph without any is left without, and characters given with it stay.
#[test]
fn para_set_indents_in_points_win_over_indents_in_characters() {
    use doc4me_doc::{Path, Pos};
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "One"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Two"}));
    let own = |s: &Session, i: usize| s.doc.para_at(&Pos::body(i, 0)).unwrap().props.clone();
    let shown = |s: &Session, i: usize| s.doc.styles.resolve_para(&own(s, i));
    {
        let p = &mut s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props;
        (p.indent_first_chars, p.indent_first) = (Some(4.0), Some(70.85));
    }
    assert!((shown(&s, 0).indent_first - 70.85).abs() > 1.0, "four characters, not the points beside them");
    let cm = 2.5 * 72.0 / 2.54;

    s.sel = crate::Selection::caret(Pos::body(0, 0));
    run(&mut s, "para.set", json!({"props": {"indentFirst": cm}}));
    assert_eq!((own(&s, 0).indent_first, own(&s, 0).indent_first_chars), (Some(cm), Some(0.0)));
    assert!((shown(&s, 0).indent_first - cm).abs() < 0.01, "2.5 cm on the page");

    s.sel = crate::Selection::caret(Pos::body(1, 0));
    run(&mut s, "para.set", json!({"props": {"indentFirst": cm}}));
    assert_eq!(own(&s, 1).indent_first_chars, None, "no characters to cancel, none written");

    // The style's characters, on the start edge through `onPage`, give way too.
    run(&mut s, "styles.modify", json!({"style": "Normal", "para": {"indentLeftChars": 2.0}}));
    run(&mut s, "para.set", json!({"props": {}, "onPage": {"left": 36.0}}));
    assert_eq!((own(&s, 1).indent_left, own(&s, 1).indent_left_chars), (Some(36.0), Some(0.0)));
    assert!((shown(&s, 1).indent_left - 36.0).abs() < 0.01);

    // Characters given along with the points are kept.
    run(&mut s, "para.set", json!({"props": {"indentFirst": 24.0, "indentFirstChars": 2.0}}));
    assert_eq!(own(&s, 1).indent_first_chars, Some(2.0));
}

fn column_doc() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "abcdef\nabcdef\nabcdef"}));
    s
}

#[test]
fn focus_and_full_screen_replace_each_other() {
    // #1678: Focus and Full Screen View are separate screen states; one on turns the other off.
    // Both are registry commands, so Customize Keyboard can bind them.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Hello"}));
    let undo = s.undo_labels();
    assert!(s.registry.get("view.fullScreenView").is_some() && s.registry.get("view.focus").is_some());

    assert_eq!(run(&mut s, "view.focus", json!({}))["value"], true);
    assert!(s.view.focus_mode && !s.view.full_screen_view);
    assert_eq!(run(&mut s, "view.fullScreenView", json!({}))["value"], true);
    assert!(s.view.full_screen_view && !s.view.focus_mode);
    assert_eq!(run(&mut s, "view.focus", json!({"value": true}))["value"], true);
    assert!(s.view.focus_mode && !s.view.full_screen_view);
    assert_eq!(run(&mut s, "view.focus", json!({}))["value"], false);
    assert!(!s.view.focus_mode && !s.view.full_screen_view);
    assert_eq!(run(&mut s, "view.fullScreenView", json!({"value": false}))["value"], false);
    assert!(!s.view.full_screen_view);
    // Full Screen is the window alone: it leaves Focus be.
    run(&mut s, "view.focus", json!({"value": true}));
    run(&mut s, "view.fullScreen", json!({"value": true}));
    assert!(s.view.focus_mode && s.view.full_screen);
    run(&mut s, "view.focus", json!({"value": false}));
    run(&mut s, "view.fullScreen", json!({"value": false}));

    // Immersive Reader is a reading view, not Focus.
    run(&mut s, "view.immersive", json!({}));
    assert!(s.view.read_mode && !s.view.focus_mode);

    assert_eq!(text(&s), "Hello");
    assert_eq!(s.undo_labels(), undo);
}

/// Issue #768: zooming by percent after One Page or Page Width keeps one page per row.
#[test]
fn zoom_after_one_page_keeps_single_column() {
    let mut s = s();
    run(&mut s, "view.onePage", json!({}));
    assert!(s.view.single_column);
    run(&mut s, "view.zoomOut", json!({}));
    assert!(s.view.fit.is_empty() && s.view.single_column);
    run(&mut s, "view.zoom", json!({"value": 50}));
    assert!(s.view.single_column);
    run(&mut s, "view.multiplePages", json!({}));
    assert!(!s.view.single_column);
    run(&mut s, "view.zoomIn", json!({}));
    assert!(!s.view.single_column);
    run(&mut s, "view.pageWidth", json!({}));
    run(&mut s, "view.sideToSide", json!({}));
    assert!(!s.view.single_column);
    run(&mut s, "view.vertical", json!({}));
    assert!(s.view.single_column);
    run(&mut s, "view.zoom", json!({"value": 50}));
    assert!(s.view.fit.is_empty() && s.view.single_column);
}

#[test]
fn opening_text_resets_percentage_zoom_regardless_of_page_layout() {
    for layout in [None, Some("view.onePage"), Some("view.pageWidth")] {
        let mut s = s();
        if let Some(command) = layout {
            run(&mut s, command, json!({}));
        }
        run(&mut s, "view.zoom", json!({"value": 40}));
        assert_eq!(s.view.single_column, layout.is_some());

        run(&mut s, "file.open", json!({"path": "note.txt", "data": "aGk="}));
        assert!((s.view.zoom - 1.0).abs() < 1e-6, "previous layout: {layout:?}");
        assert!(s.view.fit.is_empty() && !s.view.single_column);
    }
}

/// The Numeral setting also applies to print and PDF output, not just the screen layout.
#[test]
fn export_layout_follows_the_numeral_setting() {
    use doc4me_layout::Placed;
    fn glyph_ids(s: &Session) -> Vec<u32> {
        let mut out = Vec::new();
        for page in &s.export_layout().pages {
            for it in &page.items {
                if let Placed::Lines { para, .. } = it {
                    out.extend(para.glyphs.iter().map(|g| g.gid));
                }
            }
        }
        out
    }
    let mut s = s();
    s.doc = doc4me_doc::Document::from_text("Year 2024");
    let western = glyph_ids(&s);
    assert!(!western.is_empty());
    run(&mut s, "view.numeral", json!({"value": "hindi"}));
    assert_ne!(glyph_ids(&s), western, "Hindi digits reach the printed layout");
}

/// #7593: a save to a format that can't be encrypted is refused while Encrypt with Password is
/// set, as a `password` given to that save is, instead of writing the document in the clear.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_save_that_cannot_keep_the_password_writes_nothing() {
    let dir = scratch_dir("password-plain-save");
    let mut a = s();
    run(&mut a, "document.setText", json!({"text": "Confidential memo"}));
    run(&mut a, "file.encrypt", json!({"password": "fixture-memo"}));
    for name in ["memo.rtf", "memo.txt"] {
        let target = dir.join(name);
        let result = a.run("file.save", &json!({"path": target.to_string_lossy()}));
        assert!(matches!(&result, Err(crate::CmdError::Params(message)) if message.contains("password")), "{name}: {result:?}");
        assert!(!target.exists(), "{name} was written in the clear");
        assert!(a.path.is_none() && a.dirty && a.password.is_some(), "{name}");
    }
    // An exported copy is the user's explicit choice of a separate, unprotected file.
    let copy = dir.join("copy.txt");
    let exported = run(&mut a, "file.save", json!({"path": copy.to_string_lossy(), "copy": true}));
    assert_eq!(exported["encrypted"], false);
    assert!(std::fs::read_to_string(&copy).unwrap().contains("Confidential memo"));
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_conditional_pdf_save_with_metric_notices_updates_the_written_stamp() {
    let dir = scratch_dir("pdf-notices-unchanged");
    let path = dir.join("document.pdf");
    std::fs::write(&path, b"existing destination").unwrap();
    let initial_stamp = crate::io::file_stamp(&path);
    assert!(initial_stamp.is_some());
    let mut a = s();
    run(&mut a, "document.setText", json!({"text": "New PDF contents"}));
    a.path = Some(path.clone());
    a.disk_stamp = initial_stamp;
    let params = json!({"ifUnchanged": true, "metricFontNotices": true});
    let saved = a.run("file.save", &params).unwrap();
    assert_eq!(saved["saved"], true);
    assert!(saved["metricFontNotices"].is_array());
    assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"));
    let saved_stamp = crate::io::file_stamp(&path);
    assert_ne!(saved_stamp, initial_stamp);
    assert_eq!(a.disk_stamp, saved_stamp);
    assert!(!a.dirty);

    std::fs::write(&path, b"another program's contents").unwrap();
    run(&mut a, "text.insert", json!({"text": "Another edit"}));
    let error = a.run("file.save", &params).unwrap_err().to_string();
    assert!(error.contains("another program"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), b"another program's contents");
    assert_eq!(a.disk_stamp, saved_stamp);
    assert!(a.dirty);
    let _ = std::fs::remove_dir_all(dir);
}

/// #5232 review: File › Print without Print Markup leaves out tracked deletions in layout,
/// so the page count matches the PDF export and deletions take no blank space.
#[test]
fn print_jobs_without_markup_lay_out_the_final_text() {
    let text: Vec<String> = (0..200).map(|i| format!("Line {i} of the original agreement")).collect();
    let mut s = Session::new(doc4me_doc::Document::from_text(&text.join("\n")));
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Replaced"})).unwrap();
    // With markup: 200 deleted lines take space in print.
    let (marked_pdf, marked_plan) = s.print_pdf(&json!({"markup": true})).unwrap();
    assert!(marked_plan.chosen > 1);
    assert!(marked_pdf.starts_with(b"%PDF-"));
    // Without markup: final text only, 1 page.
    let (plain_pdf, plain_plan) = s.print_pdf(&json!({"markup": false})).unwrap();
    assert_eq!(plain_plan.chosen, 1);
    assert!(plain_pdf.starts_with(b"%PDF-"));
}

/// #5232 review: page images (render_png and file.exportPng) respect Track Changes Options
/// colours and hidden deletions.
#[test]
fn markup_png_takes_the_track_changes_option_colours() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Governed by Kansas law."));
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.text", &json!({"text": "Kansas"})).unwrap();
    s.run("text.insert", &json!({"text": "Missouri"})).unwrap();

    let markup_opts = json!({"markup": true});
    let by_author_opts = cmd::file::export_options(&s, &markup_opts);
    let by_author_png = crate::io_ext::render_png(&s.doc, 0, 1.0, &by_author_opts).unwrap();

    // Change tracking options to blue insertions / red deletions.
    s.run("review.trackingOptions", &json!({"insertColor": "0000FF", "deleteColor": "FF0000"})).unwrap();
    let coloured_opts = cmd::file::export_options(&s, &markup_opts);
    let coloured_png = crate::io_ext::render_png(&s.doc, 0, 1.0, &coloured_opts).unwrap();
    assert_ne!(by_author_png, coloured_png, "PNG export must reflect tracking colours");

    // Also verify via file.exportPng command.
    struct TempDir(std::path::PathBuf);
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let dir = TempDir(std::env::temp_dir().join(format!("doc4me-tracking-png-{}", std::process::id())));
    std::fs::create_dir_all(&dir.0).unwrap();
    let p1 = dir.0.join("by_author.png");
    let p2 = dir.0.join("coloured.png");
    s.run("review.trackingOptions", &json!({"insertColor": "byAuthor", "deleteColor": "byAuthor"})).unwrap();
    s.run("file.exportPng", &json!({"path": p1.to_string_lossy(), "markup": true, "scale": 1.0})).unwrap();
    s.run("review.trackingOptions", &json!({"insertColor": "0000FF", "deleteColor": "FF0000"})).unwrap();
    s.run("file.exportPng", &json!({"path": p2.to_string_lossy(), "markup": true, "scale": 1.0})).unwrap();
    assert_ne!(std::fs::read(&p1).unwrap(), std::fs::read(&p2).unwrap());
    assert_eq!(std::fs::read(&p1).unwrap(), by_author_png);
    assert_eq!(std::fs::read(&p2).unwrap(), coloured_png);

    // Verify hidden deletions take no space in PNG export.
    s.run("review.trackingOptions", &json!({"deleteMark": "hidden"})).unwrap();
    let hidden_opts = cmd::file::export_options(&s, &markup_opts);
    let hidden_png = crate::io_ext::render_png(&s.doc, 0, 1.0, &hidden_opts).unwrap();
    assert_ne!(hidden_png, coloured_png, "hidden deletions must affect PNG pixels/layout");
}

/// #4685: Home › Paragraph › Shading on text selected inside a paragraph shades that text, as in
/// Word, so No Color takes off a text shading a file gave it (an orange "highlight" from a .docx is
/// `w:shd`, which Text Highlight Color › No Color leaves, in Word too). A caret or a whole
/// paragraph still shades the paragraph.
#[test]
fn shading_selected_text_shades_the_text_and_no_color_clears_it() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Orange text here"}));
    run(&mut s, "select.text", json!({"text": "Orange"}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading, p.props_of_char(7).shading), (None, orange, None));
    // Highlight › No Color doesn't take it off; Shading › No Color does.
    run(&mut s, "format.highlight", json!({"color": "none"}));
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().props_of_char(0).shading, orange);
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(s.doc.para_at(&s.sel.focus).unwrap().props_of_char(0).shading, None);
    // A caret, or the whole paragraph, shades the paragraph and leaves the text alone.
    for whole in [false, true] {
        let mut s = self::s();
        run(&mut s, "text.insert", json!({"text": "Orange text here"}));
        run(&mut s, if whole { "select.all" } else { "caret.left" }, json!({}));
        run(&mut s, "para.shading", json!({"color": "FFA500"}));
        let p = s.doc.para_at(&s.sel.focus).unwrap();
        assert_eq!((p.props.shading, p.props_of_char(0).shading), (orange, None), "whole: {whole}");
    }
    // All the text of a paragraph that isn't the last is still text: a selection with its mark
    // would end at the next paragraph's start.
    let mut s = self::s();
    run(
        &mut s,
        "document.setText",
        json!({"text": "Word
More"}),
    );
    run(&mut s, "select.text", json!({"text": "Word"}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading), (None, orange));
    // A selected text box shades its anchor's paragraph, not every line of the box.
    let mut s = self::s();
    run(&mut s, "text.insert", json!({"text": "Anchor"}));
    run(&mut s, "insert.textBox", json!({"text": "Inside"}));
    let id = s.doc.parts.iter().find(|(_, p)| p.kind == doc4me_doc::PartKind::TextBox).map(|(id, _)| *id).unwrap();
    let end = s.doc.text_box_anchor(id).unwrap();
    let start = doc4me_doc::Pos { off: end.off - doc4me_doc::para::OBJ.len_utf8(), ..end.clone() };
    run(&mut s, "select.range", json!({"anchor": start, "focus": end}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let boxed = s.doc.parts.get(&id).and_then(|p| p.blocks.first()).and_then(|b| b.as_para()).unwrap();
    assert_eq!(boxed.props_of_char(0).shading, None, "the box's text isn't shaded");
    assert_eq!(s.doc.para_at(&end).unwrap().props.shading, orange);
    // A selected field is text (its object character isn't a drawing): No Color clears its shading.
    let mut s = self::s();
    run(&mut s, "text.insert", json!({"text": "Page "}));
    run(&mut s, "insert.pageNumber", json!({"position": "current"}));
    let end = s.sel.focus.clone();
    let start = doc4me_doc::Pos { off: end.off - doc4me_doc::para::OBJ.len_utf8(), ..end.clone() };
    run(&mut s, "select.range", json!({"anchor": start, "focus": end}));
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    let p = s.doc.para_at(&end).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(start.off).shading), (None, orange), "the field is shaded");
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(s.doc.para_at(&end).unwrap().props_of_char(start.off).shading, None);
    // Borders and Shading › Apply to: Paragraph shades the paragraph, whatever is selected.
    run(&mut s, "select.text", json!({"text": "Page"}));
    run(&mut s, "para.shading", json!({"color": "FFA500", "paragraph": true}));
    let p = s.doc.para_at(&s.sel.focus).unwrap();
    assert_eq!((p.props.shading, p.props_of_char(0).shading), (orange, None));
}

/// The shading of the cell holding `pos`.
fn cell_shading(s: &Session, pos: &Pos) -> Option<doc4me_doc::Rgb> {
    let (tp, r, c) = pos.path.cell().expect("in a cell");
    s.doc.table(pos.story, &tp).and_then(|t| t.rows.get(r)).and_then(|row| row.cells.get(c)).and_then(|cl| cl.props.shading)
}

/// #4685 review: in a cell's last paragraph all of its text stands for the paragraph with its
/// mark (a selection can't reach the next paragraph's start there), so Shading doesn't shade it as
/// text; part of the text is text. What isn't text shades the cell.
#[test]
fn shading_all_of_a_cells_last_paragraph_shades_the_cell() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    for (from, to, whole) in [(0, 9, true), (0, 4, false)] {
        let mut s = s();
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        run(&mut s, "text.insert", json!({"text": "Cell text"}));
        let cell = s.sel.focus.clone();
        assert!(cell.path.cell().is_some());
        run(&mut s, "select.range", json!({"anchor": Pos { off: from, ..cell.clone() }, "focus": Pos { off: to, ..cell.clone() }}));
        run(&mut s, "para.shading", json!({"color": "FFA500"}));
        let p = s.doc.para_at(&cell).unwrap();
        let want = if whole { (orange, None, None) } else { (None, None, orange) };
        assert_eq!((cell_shading(&s, &cell), p.props.shading, p.props_of_char(0).shading), want, "{from}..{to}");
    }
}

/// #7873: with the caret in a table cell, Home › Paragraph › Shading shades the cell, to its edges, as in Word: a
/// paragraph's shading stops at the cell's margins. No Color takes it off, with a shading the paragraph carries;
/// Borders and Shading › Apply to: Paragraph still shades the paragraph.
#[test]
fn shading_in_a_table_cell_shades_the_cell() {
    let orange = doc4me_doc::Rgb::parse("FFA500");
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
    run(&mut s, "text.insert", json!({"text": "Cell"}));
    let cell = s.sel.focus.clone();
    let shadings = |s: &Session| (cell_shading(s, &cell), s.doc.para_at(&cell).unwrap().props.shading);
    run(&mut s, "para.shading", json!({"color": "FFA500"}));
    assert_eq!(shadings(&s), (orange, None), "the cell is shaded, not its paragraph");
    let other = s.doc.table(cell.story, &cell.path.cell().unwrap().0).and_then(|t| t.rows.get(1)).and_then(|r| r.cells.first()).unwrap();
    assert_eq!(other.props.shading, None, "only the caret's cell");
    run(&mut s, "para.shading", json!({"color": "FFA500", "paragraph": true}));
    assert_eq!(shadings(&s), (orange, orange), "Apply to: Paragraph shades the paragraph");
    run(&mut s, "para.shading", json!({"color": null}));
    assert_eq!(shadings(&s), (None, None), "No Color clears the cell and the paragraph");
}

/// A document whose content is another format than its extension says opens by what it holds,
/// as in Word: RTF saved as `.doc` (accounting systems and report generators save their documents
/// that way), a `.docx` package renamed `.doc`, and RTF renamed `.docx`.
#[test]
fn documents_open_by_content_when_the_extension_is_wrong() {
    let text = |doc: &doc4me_doc::Document| doc.plain_text(StoryRef::Body);
    let rtf = b"{\\rtf1\\ansi\\ansicpg1251\\deff0{\\fonttbl{\\f0 Times New Roman;}}\\f0 \\'d1\\'f7\\'e5\\'f2 \\'b9 12\\par Invoice line\\par}";
    for name in ["Счет 12.doc", "report.DOC", "letter.dot", "renamed.docx"] {
        let doc = crate::io::open_bytes(name, rtf).unwrap_or_else(|e| panic!("{name}: {e}"));
        let t = text(&doc);
        assert!(t.contains("Счет № 12") && t.contains("Invoice line"), "{name}: {t:?}");
    }
    // A Word package renamed `.doc` or `.rtf`.
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "Packaged text"}));
    let docx = crate::io::save_bytes("a.docx", &s.doc).unwrap();
    for name in ["package.doc", "package.rtf"] {
        let doc = crate::io::open_bytes(name, &docx).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(text(&doc).contains("Packaged text"), "{name}");
    }
    // Matching content still goes the usual way, and garbage stays an error.
    assert!(text(&crate::io::open_bytes("plain.rtf", rtf).unwrap()).contains("Invoice line"));
    assert!(crate::io::open_bytes("broken.doc", b"\x00\x01not a document").is_err());
}

/// #2853: a Word XML Document (Word 2003 XML or Flat OPC) or a web page saved under a `.doc`
/// name opens by what it holds, as in Word; it went to the Word 97-2003 reader, which refused it,
/// and the window showed a blank page.
#[test]
fn word_xml_and_web_pages_saved_as_doc_open_by_content() {
    let text = |doc: &doc4me_doc::Document| doc.plain_text(StoryRef::Body);
    let mut s = Session::new(doc4me_doc::Document::new());
    run(&mut s, "text.insert", json!({"text": "Truyện ngắn, chương một"}));
    run(&mut s, "format.bold", json!({}));
    let word2003 = crate::io::ExportOptions { word2003: true, ..Default::default() };
    let xml2003 = crate::io::save_bytes_opts("a.xml", &s.doc, &word2003).unwrap();
    let flat = crate::io::save_bytes("a.xml", &s.doc).unwrap();
    assert!(xml2003.windows(14).any(|w| w == b"w:wordDocument") && flat.windows(11).any(|w| w == b"pkg:package"));
    for (what, bytes) in [("Word 2003 XML", &xml2003), ("Flat OPC", &flat)] {
        for name in ["soulsoul.txt.doc", "Story.DOC", "story.dot", "story.docx", "story.rtf"] {
            let doc = crate::io::open_bytes(name, bytes).unwrap_or_else(|e| panic!("{what} as {name}: {e}"));
            assert!(text(&doc).contains("Truyện ngắn, chương một"), "{what} as {name}: {:?}", text(&doc));
        }
    }
    // With a byte-order mark and blank lines before the declaration.
    let bom = [&[0xEF, 0xBB, 0xBF][..], b"\r\n  ", &xml2003].concat();
    assert!(text(&crate::io::open_bytes("bom.doc", &bom).unwrap()).contains("chương một"));

    // Web pages: Word's Save as Web Page, and a report generator's HTML under a `.doc` name.
    let pages: [&str; 3] = [
        "<html xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:w=\"urn:schemas-microsoft-com:office:word\">\r\n<head><meta charset=utf-8></head>\r\n<body lang=VI><p class=MsoNormal><b>Báo cáo</b> tháng 9</p></body></html>",
        "\u{FEFF}<!DOCTYPE html>\n<!-- generated -->\n<html><body><h1>Báo cáo</h1><p>tháng 9</p></body></html>",
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE HTML PUBLIC \"-//W3C//DTD XHTML 1.0 Strict//EN\" \"x\"><HTML><BODY><P>Báo cáo tháng 9</P></BODY></HTML>",
    ];
    for (i, page) in pages.iter().enumerate() {
        for name in ["report.doc", "report.docx", "report.rtf"] {
            let doc = crate::io::open_bytes(name, page.as_bytes()).unwrap_or_else(|e| panic!("page {i} as {name}: {e}"));
            let t = text(&doc);
            assert!(t.contains("Báo cáo") && t.contains("tháng 9") && !t.contains('<'), "page {i} as {name}: {t:?}");
        }
    }
    // A web page in an unknown extension is still plain text, other XML still no Word document.
    assert!(text(&crate::io::open_bytes("page.log", pages[1].as_bytes()).unwrap()).contains("<html>"));
    assert!(crate::io::open_bytes("note.doc", b"<?xml version=\"1.0\"?><note>hi</note>").is_err());
    // Nor is XML whose root only starts like `html`.
    for xml in [&b"<htmlish>text</htmlish>"[..], b"<!DOCTYPE htmlish><htmlish>text</htmlish>"] {
        assert!(crate::io::open_bytes("other.doc", xml).is_err(), "{:?}", String::from_utf8_lossy(xml));
    }
}

/// #1384: File Explorer's New › Microsoft Word Document makes an empty, zero-byte .docx. It opens
/// as a new blank document on the Normal template, and Save writes it back to that file instead
/// of asking for a name.
#[test]
fn an_empty_file_opens_as_a_blank_document_saved_back_to_it() {
    let dir = std::env::temp_dir().join(format!("doc4me-1384-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("New Microsoft Word Document.docx");
    std::fs::write(&path, b"").unwrap();
    let mut s = s();
    run(&mut s, "file.options", json!({"region": "it-IT"}));
    s.set_editing_language(Some("it-IT"));
    run(&mut s, "text.insert", json!({"text": "An untitled draft"}));
    let r = run(&mut s, "file.open", json!({"path": path.to_string_lossy()}));
    assert_eq!((r["paragraphs"].as_u64(), r["words"].as_u64()), (Some(1), Some(0)), "{r}");
    assert_eq!(text(&s), "");
    assert_eq!(s.path.as_deref(), Some(path.as_path()));
    assert!(!s.dirty);
    let sp = &s.doc.last_section;
    assert_eq!((sp.page_w, sp.page_h), (595.28, 841.89), "the region's paper, as File › New gives");
    assert_eq!(s.doc.styles.default_chr.lang.as_deref(), Some("it-IT"), "in the editing language");

    run(&mut s, "text.insert", json!({"text": "Ciao"}));
    let r = run(&mut s, "file.save", json!({}));
    assert_eq!(r["saved"], true, "{r}");
    assert!(!s.ui_requests.iter().any(|q| q["open"] == "saveAs"), "no Save As");
    let saved = crate::io::open_path(&path).unwrap();
    assert_eq!(saved.plain_text(StoryRef::Body), "Ciao");

    // The same from the browser's picker (the web), which hands over the bytes.
    run(&mut s, "file.open", json!({"path": "Vuoto.docx", "data": ""}));
    assert_eq!((text(&s), s.doc.last_section.page_w), (String::new(), 595.28));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn list_buttons_follow_the_paragraphs_own_level() {
    use crate::cmd::para::{ListButtons, list_buttons};
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "item"}));
    let state = |s: &Session| {
        let rp = s.doc.para_at(&s.sel.focus).map(|p| s.doc.styles.resolve_para(&p.props));
        list_buttons(&s.doc, rp.and_then(|r| r.numbering))
    };
    assert_eq!(state(&s), ListButtons::default(), "plain text: no list button on");
    run(&mut s, "para.bullets", json!({}));
    assert_eq!(state(&s), ListButtons { bullets: true, numbering: false, multilevel: false });
    // A bulleted list whose second level is numbered: at level 2 the paragraph is numbered.
    let num = s.doc.para_at(&s.sel.focus).unwrap().props.numbering.unwrap().num;
    let numbered = doc4me_doc::numbering::Level { text: "%2.".into(), ..Default::default() };
    Arc::make_mut(&mut s.doc.numbering).nums.iter_mut().find(|n| n.id == num).unwrap().level_overrides.push((1, numbered));
    run(&mut s, "para.listLevel", json!({"level": 1}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: false });
    run(&mut s, "para.numbering", json!({}));
    assert_eq!(state(&s), ListButtons::default(), "Numbering toggles off the paragraph's effective numbered level");
    run(&mut s, "para.numbering", json!({}));
    run(&mut s, "para.listLevel", json!({"level": 1}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: false }, "1. a. i. is not multilevel");
    // Legal numbering (1. 1.1. 1.1.1.) numbers levels together, even on its first level. (Its
    // first level reads like "1." numbering, which the button would toggle off, so start plain.)
    run(&mut s, "para.numbering", json!({"off": true}));
    run(&mut s, "para.multilevel", json!({"kind": "legal"}));
    run(&mut s, "para.listLevel", json!({"level": 0}));
    assert_eq!(state(&s), ListButtons { bullets: false, numbering: true, multilevel: true });
    run(&mut s, "para.listLevel", json!({"level": 2}));
    assert!(state(&s).multilevel);
    run(&mut s, "para.numbering", json!({"off": true}));
    assert_eq!(state(&s), ListButtons::default());
}

/// A one-row table converted from tab-separated `text`.
fn table_from(text: &str) -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": text}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "table.fromText", json!({}));
    s
}

fn table_texts(s: &Session) -> Vec<Vec<String>> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
    t.rows.iter().map(|r| r.cells.iter().map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect()).collect()).collect()
}

#[test]
fn column_edits_reach_cells_beyond_the_explicit_grid() {
    let mut s = table_from("A\tB\nX\tY");
    let doc4me_doc::Block::Table(t) = Arc::make_mut(&mut s.doc.body[0]) else { panic!("no table") };
    t.rows[1].props.grid_before = 3;
    let original = t.clone();
    let caret = json!({"pos": {"story": "body", "path": [0, 1, 0, 0], "off": 0}});
    for (command, to, expected) in [("table.insertColumnLeft", 0, ["", "X", "Y"]), ("table.insertColumnRight", 1, ["X", "", "Y"])] {
        run(&mut s, "caret.set", caret.clone());
        run(&mut s, command, json!({}));
        let texts = table_texts(&s);
        assert_eq!(texts[0], ["A", "B"]);
        assert_eq!(texts[1], expected);
        assert_eq!(s.sel.focus.path.0, [0, 1, to, 0]);
        let t = s.doc.body[0].as_table().unwrap();
        let g = t.grid_col(1, to as usize);
        assert_eq!(g, 3 + to as usize);
        assert!(g < t.grid.len());
        assert!((t.total_width() - original.total_width()).abs() < 0.01);
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc.body[0].as_table(), Some(&original));
    }

    // Deleting X needs no new grid widths and must leave both explicit columns alone.
    run(&mut s, "caret.set", caret);
    run(&mut s, "table.deleteColumn", json!({}));
    let texts = table_texts(&s);
    assert_eq!(texts[0], ["A", "B"]);
    assert_eq!(texts[1], ["Y"]);
    assert_eq!(s.doc.body[0].as_table().unwrap().grid, original.grid);
}

#[test]
fn deleting_the_only_explicit_column_keeps_cells_in_implicit_columns() {
    let mut s = table_from("A\tB");
    let doc4me_doc::Block::Table(t) = Arc::make_mut(&mut s.doc.body[0]) else { panic!("no table") };
    t.grid.truncate(1);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    run(&mut s, "table.deleteColumn", json!({}));
    assert_eq!(table_texts(&s), [["B"]]);
}

#[test]
fn a_saturated_gap_refuses_column_insertion_without_moving_the_caret_or_rescaling() {
    let mut s = table_from("A\tB\nX\tY");
    let doc4me_doc::Block::Table(t) = Arc::make_mut(&mut s.doc.body[0]) else { panic!("no table") };
    t.rows[1].props.grid_before = doc4me_doc::table::MAX_COLS as u32;
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    let before = s.doc.body[0].clone();
    let caret = s.sel.focus.clone();
    assert!(s.run("table.insertColumnRight", &json!({})).is_err());
    assert_eq!(s.doc.body[0], before);
    assert_eq!(s.sel.focus, caret);
}

fn table_spans(s: &Session) -> Vec<Vec<usize>> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
    t.rows.iter().map(|r| r.cells.iter().map(doc4me_doc::Cell::span).collect()).collect()
}

fn table_vmerge(s: &Session) -> Vec<Vec<doc4me_doc::props::VMerge>> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).expect("a table");
    t.rows.iter().map(|r| r.cells.iter().map(|c| c.props.vmerge).collect()).collect()
}

/// #2592: a vertically merged cell splits into rows that divide its height; other counts are
/// refused without changing anything.
#[test]
fn split_cells_of_a_vertically_merged_cell() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let merged = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(3, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    let mut s = merged();
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [Continue, No]]);
    run(&mut s, "table.split", json!({"columns": 2, "rows": 2}));
    assert_eq!(s.doc.body.iter().find_map(|b| b.as_table()).unwrap().rows.len(), 4, "no new rows");
    assert_eq!(table_vmerge(&s), [[Restart, Restart, No], [Continue, Continue, No], [Restart, Restart, No], [Continue, Continue, No]]);
    assert_eq!(table_spans(&s), [[1, 1, 1], [1, 1, 1], [1, 1, 1], [1, 1, 1]]);
    // The caret in a continued cell splits the whole merged cell.
    let mut s = merged();
    run(&mut s, "caret.set", json!({"pos": cell(2, 0)}));
    run(&mut s, "table.split", json!({"columns": 1, "rows": 4}));
    assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]]);
    let mut s = merged();
    let (depth, before) = (s.undo_depth(), table_vmerge(&s));
    let e = s.run("table.split", &json!({"columns": 1, "rows": 3})).unwrap_err();
    assert!(matches!(e, crate::CmdError::Params(_)), "{e:?}");
    assert!(e.to_string().contains("The number must be a divisor of 4"), "3 doesn't divide 4: {e}");
    assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    // 1 × 1 on the 4-row cell changes nothing either.
    let mut s = merged();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [Continue, No]]);
}

/// #2592, as Word does: a vertically merged cell splits into 1 to its height rows; its height
/// cuts it into one cell per row, 1 × 1 changes nothing, a number that doesn't divide the height or more than it is refused with Word's messages and
/// nothing changes, also when neighbours are merged with it first.
#[test]
fn split_cells_of_a_merged_cell_follow_word() {
    use doc4me_doc::props::VMerge::{Continue, None as No, Restart};
    let cell = |r: u32, c: u32| json!({"story": "body", "path": [0, r, c, 0], "off": 0});
    let merged = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    for params in [json!({"columns": 1, "rows": 3}), json!({"columns": 1, "rows": 4}), json!({"columns": 2, "rows": 3})] {
        let mut s = merged();
        let (depth, before) = (s.undo_depth(), table_vmerge(&s));
        let e = s.run("table.split", &params).unwrap_err().to_string();
        assert!(e.contains("The number must be between 1 and 2"), "{e}");
        assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    }
    // 1 × 1 on a merged cell is a no-op (Word, 2 to 5 rows).
    let mut s = merged();
    let before = table_vmerge(&s);
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), before);
    {
        let params = json!({"columns": 1, "rows": 2});
        let mut s = merged();
        run(&mut s, "table.split", params.clone());
        assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]], "{params}");
        assert_eq!(table_texts(&s)[0][0], "AC");
        assert_eq!(table_texts(&s)[1][0], "");
    }
    // A 3-row cell: 2 rows is not a divisor (Word's alert, nothing changes); 1 × 1 is a no-op; 3 rows gives one cell per row.
    let tall = || {
        let mut s = table_from("A\tB\nC\tD\nE\tF\nG\tH");
        run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(2, 0)}));
        run(&mut s, "table.merge", json!({}));
        s
    };
    for params in [json!({"columns": 1, "rows": 2}), json!({"columns": 2, "rows": 2})] {
        let mut s = tall();
        let (depth, before) = (s.undo_depth(), table_vmerge(&s));
        let e = s.run("table.split", &params).unwrap_err();
        assert!(matches!(e, crate::CmdError::Params(_)), "{e:?}");
        assert!(e.to_string().contains("The number must be a divisor of 3"), "{e}");
        assert_eq!((s.undo_depth(), table_vmerge(&s)), (depth, before));
    }
    let mut s = tall();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_vmerge(&s), [[Restart, No], [Continue, No], [Continue, No], [No, No]]);
    assert_eq!(table_texts(&s)[0][0], "ACE");
    let mut s = tall();
    run(&mut s, "table.split", json!({"columns": 1, "rows": 3}));
    assert_eq!(table_vmerge(&s), [[No, No], [No, No], [No, No], [No, No]]);
    // Merge cells before split, then 1 × 1: one cell, as before (merging through Split Cells).
    let mut s = table_from("A\tB\nC\tD");
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    run(&mut s, "table.split", json!({"columns": 1, "rows": 1}));
    assert_eq!(table_spans(&s), [[2], [2]]);
    assert_eq!(table_vmerge(&s), [[doc4me_doc::props::VMerge::Restart], [doc4me_doc::props::VMerge::Continue]]);
    // The merged cell and its neighbours, merged first: the limit is the selection's height.
    let mut s = merged();
    run(&mut s, "select.range", json!({"anchor": cell(0, 0), "focus": cell(1, 1)}));
    let e = s.run("table.split", &json!({"columns": 1, "rows": 3})).unwrap_err().to_string();
    assert!(e.contains("The number must be between 1 and 2"), "{e}");
}

// Hand-written synthetic fixture (no system dictionary data).

// Hand-written synthetic fixtures (no system dictionary data): Spain's has `vosotros` forms,
// Uruguay's has `vos` ones' verbs only (the forms come from the voseo rules).

/// #2882: Set As Default survives preference serialization and overrides the interface language.
#[test]
fn default_proofing_language_survives_a_restart() {
    let mut first = s();
    first.set_editing_language(Some("en-US"));
    run(&mut first, "review.language", json!({"lang": "FR_fr", "default": true}));
    let saved = serde_json::to_vec(&first.prefs).unwrap();
    run(&mut first, "review.language", json!({"lang": "en-GB"}));
    run(&mut first, "edit.undo", json!({}));
    run(&mut first, "file.new", json!({}));
    assert_eq!(first.doc.styles.default_chr.lang.as_deref(), Some("fr-FR"));

    let mut second = s();
    second.prefs = serde_json::from_slice(&saved).unwrap();
    second.set_editing_language(Some("pl-PL"));
    assert_eq!(second.doc.styles.default_chr.lang.as_deref(), Some("fr-FR"));
    assert!(!second.dirty && !second.can_undo());
    run(&mut second, "file.new", json!({}));
    assert_eq!(second.doc.styles.default_chr.lang.as_deref(), Some("fr-FR"));
    let data = crate::cmd::insert::base64_encode(b"Bonjour");
    run(&mut second, "file.open", json!({"path": "note.txt", "data": data}));
    assert_eq!(second.doc.styles.default_chr.lang.as_deref(), Some("fr-FR"));

    let mut english = doc4me_doc::Document::from_text("English document");
    Arc::make_mut(&mut english.styles).default_chr.lang = Some("en-GB".into());
    let bytes = crate::io::save_bytes("english.docx", &english).unwrap();
    let data = crate::cmd::insert::base64_encode(&bytes);
    run(&mut second, "file.open", json!({"path": "english.docx", "data": data}));
    second.set_editing_language(Some("ru-RU"));
    assert_eq!(second.doc.styles.default_chr.lang.as_deref(), Some("en-GB"));
    run(&mut second, "file.new", json!({"template": "letter"}));
    assert_eq!(second.doc.styles.default_chr.lang.as_deref(), Some("en-US"));
}

/// Older or malformed settings retain the interface fallback and unrelated preferences.
#[test]
fn default_proofing_language_ignores_damaged_preferences() {
    for value in [json!(null), json!("not a tag"), json!(17), json!([])] {
        let mut session = s();
        session.prefs = serde_json::from_value(json!({"defaultLanguage": value, "detectLanguage": false})).unwrap();
        session.set_editing_language(Some("pl-PL"));
        assert_eq!(session.doc.styles.default_chr.lang.as_deref(), Some("pl-PL"));
        assert!(!session.prefs.detect_language);
    }
    let mut old = s();
    old.prefs = serde_json::from_str("{}").unwrap();
    old.set_editing_language(Some("ru-RU"));
    assert_eq!(old.doc.styles.default_chr.lang.as_deref(), Some("ru-RU"));
}

/// #2882: a final protection rejection rolls back the saved default as well as the document.
#[test]
fn rejected_default_proofing_language_does_not_survive_a_restart() {
    for saved in [None, Some("pl-PL")] {
        let mut session = Session::new(doc4me_doc::Document::from_text("Locked intro.\nEditable text.\nLocked end."));
        session.prefs.default_language = saved.map(str::to_string);
        session.set_editing_language(Some("en-US"));
        run(&mut session, "select.text", json!({"text": "Editable text."}));
        run(&mut session, "review.restrict", json!({"exception": "add"}));
        run(&mut session, "review.restrict", json!({"mode": "readOnly"}));
        run(&mut session, "select.text", json!({"text": "Editable"}));
        // Selection-only language formatting is allowed inside the exception.
        run(&mut session, "review.language", json!({"lang": "en-GB"}));
        let before = session.doc.clone();
        let prefs = serde_json::to_value(&session.prefs).unwrap();
        let undo = session.undo_labels();
        let error = session.run("review.language", &json!({"lang": "fr-FR", "default": true})).unwrap_err();
        assert!(error.to_string().contains("only the editable regions"), "{error}");
        assert_eq!(session.doc, before);
        assert_eq!(session.undo_labels(), undo);
        assert_eq!(serde_json::to_value(&session.prefs).unwrap(), prefs);
        let mut restarted = s();
        restarted.prefs = serde_json::from_value(prefs).unwrap();
        restarted.set_editing_language(Some("en-US"));
        run(&mut restarted, "file.new", json!({}));
        assert_eq!(restarted.doc.styles.default_chr.lang.as_deref(), Some(saved.unwrap_or("en-US")));
    }
}

/// The result of the formula field in cell `c` of row `r` of the first table, if there is one.
fn formula_result(s: &Session, r: usize, c: usize) -> Option<String> {
    let t = s.doc.body.iter().find_map(|b| b.as_table())?;
    t.rows.get(r)?.cells.get(c)?.blocks.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).find_map(|o| match o {
        doc4me_doc::InlineObject::Field { instr, result, .. } if instr.starts_with('=') => Some(result.clone()),
        _ => None,
    })
}

/// A 4 × 4 matrix (values 1 to 9 under the header) with an empty fifth row; the caret in its
/// second cell.
fn formula_table() -> Session {
    let mut s = s();
    run(&mut s, "table.quick", json!({"kind": "matrix"}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 3, 1, 0], "off": 0}}));
    run(&mut s, "table.insertRowBelow", json!({}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1, 4, 1, 0], "off": 0}}));
    s
}

#[test]
fn table_formula_reads_cell_references_and_functions() {
    let mut s = formula_table();
    let r = run(&mut s, "table.formula", json!({"formula": "=B2+B3*2"}));
    assert_eq!(r["result"], "9");
    assert_eq!(formula_result(&s, 4, 1).as_deref(), Some("9"));
    let mut s = formula_table();
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=IF(SUM(ABOVE)>10, 1, 0)"}))["result"], "1");
    let mut s = formula_table();
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(B2:C3) \\# \"0.00\""}))["result"], "12.00");
}

#[test]
fn table_formula_bare_function_name_takes_its_direction_from_the_cell() {
    let mut s = formula_table();
    let r = run(&mut s, "table.formula", json!({"formula": "=SUM"}));
    assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some("=SUM(ABOVE)"), Some("12")));
}

/// A formula's `\*` switches format its result when the formula is inserted and when Update Field
/// works it out again.
#[test]
fn table_formula_results_take_the_format_switches() {
    for (formula, inserted, updated) in [
        (r"=SUM(ABOVE) \* CardText", "twelve", "twenty-one"),
        (r"=SUM(ABOVE) \* CardText \* Caps", "Twelve", "Twenty-one"),
        (r"=SUM(ABOVE) \* OrdText \* Upper", "TWELFTH", "TWENTY-FIRST"),
        (r"=SUM(ABOVE) \* MERGEFORMAT", "12", "21"),
    ] {
        let mut s = formula_table();
        let r = run(&mut s, "table.formula", json!({"formula": formula}));
        assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some(formula), Some(inserted)));
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [1, 1, 1, 0], "off": 0}, "focus": {"story": "body", "path": [1, 1, 1, 0], "off": 1}}),
        );
        run(&mut s, "text.insert", json!({"text": "10"}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 4, 1).as_deref(), Some(updated), "{formula}");
    }
}

#[test]
fn table_formula_results_take_dollar_text_and_hex() {
    for (formula, inserted, updated) in [
        (r"=SUM(ABOVE) \* DollarText", "twelve and 00/100", "twenty-one and 00/100"),
        (r"=SUM(ABOVE) \* DollarText \* Upper", "TWELVE AND 00/100", "TWENTY-ONE AND 00/100"),
        (r"=SUM(ABOVE) \* Hex", "C", "15"),
    ] {
        let mut s = formula_table();
        let r = run(&mut s, "table.formula", json!({"formula": formula}));
        assert_eq!((r["formula"].as_str(), r["result"].as_str()), (Some(formula), Some(inserted)));
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [1, 1, 1, 0], "off": 0}, "focus": {"story": "body", "path": [1, 1, 1, 0], "off": 1}}),
        );
        run(&mut s, "text.insert", json!({"text": "10"}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 4, 1).as_deref(), Some(updated), "{formula}");
    }
}

/// A one-column table (no header row) holding `cells`, in a document whose default language
/// is `lang`; the caret ends in the last cell.
fn column_table(lang: &str, cells: &[&str]) -> Session {
    let mut s = s();
    run(&mut s, "review.language", json!({"lang": lang, "default": true}));
    run(&mut s, "insert.table", json!({"rows": cells.len(), "cols": 1}));
    for (k, c) in cells.iter().enumerate() {
        if k > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        if !c.is_empty() {
            run(&mut s, "text.insert", json!({"text": c}));
        }
    }
    s
}

fn column_texts(s: &Session) -> Vec<String> {
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    t.rows.iter().map(|r| r.cells[0].blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect::<String>()).collect()
}

#[test]
fn table_sort_rejects_invalid_columns_without_changing_rows_or_history() {
    for column in [
        json!(-1),
        json!(0.5),
        json!(0.0),
        json!("0"),
        json!(null),
        json!(true),
        json!([]),
        json!({}),
        json!(1),
        json!(u32::MAX as u64 + 1),
        json!(u64::MAX),
    ] {
        let mut s = column_table("en-US", &["Charlie", "Alpha", "Bravo"]);
        s.close_typing();
        run(&mut s, "text.insert", json!({"text": "!"}));
        let before = s.doc.clone();
        let selection = s.sel.clone();
        let dirty = s.dirty;
        assert!(s.run("table.sort", &json!({"column": column, "header": false})).is_err(), "column {column}");
        assert_eq!(s.doc, before, "column {column}");
        assert_eq!(s.sel, selection, "column {column}");
        assert_eq!(s.dirty, dirty, "column {column}");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(column_texts(&s), ["Charlie", "Alpha", "Bravo"], "column {column}: refusal must not consume Undo");
        run(&mut s, "edit.redo", json!({}));
        assert_eq!(s.doc, before, "column {column}: Redo must restore the preceding edit");
    }
}

/// #836: table formulas read each cell in its language and write the result with its decimal
/// separator.
#[test]
fn table_formula_reads_and_writes_decimal_comma_in_polish() {
    let mut s = column_table("pl-PL", &["3,50", "2,25", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "5,75");
    let mut s = column_table("pl-PL", &["1 250,00", "100", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1350");
    let mut s = column_table("pl-PL", &["1\u{a0}250,50 zł", "100", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1350,50");
    let mut s = column_table("en-US", &["$1,250.50", "3.25", ""]);
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "1253.75");
}

#[test]
fn updating_table_formulas_does_not_drop_malformed_grouping_commas() {
    for (lang, operand, result) in [("en-US", "1,5", "0"), ("en-US", "190,00", "0"), ("en-US", "1,234", "1234"), ("de-DE", "190,00", "190")] {
        let mut s = column_table(lang, &["10", ""]);
        run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}));
        assert_eq!(formula_result(&s, 1, 0).as_deref(), Some("10"));
        let table = s.doc.body.iter().position(|block| block.as_table().is_some()).unwrap();
        run(
            &mut s,
            "select.range",
            json!({"anchor": {"story": "body", "path": [table, 0, 0, 0], "off": 0}, "focus": {"story": "body", "path": [table, 0, 0, 0], "off": 2}}),
        );
        run(&mut s, "text.insert", json!({"text": operand}));
        run(&mut s, "references.updateFields", json!({}));
        assert_eq!(formula_result(&s, 1, 0).as_deref(), Some(result), "{lang}: {operand}");
    }

    // A direct reference should report a nonnumeric cell rather than multiply the stripped digits.
    let mut s = column_table("en-US", &["190,00", ""]);
    let err = s.run("table.formula", &json!({"formula": "=A1*100"})).unwrap_err();
    assert_eq!(err, crate::CmdError::Failed("A1 doesn't hold a number".into()));
    assert_eq!(formula_result(&s, 1, 0), None);
}

/// Review of #844: a numbered column (`1.`, `2.`, `10.`) sorts as numbers; text with no language
/// at all follows the editing language (a Polish interface reads `3,50` as 3.5).
#[test]
fn ordinals_and_untagged_text_sort_and_sum_as_numbers() {
    let mut t = column_table("pl-PL", &["10.", "2.", "1."]);
    run(&mut t, "table.sort", json!({"column": 0, "header": false}));
    assert_eq!(column_texts(&t), ["1.", "2.", "10."]);

    let mut t = column_table("en-US", &["10", "(50)", "20"]);
    run(&mut t, "table.sort", json!({"column": 0, "header": false}));
    assert_eq!(column_texts(&t), ["(50)", "10", "20"]);

    let mut s = s();
    s.set_editing_language(Some("pl-PL"));
    Arc::make_mut(&mut s.doc.styles).default_chr.lang = None;
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 1}));
    run(&mut s, "text.insert", json!({"text": "3,50"}));
    run(&mut s, "text.tab", json!({}));
    run(&mut s, "text.insert", json!({"text": "2,25"}));
    run(&mut s, "text.tab", json!({}));
    assert_eq!(run(&mut s, "table.formula", json!({"formula": "=SUM(ABOVE)"}))["result"], "5,75");
}

/// #802: Insert › Picture takes Windows Metafiles (and EMF) at their own frame size, stored under
/// their own extension so a save writes them as WMF/EMF parts.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn insert_picture_takes_a_windows_metafile() {
    use doc4me_doc::para::InlineObject;
    // One WMF record: size in words, function, parameters.
    let rec = |func: u16, params: &[i16]| {
        let mut v = ((3 + params.len()) as u32).to_le_bytes().to_vec();
        v.extend(func.to_le_bytes());
        params.iter().for_each(|p| v.extend(p.to_le_bytes()));
        v
    };
    // A placeable WMF, 1440 × 720 units at 1440 per inch (72 × 36 points), drawing a rectangle.
    let body = [rec(0x041B, &[720, 1440, 0, 0]), rec(0, &[])].concat();
    let mut wmf = 0x9AC6_CDD7u32.to_le_bytes().to_vec();
    for v in [0i16, 0, 0, 1440, 720] {
        wmf.extend(v.to_le_bytes());
    }
    wmf.extend(1440u16.to_le_bytes());
    wmf.extend([0u8; 6]);
    let words = ((wmf.len() + 18 + body.len()) / 2) as u32;
    for v in [1u16, 9, 0x300] {
        wmf.extend(v.to_le_bytes());
    }
    wmf.extend(words.to_le_bytes());
    wmf.extend(0u16.to_le_bytes());
    wmf.extend(5u32.to_le_bytes());
    wmf.extend(0u16.to_le_bytes());
    wmf.extend(body);
    let dir = scratch_dir("insert-wmf");
    let path = dir.join("logo.wmf");
    std::fs::write(&path, &wmf).unwrap();

    let mut s = Session::new(doc4me_doc::Document::new());
    let r = run(&mut s, "insert.picture", json!({"path": path.to_string_lossy()}));
    assert_eq!((r["width"].as_f64(), r["height"].as_f64()), (Some(72.0), Some(36.0)), "{r}");
    let key = r["media"].as_str().unwrap().to_string();
    assert!(key.ends_with(".wmf"), "{key}");
    assert_eq!(s.doc.media.get(&key).map(|b| b.len()), Some(wmf.len()));
    let mut placed = false;
    s.doc.objects_in_reading_order(&mut |o| placed |= matches!(o, InlineObject::Image { media, .. } if *media == key));
    assert!(placed, "the picture is in the text");

    // Neither a picture nor a metafile: the same error as before, naming the formats.
    std::fs::write(&path, b"not a picture").unwrap();
    let err = s.run("insert.picture", &json!({"path": path.to_string_lossy()})).unwrap_err();
    assert!(err.to_string().contains("WMF, EMF"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn outline_aliases_add_one_undo_step() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "one"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "two"}));
    for id in ["outline.promote", "outline.demote", "outline.moveUp", "outline.moveDown"] {
        let (doc, sel, depth) = (s.doc.clone(), s.sel.clone(), s.undo_depth());
        run(&mut s, id, json!({}));
        assert_ne!(s.doc, doc, "{id} changed nothing");
        assert_eq!(s.undo_depth(), depth + 1, "{id}");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, doc, "{id}: one undo restores the document");
        assert_eq!(s.sel, sel, "{id}: one undo restores the selection");
        run(&mut s, "edit.redo", json!({}));
    }
}

/// Insert › Link › Place in This Document: a link to a bookmark, a heading or the top of
/// the document, the list of those places, and following the link.
#[test]
fn links_to_places_in_this_document() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Intro"}));
    run(&mut s, "para.style", json!({"style": "Heading1"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "para.style", json!({"style": "Normal"}));
    run(&mut s, "text.insert", json!({"text": "Body text here"}));
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Details"}));
    run(&mut s, "para.style", json!({"style": "Heading2"}));
    run(&mut s, "select.text", json!({"text": "Body"}));
    run(&mut s, "insert.bookmark", json!({"name": "Mark1"}));
    let links = |s: &Session| -> Vec<(String, String)> {
        s.doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| p.run_ranges().filter_map(|(r, c)| Some((c.link.clone()?, p.text.get(r)?.to_string()))).collect::<Vec<_>>())
            .collect()
    };
    // The places: the top, both headings with their levels, and the one visible bookmark.
    let t = run(&mut s, "link.targets", json!({}));
    assert_eq!(t["top"], true);
    let heads: Vec<(u64, String)> =
        t["headings"].as_array().unwrap().iter().map(|h| (h["level"].as_u64().unwrap(), h["text"].as_str().unwrap().to_string())).collect();
    assert_eq!(heads, vec![(1, "Intro".to_string()), (2, "Details".to_string())]);
    assert_eq!(t["bookmarks"], json!(["Mark1"]));
    // A bookmark link on the selection.
    run(&mut s, "select.text", json!({"text": "here"}));
    run(&mut s, "insert.link", json!({"bookmark": "Mark1"}));
    assert_eq!(links(&s), vec![("#Mark1".to_string(), "here".to_string())]);
    // A heading link at a caret inserts the heading's text; it reuses the heading's hidden bookmark.
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 0}}));
    run(&mut s, "insert.link", json!({"heading": t["headings"][1]["block"]}));
    let l = links(&s);
    assert_eq!(l.len(), 2, "{l:?}");
    let (hidden, shown) = l.iter().find(|(a, _)| a.starts_with("#_Toc")).cloned().unwrap();
    assert_eq!(shown, "Details", "{l:?}");
    let t2 = run(&mut s, "link.targets", json!({}));
    assert_eq!(t2["bookmarks"], json!(["Mark1"]), "the hidden bookmark is not listed");
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 0}}));
    run(&mut s, "insert.link", json!({"heading": t["headings"][1]["block"], "text": "again"}));
    assert!(links(&s).iter().all(|(a, _)| a == "#Mark1" || *a == hidden), "one bookmark for the heading: {:?}", links(&s));
    // The top of the document, and following the links.
    run(&mut s, "caret.set", json!({"pos": {"block": 1, "off": 0}}));
    run(&mut s, "insert.link", json!({"top": true}));
    assert!(links(&s).iter().any(|(a, t)| a == "#_top" && t == "Top of the Document"), "{:?}", links(&s));
    run(&mut s, "edit.goto", json!({"bookmark": "Mark1"}));
    assert_ne!(s.sel.focus, Pos::body(0, 0));
    run(&mut s, "edit.goto", json!({"bookmark": "_top"}));
    assert_eq!(s.sel.focus, Pos::body(0, 0));
    // Refusals change nothing.
    let rev = s.rev();
    assert!(s.run("insert.link", &json!({"bookmark": "Nope"})).is_err());
    assert!(s.run("insert.link", &json!({"heading": 1})).is_err(), "a body paragraph is not a heading");
    assert_eq!(s.rev(), rev);
}

/// A version snapshot belongs to the document it was taken from: opening another document (or
/// starting a new one) starts a new version history, so a restore can't put the previous
/// document's content into the open one (#1327 follow-up).
#[test]
fn a_version_snapshot_does_not_survive_a_document_switch() {
    let mut s = Session::new(doc4me_doc::Document::from_text("First document."));
    s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
    assert_eq!(s.versions.len(), 1);

    // A new document: the snapshot of the previous one is gone with it.
    s.run("file.new", &json!({})).unwrap();
    assert!(s.versions.is_empty(), "the snapshot of the previous document survived the switch");
    assert!(s.run("file.versions", &json!({"restore": 0})).is_err(), "the old snapshot is still restorable");
    assert_ne!(s.doc.plain_text(StoryRef::Body), "First document.", "the old document's content came back");

    // The same for an opened file.
    s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
    s.run("file.open", &json!({"path": "other.txt", "data": "aGk="})).unwrap();
    assert!(s.versions.is_empty(), "the snapshot of the previous document survived the switch");
    assert!(s.run("file.versions", &json!({"restore": 0})).is_err(), "the old snapshot is still restorable");
    assert_eq!(s.doc.plain_text(StoryRef::Body), "hi");

    // A snapshot of the open document still restores into it.
    s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
    s.run("text.insert", &json!({"text": " there"})).unwrap();
    s.run("file.versions", &json!({"restore": 0})).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "hi");
}

/// A comparison that opens the original replaces the open document, so the version snapshots
/// of the document it replaces go with it: a restore must not put the previous document back
/// over the comparison result (#1327 follow-up).
#[test]
fn a_version_snapshot_does_not_survive_a_comparison() {
    let dir = std::env::temp_dir().join(format!("doc4me-compare-versions-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("original.docx");
    let mut other = Session::new(doc4me_doc::Document::from_text("Original document."));
    other.run("file.save", &json!({"path": original.to_string_lossy()})).unwrap();

    let mut s = Session::new(doc4me_doc::Document::from_text("Current document."));
    s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
    assert_eq!(s.versions.len(), 1);
    s.run("review.compare", &json!({"original": original.to_string_lossy(), "text": "Revised document."})).unwrap();
    assert!(s.versions.is_empty(), "the snapshot of the previous document survived the comparison");
    assert!(s.run("file.versions", &json!({"restore": 0})).is_err(), "the old snapshot is still restorable");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Compare's new and revised results are untitled documents even without an `original` path.
#[test]
fn a_version_snapshot_does_not_survive_an_untitled_comparison() {
    for show_in in ["new", "revised"] {
        let mut s = Session::new(doc4me_doc::Document::from_text("Current document."));
        s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
        s.run("review.compare", &json!({"text": "Revised document.", "showIn": show_in})).unwrap();
        assert!(s.versions.is_empty(), "old snapshots survived a {show_in} comparison");
        assert!(s.run("file.versions", &json!({"restore": 0})).is_err());
        assert!(s.path.is_none() && s.file_name.is_none());
    }
}

/// A rejected comparison leaves the current document and its snapshots together.
#[test]
fn a_rejected_comparison_keeps_the_current_versions() {
    use doc4me_doc::{CharProps, InlineObject};

    let mut s = Session::new(doc4me_doc::Document::from_text("Editable. Locked."));
    s.path = Some(std::path::PathBuf::from("original.docx"));
    s.file_name = Some("original.docx".into());
    s.run("file.versions", &json!({"save": "snapshot"})).unwrap();
    let end = s.doc.end_of(StoryRef::Body);
    s.doc.insert_object(&end, InlineObject::PermEnd { id: 1 }, &CharProps::default()).unwrap();
    let start = s.doc.start_of(StoryRef::Body);
    s.doc.insert_object(&start, InlineObject::PermStart { id: 1, group: String::new(), editor: s.author.clone() }, &CharProps::default()).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    let before = s.doc.clone();

    assert!(s.run("review.compare", &json!({"text": "Different document.", "showIn": "new"})).is_err());
    assert_eq!(s.doc, before);
    assert_eq!(s.versions.len(), 1, "a rejected comparison discarded the current document's snapshot");
    assert_eq!(s.path.as_deref(), Some(std::path::Path::new("original.docx")));
    assert_eq!(s.file_name.as_deref(), Some("original.docx"));
}

#[test]
fn exported_page_images_draw_headers_at_full_strength() {
    // file.exportPng (and `doc4me-cli render`) drew headers and footers dimmed, as the screen
    // does while the body is edited; Word's exported pages and Doc4Me's PDF don't.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Body"}));
    let mut hp = doc4me_doc::Paragraph::with_text("HEADER", doc4me_doc::props::CharProps { size: Some(28.0), ..Default::default() });
    hp.props.align = Some(doc4me_doc::props::Align::Left);
    let id = s.doc.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp)]);
    s.doc.last_section.headers.default = Some(id);
    let dir = std::env::temp_dir().join(format!("doc4me-png-header-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("p.png");
    s.run("file.exportPng", &json!({"path": path.to_string_lossy(), "scale": 1.0})).unwrap();
    let img = image::open(&path).unwrap().to_luma8();
    // The darkest pixel in the top tenth of the page (the header) is black, not grey.
    let top = img.height() / 10;
    let darkest = (0..top).flat_map(|y| (0..img.width()).map(move |x| (x, y))).map(|(x, y)| img.get_pixel(x, y)[0]).min().unwrap();
    assert!(darkest < 60, "header drawn dimmed: darkest pixel {darkest}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Text typed right after a footnote or endnote number is plain body text, not another raised number.
#[test]
fn typing_after_a_note_number_is_not_superscript() {
    for (cmd_id, style) in [("references.footnote", "FootnoteReference"), ("references.endnote", "EndnoteReference")] {
        let mut s = s();
        run(&mut s, "text.insert", json!({"text": "One"}));
        run(&mut s, cmd_id, json!({"text": "Note"}));
        s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
        assert_eq!(s.doc.para_at(&s.sel.focus).and_then(|p| p.props_at(p.len()).style.clone()).as_deref(), Some(style));
        assert_eq!(s.typing_props().style, None, "{cmd_id}");
        run(&mut s, "text.insert", json!({"text": " after"}));
        let end = s.doc.end_of(StoryRef::Body);
        assert_eq!(s.doc.para_at(&end).map(|p| p.props_of_char(p.len() - 1).style.clone()), Some(None), "{cmd_id}");
    }
}

/// #1876 review: only Web Layout wraps to the window's `web_width`. Draft and Outline keep a fixed
/// 800 pt column, also after a visit to a wide Web Layout, and the window width is never serialized.
#[test]
fn draft_keeps_its_column_after_web_layout() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "Draft text wraps in a fixed column. ".repeat(80)}));
    run(&mut s, "view.draft", json!({}));
    let before = s.layout();
    assert_eq!(before.pages[0].w, 800.0);
    run(&mut s, "view.webLayout", json!({}));
    s.view.web_width = 1400.0;
    assert_eq!(s.layout().pages[0].w, 1400.0, "Web Layout follows the window");
    run(&mut s, "view.draft", json!({}));
    assert_eq!(s.layout().pages[0].w, 800.0, "Draft never sees Web Layout's window width");
    run(&mut s, "view.outline", json!({}));
    assert_eq!(s.layout().pages[0].w, 800.0, "nor does Outline");
    let serialized = serde_json::to_value(&s.view).unwrap();
    assert!(serialized.get("webWidth").is_none(), "a window width is not view state to keep");
    let restored: crate::ViewState = serde_json::from_value(serialized).unwrap();
    assert_eq!(restored.web_width, 800.0);
}

#[test]
fn rtf_list_round_trip_keeps_text() {
    for cmd in ["para.bullets", "para.numbering", "para.multilevel", "para.defineBullet"] {
        let mut s = Session::new(doc4me_doc::Document::from_text("first\nsecond"));
        run(&mut s, "select.all", json!({}));
        run(&mut s, cmd, json!({}));
        let bytes = crate::io::save_bytes("x.rtf", &s.doc).unwrap();
        let d = crate::io::open_bytes("x.rtf", &bytes).unwrap();
        assert_eq!(d.plain_text(StoryRef::Body), "first\nsecond", "{cmd}");
    }
}

/// #2080: defaults apply on New/Open, saved zoom wins unless explicitly overridden.
#[test]
fn default_document_zoom_respects_saved_zoom_and_explicit_override() {
    use doc4me_doc::{Document, Zoom, ZoomFit};
    let mut session = s();
    run(&mut session, "file.options", json!({"defaultZoom": 125}));
    assert_eq!(session.view.zoom, 1.0, "changing the preference does not zoom this document");
    run(&mut session, "file.new", json!({}));
    assert_eq!(session.view.zoom, 1.25);
    assert!(!session.dirty && session.doc.settings.zoom.is_none());
    let mut doc = Document::from_text("Synthetic zoom fixture");
    doc.settings.zoom = Some(Zoom { percent: 175, fit: Some(ZoomFit::OnePage) });
    let bytes = doc4me_docx::write(&doc).unwrap();
    let data = cmd::insert::base64_encode(&bytes);
    run(&mut session, "file.open", json!({"path": "synthetic.docx", "data": data}));
    assert_eq!(session.view.zoom, 1.75);
    assert_eq!(session.view.fit, "onePage");
    run(&mut session, "file.options", json!({"overrideDocumentZoom": true}));
    assert_eq!(session.view.zoom, 1.75, "the preference leaves the current view alone");
    run(&mut session, "file.open", json!({"path": "synthetic.docx", "data": data}));
    assert_eq!(session.view.zoom, 1.25);
    assert!(session.view.fit.is_empty());
    assert_eq!(session.doc.settings.zoom, doc.settings.zoom, "opening does not rewrite the stored zoom");
    assert!(!session.dirty);
    run(&mut session, "file.open", json!({"path": "synthetic.txt", "data": cmd::insert::base64_encode(b"plain text")}));
    assert_eq!(session.view.zoom, 1.25);
    run(&mut session, "file.options", json!({"defaultZoom": "pageWidth"}));
    run(&mut session, "file.new", json!({"template": "letter"}));
    assert_eq!(session.view.fit, "pageWidth");
    assert!(session.view.single_column);
    run(&mut session, "file.options", json!({"defaultZoom": "document"}));
    run(&mut session, "file.open", json!({"path": "synthetic.docx", "data": data}));
    assert_eq!(session.view.fit, "onePage");
    assert_eq!(session.view.zoom, 1.75);
    let mut legacy = Session::new(Document::new());
    legacy.view.zoom = 0.8;
    legacy.view.fit = "pageWidth".into();
    legacy.set_document(doc);
    assert_eq!(legacy.view.zoom, 0.8, "without a preference, non-file document switches keep their old view");
    assert_eq!(legacy.view.fit, "pageWidth");
}

/// #2080: opening a second document applies the default without resetting either parked view.
#[test]
fn default_document_zoom_keeps_independent_open_document_views() {
    let mut session = s();
    run(&mut session, "file.options", json!({"defaultZoom": 125}));
    run(&mut session, "text.insert", json!({"text": "Keep this synthetic document"}));
    run(&mut session, "view.zoom", json!({"value": 175}));
    let first = session.document_id();
    run(
        &mut session,
        "file.open",
        json!({
            "path": "synthetic-second-zoom.txt",
            "data": cmd::insert::base64_encode(b"Second synthetic document")
        }),
    );
    let second = session.document_id();
    assert_ne!(first, second);
    assert_eq!(session.documents().len(), 2);
    assert_eq!(session.view.zoom, 1.25);
    run(&mut session, "view.zoom", json!({"value": 160}));
    session.activate(first).unwrap();
    assert!(session.dirty, "the unsaved first document remains open");
    assert_eq!(session.view.zoom, 1.75);
    run(&mut session, "file.options", json!({"defaultZoom": 200}));
    assert_eq!(session.view.zoom, 1.75, "changing defaults leaves the current view alone");
    session.activate(second).unwrap();
    assert_eq!(session.view.zoom, 1.6, "activating an open document keeps its own zoom");
}

/// #2080: replacing the last closed document uses configured defaults without changing legacy views.
#[test]
fn default_document_zoom_applies_when_closing_the_last_document() {
    for (preference, zoom, fit) in [(json!(125), 1.25, ""), (json!("pageWidth"), 1.0, "pageWidth")] {
        let mut session = s();
        run(&mut session, "file.options", json!({"defaultZoom": preference}));
        run(&mut session, "view.zoom", json!({"value": 175}));
        let closed = session.document_id();
        session.close_document(closed).unwrap();
        assert_ne!(session.document_id(), closed);
        assert_eq!(session.documents().len(), 1);
        assert_eq!(session.view.zoom, zoom);
        assert_eq!(session.view.fit, fit);
        assert!(!session.dirty && session.doc.settings.zoom.is_none());
    }
    let mut legacy = s();
    legacy.view.zoom = 0.8;
    legacy.view.fit = "onePage".into();
    let closed = legacy.document_id();
    legacy.close_document(closed).unwrap();
    assert_eq!(legacy.view.zoom, 0.8, "no configured default keeps the previous zoom");
    assert_eq!(legacy.view.fit, "onePage");
}

/// #2080: invalid options are atomic and legacy saved preferences keep their other values.
#[test]
fn default_document_zoom_validates_options_and_saved_preferences() {
    use doc4me_doc::{Zoom, ZoomFit};
    let mut session = s();
    for value in [json!(0), json!(501), json!(-1), json!(125.5), json!(true), json!({}), json!([]), json!("invalid")] {
        let prefs = session.prefs.clone();
        assert!(session.run("file.options", &json!({"defaultZoom": value, "units": "centimeters"})).is_err());
        assert_eq!(session.prefs, prefs);
    }
    run(&mut session, "file.options", json!({"defaultZoom": "onePage", "overrideDocumentZoom": true}));
    assert_eq!(session.prefs.default_zoom, Some(Zoom { percent: 100, fit: Some(ZoomFit::OnePage) }));
    let before = session.prefs.clone();
    assert!(session.run("file.options", &json!({"defaultZoom": 200, "overrideDocumentZoom": "yes"})).is_err());
    assert_eq!(session.prefs, before);
    run(&mut session, "file.options", json!({"defaultZoom": null}));
    assert!(session.prefs.default_zoom.is_none());
    for value in [
        json!(false),
        json!("onePage"),
        json!({"percent": 0}),
        json!({"percent": 501}),
        json!({"percent": 125.5}),
        json!({"percent": 100, "fit": "invalid"}),
    ] {
        let prefs: crate::Prefs = serde_json::from_value(json!({"defaultZoom": value, "ignoreNumbers": false})).unwrap();
        assert!(prefs.default_zoom.is_none());
        assert!(!prefs.ignore_numbers);
    }
    let legacy: crate::Prefs = serde_json::from_value(json!({"ignoreNumbers": false})).unwrap();
    assert!(legacy.default_zoom.is_none() && !legacy.override_document_zoom);
}

/// #3490: `table.cellMargins` preserves existing margins for any sides not passed.
#[test]
fn table_cell_margins_preserves_unpassed_sides() {
    let mut s = s();
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    let (tp, _, _) = s.sel.focus.path.cell().unwrap();

    // 1. Updating 'top' only retains default left (5.4), bottom (0.0), and right (5.4).
    run(&mut s, "table.cellMargins", json!({"top": 20.0}));
    let margins = s.doc.table(StoryRef::Body, &tp).unwrap().props.cell_margins.unwrap();
    assert_eq!(margins, [20.0, 5.4, 0.0, 5.4]);

    // 2. Updating 'left' subsequently retains previously set top (20.0), bottom (0.0), and right (5.4).
    run(&mut s, "table.cellMargins", json!({"left": 10.0}));
    let margins = s.doc.table(StoryRef::Body, &tp).unwrap().props.cell_margins.unwrap();
    assert_eq!(margins, [20.0, 10.0, 0.0, 5.4]);

    // 3. Updating 'bottom' retains top (20.0), left (10.0), and right (5.4).
    run(&mut s, "table.cellMargins", json!({"bottom": 8.0}));
    let margins = s.doc.table(StoryRef::Body, &tp).unwrap().props.cell_margins.unwrap();
    assert_eq!(margins, [20.0, 10.0, 8.0, 5.4]);

    // 4. Updating 'right' retains top (20.0), left (10.0), and bottom (8.0).
    run(&mut s, "table.cellMargins", json!({"right": 15.0}));
    let margins = s.doc.table(StoryRef::Body, &tp).unwrap().props.cell_margins.unwrap();
    assert_eq!(margins, [20.0, 10.0, 8.0, 15.0]);

    // 5. Updating multiple sides at once retains unpassed sides.
    run(&mut s, "table.cellMargins", json!({"top": 0.0, "bottom": 0.0}));
    let margins = s.doc.table(StoryRef::Body, &tp).unwrap().props.cell_margins.unwrap();
    assert_eq!(margins, [0.0, 10.0, 0.0, 15.0]);
}

#[test]
fn headless_ui_requests_stay_bounded() {
    let mut s = s();
    let big = "x".repeat(1 << 20);
    for _ in 0..200 {
        run(&mut s, "edit.pasteSpecial", json!({"text": big}));
        run(&mut s, "edit.goto", json!({}));
    }
    assert!(s.ui_requests.len() <= 64, "len = {}", s.ui_requests.len());
    let size: usize = s.ui_requests.iter().map(|r| r.to_string().len()).sum();
    assert!(size < 4 << 20, "queued {size} bytes");
}

/// #4467: `document.inspect` lists a footer's fields and marks the ones each page shows its own
/// value of, so a caller knows "1 of 1" is a stored result and not what page 2 shows.
#[test]
fn inspect_marks_page_fields_in_headers_and_footers() {
    let mut s = s();
    let id = run(&mut s, "insert.pageNumber", json!({"format": "x of y"}))["story"].as_u64().unwrap();
    let doc = run(&mut s, "document.inspect", json!({}));
    let part = doc["parts"].as_array().unwrap().iter().find(|p| p["id"] == id).unwrap().clone();
    assert_eq!(part["text"], "Page 1 of 1");
    assert_eq!(part["fields"], json!([{"code": "PAGE", "result": "1", "perPage": true}, {"code": "NUMPAGES", "result": "1", "perPage": true}]));
}

/// Font › Emphasis mark puts a mark over (or under) each selected character, and the layout
/// draws one per character; Format state reports it, and none takes it off.
#[test]
fn emphasis_marks_are_set_and_drawn() {
    use doc4me_doc::props::EmphasisMark;
    let mut s = Session::new(doc4me_doc::Document::from_text("強調する"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.emphasisMark", json!({"mark": "circle"}));
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert_eq!(p.props_of_char(0).emphasis, Some(EmphasisMark::Circle));
    assert_eq!(run(&mut s, "format.state", json!({}))["emphasisMark"], "circle");
    // One mark per character: hollow circles, drawn as shapes.
    let draws = s.layout().pages.first().map(|pg| doc4me_layout::display::page_display(&s.doc, pg, &Default::default())).unwrap_or_default();
    let marks = draws
        .iter()
        .filter(|d| matches!(d, doc4me_layout::display::Draw::Shape { kind: doc4me_doc::para::ShapeKind::Ellipse, fill: None, .. }))
        .count();
    assert_eq!(marks, 4);
    run(&mut s, "format.emphasisMark", json!({"mark": "none"}));
    assert_eq!(s.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).emphasis, Some(EmphasisMark::None));
    assert!(s.run("format.emphasisMark", &json!({"mark": "sparkles"})).is_err());
}

/// A Single File Web Page under a Word or RTF name opens as one, like the web pages of #2853.
#[test]
fn a_single_file_web_page_saved_as_doc_opens_by_content() {
    let mht = "MIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/html; charset=\"utf-8\"\r\n\r\n<p>Izvje\u{161}taj</p>\r\n--B--\r\n";
    for name in ["report.doc", "report.docx", "report.rtf"] {
        let doc = crate::io::open_bytes(name, mht.as_bytes()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(doc.plain_text(StoryRef::Body), "Izvje\u{161}taj", "{name}");
    }
}

#[test]
fn page_keys_and_clicks_stay_on_the_target_copy_of_a_repeated_table_heading() {
    use doc4me_doc::{Block, Document, Paragraph, Table, para_block};

    // One tall body row per page, all under the same heading.
    let mut table = Table::new(4, 1, 360.0);
    table.rows[0].props.header = true;
    table.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("Heading", Default::default()))];
    for row in table.rows.iter_mut().skip(1) {
        row.props.height = Some(400.0);
        row.props.height_rule = doc4me_doc::props::HeightRule::AtLeast;
    }
    let mut doc = Document::new();
    doc.body.insert(0, Arc::new(Block::Table(table)));
    let mut s = Session::new(doc);
    run(&mut s, "caret.docStart", json!({}));
    let heading = s.sel.focus.clone();
    let layout = s.layout();
    assert!(layout.pages.len() >= 3);
    let at = layout.caret(&heading).unwrap();
    for (command, target) in [("caret.pageDown", 1), ("caret.pageDown", 2), ("caret.pageUp", 1)] {
        run(&mut s, command, json!({}));
        assert_eq!(s.sel.focus.path, heading.path);
        assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, target, "{command}");
    }
    run(&mut s, "caret.set", json!({"page": 2, "x": at.x, "y": at.top + at.height / 2.0}));
    assert_eq!(s.sel.focus.path, heading.path);
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 2);
    assert_eq!(layout.caret_on(&heading, layout.pages.len()).unwrap().page, at.page);

    // Document Start must still go to the original row, even from the same offset.
    run(&mut s, "caret.docStart", json!({}));
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, at.page);
}

#[test]
fn down_from_bottom_of_table_page_moves_to_next_page_heading_copy() {
    use doc4me_doc::{Block, Document, Paragraph, Path, Table, para_block};

    // One tall body row per page, all under a repeated heading row.
    let mut table = Table::new(4, 1, 360.0);
    table.rows[0].props.header = true;
    table.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("Heading", Default::default()))];
    for (i, row) in table.rows.iter_mut().skip(1).enumerate() {
        row.props.height = Some(400.0);
        row.props.height_rule = doc4me_doc::props::HeightRule::AtLeast;
        row.cells[0].blocks = vec![para_block(Paragraph::with_text(&format!("Row {}", i + 1), Default::default()))];
    }
    let mut doc = Document::new();
    doc.body.insert(0, Arc::new(Block::Table(table)));
    let mut s = Session::new(doc);
    run(&mut s, "caret.docStart", json!({}));
    let layout = s.layout();
    assert!(layout.pages.len() >= 3);

    // Down from page 0 heading -> Row 1 on page 0.
    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, Path(vec![0, 1, 0, 0]));
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 0);

    // Down from Row 1 on page 0 -> repeated Heading on page 1, not page 0.
    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, Path(vec![0, 0, 0, 0]));
    assert_eq!(s.page_hint, 1);
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 1);

    // Down again -> Row 2 on page 1, then repeated Heading on page 2.
    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, Path(vec![0, 2, 0, 0]));
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 1);

    run(&mut s, "caret.down", json!({}));
    assert_eq!(s.sel.focus.path, Path(vec![0, 0, 0, 0]));
    assert_eq!(s.page_hint, 2);
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 2);

    // Up from the repeated Heading on page 2 -> Row 2 on page 1.
    run(&mut s, "caret.up", json!({}));
    assert_eq!(s.sel.focus.path, Path(vec![0, 2, 0, 0]));
    assert_eq!(s.page_hint, 1);
    assert_eq!(layout.caret_on(&s.sel.focus, s.page_hint).unwrap().page, 1);
}

#[test]
fn page_down_and_up_move_by_a_page_in_the_continuous_views() {
    // Web Layout, Draft and Outline are one long page: Page Down/Up move as far as they do
    // between the pages of Print Layout.
    let after_page_down = |view: &str| {
        let mut s = s();
        for i in 0..200 {
            run(&mut s, "text.insert", json!({"text": format!("Paragraph {i}")}));
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, view, json!({}));
        run(&mut s, "caret.docStart", json!({}));
        let start = s.sel.focus.clone();
        run(&mut s, "caret.pageDown", json!({}));
        let down = s.sel.focus.clone();
        run(&mut s, "caret.pageUp", json!({}));
        assert_eq!(s.sel.focus, start, "{view}: Page Up goes back");
        run(&mut s, "caret.docEnd", json!({}));
        let end = s.sel.focus.clone();
        run(&mut s, "caret.pageDown", json!({}));
        assert_eq!(s.sel.focus, end, "{view}: Page Down stops at the end");
        down
    };
    let print = after_page_down("view.printLayout");
    assert!(print.path.0[0] > 10, "Print Layout: Page Down goes to the next page: {print:?}");
    for view in ["view.draft", "view.outline", "view.webLayout"] {
        assert_eq!(after_page_down(view), print, "{view}");
    }
}

#[test]
fn page_down_and_up_never_stay_on_a_line_in_the_continuous_views() {
    use doc4me_doc::props::LineSpacing;

    // The text area is less than an inch high, so the views use a 72 pt step. A step can cross
    // different numbers of 30 pt lines in the two directions. Start inside the document so the
    // test exercises movement in both directions without running into the first line.
    let lead_in = 12;
    let long = "Lorem ipsum dolor sit amet ".repeat(2);
    let text = format!("{}{long}{}", "a\n".repeat(lead_in), "\na".repeat(60));
    for view in ["view.draft", "view.outline", "view.webLayout"] {
        let mut s = Session::new(doc4me_doc::Document::from_text(&text));
        run(&mut s, "layout.margins", json!({"top": 370, "bottom": 370}));
        for (i, path) in s.doc.para_paths(StoryRef::Body).iter().enumerate() {
            let p = s.doc.para_mut(StoryRef::Body, path).unwrap();
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p.props.line_spacing = Some(LineSpacing::Exactly(30.0));
            if i != lead_in {
                p.props.indent_right = Some(700.0);
            }
        }
        run(&mut s, view, json!({}));
        run(&mut s, "caret.set", json!({"pos": {"block": lead_in}}));
        run(&mut s, "caret.end", json!({}));
        assert_eq!(s.sel.focus, Pos::body(lead_in, long.len()), "{view}: the long paragraph is one line");
        let mut at = s.sel.focus.clone();
        let layout = s.layout();
        let start = layout.caret(&at).unwrap();
        let first = layout.caret(&Pos::body(0, 0)).unwrap();
        assert!(start.top - first.top > 3.0 * 72.0, "{view}: there is room above the long line for all three reverse steps");
        for step in 0..3 {
            run(&mut s, "caret.pageDown", json!({}));
            assert!(s.sel.focus.path > at.path, "{view}: Page Down {step} moves to a later paragraph from {at:?}");
            at = s.sel.focus.clone();
            if step == 0 {
                let next = s.layout().caret(&at).unwrap();
                assert!(next.x < start.x, "{view}: the destination line ends left of the starting caret");
            }
        }
        for step in 0..3 {
            run(&mut s, "caret.pageUp", json!({}));
            assert!(s.sel.focus.path < at.path, "{view}: Page Up {step} moves to an earlier paragraph from {at:?}");
            at = s.sel.focus.clone();
        }
    }
}

#[test]
fn page_down_extends_a_selection_that_ends_in_collapsed_outline_text() {
    // Selecting a collapsed heading and its content ends the selection in hidden text; Page Down
    // still extends it from where it shows (the heading), keeping its anchor.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "First"}));
    for i in 0..5 {
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": format!("Hidden {i}")}));
    }
    run(&mut s, "text.newParagraph", json!({}));
    run(&mut s, "text.insert", json!({"text": "Second"}));
    for i in 0..200 {
        run(&mut s, "text.newParagraph", json!({}));
        run(&mut s, "text.insert", json!({"text": format!("Shown {i}")}));
    }
    run(&mut s, "view.outline", json!({}));
    for block in [0, 6] {
        run(&mut s, "caret.set", json!({"pos": {"block": block}}));
        run(&mut s, "outline.promoteToHeading1", json!({}));
    }
    run(&mut s, "outline.collapse", json!({"block": 0}));
    run(&mut s, "outline.selectSubtree", json!({"block": 0}));
    let anchor = s.sel.anchor.clone();
    assert_eq!(s.sel.focus.path.0, [5], "the selection ends in the last hidden paragraph");
    assert!(s.layout().caret(&s.sel.focus).is_none(), "the outline doesn't show its end");
    run(&mut s, "caret.pageDown", json!({"extend": true}));
    assert_eq!(s.sel.anchor, anchor, "the anchor stays");
    assert!(s.sel.focus.path.0[0] > 6, "Page Down extends the selection a page on: {:?}", s.sel.focus);
    assert!(s.layout().caret(&s.sel.focus).is_some(), "to a place the outline shows");
}

#[test]
fn page_down_and_up_reach_the_ends_on_first_and_last_page() {
    let mut s = s();
    for i in 0..80 {
        if i > 0 {
            run(&mut s, "text.newParagraph", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": format!("Paragraph {i}")}));
    }
    let pages = s.layout().pages.len();
    assert!(pages >= 2, "expected a multi-page document, got {pages}");
    run(&mut s, "caret.docStart", json!({}));
    let start = s.sel.focus.clone();
    // Advance page by page until the last page, then one more PageDown must reach the end.
    for _ in 0..pages {
        run(&mut s, "caret.pageDown", json!({}));
    }
    let end = s.doc.end_of(doc4me_doc::StoryRef::Body);
    assert_eq!(s.sel.focus, end, "PageDown on the last page reaches the end of the document");
    // Step back page by page until page 0, then one more PageUp must reach the start.
    for _ in 0..pages {
        run(&mut s, "caret.pageUp", json!({}));
    }
    assert_eq!(s.sel.focus, start, "PageUp on the first page reaches the start of the document");
}

/// #5616: Copy Formatting's formatting stays for every Paste Formatting, as in Word; it doesn't
/// arm the one-shot Format Painter brush.
#[test]
fn copied_formatting_pastes_again_and_again() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Bold one two"}));
    run(&mut s, "select.text", json!({"text": "Bold"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copyFormat", json!({}));
    assert!(s.painter.is_none());
    for word in ["one", "two"] {
        run(&mut s, "select.text", json!({"text": word}));
        run(&mut s, "edit.pasteFormat", json!({}));
        assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true), "{word}");
    }
    assert_eq!(s.doc.plain_text(doc4me_doc::StoryRef::Body), "Bold one two");
}

/// #5616: arming and cancelling the Format Painter leaves Copy Formatting's pick; a brush's pick
/// is what Paste Formatting applies next.
#[test]
fn cancelling_the_format_painter_keeps_the_copied_formatting() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Bold one two"}));
    run(&mut s, "select.text", json!({"text": "Bold"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copyFormat", json!({}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "edit.formatPainter", json!({}));
    assert!(s.painter.is_none());
    run(&mut s, "select.text", json!({"text": "one"}));
    run(&mut s, "edit.pasteFormat", json!({}));
    assert_eq!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
    // A brush picked from plain text replaces the bold pick.
    run(&mut s, "select.text", json!({"text": "two"}));
    run(&mut s, "edit.formatPainter", json!({}));
    run(&mut s, "select.text", json!({"text": "Bold"}));
    run(&mut s, "edit.pasteFormat", json!({}));
    assert_ne!(s.run("format.state", &json!({})).unwrap()["bold"], json!(true));
}

/// #5616: Paste Formatting at a bare caret keeps the word's own hyperlink and tracked insertion.
#[test]
fn a_caret_paste_formatting_keeps_the_targets_link_and_tracked_marks() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "source target"}));
    run(&mut s, "select.text", json!({"text": "source"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copyFormat", json!({}));
    run(&mut s, "select.text", json!({"text": "target"}));
    run(&mut s, "insert.link", json!({"url": "https://example.com/"}));
    run(&mut s, "select.collapse", json!({}));
    run(&mut s, "caret.right", json!({}));
    run(&mut s, "edit.pasteFormat", json!({}));
    let at_caret = |s: &Session| {
        let f = s.sel.focus.clone();
        s.doc.para_at(&f).map(|p| p.props_of_char(f.off).clone()).unwrap_or_default()
    };
    let c = at_caret(&s);
    assert!(c.link.is_some(), "the target kept its hyperlink");
    assert_eq!(c.bold, Some(true));
    // A tracked insertion stays tracked.
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": " added"}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    run(&mut s, "caret.left", json!({}));
    assert!(at_caret(&s).ins.is_some(), "the insertion is tracked before");
    run(&mut s, "edit.pasteFormat", json!({}));
    assert!(at_caret(&s).ins.is_some(), "Paste Formatting kept the insertion mark");
}

/// #5616: Paste Formatting over a selection keeps the target's hyperlink and tracked marks too.
#[test]
fn a_range_paste_formatting_keeps_the_targets_link_and_tracked_marks() {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "source target"}));
    run(&mut s, "select.text", json!({"text": "source"}));
    run(&mut s, "format.bold", json!({}));
    run(&mut s, "edit.copyFormat", json!({}));
    run(&mut s, "select.text", json!({"text": "target"}));
    run(&mut s, "insert.link", json!({"url": "https://example.com/"}));
    run(&mut s, "select.text", json!({"text": "target"}));
    run(&mut s, "edit.pasteFormat", json!({}));
    let (a, _) = s.sel.ordered();
    let c = s.doc.para_at(&a).map(|p| p.props_of_char(a.off).clone()).unwrap_or_default();
    assert!(c.link.is_some(), "the target kept its hyperlink");
    assert_eq!(c.bold, Some(true));
    // A tracked insertion selected as a range stays tracked.
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": " added"}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    run(&mut s, "select.text", json!({"text": "added"}));
    let at_start = |s: &Session| {
        let (a, _) = s.sel.ordered();
        s.doc.para_at(&a).map(|p| p.props_of_char(a.off).clone()).unwrap_or_default()
    };
    assert!(at_start(&s).ins.is_some(), "the insertion is tracked before");
    run(&mut s, "edit.pasteFormat", json!({}));
    let c = at_start(&s);
    assert!(c.ins.is_some(), "Paste Formatting kept the insertion mark");
    assert_eq!(c.bold, Some(true));
}

/// #8068: A text box reachable only inside nested shape groups survives mutating Session commands
/// (which call `prune_text_boxes`) and copy/paste adoption, while an unreachable box is pruned.
#[test]
fn nested_group_text_box_survives_mutating_session_commands() {
    use doc4me_doc::para::{GroupChild, InlineObject, ShapeKind};
    use doc4me_doc::{CharProps, Document, Paragraph, PartKind, Path, para_block};

    let mut d = Document::from_text("body");
    let para_of = |t: &str| vec![para_block(Paragraph::with_text(t, CharProps::default()))];
    let nested_tb = d.add_part(PartKind::TextBox, para_of("nested group box"));
    let orphan_tb = d.add_part(PartKind::TextBox, para_of("orphan box"));

    let shape = InlineObject::Shape {
        kind: ShapeKind::TextBox,
        w: 50.0,
        h: 20.0,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        float: Default::default(),
        story: Some(nested_tb),
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let group = |obj: InlineObject| InlineObject::Group {
        w: 100.0,
        h: 100.0,
        float: Default::default(),
        ch_w: 100.0,
        ch_h: 100.0,
        children: vec![GroupChild { x: 0.0, y: 0.0, obj }],
        canvas: None,
    };
    d.insert_object(&Pos::body(0, 0), group(group(shape)), &CharProps::default()).unwrap();

    let mut s = Session::new(d);
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "text.insert", json!({"text": " edited"}));

    assert!(s.doc.parts.contains_key(&nested_tb), "nested group text box must survive prune");
    assert!(!s.doc.parts.contains_key(&orphan_tb), "unreachable text box must still be pruned");
    assert_eq!(s.doc.plain_text(StoryRef::Part(nested_tb)), "nested group box");
    let objs = &s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().objects;
    assert_eq!(objs.len(), 1);
    assert_eq!(objs[0].text_boxes(), vec![nested_tb]);

    // Copy/paste adopts the nested-group text box into a fresh story via text_box_slots() and survives prune.
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let ids: Vec<u32> = s.doc.para(StoryRef::Body, &Path::top(0)).unwrap().objects.iter().flat_map(InlineObject::text_boxes).collect();
    assert_eq!(ids.len(), 2, "original and pasted nested groups each hold a text box");
    assert_ne!(ids[0], ids[1], "pasted nested group box gets its own story id");
    for id in ids {
        assert_eq!(s.doc.plain_text(StoryRef::Part(id)), "nested group box");
    }
}

/// #9865: a template saved over the document's own file is the file now, so AutoSave goes on
/// from it instead of taking Doc4Me's own write for another program's.
#[test]
fn a_template_saved_over_the_own_file_keeps_autosave_going() {
    use serde_json::json;
    let dir = std::env::temp_dir().join(format!("doc4me-9865-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join("own.dotx").to_string_lossy().to_string();
    let mut s = crate::Session::new(doc4me_doc::Document::from_text("Mine"));
    s.run("file.save", &json!({"path": p})).unwrap();
    s.run("text.insert", &json!({"text": "more "})).unwrap();
    s.run("file.saveTemplate", &json!({"path": p})).unwrap();
    s.run("text.insert", &json!({"text": "again "})).unwrap();
    s.run("file.save", &json!({"ifUnchanged": true})).expect("the template is the file now");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A style keeps its id when it is renamed, so a later one can have that id as its name, in
/// another case. Renaming the first back must still see the other's name.
#[test]
fn a_renamed_style_cant_take_back_a_name_now_anothers() {
    for command in ["styles.modify", "table.modifyStyle"] {
        let mut s = s();
        run(&mut s, "insert.table", json!({"rows": 2, "cols": 2}));
        run(&mut s, "table.newStyle", json!({"name": "Mine", "apply": false}));
        run(&mut s, command, json!({"style": "Mine", "name": "Other"}));
        assert_eq!(s.doc.styles.get("Mine").map(|x| x.name.as_str()), Some("Other"), "{command}: the id stays");
        // Its old name is free until another style has it.
        run(&mut s, command, json!({"style": "Other", "name": "Mine"}));
        run(&mut s, command, json!({"style": "Mine", "name": "Other"}));
        run(&mut s, "table.newStyle", json!({"name": "mine", "apply": false}));
        assert!(s.run(command, &json!({"style": "Other", "name": "Mine"})).is_err(), "{command}: another style's name");
        let named = s.doc.styles.styles.iter().filter(|x| x.name.eq_ignore_ascii_case("mine")).count();
        assert_eq!(named, 1, "{command}");
        // A style may be given its own name, in another case too.
        run(&mut s, command, json!({"style": "Other", "name": "OTHER"}));
        assert_eq!(s.doc.styles.get("Mine").map(|x| x.name.as_str()), Some("OTHER"), "{command}");
    }
}

#[test]
fn a_repeated_comparison_is_still_an_edit() {
    let dir = std::env::temp_dir().join(format!("doc4me-compare-twice-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = dir.join("original.docx");
    let mut other = Session::new(doc4me_doc::Document::from_text("Original document."));
    other.run("file.save", &json!({"path": original.to_string_lossy()})).unwrap();

    let mut s = Session::new(doc4me_doc::Document::from_text("Current document."));
    let compare = json!({"original": original.to_string_lossy(), "text": "Revised document."});
    s.run("review.compare", &compare).unwrap();
    let depth = s.undo_depth();
    assert!(s.dirty);
    s.run("review.compare", &compare).unwrap();
    assert_eq!(s.undo_depth(), depth + 1, "the second comparison is an edit of its own");
    assert!(s.dirty, "the comparison result is unsaved");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn thesaurus_at_a_caret_looks_up_a_quoted_word_without_its_quotes() {
    // The word unit now takes `’`, so `‘good’` gives `good’`; the lookup drops enclosing quotes.
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "a ‘good’ day"}));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 6}}));
    let r = run(&mut s, "review.thesaurus", json!({}));
    assert_eq!(r["word"], json!("good"));
    assert!(r["synonyms"].as_array().is_some_and(|a| !a.is_empty()), "{r}");
}

#[test]
fn the_word_a_synonym_replaces_keeps_its_quotes() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "a ‘good’ day don’t"}));
    let word = |s: &mut Session, off: usize| {
        run(s, "caret.set", json!({"pos": Pos::body(0, off)}));
        let (a, b) = crate::cmd::review::thesaurus_word(s, &s.sel.focus).unwrap();
        s.doc.para_at(&a).unwrap().text[a.off..b.off].to_string()
    };
    assert_eq!(word(&mut s, 6), "good");
    assert_eq!(word(&mut s, 20), "don’t");
}
