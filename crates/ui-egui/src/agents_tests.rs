use super::*;
use std::cell::Cell;
use std::rc::Rc;
use std::sync::mpsc::{Sender, channel};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

type Queue = Rc<Cell<Option<Sender<ControlRequest>>>>;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().canonicalize().unwrap().join(format!("doc4me-agents-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An app whose agent channel hands its sender to `queue` while it runs.
fn app(default: &Path, queue: &Queue) -> WordApp {
    let q = queue.clone();
    let start: Start = Box::new(move |_| {
        let (tx, requests) = channel();
        q.set(Some(tx));
        let q = q.clone();
        Ok(Server { port: 50123, requests, stop: Box::new(move || q.set(None)) })
    });
    WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default())
        .with_agents(Agents::new(start, Some(default.join("Agents"))))
}

fn harness(app: WordApp) -> Harness<'static, WordApp> {
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 900.0)).build_ui_state(
        |ui, app: &mut WordApp| {
            let ctx = ui.ctx().clone();
            app.logic(&ctx);
            app.ui(ui);
        },
        app,
    );
    h.run_steps(4);
    h
}

fn ask(h: &mut Harness<'static, WordApp>, queue: &Queue, method: &str, params: Value) -> Value {
    let (req, rx) = ControlRequest::new(method, params);
    let tx = queue.take().expect("the channel runs");
    tx.send(req).unwrap();
    queue.set(Some(tx));
    for _ in 0..80 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().raw_input_hook(&mut raw);
        *h.input_mut() = raw;
        h.step();
        if let Ok(v) = rx.try_recv() {
            return v;
        }
    }
    panic!("no reply to {method}");
}

fn running(queue: &Queue) -> bool {
    let tx = queue.take();
    let on = tx.is_some();
    queue.set(tx);
    on
}

fn open_page(app: &mut WordApp) {
    app.run("ui.backstage", json!({"value": true, "page": "options"})).unwrap();
    app.ui.options_pane = "agents".into();
}

#[test]
fn agents_come_in_only_while_the_person_lets_them() {
    let d = dir("consent");
    let queue = Queue::default();
    let mut h = harness(app(&d, &queue));
    assert!(!running(&queue) && !d.join("Agents").exists());
    open_page(h.state_mut());
    h.run_steps(3);
    h.get_by_label("Let AI agents use this window").click();
    h.run_steps(4);
    assert!(running(&queue) && h.state().ui.agents_allowed && d.join("Agents").is_dir());
    assert!(h.query_by_label("Agents can connect on 127.0.0.1:50123.").is_some());
    h.get_by_label("Let AI agents use this window").click();
    h.run_steps(4);
    assert!(!running(&queue) && !h.state().ui.agents_allowed);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agents_requests_and_input_keep_to_its_folders() {
    let d = dir("folders");
    let queue = Queue::default();
    let mut a = app(&d, &queue);
    a.ui.agents_allowed = true;
    let mut h = harness(a);
    let save = |p: &Path| json!({"command": "file.saveAs", "params": {"path": p.to_string_lossy()}});
    let inside = ask(&mut h, &queue, "engine.execute", save(&d.join("Agents/a.docx")));
    assert_eq!(inside["ok"], true, "{inside}");
    let outside = ask(&mut h, &queue, "engine.execute", save(&d.join("b.docx")));
    assert!(outside["error"].as_str().is_some_and(|e| e.contains("outside the write root")), "{outside}");
    let shot = ask(&mut h, &queue, "ui.render", json!({"path": d.join("c.png").to_string_lossy()}));
    assert_eq!(shot["ok"], false, "{shot}");
    // A file dropped by path, before it is even looked for.
    let drop = ask(&mut h, &queue, "ui.drop", json!({"paths": [d.join("missing.docx").to_string_lossy()]}));
    assert!(drop["error"].as_str().is_some_and(|e| e.contains("outside the read root")), "{drop}");
    // The input it queues is confined while it plays, and for a few frames after.
    ask(&mut h, &queue, "ui.key", json!({"key": "a"}));
    assert!(h.state().frame_roots().is_some());
    h.run_steps(usize::from(AFTER_INPUT) + 2);
    assert!(h.state().frame_roots().is_none(), "the person's own turn again");
    // The person saves where they like.
    h.state_mut().run("file.saveAs", json!({"path": d.join("b.docx").to_string_lossy()})).unwrap();
    let state = ask(&mut h, &queue, "ui.inspect", json!({}));
    assert_eq!(state["result"]["agents"]["readFolder"], json!(d.join("Agents").to_string_lossy()));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn an_agent_can_turn_itself_off_but_not_further_in() {
    let d = dir("self");
    let queue = Queue::default();
    let mut a = app(&d, &queue);
    a.ui.agents_allowed = true;
    open_page(&mut a);
    let mut h = harness(a);
    let pick = ask(&mut h, &queue, "ui.focus", json!({"label": "Folder agents can save to", "role": "TextInput"}));
    assert_eq!(pick["ok"], true, "{pick}");
    ask(&mut h, &queue, "ui.text", json!({"text": "/"}));
    ask(&mut h, &queue, "ui.key", json!({"key": "Enter"}));
    h.run_steps(4);
    assert_eq!(h.state().ui.agents_write_folder, "");
    assert!(h.query_by_label_contains("Only you can change these settings").is_some());
    h.run_steps(20);
    // Nor does what it typed wait there for the person's next click.
    h.get_by_label("Let AI agents use this window").hover();
    h.run_steps(3);
    assert_eq!(h.state().ui.agents_write_folder, "");
    // The click closes the channel it came by, so there may be no answer to it.
    let (req, _rx) = ControlRequest::new("ui.click", json!({"label": "Let AI agents use this window"}));
    queue.take().expect("the channel runs").send(req).unwrap();
    for _ in 0..30 {
        let mut raw = std::mem::take(h.input_mut());
        h.state_mut().raw_input_hook(&mut raw);
        *h.input_mut() = raw;
        h.step();
    }
    assert!(!h.state().ui.agents_allowed && !running(&queue));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_folder_that_is_not_there_grants_nothing() {
    let d = dir("missing");
    let queue = Queue::default();
    let mut a = app(&d, &queue);
    a.ui.agents_allowed = true;
    a.ui.agents_read_folder = d.join("gone").to_string_lossy().into_owned();
    open_page(&mut a);
    let mut h = harness(a);
    assert!(h.query_by_label_contains("Agents can't open or save files").is_some());
    let r = ask(&mut h, &queue, "engine.execute", json!({"command": "file.saveAs", "params": {"path": d.join("Agents/a.docx").to_string_lossy()}}));
    assert!(r["error"].as_str().is_some_and(|e| e.contains("not granted")), "{r}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn settings_survive_and_bad_ones_let_nobody_in() {
    let ui = crate::UiState { agents_allowed: true, agents_write_folder: "/w".into(), agents_when_closed: WhenClosed::Ask, ..Default::default() };
    let v = serde_json::to_value(&ui).unwrap();
    // The names `doc4me-cli mcp` reads.
    assert_eq!((&v["agentsAllowed"], &v["agentsWriteFolder"], &v["agentsWhenClosed"]), (&json!(true), &json!("/w"), &json!("ask")));
    let back = crate::UiState::from_json(br#"{"agentsAllowed": "yes", "agentsReadFolder": 7, "agentsWhenClosed": "never"}"#).unwrap();
    assert!(!back.agents_allowed && back.agents_read_folder.is_empty() && back.agents_when_closed == WhenClosed::Open);
}
