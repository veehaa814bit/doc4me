use crate::Services;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use doc4me_engine::Session;
use serde_json::json;

pub(crate) fn app() -> WordApp {
    WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default())
}

pub(crate) fn options_frames(h: &mut egui_kittest::Harness<'static, WordApp>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

/// The Agents page names itself once.
#[test]
fn agents_page_has_one_heading() {
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "agents"})).unwrap();
    let mut h = crate::window_rig::builder().build_app(a);
    options_frames(&mut h, 3);
    use egui_kittest::kittest::NodeT;
    // The nav entry is a list item; every other node that carries the name is a title.
    let titles = h.query_all_by_label("Agents").filter(|n| n.accesskit_node().role() != egui::accesskit::Role::ListItem).count();
    assert_eq!(titles, 2, "the page's group and its title, no second heading");
}

/// An empty Initials box paints the initials it falls back to.
#[test]
fn empty_initials_box_paints_the_default_initials() {
    fn painted(shapes: &[egui::epaint::ClippedShape], out: &mut Vec<String>) {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
                egui::Shape::Vec(v) => v.iter().for_each(|c| walk(c, out)),
                _ => {}
            }
        }
        shapes.iter().for_each(|c| walk(&c.shape, out));
    }
    let shown = || {
        let mut a = app();
        a.session.author = "Zora Quentin".into();
        a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "general"})).unwrap();
        let mut h = crate::window_rig::builder().build_app(a);
        options_frames(&mut h, 3);
        let mut texts = Vec::new();
        painted(&h.output().shapes, &mut texts);
        texts
    };
    assert!(shown().iter().any(|t| t == "ZQ"), "empty box paints the default initials");
}

/// Lengths read as the interface's language writes their units, and can be typed that way.
#[test]
fn length_units_follow_the_interface_language() {
    use doc4me_geom::Unit;
    let mut a = app();
    a.run("file.options", json!({"units": "centimeters", "region": "ru-RU"})).unwrap();
    let mut h = crate::window_rig::builder().build_app(a);
    for (language, cm, mm, points) in [("ru", " см", " мм", " пт"), ("th", " ซม.", " มม.", " pt"), ("en", " cm", " mm", " pt")] {
        h.state_mut().run("ui.language", json!({"value": language})).unwrap();
        options_frames(&mut h, 2);
        assert_eq!([Unit::Centimeters, Unit::Millimeters, Unit::Points].map(crate::options::suffix), [cm, mm, points]);
        assert_eq!(crate::options::length(72.0), format!("2,54{cm}"));
        for typed in [format!("25,4{mm}"), "1 in".into(), "25.4 mm".into(), "2,54".into(), format!("72{points}")] {
            let value = crate::options::parse_length(&typed, Unit::Centimeters).unwrap();
            assert!((value - 2.54).abs() < 1e-3, "{language}: {typed} is {value}");
        }
        assert_eq!(crate::options::parse_length("2 xyz", Unit::Centimeters), None);
    }
}

/// Protection lets people into parts of a document by their user name, so it can't be changed here
/// while the document is protected.
#[test]
fn the_user_name_is_fixed_while_the_document_is_protected() {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let mut a = app();
    a.session.author = "Zora".into();
    a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "general"})).unwrap();
    let mut h = crate::window_rig::builder().build_app(a);
    options_frames(&mut h, 3);
    let off = |h: &egui_kittest::Harness<'_, WordApp>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "User name:").accesskit_node().is_disabled()
    };
    assert!(!off(&h));
    h.state_mut().run("review.restrict", json!({"mode": "readOnly"})).unwrap();
    options_frames(&mut h, 2);
    assert!(off(&h));
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "User name:").click();
    options_frames(&mut h, 2);
    h.event(egui::Event::Text("Somebody".into()));
    options_frames(&mut h, 2);
    assert_eq!(h.state().session.author, "Zora");
}

/// The custom dictionary's path is taken on Enter, not on every key, which would pass through
/// other files' names. Leaving the page, or a change from elsewhere, drops what wasn't applied.
#[test]
fn a_dictionary_path_waits_for_enter() {
    use egui_kittest::kittest::{NodeT as _, Queryable as _};
    let dir = std::env::temp_dir().join(format!("doc4me-dictionary-path-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (short, long) = (dir.join("notes"), dir.join("notes.dic"));
    std::fs::write(&short, "a private note").unwrap();
    std::fs::write(&long, "zorble\n").unwrap();
    let typed = |h: &egui_kittest::Harness<'_, WordApp>| {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Dictionary file:").accesskit_node().value().unwrap_or_default()
    };
    let enter_text = |h: &mut egui_kittest::Harness<'static, WordApp>, text: &str| {
        let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Dictionary file:");
        field.scroll_to_me();
        field.click();
        options_frames(h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        for c in text.chars() {
            h.event(egui::Event::Text(c.to_string()));
            options_frames(h, 1);
        }
    };
    let mut a = app();
    a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "proofing"})).unwrap();
    let mut h = crate::window_rig::builder().with_size(egui::vec2(1200.0, 1600.0)).build_app(a);
    options_frames(&mut h, 3);

    enter_text(&mut h, long.to_str().unwrap());
    assert_eq!((h.state().session.prefs.custom_dictionary.clone(), typed(&h)), (None, long.to_string_lossy().into_owned()));
    // Another page and back: the unapplied path is gone.
    for pane in ["general", "proofing"] {
        h.state_mut().run("ui.backstage", json!({"value": true, "page": "options", "pane": pane})).unwrap();
        options_frames(&mut h, 4);
    }
    assert_eq!(typed(&h), "");

    enter_text(&mut h, long.to_str().unwrap());
    h.key_press(egui::Key::Enter);
    options_frames(&mut h, 3);
    assert_eq!(h.state().session.prefs.custom_dictionary.as_deref(), long.to_str());
    assert_eq!(std::fs::read_to_string(&short).unwrap(), "a private note");

    enter_text(&mut h, "half typed");
    h.state_mut().run("file.options", json!({"customDictionary": "auto"})).unwrap();
    options_frames(&mut h, 3);
    assert_eq!(typed(&h), "", "a change from elsewhere wins");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Interface size takes any whole percentage, not only the listed ones, once it is typed.
#[test]
fn interface_size_takes_a_size_between_the_choices() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable as _;
    let mut a = crate::WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
    a.run("ui.backstage", serde_json::json!({"value": true, "page": "options", "pane": "general"})).unwrap();
    let mut h = crate::window_app::harness(a);
    crate::window_rig::frames(&mut h, 4);
    let field =
        |h: &crate::window_rig::Window| h.query_all_by_role(Role::TextInput).find(|n| n.value().is_some_and(|v| v.contains("100"))).unwrap().rect();
    let at = field(&h).center();
    h.event(egui::Event::PointerMoved(at));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE });
        crate::window_rig::frames(&mut h, 2);
    }
    h.event(egui::Event::Text("137".into()));
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(h.state().ui.interface_size.percent(), 100, "not before it is typed");
    for pressed in [true, false] {
        h.event(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE });
    }
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(h.state().ui.interface_size.percent(), 137);
}

/// The paper and the smoothing of the page on screen are chosen here too, not only on the View tab.
#[test]
fn the_page_on_screen_has_its_colour_and_smoothing_here() {
    use egui::accesskit::Role;
    use egui_kittest::kittest::Queryable;
    let mut a = app();
    a.run("ui.backstage", json!({"value": true, "page": "options", "pane": "general"})).unwrap();
    let mut h = crate::window_rig::builder().build_app(a);
    options_frames(&mut h, 3);
    let pick = |h: &mut egui_kittest::Harness<'static, WordApp>, name: &str, choice: &str| {
        h.get_by_role_and_label(Role::ComboBox, name).click();
        options_frames(h, 3);
        h.query_all_by_label(choice).last().expect("the choice is listed").click();
        options_frames(h, 3);
    };
    pick(&mut h, "Screen paper color:", "Cream");
    pick(&mut h, "Screen text smoothing:", "Subpixel");
    let prefs = &h.state().session.prefs;
    assert_eq!((prefs.screen_paper.as_deref(), prefs.screen_text_smoothing.as_deref()), (Some("cream"), Some("subpixel")));
    pick(&mut h, "Screen paper color:", "Document");
    pick(&mut h, "Screen text smoothing:", "System");
    let prefs = &h.state().session.prefs;
    assert_eq!((prefs.screen_paper.as_deref(), prefs.screen_text_smoothing.as_deref()), (None, None), "the first choice is the default");
}
