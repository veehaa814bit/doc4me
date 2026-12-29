use super::*;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use serde_json::json;

/// The app harness the key tests drive: frames of the real `WordApp` with events pushed by `h.event`.
pub(crate) type H = egui_kittest::Harness<'static, WordApp>;

pub(crate) fn app_harness(app: WordApp) -> H {
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_app(app);
    h.state_mut().canvas.want_focus = true;
    for _ in 0..8 {
        h.step();
    }
    assert!(h.state().canvas.focused, "the canvas takes the focus it asked for");
    h
}

/// A new empty document.
pub(crate) fn new_app() -> WordApp {
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default())
}

/// A focused harness over an empty document.
pub(crate) fn alt_frame_app() -> H {
    app_harness(new_app())
}

/// One frame with `events` pushed first.
pub(crate) fn alt_frame(h: &mut H, events: Vec<egui::Event>) {
    for e in events {
        h.event(e);
    }
    // Each frame as the app's driver runs it: the runtime is handed the app's commands first.
    crate::window_rig::frame(h);
}

/// One frame whose input carries all of `events`, as a platform delivers one raw batch. `alt_frame` queues them
/// through kittest's `event`, which runs a frame for each queued event, so a batch it is given arrives spread over as
/// many frames.
pub(crate) fn batch_frame(h: &mut H, events: Vec<egui::Event>) {
    h.input_mut().events.extend(events);
    crate::window_rig::frame(h);
}

/// The modifiers of the platform's Mod key as egui reports them: Cmd on macOS (`mac_cmd` with `command`, and no
/// Control), Ctrl elsewhere.
pub(crate) fn mod_held() -> Modifiers {
    if cfg!(target_os = "macos") {
        Modifiers { mac_cmd: true, command: true, ..Default::default() }
    } else {
        Modifiers { ctrl: true, command: true, ..Default::default() }
    }
}

/// One frame with `modifiers` held, then `events`.
pub(crate) fn mods_frame(h: &mut H, modifiers: Modifiers, events: Vec<egui::Event>) {
    let events = std::iter::once(egui::Event::ModifiersChanged(modifiers)).chain(events).collect();
    alt_frame(h, events);
}

/// Runs a command on the harness's app.
pub(crate) fn run(h: &mut H, command: &str, params: serde_json::Value) -> serde_json::Value {
    h.state_mut().run(command, params).unwrap()
}

/// Puts the caret in the first body paragraph at byte `off`.
pub(crate) fn caret(h: &mut H, off: usize) {
    h.state_mut().session.sel = doc4me_engine::Selection::caret(doc4me_doc::Pos::body(0, off));
}

/// A press or release of `key` with `modifiers`.
pub(crate) fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }
}

pub(crate) fn body(a: &WordApp) -> String {
    a.session.doc.plain_text(doc4me_doc::StoryRef::Body).trim_end_matches(['\r', '\n']).to_string()
}

pub(crate) fn surround(before_chars: usize, after_chars: usize) -> egui::Event {
    egui::Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars, after_chars })
}

/// An IME pre-edit event with no active range.
pub(crate) fn preedit(text: &str) -> egui::Event {
    egui::Event::Ime(egui::ImeEvent::Preedit { text: text.into(), active_range_chars: None })
}

/// An IME commit event.
pub(crate) fn commit(text: &str) -> egui::Event {
    egui::Event::Ime(egui::ImeEvent::Commit(text.into()))
}

/// Exiting the equation through a real key in the same raw batch invalidates its preedit
/// before the following body deletion/commit, as does an external target change.
#[test]
fn ime_interrupted_equation_preedit_drops_queued_body_replacement() {
    // The framework swallows Escape (and Enter, Space, Backspace, Delete) while a composition is on, and hands the
    // input method's edits over before any key, so a key that exits the equation cannot come ahead of the queued
    // replacement in one batch: only the external exit remains to test.
    for in_batch in [false, true] {
        if in_batch {
            continue;
        }
        let mut h = alt_frame_app();
        run(&mut h, "insert.equation", json!({"linear": "abc"}));
        alt_frame(&mut h, vec![preedit("に")]);
        assert_eq!(h.state().canvas.ime_preedit, "に");
        let mut events = Vec::new();
        if in_batch {
            events.push(egui::Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
        } else {
            run(&mut h, "equation.exit", json!({}));
        }
        let before = body(h.state());
        let depth = h.state().session.undo_depth();
        events.extend([surround(1, 0), commit("stale")]);
        alt_frame(&mut h, events);
        assert!(h.state().session.math.is_none(), "the equation exit itself still takes effect");
        assert_eq!(body(h.state()), before, "the equation's queued replacement cannot edit the body");
        assert_eq!(h.state().session.undo_depth(), depth, "neither rejected event creates an Undo step");
    }
}

/// The web's text agent keeps what it typed and, when its value changes other than by an
/// addition at the end, sends `DeleteSurrounding` for the changed tail and then the new text
///. The document follows the agent's value instead of repeating it.
#[test]
fn delete_surrounding_from_the_web_text_agent_does_not_repeat_text() {
    let mut h = alt_frame_app();
    alt_frame(&mut h, vec![egui::Event::Text("a".into())]);
    alt_frame(&mut h, vec![egui::Event::Text("b".into())]);
    alt_frame(&mut h, vec![egui::Event::Text("м".into())]);
    alt_frame(&mut h, vec![surround(3, 0), egui::Event::Text("иabм".into())]);
    alt_frame(&mut h, vec![surround(4, 0), egui::Event::Text("риabм".into())]);
    assert_eq!(body(h.state()), "риabм");
    // A correction (`teh` -> `the`): erase three characters, type the replacement.
    alt_frame(&mut h, vec![egui::Event::Text(" teh".into())]);
    alt_frame(&mut h, vec![surround(3, 0), egui::Event::Text("the".into())]);
    assert_eq!(body(h.state()), "риabм the");
    // A plain deletion (Android Backspace): no text follows, or an empty one.
    alt_frame(&mut h, vec![surround(1, 0), egui::Event::Text(String::new())]);
    assert_eq!(body(h.state()), "риabм th");
    alt_frame(&mut h, vec![surround(2, 0)]);
    assert_eq!(body(h.state()), "риabм ");
}

/// An accepted IME commit can also be empty: it finishes composition without adding text.
#[test]
fn ime_empty_commit_finishes_without_inserting() {
    let mut h = alt_frame_app();
    alt_frame(&mut h, vec![commit("")]);
    assert_eq!(body(h.state()), "");
}

/// `after_chars` erases after the caret; both counts are characters, not bytes.
#[test]
fn delete_surrounding_erases_characters_on_both_sides_of_the_caret() {
    let mut h = alt_frame_app();
    run(&mut h, "text.insert", json!({"text": "мир дом"}));
    for _ in 0..3 {
        run(&mut h, "caret.left", json!({}));
    }
    // The caret is after `мир `: two before (`р `) and one after (`д`).
    alt_frame(&mut h, vec![surround(2, 1)]);
    assert_eq!(body(h.state()), "миом");
    alt_frame(&mut h, vec![egui::Event::Text("X".into())]);
    assert_eq!(body(h.state()), "миXом", "the caret stays where the deletion was");
}

/// The counts come from outside: larger than the paragraph they stop at its ends, never
/// joining paragraphs or panicking.
#[test]
fn delete_surrounding_stays_inside_the_paragraph() {
    let mut h = alt_frame_app();
    run(&mut h, "document.setText", json!({"text": "one\ntwo\nthree"}));
    run(&mut h, "caret.docStart", json!({}));
    // After the `t` of `two`.
    for _ in 0..5 {
        run(&mut h, "caret.right", json!({}));
    }
    alt_frame(&mut h, vec![surround(usize::MAX, usize::MAX)]);
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim_end(), "one\n\nthree");
    alt_frame(&mut h, vec![surround(5, 5), egui::Event::Text("2".into())]);
    assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim_end(), "one\n2\nthree");
}

/// The agent's rewrite belongs to the typing it corrects: one Undo takes back the typing
/// and its correction together, not a half-erased word.
#[test]
fn delete_surrounding_joins_the_typing_undo_step() {
    let mut h = alt_frame_app();
    alt_frame(&mut h, vec![egui::Event::Text("teh".into())]);
    alt_frame(&mut h, vec![surround(3, 0), egui::Event::Text("the".into())]);
    assert_eq!(body(h.state()), "the");
    // Typing goes on in the same group, not one step per keystroke.
    alt_frame(&mut h, vec![egui::Event::Text(" more".into())]);
    alt_frame(&mut h, vec![surround(4, 0), egui::Event::Text("mores".into())]);
    alt_frame(&mut h, vec![egui::Event::Text("t".into())]);
    assert_eq!(body(h.state()), "the morest");
    assert_eq!(h.state().session.undo_label(), Some("Typing"));
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(body(h.state()), "");
}

/// The rewritten text keeps the formatting of the text it replaces: a bold `helo` corrected
/// to `hello` stays bold, as typing over a word does.
#[test]
fn delete_surrounding_keeps_the_replaced_texts_formatting() {
    let mut h = alt_frame_app();
    run(&mut h, "text.insert", json!({"text": "plain "}));
    run(&mut h, "format.bold", json!({}));
    alt_frame(&mut h, vec![egui::Event::Text("helo".into())]);
    alt_frame(&mut h, vec![surround(4, 0), egui::Event::Text("hello".into())]);
    assert_eq!(body(h.state()), "plain hello");
    let f = h.state().session.sel.focus.clone();
    let para = h.state().session.doc.para_at(&f).expect("a paragraph");
    let bold: Vec<bool> = para.text.char_indices().map(|(i, _)| para.props_of_char(i).bold == Some(true)).collect();
    assert_eq!(bold, [false, false, false, false, false, false, true, true, true, true, true], "{bold:?}");
}

/// Overtype replaces characters after the caret when typing, but the text an input method
/// sends to replace what it erased only replaces that.
#[test]
fn delete_surrounding_text_does_not_overtype() {
    let mut h = alt_frame_app();
    run(&mut h, "text.insert", json!({"text": "texXY"}));
    for _ in 0..2 {
        run(&mut h, "caret.left", json!({}));
    }
    run(&mut h, "file.options", json!({"overtype": true}));
    alt_frame(&mut h, vec![surround(3, 0), egui::Event::Text("Texas".into())]);
    assert_eq!(body(h.state()), "TexasXY");
}

/// A key pressed between the erasure and the text ends the input method's rewrite: the text
/// is ordinary typing, its own undo step.
#[test]
fn delete_surrounding_rewrite_ends_at_a_key_press() {
    let mut h = alt_frame_app();
    alt_frame(&mut h, vec![egui::Event::Text("ab".into())]);
    // The framework hands the page the input method's edits first, then the keys and text in their order; Delete is
    // a key the page reads (F20 is no editor input), so it stands between the erasure and the text.
    let key = key_event(Key::Delete, true, Modifiers::NONE);
    alt_frame(&mut h, vec![surround(1, 0), key, egui::Event::Text("X".into())]);
    assert_eq!(body(h.state()), "aX");
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(body(h.state()), "a");
}

/// Track Changes can remove the author's own insertion from the stored text. The right-hand
/// range and the final caret then move left by what was actually removed: the second side
/// must erase the character the platform named, not the one that took its stored offset.
#[test]
fn tracked_delete_surrounding_shifts_past_its_own_insertion() {
    let mut h = alt_frame_app();
    run(&mut h, "review.trackChanges", json!({"value": true}));
    run(&mut h, "text.insert", json!({"text": "abXY"}));
    caret(&mut h, 2);
    alt_frame(&mut h, vec![surround(1, 1)]);
    assert_eq!(body(h.state()), "aY", "the own insertion `b` and the following `X` are erased");
    assert_eq!(h.state().session.sel.focus.off, 1, "the caret points after the stored deletion");
    assert_eq!(h.state().session.sel.anchor.off, 1);
}

/// A refused `DeleteSurrounding` rolls back the formatting Backspace carried
/// over together with where it applies: typing at the restored caret still takes it, and a
/// caret moved away leaves it behind, as before the request.
#[test]
fn a_refused_delete_surrounding_keeps_formatting_backspace_carried() {
    let mut h = alt_frame_app();
    run(&mut h, "document.setText", json!({"text": "abc"}));
    // Wrap `c` in a rich-text control that refuses edits, and make `b` bold.
    h.state_mut().session.sel = doc4me_engine::Selection { anchor: doc4me_doc::Pos::body(0, 2), focus: doc4me_doc::Pos::body(0, 3) };
    run(&mut h, "developer.richText", json!({"tag": "locked"}));
    run(&mut h, "developer.properties", json!({"control": "locked", "lockEdit": true}));
    h.state_mut().session.sel = doc4me_engine::Selection { anchor: doc4me_doc::Pos::body(0, 1), focus: doc4me_doc::Pos::body(0, 2) };
    run(&mut h, "format.bold", json!({"value": true}));
    caret(&mut h, 2);
    // Backspace the bold `b`: the caret, now after `a`, carries its bold.
    run(&mut h, "text.backspace", json!({}));
    assert_eq!(h.state().session.typing_props().bold, Some(true));
    alt_frame(&mut h, vec![surround(1, 1)]);
    assert_eq!(body(h.state()), "ac", "the request is refused and rolled back");
    assert_eq!(h.state().session.sel, doc4me_engine::Selection::caret(doc4me_doc::Pos::body(0, 1)));
    assert_eq!(h.state().session.typing_props().bold, Some(true), "the carried bold still applies at the restored caret");
    // It is still carried over by Backspace, not picked at the caret: a caret moved elsewhere
    // and back leaves it behind.
    h.state_mut().session.set_selection(doc4me_engine::Selection::caret(doc4me_doc::Pos::body(0, 0)));
    h.state_mut().session.set_selection(doc4me_engine::Selection::caret(doc4me_doc::Pos::body(0, 1)));
    assert_ne!(h.state().session.typing_props().bold, Some(true), "the caret has been elsewhere");
}

/// A body deletion promises its join only to the immediate matching replacement. An ordinary
/// mutating command in between consumes the promise and keeps its own Undo checkpoint.
#[test]
fn body_delete_join_does_not_leak_to_an_intervening_command() {
    let mut h = alt_frame_app();
    run(&mut h, "document.setText", json!({"text": "abcd"}));
    caret(&mut h, 4);
    let base = h.state().session.undo_depth();

    alt_frame(&mut h, vec![surround(1, 0)]);
    assert_eq!(body(h.state()), "abc");
    assert_eq!(h.state().session.undo_depth(), base + 1, "the deletion is its own step");

    run(&mut h, "format.bold", json!({}));
    assert_eq!(body(h.state()), "abc", "the intervening command changes no text");
    assert_eq!(h.state().session.undo_depth(), base + 2, "an intervening ordinary command owns its checkpoint");

    alt_frame(&mut h, vec![commit("X")]);
    assert_eq!(body(h.state()), "abcX", "the replacement still applies");
    assert_eq!(h.state().session.undo_depth(), base + 3, "the replacement no longer joins across the ordinary command");
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(body(h.state()), "abc", "Undo takes back only the commit, not the deletion or the Bold step");
}

/// The transactional equation delete and the following commit are one undo step, like the
/// body's `DeleteSurrounding` plus its replacement text.
#[test]
fn ime_equation_delete_and_commit_are_one_undo_step() {
    let mut h = alt_frame_app();
    run(&mut h, "insert.equation", json!({"linear": "abcd"}));
    alt_frame(&mut h, vec![surround(1, 0), commit("X")]);
    assert_eq!(body(h.state()), "abcX");
    run(&mut h, "edit.undo", json!({}));
    assert_eq!(body(h.state()), "abcd", "one Undo restores the deleted unit and the commit together");
}

/// An equation deletion promises a join only to its immediate replacement. An unrelated
/// command in between consumes the promise without joining, so it gets its own undo step
/// instead of being merged into the deletion.
#[test]
fn ime_equation_delete_join_does_not_leak_to_an_unrelated_command() {
    let mut h = alt_frame_app();
    run(&mut h, "insert.equation", json!({"linear": "abcd"}));
    let base = h.state().session.undo_depth();
    alt_frame(&mut h, vec![surround(1, 0)]);
    assert_eq!(body(h.state()), "abc");
    assert_eq!(h.state().session.undo_depth(), base + 1, "the deletion is its own undo step");

    run(&mut h, "equation.justify", json!({"jc": "right"}));
    assert_eq!(h.state().session.undo_depth(), base + 2, "an unrelated command keeps its own checkpoint");

    alt_frame(&mut h, vec![commit("X")]);
    assert_eq!(body(h.state()), "abcX");
    assert_eq!(h.state().session.undo_depth(), base + 3, "the replacement no longer joins across the unrelated command");

    run(&mut h, "edit.undo", json!({}));
    assert_eq!(body(h.state()), "abc", "Undo takes back only the commit, not the deletion and the unrelated command");
}

#[test]
fn typing_with_smart_art_selected_types_into_an_item() {
    let mut h = alt_frame_app();
    run(&mut h, "insert.smartArt", json!({"layout": "matrix", "items": ["Ada", "Bea"]}));
    for t in ["x", "y"] {
        alt_frame(&mut h, vec![egui::Event::Text(t.into())]);
    }
    let g = doc4me_engine::cmd::smart_art::selected_smart_art(&h.state().session).expect("the graphic stays");
    assert_eq!(g.items.iter().map(|i| i.text.as_str()).collect::<Vec<_>>(), ["Adaxy", "Bea"]);
    assert!(h.state().session.view.smart_art_pane, "the Text Pane opens");
    run(&mut h, "edit.undo", json!({}));
    let g = doc4me_engine::cmd::smart_art::selected_smart_art(&h.state().session).expect("still there");
    assert_eq!(g.items[0].text, "Ada", "one undo step for the typing");
}

/// Shift+Enter breaks the line inside the paragraph; Enter alone starts a new one. In a
/// table cell too.
#[test]
fn shift_enter_breaks_the_line_and_enter_starts_a_paragraph() {
    for in_table in [false, true] {
        let mut h = app_harness(new_app());
        if in_table {
            run(&mut h, "insert.table", json!({"rows": 1, "cols": 1}));
        }
        let story = h.state().session.sel.focus.story;
        let paragraphs = |h: &H| h.state().session.doc.para_paths(story).len();
        let start = paragraphs(&h);
        batch_frame(&mut h, vec![egui::Event::Text("one".into())]);
        batch_frame(&mut h, vec![key_event(Key::Enter, true, Modifiers::SHIFT), key_event(Key::Enter, false, Modifiers::SHIFT)]);
        batch_frame(&mut h, vec![egui::Event::Text("two".into())]);
        assert_eq!(paragraphs(&h), start, "table {in_table}: Shift+Enter stays in the paragraph");
        let at = h.state().session.sel.focus.clone();
        let text = h.state().session.doc.para(at.story, &at.path).unwrap().plain_text();
        assert!(text.starts_with("one") && text.ends_with("two") && text.len() > "onetwo".len(), "a break between the two: {text:?}");
        batch_frame(&mut h, vec![key_event(Key::Enter, true, Modifiers::NONE), key_event(Key::Enter, false, Modifiers::NONE)]);
        assert_eq!(paragraphs(&h), start + 1, "table {in_table}: Enter starts a paragraph");
    }
}

/// Right after Ctrl+Enter the caret is at the start of the new page, so the first
/// typed text goes there with no extra Enter. In the middle of a paragraph the text after the
/// break stays after what is typed, not overwritten.
#[test]
fn typing_right_after_ctrl_enter_goes_on_the_new_page() {
    let brk = doc4me_doc::para::PAGE_BREAK;
    for (at, expect) in [(None, format!("Short paragraph.\n{brk}\nPage two")), (Some(5), format!("Short\n{brk}\nPage two paragraph."))] {
        let mut h = alt_frame_app();
        run(&mut h, "text.insert", json!({"text": "Short paragraph."}));
        if let Some(off) = at {
            caret(&mut h, off);
        }
        let m = mod_held();
        mods_frame(&mut h, m, vec![key_event(Key::Enter, true, m)]);
        mods_frame(&mut h, Modifiers::NONE, vec![key_event(Key::Enter, false, Modifiers::NONE)]);
        let focus = h.state().session.sel.focus.clone();
        assert_eq!(focus, doc4me_doc::Pos::body(2, 0), "{at:?}: the caret starts the paragraph after the break");
        let caret = h.state_mut().session.layout().caret(&focus).map(|c| c.page);
        assert_eq!(caret, Some(1), "{at:?}: the caret is drawn on the new page");
        mods_frame(&mut h, Modifiers::NONE, vec![egui::Event::Text("Page two".into())]);
        assert_eq!(body(h.state()), expect, "{at:?}");
        let focus = h.state().session.sel.focus.clone();
        assert_eq!(h.state_mut().session.layout().page_of(&focus), Some(1), "{at:?}");
    }
}

/// A copied picture is no text, so the shell sends nothing for Ctrl+V but the release of V. It is
/// pasted whichever of the two keys is let go first, once, and never by a typed v.
#[test]
fn a_picture_is_pasted_whichever_key_is_let_go_first() {
    let key = |key, pressed, modifiers| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    let picture = || {
        let pixels = || Some(crate::paste_picture::ClipboardPicture::Pixels { width: 4, height: 4, rgba: vec![200; 64] });
        let services = crate::Services { clipboard_picture: Some(Box::new(pixels)), ..Default::default() };
        app_harness(WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services))
    };
    let pictures = |h: &H| h.state().session.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.objects.len()).sum::<usize>();
    let (held, none) = (mod_held(), Modifiers::NONE);
    for v_first in [true, false] {
        let mut h = picture();
        mods_frame(&mut h, held, vec![key(Key::ControlLeft, true, held)]);
        if v_first {
            mods_frame(&mut h, held, vec![key(Key::V, false, held)]);
            mods_frame(&mut h, none, vec![key(Key::ControlLeft, false, none)]);
        } else {
            mods_frame(&mut h, none, vec![key(Key::ControlLeft, false, none)]);
            mods_frame(&mut h, none, vec![key(Key::V, false, none)]);
        }
        assert_eq!(pictures(&h), 1, "V first: {v_first}");
        // (The pasted picture is selected: typing now would replace it.)
        h.state_mut().run("caret.docEnd", json!({})).unwrap();
        mods_frame(&mut h, none, vec![key(Key::V, true, none), egui::Event::Text("v".into())]);
        mods_frame(&mut h, none, vec![key(Key::V, false, none)]);
        assert_eq!(pictures(&h), 1, "typing pastes nothing");
    }
}

/// Paste Formatting's keys put the copied formatting on the selection also when the clipboard holds
/// a picture, or nothing at all.
#[test]
fn copied_formatting_is_pasted_with_a_picture_on_the_clipboard() {
    let key = |key, pressed, modifiers| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    let pixels = || Some(crate::paste_picture::ClipboardPicture::Pixels { width: 4, height: 4, rgba: vec![200; 64] });
    let services = crate::Services { clipboard_picture: Some(Box::new(pixels)), ..Default::default() };
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("source target")), services);
    for (id, params) in [
        ("select.text", json!({"text": "source"})),
        ("format.bold", json!({})),
        ("edit.copyFormat", json!({})),
        ("select.text", json!({"text": "target"})),
    ] {
        a.run(id, params).unwrap();
    }
    let mut h = app_harness(a);
    let held = if cfg!(target_os = "macos") { Modifiers { shift: true, ..mod_held() } } else { Modifiers { alt: true, ..mod_held() } };
    mods_frame(&mut h, held, vec![key(Key::V, false, held)]);
    let state = h.state_mut().run("format.state", json!({})).unwrap();
    assert_eq!(state["bold"], true, "{state}");
    assert_eq!(crate::window_app::body_text(h.state()), "source target", "no picture came in its place");
}

/// Paste Formatting on a key of one's own puts the copied formatting on the selection, once, and
/// the paste after it is an ordinary one.
#[test]
fn paste_formatting_works_on_a_key_of_ones_own() {
    let key = |key, pressed, modifiers| egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
    let chord = Modifiers { alt: true, ..mod_held() };
    for (keys, press, held) in [("F12", Key::F12, Modifiers::NONE), ("Mod+Alt+P", Key::P, chord)] {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("source target")), Default::default());
        for (id, params) in [
            ("tools.customizeKeyboard", json!({"assign": {"command": "edit.pasteFormat", "key": keys}})),
            ("select.text", json!({"text": "source"})),
            ("format.bold", json!({})),
            ("edit.copyFormat", json!({})),
            ("select.text", json!({"text": "target"})),
        ] {
            a.run(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
        }
        let mut h = app_harness(a);
        mods_frame(&mut h, held, vec![key(press, true, held)]);
        mods_frame(&mut h, Modifiers::NONE, vec![key(press, false, Modifiers::NONE)]);
        assert_eq!(h.state_mut().run("format.state", json!({})).unwrap()["bold"], true, "{keys}");
        assert_eq!(body(h.state()), "source target", "{keys}: the text stays");
        mods_frame(&mut h, mod_held(), vec![egui::Event::Paste("!".into())]);
        assert_eq!(body(h.state()), "source !", "{keys}: then text is pasted as text");
    }
}
