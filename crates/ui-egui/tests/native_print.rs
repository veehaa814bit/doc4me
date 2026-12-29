//! Native print onboarding preserves engine PDF generation and submits the selected settings.
use doc4me_engine::Session;
use doc4me_ui_egui::printing::{Duplex, Feedback, Printer};
use doc4me_ui_egui::{Services, WordApp};
use serde_json::json;
use std::{cell::RefCell, rc::Rc};

#[test]
fn control_print_discovery_reports_metadata_without_host_side_effects() {
    use doc4me_ui_egui::control::{ControlRequest, Outcome, handle};
    use std::cell::Cell;
    let discoveries = Rc::new(Cell::new(0));
    let submissions = Rc::new(Cell::new(0));
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    let observed = discoveries.clone();
    app.services.printers = Some(Box::new(move || {
        observed.set(observed.get() + 1);
        let (_, receiver) = std::sync::mpsc::channel();
        receiver
    }));
    let observed = submissions.clone();
    app.services.print_native = Some(Box::new(move |_, _, _, _, _| {
        observed.set(observed.get() + 1);
        let (_, receiver) = std::sync::mpsc::channel();
        receiver
    }));
    let ctx = egui::Context::default();
    let (request, _) = ControlRequest::new("engine.commands", json!({"search":"print"}));
    let Outcome::Done(reply) = handle(&mut app, &ctx, &request) else { panic!("metadata replies immediately") };
    assert_eq!(reply["ok"], true);
    let commands = reply["result"].as_array().unwrap();
    assert!(commands.iter().any(|command| command["id"] == "file.print"), "engine print commands remain visible");
    let settings = commands.iter().find(|command| command["id"] == "ui.printSettings").unwrap();
    assert_eq!(settings["enabled"], true, "settings/status inspection is available");
    for field in ["printer", "copies", "duplex", "grayscale", "refresh", "status", "detail"] {
        assert!(settings["params"].as_str().unwrap().contains(field), "documented setting: {field}");
    }
    for id in ["ui.printSubmit", "ui.print"] {
        let command = commands.iter().find(|command| command["id"] == id).unwrap();
        assert_eq!(command["enabled"], false, "a printer must be selected before submission");
        for field in ["range", "pages", "parity", "copies", "collate"] {
            assert!(command["params"].as_str().unwrap().contains(field), "{id}: {field}");
        }
    }
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue"})).unwrap();
    let Outcome::Done(reply) = handle(&mut app, &ctx, &request) else { panic!("metadata replies immediately") };
    for id in ["ui.printSubmit", "ui.print"] {
        let command = reply["result"].as_array().unwrap().iter().find(|command| command["id"] == id).unwrap();
        assert_eq!(command["enabled"], true, "the selected queue enables {id}");
    }
    assert_eq!(discoveries.get(), 0, "metadata never starts printer discovery");
    assert_eq!(submissions.get(), 0, "metadata never submits");
    assert!(app.dialog.is_none() && !app.ui.backstage, "metadata never opens a dialog or Print page");
    assert!(!app.printing.busy() && !app.session.dirty);
}

#[test]
fn native_print_uses_selected_settings_and_reports_spool_errors() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    app.run("text.insert", json!({"text": "A document to print"})).unwrap();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let observed = jobs.clone();
    app.services.print_native = Some(Box::new(move |bytes, settings, collate, _, _| {
        observed.borrow_mut().push((bytes, settings, collate));
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Err("printer is offline".into())).unwrap();
        receiver
    }));
    assert!(app.run("ui.print", json!({})).is_err());
    assert!(jobs.borrow().is_empty(), "opening settings/exporting does not spool");
    app.printing.printers.push(Printer { name: "Chosen queue".into(), default: false });
    let configured = app.run("ui.printSettings", json!({"printer":"Chosen queue", "copies":3,"duplex":"shortEdge","grayscale":true})).unwrap();
    assert_eq!(configured["ready"], true);
    assert_eq!(configured["printers"][0]["name"], "Chosen queue");
    app.run("ui.print", json!({})).unwrap();
    assert!(app.printing.busy());
    assert!(!app.close_requested(), "a pending print job cannot be interrupted by normal close");
    let jobs = jobs.borrow();
    assert_eq!(jobs.len(), 1);
    assert!(jobs[0].0.starts_with(b"%PDF"));
    assert_eq!(jobs[0].1.printer, "Chosen queue");
    assert_eq!(jobs[0].1.copies, 3);
    assert_eq!(jobs[0].1.duplex, Some(Duplex::ShortEdge));
    assert!(jobs[0].1.grayscale);
    assert!(jobs[0].2, "copies are collated by default");
    app.poll_printing(&egui::Context::default());
    assert_eq!(app.printing.message, Some(Feedback::Failed("printer is offline".into())));
    assert!(app.status_msg.as_ref().unwrap().0.contains("printer is offline"));
}

#[test]
fn print_settings_are_visible_in_a_narrow_window() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    // The labels below are English; an integration test otherwise follows the machine's language.
    app.ui.language = "en".into();
    app.run("text.insert", json!({"text": "A document to print"})).unwrap();
    app.services.printers = Some(Box::new(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok(vec![Printer { name: "Test queue".into(), default: true }])).unwrap();
        receiver
    }));
    app.services.print_native = Some(Box::new(|_, _, _, _, _| {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("queued".into())).unwrap();
        receiver
    }));
    app.run("ui.printSettings", json!({"copies": 3})).unwrap();
    app.ui.backstage = true;
    app.ui.backstage_page = "print".into();
    let mut harness = egui_kittest::Harness::builder().with_size(egui::vec2(800.0, 700.0)).build_ui_state(
        |ui, app: &mut WordApp| {
            app.logic(ui.ctx());
            app.ui(ui);
        },
        app,
    );
    harness.run_steps(5);
    assert_eq!(harness.state().ui.print.copies, 3, "the page follows native settings");
    assert_eq!(harness.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Slider)).count(), 0, "no duplicate copies slider");
    assert!(!harness.get_by_label("Refresh printers").accesskit_node().is_disabled());
    assert!(!harness.get_by_label("Grayscale").accesskit_node().is_disabled());
    harness.get_by_label("Grayscale").click();
    harness.run_steps(2);
    assert!(harness.state().printing.settings.grayscale);
    assert!(harness.state().printing.ready());
}

#[test]
fn invalid_print_settings_are_rejected_without_partial_changes() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    let before = app.run("ui.printSettings", json!({})).unwrap();
    for params in [
        json!({"printer":"Missing"}),
        json!({"copies":0}),
        json!({"copies":1000}),
        json!({"copies":1.5}),
        json!({"copies":-1}),
        json!({"copies":"3"}),
        json!({"duplex":"maybe"}),
        json!({"grayscale":"yes"}),
        json!({"refresh":"yes"}),
        json!({"copies":3,"duplex":"invalid"}),
        json!([]),
    ] {
        assert!(app.run("ui.printSettings", params.clone()).is_err(), "{params}");
        assert_eq!(app.run("ui.printSettings", json!({})).unwrap(), before, "no partial update: {params}");
    }
}

#[test]
fn repeated_fast_jobs_each_surface_an_identical_receipt() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue"})).unwrap();
    app.services.print_native = Some(Box::new(|_, _, _, _, _| {
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("same receipt".into())).unwrap();
        receiver
    }));
    for _ in 0..2 {
        app.status_msg = None;
        app.run("ui.printSubmit", json!({})).unwrap();
        // Completion may be consumed by the shared widget before the app's logic pass.
        app.printing.poll(&egui::Context::default());
        app.poll_printing(&egui::Context::default());
        assert!(app.status_msg.as_ref().unwrap().0.contains("same receipt"));
        app.status_msg = None;
        app.poll_printing(&egui::Context::default());
        assert!(app.status_msg.is_none());
    }
}

#[test]
fn native_ranges_and_parity_do_not_duplicate_spooler_copies() {
    // A fixed creation date: without one each PDF is stamped with the current time, and the two
    // compared below differ when a clock second ticks over between them (#987).
    let mut doc = doc4me_doc::Document::new();
    doc.core.created = "2026-01-01T00:00:00Z".into();
    let mut app = WordApp::new(Session::new(doc), Services::default());
    for page in 1..=3 {
        app.run("text.insert", json!({"text":format!("Distinct page {page}")})).unwrap();
        if page < 3 {
            app.run("insert.pageBreak", json!({})).unwrap();
        }
    }
    assert_eq!(app.session.export_layout().pages.len(), 3);
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue","copies":3})).unwrap();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let observed = jobs.clone();
    app.services.print_native = Some(Box::new(move |bytes, settings, collate, _, _| {
        observed.borrow_mut().push((bytes, settings, collate));
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("queued".into())).unwrap();
        receiver
    }));
    for bad in [json!({"pages":"8"}), json!({"parity":"bad"}), json!({"copies":0}), json!({"collate":"yes"})] {
        assert!(app.run("ui.printSubmit", bad).is_err());
    }
    assert!(jobs.borrow().is_empty(), "invalid settings do not send any job");
    let params = json!({"pages":"1-3","parity":"odd","collate":false});
    let (expected, plan) = app.session.print_pdf(&params).unwrap();
    assert_eq!(plan.pages, vec![0, 2]);
    app.run("ui.printSubmit", params).unwrap();
    let jobs = jobs.borrow();
    let stamped = |pdf: &[u8]| pdf.windows(16).any(|w| w == b"D:20260101000000");
    assert!(stamped(&expected) && stamped(&jobs[0].0), "both PDFs carry the document's own creation date");
    assert_eq!(jobs[0].0, expected, "the PDF contains only the two selected pages, once each");
    assert_eq!(jobs[0].1.copies, 3, "copies go to the spooler, not the PDF");
    assert!(!jobs[0].2, "uncollated copies reach the spooler");
}

#[test]
fn native_print_passes_orientation_options_to_spooler() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    app.run("text.insert", json!({"text": "Test orientation"})).unwrap();
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue"})).unwrap();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let observed = jobs.clone();
    app.services.print_native = Some(Box::new(move |bytes, settings, collate, options, _| {
        observed.borrow_mut().push((bytes, settings, collate, options));
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("queued".into())).unwrap();
        receiver
    }));

    // 1. Default (auto for portrait document) sends orientation-requested=3
    app.run("ui.printSubmit", json!({})).unwrap();
    assert_eq!(orientation(&jobs.borrow().last().unwrap().3), [("orientation-requested", "3")]);
    app.printing.poll(&egui::Context::default());
    app.poll_printing(&egui::Context::default());

    // 2. Explicit landscape sends orientation-requested=4 and landscape=true
    app.run("ui.printSubmit", json!({"orientation": "landscape"})).unwrap();
    assert_eq!(orientation(&jobs.borrow().last().unwrap().3), [("orientation-requested", "4"), ("landscape", "true")]);
    app.printing.poll(&egui::Context::default());
    app.poll_printing(&egui::Context::default());

    // 3. Explicit portrait sends orientation-requested=3
    app.run("ui.printSubmit", json!({"orientation": "portrait"})).unwrap();
    assert_eq!(orientation(&jobs.borrow().last().unwrap().3), [("orientation-requested", "3")]);
}

/// The options that say which way up a job is.
fn orientation(options: &[(String, String)]) -> Vec<(&str, &str)> {
    options.iter().filter(|(key, _)| key != "media").map(|(key, value)| (key.as_str(), value.as_str())).collect()
}

/// An app on `doc` with one printer chosen, and every job it is given: the PDF and the options.
type Sent = Rc<RefCell<Vec<(Vec<u8>, Vec<(String, String)>)>>>;
fn printing(doc: doc4me_doc::Document) -> (WordApp, Sent) {
    let mut app = WordApp::new(Session::new(doc), Services::default());
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue"})).unwrap();
    let sent = Sent::default();
    let observed = sent.clone();
    app.services.print_native = Some(Box::new(move |bytes, _, _, options, _| {
        observed.borrow_mut().push((bytes, options));
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("queued".into())).unwrap();
        receiver
    }));
    (app, sent)
}

/// Prints with `params` and returns the job's PDF and the paper it asks the printer for.
fn print_with(app: &mut WordApp, sent: &Sent, params: serde_json::Value) -> (Vec<u8>, Option<String>) {
    app.run("ui.printSubmit", params).unwrap();
    app.printing.poll(&egui::Context::default());
    app.poll_printing(&egui::Context::default());
    let (bytes, options) = sent.borrow().last().unwrap().clone();
    (bytes, options.into_iter().find(|(key, _)| key == "media").map(|(_, value)| value))
}

/// The first page's size in a PDF, rounded to whole points.
fn media_box(bytes: &[u8]) -> (f32, f32) {
    let text = String::from_utf8_lossy(bytes);
    let at = text.find("/MediaBox[").unwrap() + "/MediaBox[".len();
    let sides: Vec<f32> = text[at..].split(']').next().unwrap().split_whitespace().map(|n| n.parse().unwrap()).collect();
    (sides[2].round(), sides[3].round())
}

/// The printer is asked for the paper the job is made for: the document's own, the paper it is scaled to, or the
/// sheet several pages stand on. Without it an A5 document comes out on the printer's usual paper.
#[test]
fn a_job_asks_the_printer_for_its_paper() {
    let (mut app, sent) = printing(doc4me_doc::Document::from_text("A5 form"));
    app.run("layout.size", json!({"name": "A5"})).unwrap();
    let paper = |app: &mut WordApp, params| print_with(app, &sent, params).1;
    assert_eq!(paper(&mut app, json!({"paper": "none"})).as_deref(), Some("iso_a5_148x210mm"));
    assert_eq!(paper(&mut app, json!({"orientation": "landscape"})).as_deref(), Some("iso_a5_148x210mm"));
    assert_eq!(paper(&mut app, json!({"paper": "A4"})).as_deref(), Some("iso_a4_210x297mm"));
    assert_eq!(paper(&mut app, json!({"pagesPerSheet": 4})).as_deref(), Some("iso_a5_148x210mm"));
    // A size no printer has a name for: the printer's own setting stands.
    app.run("layout.size", json!({"width": 300.0, "height": 500.0})).unwrap();
    assert_eq!(paper(&mut app, json!({})), None);
}

/// The papers of the printer itself are offered beside the standard sizes, and a job for one is laid out for it and asks
/// for it by the printer's own word; another printer's are never used.
#[test]
fn a_job_prints_on_a_paper_of_the_printers_own() {
    use doc4me_ui_egui::printer_papers::{Paper, from_lpoptions};
    fn papers(printer: &str) -> Vec<Paper> {
        match printer {
            "Queue" => from_lpoptions("PageSize/Media Size: *A4 A4.Borderless 4x6 w200h400Label"),
            _ => from_lpoptions("PageSize/Media Size: *A4 5x7"),
        }
    }
    let (mut app, sent) = printing(doc4me_doc::Document::from_text("Photo"));
    app.services.print_papers = Some(papers);
    let found = |app: &mut WordApp| {
        for _ in 0..500 {
            let page = app.run("ui.printPage", json!({})).unwrap();
            if page["findingPapers"] == json!(false) {
                return page;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the printer never answered");
    };
    let page = found(&mut app);
    assert_eq!(page["printerPapers"][2], json!({"name": "4x6", "media": "4x6", "mm": [101.6, 152.4]}));
    // Chosen for the page, by either name.
    let chosen = app.run("ui.printPage", json!({"paper": "a4 borderless"})).unwrap();
    assert_eq!(chosen["paper"], "A4.Borderless");
    let settings = app.ui.print.params();
    let (pdf, media) = print_with(&mut app, &sent, settings);
    assert_eq!((media_box(&pdf), media.as_deref()), ((595.0, 842.0), Some("A4.Borderless")));
    // Named by the job alone.
    let (pdf, media) = print_with(&mut app, &sent, json!({"paper": "w200h400label", "pagesPerSheet": 4}));
    assert_eq!((media_box(&pdf), media.as_deref()), ((200.0, 400.0), Some("w200h400Label")));
    assert!(app.run("ui.printSubmit", json!({"paper": "Napkin"})).is_err());
    // A document of the paper's size gets it without being asked; a standard size keeps its own name.
    app.run("layout.size", json!({"width": 288.0, "height": 432.0})).unwrap();
    assert_eq!(print_with(&mut app, &sent, json!({})).1.as_deref(), Some("4x6"));
    app.run("layout.size", json!({"name": "A4"})).unwrap();
    assert_eq!(print_with(&mut app, &sent, json!({})).1.as_deref(), Some("iso_a4_210x297mm"));
    // Another printer: the choice is gone with the papers it was among.
    app.printing.printers.push(Printer { name: "Other".into(), default: false });
    app.run("ui.printSettings", json!({"printer": "Other"})).unwrap();
    let page = found(&mut app);
    assert_eq!((&page["paper"], &page["printerPapers"][1]["name"]), (&json!("none"), &json!("5x7")));
    assert!(app.run("ui.printSubmit", json!({"paper": "w200h400Label"})).is_err());
}

/// Comments in balloons widen the printed page, which is shrunk to the document's paper.
#[test]
fn a_page_with_balloons_asks_for_the_documents_paper() {
    let (mut app, sent) = printing(doc4me_doc::Document::from_text("Reviewed"));
    app.run("layout.size", json!({"name": "A4"})).unwrap();
    app.run("select.text", json!({"text": "Reviewed"})).unwrap();
    app.run("review.newComment", json!({"text": "Check this"})).unwrap();
    app.run("file.printMarkup", json!({"value": true})).unwrap();
    app.session.prefs.markup.comments = true;
    let (pdf, paper) = print_with(&mut app, &sent, json!({}));
    assert!(media_box(&pdf).0 > 596.0, "the fixture has balloons: {:?}", media_box(&pdf));
    assert_eq!(paper.as_deref(), Some("iso_a4_210x297mm"));
    let up = sent.borrow().last().unwrap().1.clone();
    assert_eq!(orientation(&up), [("orientation-requested", "3")]);
}

/// The paper is that of the first page printed, in the text as it prints: with No Markup, tracked deletions take no
/// space, so a section of another size can start on an earlier page.
#[test]
fn a_job_takes_its_paper_from_the_first_page_it_prints() {
    use doc4me_doc::{Document, Path, StoryRef};
    let old = "Old text ".repeat(800);
    let mut doc = Document::from_text(&format!("{old}\nA5 form"));
    doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::default());
    let (_, w, h) = doc4me_geom::paper_by_name("A5").unwrap();
    doc.last_section.page_w = w;
    doc.last_section.page_h = h;
    let (mut app, sent) = printing(doc);
    app.run("review.trackChanges", json!({"value": true})).unwrap();
    app.run("select.text", json!({"text": old})).unwrap();
    app.run("text.insert", json!({"text": "Cover"})).unwrap();
    assert_eq!(app.session.print_layout(true).pages[1].section, 0, "with the deletion shown, page two is still the cover's");
    assert_eq!(app.session.print_layout(false).pages[1].section, 1);
    for count in [1, 4] {
        let (pdf, paper) = print_with(&mut app, &sent, json!({"pages": "2", "markup": false, "pagesPerSheet": count}));
        assert_eq!(media_box(&pdf), (w.round(), h.round()), "{count} per sheet");
        assert_eq!(paper.as_deref(), Some("iso_a5_148x210mm"), "{count} per sheet");
    }
}

/// A booklet is printed on landscape sheets, and its copies are left to the spooler.
#[test]
fn a_booklet_prints_on_landscape_sheets() {
    let (mut app, sent) = printing(doc4me_doc::Document::from_text("1\u{c}2\u{c}3\u{c}4\u{c}5"));
    let (pdf, paper) = print_with(&mut app, &sent, json!({"pagesPerSheet": "booklet", "copies": 2}));
    assert_eq!(String::from_utf8_lossy(&pdf).matches("/MediaBox[").count(), 4, "two sheets, two sides, one copy");
    assert!(paper.is_some());
    let up = sent.borrow().last().unwrap().1.clone();
    assert_eq!(orientation(&up)[0], ("orientation-requested", "4"));
}

/// #4734: the job sent to the printer has no link annotations, which a printer driver can't fit
/// to the paper ("flatten page annotations before using shrink-to-fit"); `file.printPdf` (Save
/// these pages as PDF) keeps them.
#[test]
fn native_print_job_leaves_out_link_annotations() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
    app.run("insert.link", json!({"url": "https://example.com", "text": "a link"})).unwrap();
    app.printing.printers.push(Printer { name: "Queue".into(), default: true });
    app.run("ui.printSettings", json!({"printer":"Queue"})).unwrap();
    let jobs = Rc::new(RefCell::new(Vec::new()));
    let observed = jobs.clone();
    app.services.print_native = Some(Box::new(move |bytes, _, _, _, _| {
        observed.borrow_mut().push(bytes);
        let (sender, receiver) = std::sync::mpsc::channel();
        sender.send(Ok("queued".into())).unwrap();
        receiver
    }));
    let annots = |bytes: &[u8]| String::from_utf8_lossy(bytes).contains("/Annots");
    app.run("ui.printSubmit", json!({"paper": "A4"})).unwrap();
    assert!(!annots(&jobs.borrow()[0]), "the printer gets no link annotations");
    let (saved, _) = app.session.print_pdf(&json!({"paper": "A4"})).unwrap();
    assert!(annots(&saved), "a saved print PDF keeps its links");
}
