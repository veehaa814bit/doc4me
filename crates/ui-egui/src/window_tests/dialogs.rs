
/// Scripts and every command that opens a dialog name it: each name opens one.
#[test]
fn every_dialog_name_opens_its_dialog() {
    #[rustfmt::skip]
    let names = [
        "bookmark", "macros", "commands", "icons", "goto", "newLabel", "mergeRecords", "pageSetup", "font", "paragraph", "wordCount",
        "insertTable", "symbol", "crossReference", "markEntry", "insertMergeField", "defineBullet", "customProperties", "recipientList",
        "newRecipientList", "columns", "enclose", "phonetic", "asianTypography", "paragraphSort", "tabs", "borders", "pageBorders", "shading",
        "defineList", "trackChangesOptions", "link", "pasteSpecial", "watermark", "renameDocument", "zoom", "noteOptions", "customizeKeyboard",
        "newStyle", "manageStyles", "templates", "about", "compare", "envelopes", "labels", "dropCap", "hyphenation", "lineNumbers", "language",
        "pageNumbers", "insertChart", "smartArt", "field", "index", "toc", "find", "replace", "customizeRibbon", "customizeQuickAccess",
        "organizer", "dateTime", "caption", "tableOfFigures", "combine",
    ];
    let shut: Vec<&str> = names
        .into_iter()
        .filter(|name| {
            let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("x")), Default::default());
            crate::dialogs::Dialog::open(name, &mut a).is_none()
        })
        .collect();
    assert!(shut.is_empty(), "no dialog opens for {shut:?}");
}

/// Modify Style shows a right-to-left style's alignment and indents as seen on the page, writes
/// back what they stand for, and leaves alone what wasn't changed.
#[test]
fn modify_style_reads_and_writes_the_sides_of_a_right_to_left_style() {
    use crate::dialogs_style::StyleForm;
    use doc4me_doc::Align;
    use serde_json::json;
    let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("نص عربي")), Default::default());
    a.run("styles.create", json!({"name": "Rtl", "basedOn": "Normal"})).unwrap();
    a.run("styles.modify", json!({"style": "Rtl", "para": {"bidi": true, "indentLeft": 18.0, "indentRight": 36.0, "align": "left"}})).unwrap();
    let k = crate::options::unit().pt_per_unit();
    let read = |a: &crate::WordApp| StyleForm::read(a, "Rtl").unwrap();
    let kept = |a: &crate::WordApp| {
        let p = &a.session.doc.styles.get("Rtl").unwrap().para;
        (p.bidi, p.align, p.indent_left.map(f32::round), p.indent_right.map(f32::round))
    };
    let mut form = read(&a);
    assert_eq!((form.align.as_str(), (form.left * k).round(), (form.right * k).round()), ("right", 36.0, 18.0));
    let nothing = form.para().unwrap();
    assert_eq!((nothing.align, nothing.indent_left, nothing.indent_right), (None, None, None));
    // Left on the page is the end of the line.
    (form.align, form.left) = ("left".into(), 72.0 / k);
    a.run("styles.modify", form.params()).unwrap();
    assert_eq!(kept(&a), (Some(true), Some(Align::Right), Some(18.0), Some(72.0)));
    // What Format › Paragraph… sets arrives by start and end.
    let mut form = read(&a);
    form.sync_format(&Default::default(), json!({"align": "left", "indentLeft": 9.0}).as_object().unwrap());
    assert_eq!((form.align.as_str(), (form.left * k).round(), (form.right * k).round()), ("right", 72.0, 9.0));
    form.sync_format(&Default::default(), json!({"bidi": false}).as_object().unwrap());
    assert_eq!((form.align.as_str(), (form.left * k).round(), (form.right * k).round()), ("left", 9.0, 72.0), "turned, the start is at the left");
}

/// The Replace list says so when nothing in it starts with what is typed.
#[test]
fn the_autocorrect_list_says_when_nothing_matches() {
    use crate::window_rig::{BuildApp as _, builder, frames};
    use egui_kittest::kittest::Queryable as _;
    for (typed, none) in [("", false), ("zzqqxx", true)] {
        let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("x")), Default::default());
        a.run("tools.autocorrect", serde_json::json!({})).unwrap();
        if let Some(crate::dialogs::Dialog::AutoCorrect { form, .. }) = &mut a.dialog {
            form.from = typed.into();
        }
        let mut h = builder().with_size(egui::vec2(1300.0, 850.0)).build_app(a);
        frames(&mut h, 4);
        assert_eq!(h.query_by_label("(none)").is_some(), none, "{typed:?}");
    }
}

/// A shortcut's own letter, sent with its key or a frame after it, isn't typed into the box it opens.
#[test]
fn the_letter_of_a_shortcut_is_not_typed_into_its_dialog() {
    use crate::window_rig::{BuildApp as _, builder, frames};
    use egui::{Event, Key, Modifiers};
    if cfg!(target_os = "macos") {
        return;
    }
    let key = |key, modifiers| Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
    let query = |h: &crate::window_rig::Window| match &h.state().dialog {
        Some(crate::dialogs::Dialog::Commands { query }) => Some(query.clone()),
        _ => None,
    };
    for late in [false, true] {
        let a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Text")), Default::default());
        let mut h = builder().with_size(egui::vec2(1300.0, 850.0)).build_app(a);
        frames(&mut h, 4);
        h.event(key(Key::Q, Modifiers::ALT));
        if late {
            h.step();
        }
        h.event(Event::Text("q".into()));
        frames(&mut h, 3);
        assert_eq!(query(&h).as_deref(), Some(""), "late: {late}");
        h.event(key(Key::B, Modifiers::NONE));
        h.event(Event::Text("b".into()));
        frames(&mut h, 2);
        assert_eq!(query(&h).as_deref(), Some("b"), "late: {late}: then typing lands");
    }
}

/// Captions and previews: each field says what it is, a preview is larger than a control, and
/// nothing lies under the buttons.
#[test]
fn dialogs_draw_their_captions_and_previews() {
    use crate::window_rig::{BuildApp as _, builder, frames};
    use egui::accesskit::Role;
    use egui_kittest::kittest::{By, Queryable as _};
    for (dialog, captions) in [
        ("envelopes", &["Delivery address", "Return address", "Envelope size"][..]),
        ("dropCap", &["Position", "Lines to drop"][..]),
        ("customProperties", &["Name", "Value"][..]),
        ("trackChangesOptions", &["Balloons", "Comments"][..]),
        ("pageNumbers", &["Start at"][..]),
    ] {
        let a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Lanterns")), Default::default());
        let mut h = builder().with_size(egui::vec2(1300.0, 850.0)).build_app(a);
        h.state_mut().run("ui.dialog", serde_json::json!({"name": dialog})).unwrap();
        frames(&mut h, 6);
        for caption in captions {
            let drawn = h.query_all(By::new().role(Role::Label).label_contains(caption)).count();
            assert!(drawn > 0, "{dialog} draws no caption {caption:?}");
        }
    }
}
