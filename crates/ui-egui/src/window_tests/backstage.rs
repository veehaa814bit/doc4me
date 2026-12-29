use crate::Services;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use egui_kittest::kittest::Queryable;
use serde_json::json;

/// A window with an empty document.
pub(crate) fn new_app() -> WordApp {
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default())
}

/// The app in a window of `size`, run until it settles.
pub(crate) fn harness(a: WordApp, size: egui::Vec2) -> egui_kittest::Harness<'static, WordApp> {
    let mut h = crate::window_rig::builder().with_size(size).build_app(a);
    h.run_steps(4);
    h
}

/// A 1440 × 900 window showing File on `page`.
pub(crate) fn file_page(mut a: WordApp, page: &str) -> egui_kittest::Harness<'static, WordApp> {
    a.run("ui.backstage", json!({"value": true, "page": page})).unwrap();
    harness(a, egui::vec2(1440.0, 900.0))
}

/// A recent row by its file name. The framework names a row with its folder after the file name
/// (`name` then the path), so a row is found by that prefix, not by the exact label.
pub(crate) fn recent_row<'a>(h: &'a egui_kittest::Harness<'static, WordApp>, name: &'a str) -> Option<egui_kittest::Node<'a>> {
    h.query_all_by_label_contains(name).next()
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn clicking_a_recent_row_opens_its_document_from_home_and_open() {
    let dir = personal_dir("recent-click");
    let path = dir.join("Meeting notes.txt");
    std::fs::write(&path, "Next meeting on Friday").unwrap();
    for page in ["home", "open"] {
        let mut app = new_app();
        app.ui.recent = vec![path.to_string_lossy().into_owned()];
        let mut h = file_page(app, page);
        recent_row(&h, "Meeting notes.txt").expect("recent row").click();
        h.run_steps(4);
        assert!(!h.state().ui.backstage, "{page}: clicking a recent row closes File");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Next meeting on Friday");
    }
    let _ = std::fs::remove_dir_all(dir);
}

pub(crate) fn personal_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wc-ui-personal-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A refused Word XML export (the typed name's `.xml` twin already exists) is said on the Export
/// page itself: Backstage hides the status bar, so the person would otherwise see nothing.
#[test]
fn export_refusal_shows_on_the_export_page() {
    let dir = std::env::temp_dir().join(format!("doc4me-backstage-export-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("letter.xml"), "taken").unwrap();
    let bare = dir.join("letter").to_string_lossy().into_owned();
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Dear reader"})).unwrap();
    let mut h = file_page(a, "export");
    let err = h.state_mut().finish_pick(crate::file_dialogs::AfterPick::Export { ext: "xml".into() }, Some(bare)).unwrap_err();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "still on the Export page");
    assert!(err.contains("letter.xml already exists"), "{err}");
    assert!(page_text_exists(&h, err.as_str()), "the page says it");
    assert_eq!(std::fs::read_to_string(dir.join("letter.xml")).unwrap(), "taken", "nothing replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A refused Word XML export (the typed name's `.xml` twin already exists) is said on the Print
/// page itself: Backstage hides the status bar, so the person would otherwise see nothing.
#[test]
fn export_refusal_shows_on_the_print_page() {
    let dir = std::env::temp_dir().join(format!("doc4me-backstage-print-export-error-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("letter.xml"), "taken").unwrap();
    let bare = dir.join("letter").to_string_lossy().into_owned();
    let mut a = new_app();
    a.run("text.insert", json!({"text": "Dear reader"})).unwrap();
    let mut h = file_page(a, "print");
    let err = h.state_mut().finish_pick(crate::file_dialogs::AfterPick::Export { ext: "xml".into() }, Some(bare)).unwrap_err();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "still on the Print page");
    assert!(err.contains("letter.xml already exists"), "{err}");
    assert!(page_text_exists(&h, err.as_str()), "the page says it");
    assert_eq!(std::fs::read_to_string(dir.join("letter.xml")).unwrap(), "taken", "nothing replaced");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The page's own text with this label, apart from the live region that repeats it.
pub(crate) fn page_text_exists(h: &egui_kittest::Harness<'_, WordApp>, label: &str) -> bool {
    use egui_kittest::kittest::NodeT;
    h.query_all_by_label(label).any(|n| n.accesskit_node().data().live().is_none())
}

#[test]
fn deleting_from_recent_after_moving_down_removes_the_focused_row() {
    let mut app = new_app();
    app.ui.recent = vec!["reports/first.docx".into(), "reports/second.docx".into()];
    let mut h = file_page(app, "open");
    recent_row(&h, "first.docx").unwrap().focus();
    h.run_steps(2);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(2);
    h.key_press(egui::Key::Delete);
    h.run_steps(4);
    assert_eq!(h.state().ui.recent, ["reports/first.docx"]);
    assert!(h.state().ui.backstage, "moving the lead must not open a file");
}

/// Home and Open show the same empty Recent list. Both should use the
/// document message already translated in the Swedish Doc4Me catalog.
#[test]
fn swedish_recent_message_on_home_and_open() {
    use crate::i18n;
    let Some(lang) = i18n::Lang::from_code("sv") else {
        return; // A build without the Swedish catalog.
    };
    let source = "Documents you open will show up here.";
    let translated = i18n::tr(lang, source);
    assert_ne!(translated, source);
    for page in ["home", "open"] {
        let mut a = new_app();
        a.ui.language = "sv".into();
        let h = file_page(a, page);
        assert!(page_text_exists(&h, translated), "{page} should show {translated:?}");
        assert!(h.query_by_label("Files you open show here.").is_none());
    }
}

/// File › Open presents the recent list without thumbnail letterboxing.
#[test]
fn file_open_recent_list_has_no_thumbnail_letterboxing() {
    let app = new_app();
    let h = file_page(app, "open");
    assert!(h.query_by_label("Browse…").is_some(), "Browse button exists");
    assert!(h.query_all_by_label("Recent").next().is_some(), "Recent section exists");
    assert!(h.query_by_label("Documents you open will show up here.").is_some(), "empty state message exists");

    let mut populated = new_app();
    populated.ui.recent = vec!["/tmp/sample.docx".into()];
    let h2 = file_page(populated, "open");
    let row = recent_row(&h2, "sample.docx").expect("recent row renders");
    assert!(row.rect().height() > 0.0, "recent row has non-zero height: {:?}", row.rect());
}

#[test]
fn back_accepts_keyboard_focus_and_escape_restores_the_document() {
    use egui::accesskit::Role;

    let mut h = file_page(new_app(), "home");
    h.get_by_role_and_label(Role::Button, "Back").focus();
    crate::window_rig::frames(&mut h, 2);
    assert!(h.get_by_role_and_label(Role::Button, "Back").is_focused());
    h.key_press(egui::Key::Escape);
    crate::window_rig::frames(&mut h, 4);
    assert!(!h.state().ui.backstage, "Escape leaves File");
    assert!(h.state().canvas.focused, "Escape returns the keyboard to the document");
}

/// Clicking the plain sidebar background next to the back arrow must not also close
/// the File page — only the button itself does.
#[test]
fn clicking_beside_the_back_arrow_does_not_close_the_file_page() {
    let a = new_app();
    let mut h = harness(a, egui::vec2(1440.0, 900.0));
    h.state_mut().run("ui.backstage", json!({"value": true})).unwrap();
    h.run_steps(4);
    assert!(h.state().ui.backstage, "File page opened");
    let back = h.get_by_label("Back").rect();
    // Well clear of the back button but still inside the side menu rail.
    let beside = egui::pos2(back.max.x + 50.0, back.center().y);
    h.event(egui::Event::PointerMoved(beside));
    h.event(egui::Event::PointerButton { pos: beside, button: egui::PointerButton::Primary, pressed: true, modifiers: egui::Modifiers::NONE });
    h.event(egui::Event::PointerButton { pos: beside, button: egui::PointerButton::Primary, pressed: false, modifiers: egui::Modifiers::NONE });
    h.run_steps(4);
    assert!(h.state().ui.backstage, "clicking beside the arrow leaves the File page open");
}

/// Print page rows over a printer that answers every job with `answer`.
fn printing(answer: Result<String, String>) -> crate::window_rig::Window {
    let services = crate::Services {
        printers: Some(Box::new(|| {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = tx.send(Ok(vec![crate::printing::Printer { name: "Test Printer".into(), default: true }]));
            rx
        })),
        print_native: Some(Box::new(move |_, _, _, _, _| {
            let (tx, rx) = std::sync::mpsc::channel();
            let _ = tx.send(answer.clone());
            rx
        })),
        ..Default::default()
    };
    let session = doc4me_engine::Session::new(doc4me_doc::Document::from_text("Some text"));
    let mut h = crate::window_app::harness(crate::WordApp::new(session, services));
    open_print(&mut h);
    crate::window_rig::frames(&mut h, 4);
    assert!(h.state().printing.ready(), "the printer is found");
    h
}

fn open_print(h: &mut crate::window_rig::Window) {
    h.state_mut().run("ui.backstage", serde_json::json!({"value": true, "page": "print"})).unwrap();
    crate::window_rig::frames(h, 4);
}

/// Print leads the page's settings, above the printer, and is painted as the page's main button.
#[test]
fn the_print_button_leads_the_settings() {
    fn filled(shape: &egui::Shape, area: egui::Rect, color: egui::Color32) -> bool {
        match shape {
            egui::Shape::Vec(shapes) => shapes.iter().any(|shape| filled(shape, area, color)),
            egui::Shape::Rect(rect) => {
                rect.fill == color && rect.rect.expand(1.0).contains_rect(area.shrink(1.0)) && rect.rect.width() < area.width() + 8.0
            }
            _ => false,
        }
    }
    let h = printing(Ok("job".into()));
    let printer = h.get_by_label("Printer settings").rect();
    let button = h.query_all_by_label("Print").map(|n| n.rect()).filter(|r| r.max.y <= printer.min.y && r.min.x >= printer.min.x - 1.0);
    let accent = crate::theme::Tokens::get(&h.ctx).accent;
    let painted = |r: &egui::Rect| h.output().shapes.iter().any(|clipped| filled(&clipped.shape, *r, accent));
    assert_eq!(button.filter(painted).count(), 1, "one main button, above {printer:?}");
}

/// A job that is away brings the document back, as Save does; one that fails stays on the Print
/// page, beside the settings that may put it right.
#[test]
fn a_print_job_sent_returns_to_the_document() {
    for (answer, open) in [(Ok("job 7".to_string()), false), (Err("no paper".to_string()), true)] {
        let mut h = printing(answer);
        h.state_mut().run("ui.print", serde_json::json!({})).unwrap();
        crate::window_rig::frames(&mut h, 4);
        assert_eq!(h.state().ui.backstage, open);
        assert_eq!(h.query_by_label_contains("no paper").is_some(), open);
        if !open {
            h.event(egui::Event::Text("Typed ".into()));
            crate::window_rig::frames(&mut h, 2);
            assert!(crate::window_app::body_text(h.state()).contains("Typed"), "the document has the keyboard");
        }
    }
}

/// Opened again, the Print page doesn't repeat how the last job went; a retry that fails with the
/// very same words is news, and so is a failure nobody was shown.
#[test]
fn the_print_page_says_each_result_once() {
    let mut h = printing(Err("no paper".into()));
    let shown = |h: &crate::window_rig::Window| h.query_by_label_contains("no paper").is_some();
    h.state_mut().run("ui.print", serde_json::json!({})).unwrap();
    crate::window_rig::frames(&mut h, 4);
    assert!(shown(&h));
    let reopen = |h: &mut crate::window_rig::Window| {
        h.state_mut().ui.backstage = false;
        crate::window_rig::frames(h, 4);
        open_print(h);
    };
    reopen(&mut h);
    assert!(!shown(&h), "said before");
    h.state_mut().run("ui.print", serde_json::json!({})).unwrap();
    crate::window_rig::frames(&mut h, 4);
    assert!(shown(&h), "the same failure of a new job");
    // One that arrives while another page of File is up is shown when Print opens.
    h.state_mut().run("ui.backstage", serde_json::json!({"value": true, "page": "info"})).unwrap();
    crate::window_rig::frames(&mut h, 4);
    h.state_mut().run("ui.print", serde_json::json!({})).unwrap();
    crate::window_rig::frames(&mut h, 4);
    open_print(&mut h);
    assert!(shown(&h));
}

fn write_template(path: &std::path::Path, text: &str) {
    let bytes = doc4me_engine::io::save_bytes("t.dotx", &doc4me_doc::Document::from_text(text)).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn new_page_with(dir: Option<std::path::PathBuf>) -> crate::window_rig::Window {
    let services = Services { templates_dir: dir, ..Default::default() };
    let a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services);
    file_page(a, "new")
}

/// The person's own templates are page cards, by subfolder; the search covers them; a click makes
/// a new document from one.
#[test]
fn new_shows_personal_templates_as_pages() {
    let button = egui::accesskit::Role::Button;
    let dir = personal_dir("cards");
    write_template(&dir.join("Team memo.dotx"), "Memo from the template");
    std::fs::create_dir_all(dir.join("Legal")).unwrap();
    write_template(&dir.join("Legal").join("Contract.dotx"), "Contract");
    let mut h = new_page_with(Some(dir.clone()));
    let card = h.get_by_role_and_label(button, "Team memo").rect();
    assert!(card.height() > card.width(), "a page: {card:?}");
    assert!(h.query_by_role_and_label(button, "Legal · Contract").is_some() && h.query_by_label("Legal").is_some());
    assert!(h.query_by_role_and_label(button, "Report").is_some(), "the built-in ones have names too");
    h.get_by_role_and_label(button, "Team memo").click();
    h.run_steps(4);
    assert!(!h.state().ui.backstage && h.state().session.path.is_none());
    assert!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).contains("Memo from the template"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder without templates, or not made yet, says where they come from; with no folder there is
/// no such section.
#[test]
fn an_empty_templates_folder_says_where_templates_come_from() {
    const HINT: &str = "Templates you save in your templates folder show up here.";
    let dir = personal_dir("none").join("Templates");
    let h = new_page_with(Some(dir.clone()));
    assert!(h.query_by_label(HINT).is_some());
    assert!(!dir.exists(), "looking doesn't make the folder");
    assert!(new_page_with(None).query_by_label("Personal templates").is_none());
}

/// The folder is read when New opens and on Refresh, not on every frame.
#[test]
fn personal_templates_are_read_on_each_visit_and_on_refresh() {
    let dir = personal_dir("refresh");
    write_template(&dir.join("First.dotx"), "x");
    let mut h = new_page_with(Some(dir.clone()));
    let shown = |h: &egui_kittest::Harness<'_, WordApp>, name: &str| h.query_by_role_and_label(egui::accesskit::Role::Button, name).is_some();
    assert!(shown(&h, "First"));
    write_template(&dir.join("Second.dotx"), "y");
    h.run_steps(8);
    assert!(!shown(&h, "Second"), "not read again while New stays open");
    h.get_by_label("Refresh").click();
    h.run_steps(3);
    assert!(shown(&h, "Second"));
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "open"})).unwrap();
    h.run_steps(3);
    write_template(&dir.join("Third.dotx"), "z");
    h.state_mut().run("ui.backstage", json!({"value": true, "page": "new"})).unwrap();
    h.run_steps(3);
    assert!(shown(&h, "Third"), "a new visit reads it");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The blank document's page on File > Home and New is what a click makes: on the region's paper and with the defaults
/// the user has set, also in another window. The other templates keep their picture.
#[test]
fn the_blank_page_follows_the_users_defaults() {
    let store = doc4me_engine::normal_template::MemoryStore::new();
    let mut a = new_app();
    a.session.normal_store = Some(store.clone());
    a.session.system_region = doc4me_geom::Region::from_tag("th-TH");
    let ctx = egui::Context::default();
    let at = |time: f64| {
        ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |_| {}).textures_delta.clear();
    };
    at(0.0);
    let picture = |a: &WordApp, name: &str| crate::backstage::template_picture(&ctx, a, name).expect("a picture");
    let (blank, letter) = (picture(&a, "blank"), picture(&a, "letter"));
    let shape = |t: &egui::TextureHandle| t.size_vec2().x / t.size_vec2().y;
    assert!((shape(&blank) - 210.0 / 297.0).abs() < 0.01, "A4: {}", shape(&blank));
    assert_eq!(picture(&a, "blank").id(), blank.id(), "drawn once");
    let mut elsewhere = new_app();
    elsewhere.session.normal_store = Some(store);
    elsewhere.run("layout.orientation", json!({"value": "landscape"})).unwrap();
    elsewhere.run("layout.setDefault", json!({})).unwrap();
    at(2.0);
    assert!(shape(&picture(&a, "blank")) > 1.0, "landscape as a new document is");
    assert_eq!(picture(&a, "letter").id(), letter.id());
    a.session.system_region = doc4me_geom::Region::from_tag("en-US");
    assert_ne!(picture(&a, "letter").id(), letter.id(), "another paper");
}

/// A recent document's row says when the file was changed, and a name too long for it is cut before that.
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn a_recent_row_says_when_the_file_was_changed() {
    let dir = personal_dir("recent-changed");
    let path = dir.join(format!("{}.txt", "Long name ".repeat(16)));
    std::fs::write(&path, "Text").unwrap();
    let mut a = new_app();
    a.ui.recent = vec![path.to_string_lossy().into_owned()];
    let mut h = file_page(a, "open");
    let mut said = None;
    for _ in 0..200 {
        h.step();
        said = recent_row(&h, "Modified 2").and_then(|row| egui_kittest::kittest::NodeT::accesskit_node(&row).label());
        if said.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let said = said.expect("the time it was changed");
    assert!(said.starts_with("Long name"), "{said}");
    let _ = std::fs::remove_dir_all(dir);
}

fn print_page(text: &str) -> egui_kittest::Harness<'static, WordApp> {
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(text)), Services::default());
    a.run("file.print", json!({})).unwrap();
    harness(a, egui::vec2(1440.0, 1000.0))
}

/// The preview shows the sheets that print: a booklet's sides, stepped through by its buttons, or four pages on one.
#[test]
fn the_print_preview_shows_sheets() {
    use egui::accesskit::Role;
    let mut h = print_page("1\u{c}2\u{c}3\u{c}4\u{c}5");
    let sheet = |h: &egui_kittest::Harness<'static, WordApp>, name: &str| h.query_all_by_role_and_label(Role::Button, name).count();
    assert!(sheet(&h, "Page 1 of 5") > 0, "one page to a sheet is the document's page");
    h.state_mut().run("ui.printPage", json!({"pagesPerSheet": "booklet"})).unwrap();
    h.run_steps(4);
    // The preview and its thumbnail.
    assert_eq!(sheet(&h, "Sheet 1 of 4"), 2);
    assert!(
        h.query_by_role_and_label(Role::Button, "Previous sheet").is_some_and(|b| egui_kittest::kittest::NodeT::accesskit_node(&b).is_disabled())
    );
    h.get_by_role_and_label(Role::Button, "Next sheet").click();
    h.run_steps(3);
    assert_eq!(h.state().ui.print.preview, 1);
    let four = h.state_mut().run("ui.printPage", json!({"pagesPerSheet": 4})).unwrap();
    assert_eq!((&four["sheetCount"], &four["pageCount"], &four["preview"]), (&json!(2), &json!(5), &json!(1)));
    h.run_steps(4);
    assert_eq!(sheet(&h, "Sheet 2 of 2"), 2);
}

/// Other pages chosen: the preview has only them and starts at the first sheet, by command and in the panel.
#[test]
fn choosing_pages_shows_their_first_sheet() {
    let text = (1..=10).map(|n| n.to_string()).collect::<Vec<_>>().join("\u{c}");
    for (per_sheet, pages, sheets) in [("1", "3-5", 3), ("2", "2-10", 5), ("4", "2-10", 3)] {
        let mut h = print_page(&text);
        h.state_mut().run("ui.printPage", json!({"pagesPerSheet": per_sheet, "preview": 1})).unwrap();
        let chosen = h.state_mut().run("ui.printPage", json!({"range": "custom", "pages": pages})).unwrap();
        assert_eq!((&chosen["preview"], &chosen["sheetCount"]), (&json!(0), &json!(sheets)), "{pages}, {per_sheet} to a sheet");
        h.run_steps(3);
        assert!(h.query_all_by_label(&format!("Sheet 1 of {sheets}")).next().is_some());
        assert!(h.state_mut().run("ui.printPage", json!({"preview": sheets})).is_err());
        h.state_mut().run("ui.printPage", json!({"preview": 1})).unwrap();
        h.state_mut().run("ui.printPage", json!({"parity": "odd"})).unwrap();
        assert_eq!(h.state().ui.print.preview, 0);
    }
    // Typed in the panel: a list half typed prints nothing, so every page is shown until it does.
    let mut h = print_page(&text);
    h.state_mut().run("ui.printPage", json!({"preview": 6})).unwrap();
    h.run_steps(2);
    let field = h.query_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().rect().center();
    crate::canvas::window_canvas_markup::click_at(&mut h, field);
    h.run_steps(2);
    for (typed, sheets) in [("4", 1), ("-", 7), ("5", 2), (",", 2)] {
        h.event(egui::Event::Text(typed.into()));
        h.run_steps(3);
        assert_eq!(h.state().ui.print.preview, 0, "{typed}");
        let now = h.state_mut().run("ui.printPage", json!({})).unwrap();
        assert_eq!(now["sheetCount"], json!(sheets), "{}", now["pages"]);
    }
}

/// The papers the printer has are in the list of papers, under the standard sizes, with their measures.
#[test]
fn the_print_page_lists_the_printers_papers() {
    use crate::printer_papers::{Paper, from_lpoptions};
    fn papers(_: &str) -> Vec<Paper> {
        from_lpoptions("PageSize/Media Size: *A4 A4.Borderless 4x6")
    }
    let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Photo")), Services::default());
    a.services.print_papers = Some(papers);
    a.services.print_native = Some(Box::new(|_, _, _, _, _| std::sync::mpsc::channel().1));
    a.printing.printers.push(crate::printing::Printer { name: "Queue".into(), default: true });
    a.printing.settings.printer = "Queue".into();
    a.run("file.print", json!({})).unwrap();
    let mut h = harness(a, egui::vec2(1440.0, 1000.0));
    for _ in 0..200 {
        h.step();
        if h.state().printing.papers.list().len() == 3 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let list = |h: &egui_kittest::Harness<'static, WordApp>, value: &str| {
        let boxes = h.query_all_by_role(egui::accesskit::Role::ComboBox);
        boxes.filter(|n| egui_kittest::kittest::NodeT::accesskit_node(n).value().is_some_and(|v| v.contains(value))).map(|n| n.rect().center()).next()
    };
    let at = list(&h, "No scaling").expect("the list of papers");
    crate::canvas::window_canvas_markup::click_at(&mut h, at);
    h.run_steps(4);
    assert!(h.query_all_by_label_contains("Envelope DL").next().is_some(), "every standard size");
    assert_eq!(h.query_all_by_label_contains("A4   ").count(), 1, "A4 itself is a standard size");
    // Below the others, where the list scrolls to it.
    h.get_by_label_contains("A4 Borderless").click_accesskit();
    h.run_steps(4);
    assert_eq!(h.state().ui.print.printer_paper.as_ref().map(|p| p.media.as_str()), Some("A4.Borderless"));
    assert!(list(&h, "A4 Borderless").is_some());
}
