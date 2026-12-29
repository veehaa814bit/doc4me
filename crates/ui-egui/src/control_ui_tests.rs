//! The control channel's requests end to end: sent through the channel, answered over the frames
//! they take, in a window laid out by egui.

use std::sync::mpsc::{Receiver, Sender};

use serde_json::{Value, json};

use crate::{ControlRequest, Services, WordApp};

struct Window {
    h: egui_kittest::Harness<'static, WordApp>,
    tx: Sender<ControlRequest>,
    /// Whether the system gives this window the keyboard.
    in_front: bool,
}

impl Window {
    fn with(services: Services) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), services).with_control(rx);
        app.run("text.insert", json!({"text": "Hello world"})).unwrap();
        let h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        let mut w = Self { h, tx, in_front: true };
        w.frames(5);
        w
    }

    fn new() -> Self {
        Self::with(Services::default())
    }

    fn frame(&mut self) {
        let mut raw = std::mem::take(self.h.input_mut());
        raw.focused = self.in_front;
        self.h.state_mut().raw_input_hook(&mut raw);
        *self.h.input_mut() = raw;
        self.h.step();
        // The harness keeps its input between steps; a host gives each frame its own.
        let input = self.h.input_mut();
        input.dropped_files.clear();
        input.hovered_files.clear();
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }

    fn send(&self, method: &str, params: Value) -> Receiver<Value> {
        let (req, reply) = ControlRequest::new(method, params);
        self.tx.send(req).unwrap();
        reply
    }

    fn call(&mut self, method: &str, params: Value) -> Value {
        let reply = self.send(method, params.clone());
        for _ in 0..600 {
            self.frame();
            if let Ok(v) = reply.try_recv() {
                return v;
            }
        }
        panic!("{method} {params}: no reply");
    }

    fn ok(&mut self, method: &str, params: Value) -> Value {
        let v = self.call(method, params.clone());
        assert_eq!(v["ok"], true, "{method} {params}: {v}");
        v["result"].clone()
    }

    fn refused(&mut self, method: &str, params: Value) -> String {
        let v = self.call(method, params.clone());
        assert_eq!(v["ok"], false, "{method} {params}: {v}");
        v["error"].as_str().unwrap().to_string()
    }

    fn dialog(&mut self, name: &str) {
        self.ok("engine.execute", json!({"command": "ui.dialog", "params": {"name": name}}));
    }

    fn text(&self) -> String {
        self.h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body)
    }

    fn para(&self) -> (doc4me_doc::Align, f32) {
        let s = &self.h.state().session;
        let p = s.doc.styles.resolve_para(&s.doc.para_at(&s.sel.focus).unwrap().props);
        (p.align, p.space_before)
    }

    fn state(&mut self) -> Value {
        self.ok("engine.execute", json!({"command": "format.state"}))
    }
}

#[test]
fn the_access_tree_names_the_controls_of_the_window() {
    let mut w = Window::new();
    let t = w.ok("ui.accessTree", json!({}));
    let nodes = t["nodes"].as_array().unwrap();
    assert!(nodes.len() > 100, "{}", nodes.len());
    let named = |name: &str| nodes.iter().find(|n| n["name"] == name);
    let bold = named("Bold").expect("the Bold button");
    assert!(bold["rect"].is_array() && bold["id"].is_u64(), "{bold}");
    assert!(nodes.iter().any(|n| n["id"] == t["root"]));
    // Every child is a node of the tree.
    let ids: std::collections::HashSet<u64> = nodes.iter().filter_map(|n| n["id"].as_u64()).collect();
    assert!(nodes.iter().flat_map(|n| n["children"].as_array().unwrap().clone()).filter(|c| !ids.contains(&c.as_u64().unwrap())).count() < 5);
    // Nobody asks any more: no tree is kept.
    w.frames(3);
    assert!(w.h.state().control.tree.is_none());
}

#[test]
fn controls_are_clicked_by_id_label_and_place() {
    let mut w = Window::new();
    w.ok("ui.click", json!({"label": "Strikethrough"}));
    assert_eq!(w.state()["strike"], true, "by label");
    let t = w.ok("ui.accessTree", json!({}));
    let id = t["nodes"].as_array().unwrap().iter().find(|n| n["name"] == "Strikethrough").unwrap()["id"].clone();
    w.ok("ui.click", json!({"id": id}));
    assert_eq!(w.state()["strike"], false, "by id");
    w.ok("ui.click", json!({"id": id.as_u64().unwrap().to_string()}));
    assert_eq!(w.state()["strike"], true, "by id as text");
    w.ok("ui.click", json!({"control": {"name": "strikethrough"}}));
    assert_eq!(w.state()["strike"], false, "with the pointer on it");
    w.ok("engine.execute", json!({"command": "select.all"}));
    w.frames(3);
    // The ribbon's and the mini toolbar's.
    assert!(w.refused("ui.click", json!({"label": "Bold"})).contains("2 controls are called `Bold`"));
    w.ok("ui.click", json!({"control": {"name": "Bold", "role": "button", "index": 0}}));
    assert_eq!(w.state()["bold"], true);
    assert!(w.refused("ui.click", json!({"control": {"name": "Bold", "index": 2}})).contains("past"));
    assert!(w.refused("ui.click", json!({"label": "No Such Button"})).contains("no control is called"));
    assert!(w.refused("ui.click", json!({"id": 1})).contains("no control has the id"));
    assert!(w.refused("ui.click", json!({"label": "Strikethrough", "coordinates": "document"})).contains("not both"));
    assert!(w.refused("ui.click", json!({})).contains("missing"));
    assert!(w.refused("ui.click", json!({"x": 5, "y": 5, "button": "fourth"})).contains("unknown button"));
}

#[test]
fn a_dialog_is_read_filled_in_and_answered() {
    let mut w = Window::new();
    assert!(w.refused("ui.dialog.inspect", json!({})).contains("no dialog is open"));
    w.dialog("paragraph");
    let d = w.ok("ui.dialog.inspect", json!({"dialog": "top"}));
    assert_eq!(d["dialog"], "paragraph");
    assert!(d["fields"].as_array().unwrap().len() > 5, "{d}");
    let i = w.ok("ui.inspect", json!({}));
    assert_eq!(i["dialogs"][0]["id"], "paragraph", "{i}");
    let r = w
        .ok("ui.dialog.set", json!({"dialog": "paragraph", "fields": [{"field": "Alignment", "value": "Center"}, {"field": "Before", "value": 12}]}));
    assert_eq!(r["fields"][1]["field"], "Before", "{r}");
    assert!(!egui::Popup::is_any_open(&w.h.ctx), "the list is shut again");
    let r = w.ok("ui.dialog.confirm", json!({"dialog": "paragraph"}));
    assert_eq!(r["closed"], true, "{r}");
    assert_eq!(w.para(), (doc4me_doc::Align::Center, 12.0));

    // All or none: a bad field leaves the ones before it as they were.
    w.dialog("paragraph");
    let e = w.refused("ui.dialog.set", json!({"fields": [{"field": "Before", "value": 30}, {"field": "Colour of the sky", "value": 1}]}));
    assert!(e.contains("no field"), "{e}");
    let e = w.refused("ui.dialog.set", json!({"fields": [{"field": "Before", "value": 30}, {"field": "Alignment", "value": "Sideways"}]}));
    assert!(e.contains("no choice"), "{e}");
    let r = w.ok("ui.dialog.inspect", json!({}));
    let before = r["fields"].as_array().unwrap().iter().find(|f| f["field"].as_str().unwrap().starts_with("Before")).unwrap().clone();
    assert!(before["value"].as_str().map_or(before["value"].as_f64() == Some(12.0), |s| s.starts_with("12")), "{before}");
    let r = w.ok("ui.dialog.cancel", json!({"dialog": "top"}));
    assert_eq!(r["closed"], true, "{r}");
    assert_eq!(w.para().1, 12.0);
}

/// An agent's typing reaches the page while the person works in another app.
#[test]
fn typing_works_in_a_window_behind_others() {
    let mut w = Window::new();
    w.in_front = false;
    w.frames(3);
    w.ok("ui.key", json!({"key": "End", "cmd": true}));
    w.ok("ui.type", json!({"text": " again"}));
    w.ok("ui.key", json!({"key": "Enter"}));
    w.ok("ui.type", json!({"text": "ไทย"}));
    assert_eq!(w.h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim(), "Hello world again\nไทย");
}

#[test]
fn a_prompt_is_answered_by_its_button() {
    let mut w = Window::new();
    w.h.state_mut().dialog = None;
    w.h.state_mut().ask_before_quit();
    assert!(w.h.state().dialog.is_some());
    let r = w.ok("ui.closeWindow", json!({}));
    assert_eq!(r["requested"], false, "the prompt comes first: {r}");
    assert!(w.refused("ui.dialog.confirm", json!({"choice": "Perhaps"})).contains("no button"));
    let r = w.ok("ui.dialog.confirm", json!({"dialog": "saveChanges", "choice": "Cancel"}));
    assert_eq!(r["closed"], true, "{r}");
    assert!(!w.h.state().quit_requested);
    assert_eq!(w.ok("ui.closeWindow", json!({}))["requested"], true);
    assert!(w.refused("ui.closeWindow", json!({"window": 99})).contains("no window"));
}

#[test]
fn replies_come_once_the_input_has_been_drawn() {
    let mut w = Window::new();
    w.h.state_mut().canvas.want_focus = true;
    w.frames(2);
    w.ok("ui.key", json!({"key": "End", "cmd": true}));
    w.ok("ui.type", json!({"text": " and more"}));
    assert_eq!(w.text().trim_end(), "Hello world and more", "typed when the reply came");
    // Requests sent together run in order.
    let a = w.send("ui.type", json!({"text": "!"}));
    let b = w.send("document.inspect", json!({"text": true}));
    let mut got = None;
    for _ in 0..60 {
        w.frame();
        if let Ok(v) = b.try_recv() {
            got = Some(v);
            break;
        }
    }
    assert_eq!(a.try_recv().unwrap()["ok"], true, "the first was answered first");
    assert!(got.unwrap().to_string().contains("and more!"));
    // Composition: the text in progress, then what it commits.
    w.ok("ui.ime", json!({"preedit": "ab", "cursor": [1, 2]}));
    w.ok("ui.ime", json!({"commit": "\u{e01}\u{e32}"}));
    assert!(w.text().trim_end().ends_with("!\u{e01}\u{e32}"), "{}", w.text());
    assert!(w.refused("ui.ime", json!({"preedit": "ab", "cursor": [1, 9]})).contains("cursor"));
    assert!(w.refused("ui.ime", json!({})).contains("preedit"));
}

#[test]
fn a_held_button_drags_until_it_is_released() {
    let mut w = Window::new();
    let at = |x: f64| json!({"x": x, "y": 80.0, "coordinates": "document", "page": 0, "hold": true});
    w.ok("ui.click", at(72.5));
    w.ok("ui.move", at(130.0));
    assert!(w.h.ctx.input(|i| i.pointer.primary_down()), "still down");
    w.ok("ui.release", json!({}));
    assert!(!w.h.ctx.input(|i| i.pointer.any_down()));
    assert!(w.h.state().session.sel.anchor != w.h.state().session.sel.focus, "the drag selected text");
    w.ok("ui.key", json!({"key": "A", "hold": true}));
    assert!(w.h.ctx.input(|i| i.key_down(egui::Key::A)));
    w.ok("ui.release", json!({"key": "A"}));
    assert!(!w.h.ctx.input(|i| i.key_down(egui::Key::A)));
    w.ok(
        "ui.drag",
        json!({"from": {"x": 72.5, "y": 80, "coordinates": "document"}, "to": {"x": 100, "y": 80, "coordinates": "document"}, "steps": 4}),
    );
    assert!(w.refused("ui.drag", json!({"from": {"x": 1, "y": 1}})).contains("`to`"));
    assert!(w.refused("ui.move", json!({"x": 1, "y": 1, "rest": 11})).contains("rest"));
    let start = std::time::Instant::now();
    w.ok("ui.move", json!({"x": 200, "y": 300, "rest": 0.05}));
    assert!(start.elapsed().as_millis() >= 50);
}

#[test]
fn files_are_dropped_by_path() {
    let dir = std::env::temp_dir().join(format!("d4-drop-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("dropped.txt");
    std::fs::write(&file, "Dropped text").unwrap();
    let mut w = Window::new();
    assert!(w.refused("ui.drop", json!({"paths": [dir.join("none.txt")]})).contains("no such file"));
    w.ok("ui.drop", json!({"paths": [file], "hover_only": true}));
    assert!(!w.text().contains("Dropped"), "only held over the window");
    w.ok("ui.drop", json!({"paths": [file]}));
    assert!(w.text().contains("Dropped text"), "{}", w.text());
    assert_eq!(w.h.state().session.documents().len(), 2, "opened once, beside the first");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_clipboard_takes_the_flavours_given() {
    let held = std::rc::Rc::new(std::cell::RefCell::new(None));
    let put = held.clone();
    let mut w = Window::with(Services {
        system_clipboard: Some(crate::system_clipboard::SystemClipboard {
            formats: doc4me_engine::clip_transfer::ExportOptions { rtf: true, png: false },
            set: Box::new(move |c| {
                *put.borrow_mut() = Some(c.clone());
                Ok(())
            }),
            get: Box::new(Default::default),
        }),
        ..Default::default()
    });
    let r = w.ok("ui.clipboard", json!({"text": "plain", "html": "<b>rich</b>", "png": "iVBORw0KGgo="}));
    assert_eq!(r["offered"], json!(["text", "html"]), "this system takes no picture");
    let clip = held.borrow().clone().unwrap();
    assert_eq!((clip.text.as_str(), clip.html.as_str(), clip.rtf), ("plain", "<b>rich</b>", None));
    assert!(w.refused("ui.clipboard", json!({})).contains("at least one"));
    assert!(w.refused("ui.clipboard", json!({"png": "aGVsbG8="})).contains("not a PNG"));
    assert!(w.refused("ui.clipboard", json!({"png": "!!"})).contains("base64"));
    // A picture too large to decode is refused before anything is written: one over the app's budget
    // and one that would take 14 GB.
    let png = |width: u32, height: u32| {
        let mut bytes = Vec::new();
        image::RgbaImage::from_pixel(1, 1, image::Rgba([200, 30, 30, 255]))
            .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        // The size IHDR declares, and its checksum over the new values.
        bytes[16..20].copy_from_slice(&width.to_be_bytes());
        bytes[20..24].copy_from_slice(&height.to_be_bytes());
        let crc =
            bytes[12..29].iter().fold(u32::MAX, |crc, b| (0..8).fold(crc ^ u32::from(*b), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())));
        bytes[29..33].copy_from_slice(&(!crc).to_be_bytes());
        doc4me_engine::cmd::insert::base64_encode(&bytes)
    };
    for (w_px, h_px) in [(9_500, 9_500), (60_000, 60_000)] {
        assert!(w.refused("ui.clipboard", json!({"text": "after", "png": png(w_px, h_px)})).contains("too large"));
    }
    assert_eq!(held.borrow().as_ref().map(|c| c.text.clone()).as_deref(), Some("plain"), "a refused request writes nothing");
    // A host with only egui's clipboard: text alone.
    let mut w = Window::new();
    assert_eq!(w.ok("ui.clipboard", json!({"text": "plain"}))["offered"], json!(["text"]));
    assert!(w.refused("ui.clipboard", json!({"html": "x"})).contains("text only"));
}

#[test]
fn ink_replay_is_held_at_a_fraction() {
    let mut w = Window::new();
    assert!(w.refused("ui.replayAt", json!({"at": 0.5})).contains("off"));
    let stroke = json!({"command": "draw.stroke", "params": {"page": 0, "points": [[100, 300], [200, 320], [300, 300]], "tool": "pen"}});
    w.ok("engine.execute", stroke);
    w.ok("engine.execute", json!({"command": "draw.replay", "params": {"value": true}}));
    w.ok("ui.replayAt", json!({"at": 0.5}));
    let at = crate::ink::replay_fraction(w.h.state()).unwrap();
    w.frames(10);
    assert_eq!(crate::ink::replay_fraction(w.h.state()), Some(at), "held");
    assert!((at - 0.5).abs() < 0.001, "{at}");
    assert!(w.refused("ui.replayAt", json!({"at": 2})).contains("0 to 1"));
}

#[test]
fn requests_address_another_open_document() {
    let mut w = Window::new();
    let first = w.h.state().session.document_id();
    w.ok("engine.execute", json!({"command": "file.new"}));
    let second = w.h.state().session.document_id();
    assert_ne!(first, second);
    w.ok("engine.execute", json!({"command": "text.insert", "params": {"text": "Third "}, "doc": first}));
    assert_eq!(w.h.state().session.document_id(), second, "the window stays");
    assert!(!w.text().contains("Third"));
    assert!(w.ok("document.inspect", json!({"doc": first, "text": true})).to_string().contains("Third "));
    assert!(w.ok("ui.render", json!({"doc": first, "scale": 0.3}))["png"].is_string());
    assert!(w.refused("engine.execute", json!({"command": "ui.tab", "doc": first})).contains("works on the window"));
    assert!(w.refused("document.inspect", json!({"doc": 987654})).contains("no open document"));
    assert!(w.refused("engine.execute", json!({"command": "file.close", "doc": first})).contains("unsaved"));
    w.ok("engine.execute", json!({"command": "file.close", "params": {"force": true}, "doc": first}));
    assert!(!w.h.state().session.is_open(first));
    assert_eq!(w.h.state().session.document_id(), second);
    let i = w.ok("ui.inspect", json!({}));
    assert_eq!((i["document"].as_u64(), i["documents"].as_array().unwrap().len()), (Some(second), 1), "{i}");
}

#[test]
fn commands_are_searched_and_quitting_is_guarded() {
    let mut w = Window::new();
    let all = w.ok("engine.commands", json!({})).as_array().unwrap().len();
    let found = w.ok("engine.commands", json!({"search": "page BREAK"}));
    let found = found.as_array().unwrap();
    assert!(!found.is_empty() && found.len() < all / 10, "{}", found.len());
    assert!(found.iter().any(|c| c["id"] == "insert.pageBreak"));
    for method in ["ui.quit", "app.quit"] {
        assert!(w.refused(method, json!({})).contains("unsaved"));
    }
    assert!(w.refused("engine.execute", json!({"command": "ui.quit"})).contains("unsaved"));
    w.ok("ui.quit", json!({"force": true}));
    assert!(w.h.state().quit_requested);
}

#[test]
fn a_screenshot_region_is_held_to_the_window() {
    let img = egui::ColorImage::new([4, 2], (0..8).map(egui::Color32::from_gray).collect());
    let r = |a: f32, b: f32, c: f32, d: f32| egui::Rect::from_min_max(egui::pos2(a, b), egui::pos2(c, d));
    let part = crate::control::crop(&img, r(0.5, 0.0, 1.0, 1.0), 2.0).unwrap();
    assert_eq!((part.size, part.pixels[0].r(), part.pixels[1].r()), ([1, 2], 1, 5));
    assert_eq!(crate::control::crop(&img, r(-5.0, -5.0, 1.0e30, 1.0e30), 2.0).unwrap().size, [4, 2]);
    assert!(crate::control::crop(&img, r(9.0, 9.0, 12.0, 12.0), 2.0).is_none());
}

#[test]
fn junk_requests_are_refused_or_ignored_and_never_panic() {
    let mut w = Window::new();
    w.dialog("font");
    let junk = [json!({}), json!([]), json!("x"), json!(null), json!(-1), json!(1e300), json!({"name": 3})];
    for method in [
        "ui.click",
        "ui.move",
        "ui.press",
        "ui.release",
        "ui.drag",
        "ui.wheel",
        "ui.focus",
        "ui.drop",
        "ui.ime",
        "ui.clipboard",
        "ui.closeWindow",
        "ui.replayAt",
        "ui.dialog.set",
        "ui.dialog.confirm",
        "ui.dialog.cancel",
        "ui.dialog.inspect",
        "ui.accessTree",
        "ui.key",
    ] {
        for (i, j) in junk.iter().enumerate() {
            let p = json!({"id": j, "label": j, "control": j, "x": j, "y": 1, "from": j, "to": j, "page": j, "button": j, "coordinates": junk[(i + 1) % junk.len()], "paths": j, "fields": j, "dialog": j, "at": j, "preedit": j, "cursor": j, "window": j, "png": j, "rest": j});
            w.call(method, p);
            w.call(method, j.clone());
        }
        w.ok("ui.release", json!({}));
    }
}

/// Every method the table in `docs/control-protocol.md` lists is one the channel answers.
#[test]
fn every_method_the_protocol_doc_lists_is_answered() {
    let doc = include_str!("../../../docs/control-protocol.md");
    let methods: Vec<&str> = doc
        .lines()
        .skip_while(|line| *line != "## Methods")
        .skip_while(|line| !line.starts_with('|'))
        .take_while(|line| line.starts_with('|'))
        .filter_map(|row| row.strip_prefix("| `")?.split(" |").next())
        .flat_map(|cell| cell.split(" / "))
        .map(|name| name.trim_matches('`'))
        .collect();
    assert!(methods.len() > 25 && methods.contains(&"engine.execute") && methods.contains(&"ui.release"), "the table: {methods:?}");
    for method in methods {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Services::default());
        let (req, _reply) = ControlRequest::new(method, json!({}));
        if let crate::control::Outcome::Done(answer) = crate::control::handle(&mut app, &egui::Context::default(), &req) {
            assert!(!answer["error"].as_str().is_some_and(|e| e.contains("unknown command")), "{method}: {answer}");
        }
    }
}

/// Resolving a comment of a document in the background first writes what was being typed in its thread, as in the shown
/// document; a refused Resolve and another thread leave the drafts alone.
#[test]
fn resolving_in_another_document_writes_its_drafts() {
    let mut w = Window::new();
    let first = w.h.state().session.document_id();
    w.ok("engine.execute", json!({"command": "text.insert", "params": {"text": "Alpha"}}));
    let new = |w: &mut Window, text: &str| {
        w.ok("engine.execute", json!({"command": "review.newComment", "params": {"text": text}}))["id"].as_u64().unwrap()
    };
    let (one, two) = (new(&mut w, "One"), new(&mut w, "Two"));
    w.ok("engine.execute", json!({"command": "file.new"}));
    let ctx = w.h.ctx.clone();
    for (id, text) in [(one, "One, edited"), (two, "Two, edited")] {
        crate::panes::type_draft(&ctx, first, u32::try_from(id).unwrap(), text);
    }
    let resolve = |id: serde_json::Value| json!({"command": "review.resolveComment", "params": {"id": id}, "doc": first});
    w.refused("engine.execute", resolve(json!(999_999)));
    let text = |w: &mut Window| w.ok("engine.execute", json!({"command": "review.comments", "doc": first})).to_string();
    assert!(!text(&mut w).contains("edited"));
    w.ok("engine.execute", resolve(json!(one)));
    let now = text(&mut w);
    assert!(now.contains("One, edited") && !now.contains("Two, edited"), "{now}");
    assert!(crate::panes::has_drafts(w.h.state(), first), "the other thread's is still being typed");
}
