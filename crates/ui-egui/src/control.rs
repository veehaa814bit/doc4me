//! Programmatic control of the running app (agents, tests, MCP bridge).
//!
//! Methods (JSON lines over the host's transport, see `docs/control-protocol.md`):
//! - `engine.execute {command, params}`: run any command (engine or `ui.*`)
//! - `engine.commands`: every command with its enablement
//! - `document.inspect`: document structure; `ui.inspect`: UI state, canvas geometry, perf
//! - `ui.click {x, y, button?, count?, shift?, cmd?}`, `ui.move {x, y}`, `ui.drag {x, y, toX, toY}`:
//!   real pointer input in screen points (reaches every widget)
//! - `ui.clickText {page, x, y}`: click at a page position (points from the page's top-left)
//! - `ui.key {key, shift?, alt?, cmd?}`, `ui.text {text}`: keyboard input through egui
//! - `ui.scroll {dy, dx?, x?, y?, unit?}`: a wheel turn; `ui.touch {phase, x, y, id?, force?}`: a
//!   finger on a touchscreen
//! - `ui.accessTree`, `ui.dialog.*` and controls named by `id`, `label` or `control`:
//!   [`crate::control_ui`]
//! - `ui.closeWindow`, `ui.clipboard`, `ui.ime`, `ui.drop`, `ui.replayAt`
//! - `ui.screenshot {path?, region?}`: PNG of the window; `ui.render {path?, page?, scale?}`: page PNG
//!   (without `path`, both reply with the PNG as base64 `png`)
//! - `ui.parity`: feature catalog parity

use std::sync::mpsc::Sender;

use serde_json::{Value, json};

use crate::WordApp;

pub struct ControlRequest {
    pub method: String,
    pub params: Value,
    pub reply: Sender<Value>,
    /// Shared with the waiter: whichever of "start" and "give up" happens first wins.
    state: std::sync::Arc<std::sync::atomic::AtomicU8>,
}

const QUEUED: u8 = 0;
const STARTED: u8 = 1;
const CANCELLED: u8 = 2;

/// The waiter's side of a [`ControlRequest`]: it gives up on a request that has not started.
#[derive(Clone)]
pub struct ControlWaiter(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl ControlWaiter {
    /// Cancel the request. True when it had not started: it will never run. False when the UI
    /// already started it: its outcome is unknown to the waiter.
    pub fn cancel(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.0.compare_exchange(QUEUED, CANCELLED, SeqCst, SeqCst).is_ok()
    }
}

impl ControlRequest {
    pub fn new(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<Value>) {
        let (req, rx, _) = Self::with_waiter(method, params);
        (req, rx)
    }

    /// Like [`ControlRequest::new`], plus the handle the waiter uses to cancel a queued request.
    pub fn with_waiter(method: impl Into<String>, params: Value) -> (Self, std::sync::mpsc::Receiver<Value>, ControlWaiter) {
        let (tx, rx) = std::sync::mpsc::channel();
        let state = std::sync::Arc::new(std::sync::atomic::AtomicU8::new(QUEUED));
        (Self { method: method.into(), params, reply: tx, state: state.clone() }, rx, ControlWaiter(state))
    }

    /// The UI is about to run the request. False when the waiter already gave up on it: it
    /// must not run.
    pub fn start(&self) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.state.compare_exchange(QUEUED, STARTED, SeqCst, SeqCst).is_ok()
    }
}

pub enum Outcome {
    Done(Value),
    Screenshot {
        path: Option<String>,
        region: Option<egui::Rect>,
    },
    /// The request reads the window's accessibility tree: handle it again once there is one.
    NeedsTree,
    /// The reply comes when the dialog has been filled in or answered.
    Dialog(crate::control_ui::Job),
}

fn ok(v: Value) -> Outcome {
    Outcome::Done(json!({"ok": true, "result": v}))
}
fn err(e: impl std::fmt::Display) -> Outcome {
    Outcome::Done(json!({"ok": false, "error": e.to_string()}))
}

pub fn inspect(app: &mut WordApp, ctx: &egui::Context) -> Value {
    let r = ctx.content_rect();
    let caret = crate::canvas::caret_screen(app).map(|(p, h)| json!({"x": p.x, "y": p.y, "h": h}));
    json!({
        "ui": app.prefs(),
        "agents": app.agents_json(),
        "view": app.session.view,
        "document": app.session.document_id(),
        "documents": app.session.documents().iter().map(|d| json!({"id": d.id, "title": d.title, "path": d.path, "dirty": d.dirty, "active": d.active})).collect::<Vec<_>>(),
        "windows": {"current": app.active_window(), "all": app.document_windows()},
        "dialogs": app.dialog.iter().map(|d| json!({"id": d.name(), "parent": null, "key": d.name(), "fields": serde_json::to_value(d).unwrap_or_default()})).collect::<Vec<_>>(),
        "status": app.status_msg.as_ref().map(|(m, _)| m),
        "dialog": app.dialog.as_ref().map(|d| serde_json::to_value(d).unwrap_or_default()),
        "window": [r.width(), r.height()],
        "canvasRect": app.canvas.canvas_rect.map(|c| [c.left(), c.top(), c.width(), c.height()]),
        "pages": app.canvas.page_rects.iter().map(|r| [r.left(), r.top(), r.width(), r.height()]).collect::<Vec<_>>(),
        "scale": app.canvas.scale,
        "caret": caret,
        "balloons": app.canvas.balloon_rects.iter().map(|(id, r)| json!({"id": id, "rect": [r.left(), r.top(), r.width(), r.height()]})).collect::<Vec<_>>(),
        "balloon": app.canvas.balloon,
        "focused": app.canvas.focused,
        "title": app.title_stem(),
        "dirty": app.session.dirty,
        "perf": {"frameMs": app.frame_ms, "renderMs": app.canvas.render_ms, "layoutMs": app.session.layout().ms, "frames": app.frames, "keyFrameMs": app.key_frame_ms, "keyFrames": app.key_frames, "frameCpuMs": app.frame_cpu_ms},
    })
}

fn key_from(name: &str) -> Option<egui::Key> {
    egui::Key::from_name(name).or(match name.to_ascii_lowercase().as_str() {
        "enter" | "return" => Some(egui::Key::Enter),
        "esc" | "escape" => Some(egui::Key::Escape),
        "delete" => Some(egui::Key::Delete),
        "backspace" => Some(egui::Key::Backspace),
        "left" => Some(egui::Key::ArrowLeft),
        "right" => Some(egui::Key::ArrowRight),
        "up" => Some(egui::Key::ArrowUp),
        "down" => Some(egui::Key::ArrowDown),
        "space" => Some(egui::Key::Space),
        "tab" => Some(egui::Key::Tab),
        "alt" | "altleft" | "altgr" => Some(egui::Key::AltLeft),
        "altright" => Some(egui::Key::AltRight),
        "home" => Some(egui::Key::Home),
        "end" => Some(egui::Key::End),
        _ => None,
    })
}

fn mods(p: &Value) -> egui::Modifiers {
    let b = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(false);
    let cmd = b("cmd") || b("command") || b("ctrl");
    egui::Modifiers {
        alt: b("alt"),
        ctrl: cmd && !cfg!(target_os = "macos"),
        shift: b("shift"),
        mac_cmd: cmd && cfg!(target_os = "macos"),
        command: cmd,
    }
}

fn move_to(app: &mut WordApp, pos: egui::Pos2) {
    app.control.pointer = Some(pos);
    app.synthetic.push(egui::Event::PointerMoved(pos));
}

/// The button goes down (and stays, for `ui.release` to let go of) or up.
fn press(app: &mut WordApp, pos: egui::Pos2, button: egui::PointerButton, pressed: bool, modifiers: egui::Modifiers) {
    app.control.held_buttons.retain(|b| *b != button);
    if pressed {
        app.control.held_buttons.push(button);
    }
    app.synthetic.push(egui::Event::PointerButton { pos, button, pressed, modifiers });
}

fn click_events(app: &mut WordApp, pos: egui::Pos2, button: egui::PointerButton, count: u64, m: egui::Modifiers) {
    move_to(app, pos);
    for _ in 0..count.clamp(1, 3) {
        press(app, pos, button, true, m);
        press(app, pos, button, false, m);
    }
}

fn button(p: &Value) -> Result<egui::PointerButton, String> {
    match p.get("button") {
        None | Some(Value::Null) => Ok(egui::PointerButton::Primary),
        Some(v) => match v.as_str() {
            Some("left" | "primary") => Ok(egui::PointerButton::Primary),
            Some("right" | "secondary") => Ok(egui::PointerButton::Secondary),
            Some("middle") => Ok(egui::PointerButton::Middle),
            _ => Err(format!("unknown button {v}: use left, right or middle")),
        },
    }
}

/// The place `p` gives: a control's centre moved by `x`, `y`; a point of a page (`coordinates`:
/// `"document"`, `page`); or a point of the window. `None` when it gives none.
fn point(app: &mut WordApp, p: &Value) -> Result<Option<egui::Pos2>, String> {
    let num = |k: &str| match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().map(|v| v as f32).filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("bad `{k}`")),
    };
    let (x, y) = (num("x")?, num("y")?);
    let (dx, dy) = (x.unwrap_or(0.0), y.unwrap_or(0.0));
    let on_page = match p.get("coordinates").map(|c| c.as_str()) {
        None | Some(Some("screen")) => false,
        Some(Some("document")) => true,
        _ => return Err("`coordinates` must be \"screen\" or \"document\"".into()),
    };
    if crate::control_ui::names_control(p) {
        let t = crate::control_ui::target(app, p)?.ok_or("no such control")?;
        let r = t.rect.ok_or("the control has no place on screen")?;
        return Ok(Some(r.center() + egui::vec2(dx, dy)));
    }
    if on_page {
        let page = match p.get("page") {
            None | Some(Value::Null) => 0,
            Some(v) => v.as_u64().and_then(|v| usize::try_from(v).ok()).ok_or("`page` must be a whole number from 0 up")?,
        };
        return crate::canvas::page_to_screen(app, page, dx, dy).map(Some).ok_or_else(|| "page not on screen".to_string());
    }
    Ok((x.is_some() || y.is_some()).then(|| egui::pos2(dx, dy)))
}

/// Whether a request names a control, itself or at an end of a drag.
fn needs_tree(req: &ControlRequest) -> bool {
    let p = &req.params;
    match req.method.as_str() {
        "ui.accessTree" | "ui.dialog.inspect" => true,
        "ui.click" | "ui.move" | "ui.focus" | "ui.press" | "ui.release" | "ui.wheel" | "ui.scroll" | "ui.drop" => crate::control_ui::names_control(p),
        "ui.drag" => ["from", "to"].iter().any(|k| p.get(k).is_some_and(crate::control_ui::names_control)),
        _ => false,
    }
}

/// Methods that queue input: their replies wait until it has been drawn.
pub(crate) fn is_input(method: &str) -> bool {
    matches!(
        method,
        "ui.click"
            | "ui.clickText"
            | "ui.move"
            | "ui.press"
            | "ui.release"
            | "ui.drag"
            | "ui.key"
            | "ui.scroll"
            | "ui.wheel"
            | "ui.touch"
            | "ui.text"
            | "ui.type"
            | "ui.ime"
            | "ui.drop"
            | "ui.focus"
    )
}

/// The document another than the shown one a request is about (`doc`).
fn other_document(app: &WordApp, p: &Value) -> Result<Option<u64>, String> {
    let id = match p.get("doc") {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v.as_u64().ok_or("`doc` must be an open document's id")?,
    };
    if !app.session.is_open(id) {
        return Err(format!("no open document has the id {id}"));
    }
    Ok((id != app.session.document_id()).then_some(id))
}

/// Run a command on an open document that isn't the one shown, which stays as it is.
fn execute_on(app: &mut WordApp, doc: u64, id: &str, mut params: Value) -> Outcome {
    if id.starts_with("ui.") || matches!(id, "file.exit" | "file.quit") {
        return err(format!("`{id}` works on the window: make the document active first (view.switchWindows {{\"id\": {doc}}})"));
    }
    let id = if id == "file.close" {
        if params.get("save").and_then(Value::as_bool) == Some(true) {
            return err("`save` applies to the shown document only: save this one first, then close it");
        }
        params = json!({"id": doc, "force": params.get("force").cloned().unwrap_or(json!(false))});
        "file.closeDocument"
    } else {
        id
    };
    if id == "file.closeDocument" {
        let target = match params.get("id") {
            None | Some(Value::Null) => doc,
            Some(v) => match v.as_u64() {
                Some(t) => t,
                None => return err("`id` must be an open document's id"),
            },
        };
        if app.document_unsaved(target) && params.get("force").and_then(Value::as_bool) != Some(true) {
            return err(UNSAVED);
        }
        // Closed from the shown document, so its window goes with it.
        return match app.execute(id, json!({"id": target, "force": true})) {
            Ok(v) => ok(v),
            Err(e) => err(e),
        };
    }
    if id == "review.resolveComment" {
        crate::panes::flush_discussion(app, doc, &params);
    }
    let r = app.session.with_document(doc, |s| s.run(id, &params));
    app.handle_requests();
    match r {
        Ok(Ok(v)) => ok(v),
        Ok(Err(e)) | Err(e) => err(e),
    }
}

/// `ui.clipboard`: put these flavours on the clipboard.
fn set_clipboard(app: &WordApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    let text = |k: &str| match p.get(k) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("`{k}` must be text")),
    };
    let (plain, html, rtf) = (text("text")?, text("html")?, text("rtf")?);
    let png = match text("png")? {
        None => None,
        Some(s) => {
            // The budgets pasted pictures have: a small file can take gigabytes to decode.
            if s.len() > 64 << 20 {
                return Err("`png` is too large".into());
            }
            let bytes = doc4me_engine::cmd::insert::base64_decode(&s).ok_or("`png` is not base64")?;
            if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
                return Err("`png` is not a PNG picture".into());
            }
            if doc4me_geom::picture::probe(&bytes).is_ok_and(|p| !p.fits(doc4me_geom::MAX_DECODED_BYTES)) {
                return Err("`png` is too large".into());
            }
            Some(bytes)
        }
    };
    if plain.is_none() && html.is_none() && rtf.is_none() && png.is_none() {
        return Err("give at least one of text, html, rtf, png".into());
    }
    let mut offered = Vec::new();
    match &app.services.system_clipboard {
        Some(c) => {
            if plain.is_some() {
                offered.push("text");
            }
            if html.is_some() {
                offered.push("html");
            }
            if rtf.is_some() && c.formats.rtf {
                offered.push("rtf");
            }
            if png.is_some() && c.formats.png {
                offered.push("png");
            }
            if offered.is_empty() {
                return Err("this system's clipboard doesn't take that from Doc4Me: give text or html too".into());
            }
            (c.set)(&doc4me_engine::clip_transfer::SystemClip {
                text: plain.unwrap_or_default(),
                html: html.unwrap_or_default(),
                rtf,
                png,
                ..Default::default()
            })?;
        }
        None => {
            let plain = plain.ok_or("this host's clipboard takes text only")?;
            ctx.copy_text(plain);
            offered.push("text");
        }
    }
    Ok(json!({"offered": offered}))
}

/// `ui.closeWindow`: the close button of a document window.
fn close_window(app: &mut WordApp, ctx: &egui::Context, p: &Value) -> Result<Value, String> {
    let id = match p.get("window") {
        None | Some(Value::Null) => app.active_window(),
        Some(v) => v.as_u64().ok_or("`window` must be a window's key (ui.inspect's windows)")?,
    };
    let viewport = app.window_viewport(id).ok_or_else(|| format!("no window has the key {id}"))?;
    if matches!(app.dialog, Some(crate::dialogs::Dialog::SaveChanges { .. })) {
        return Ok(json!({"requested": false, "reason": "a Save prompt is open: answer it first"}));
    }
    ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Close);
    Ok(json!({"requested": true}))
}

/// Programmatic calls never open the Save Changes prompt, so a command that would close a
/// document with unsaved changes is refused: save first, or pass `"force": true` in the
/// command's params (only a real boolean true counts) to discard them.
fn discard_refused(app: &mut WordApp, id: &str, params: &Value) -> Option<&'static str> {
    if id == "file.exit" {
        return quit_refused(app, params);
    }
    if crate::discards_document(id, params) {
        crate::a11y_pane::flush_draft(app);
    }
    if !app.document_unsaved(app.session.document_id()) || !crate::discards_document(id, params) {
        return None;
    }
    // With another window on the document only this one closes, and nothing is lost.
    if id == "file.close" && crate::windows::others_show_it(app) {
        return None;
    }
    // Close with `save` writes the document first, and stays open when that fails.
    if id == "file.close" && params.get("save").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    (params.get("force").and_then(Value::as_bool) != Some(true)).then_some(UNSAVED)
}

/// `app.quit` with unsaved changes: the interactive path asks, a programmatic call refuses.
pub(crate) fn quit_refused(app: &mut WordApp, params: &Value) -> Option<&'static str> {
    // A description still being typed in the Alt Text pane is unsaved work too.
    crate::a11y_pane::flush_draft(app);
    if !app.has_unsaved_documents() {
        return None;
    }
    (params.get("force").and_then(Value::as_bool) != Some(true)).then_some(UNSAVED_QUIT)
}

const UNSAVED: &str = "the document has unsaved changes: save it first, or pass {\"force\": true} to discard them";
const UNSAVED_QUIT: &str = "an open document has unsaved changes: save it first, or pass {\"force\": true} to quit without saving";

pub fn handle(app: &mut WordApp, ctx: &egui::Context, req: &ControlRequest) -> Outcome {
    let p = &req.params;
    let s = |k: &str| p.get(k).and_then(Value::as_str);
    // Numbers beyond f32 (1e300) count as missing, so no position or delta is infinite.
    let f = |k: &str| p.get(k).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
    if app.control.tree.is_none() && needs_tree(req) {
        return Outcome::NeedsTree;
    }
    macro_rules! tri {
        ($r:expr) => {
            match $r {
                Ok(v) => v,
                Err(e) => return err(e),
            }
        };
    }
    match req.method.as_str() {
        "engine.execute" | "command" => {
            let Some(id) = s("command").or(s("id")) else { return err("missing `command`") };
            let params = p.get("params").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}));
            if let Some(doc) = tri!(other_document(app, p)) {
                return execute_on(app, doc, id, params);
            }
            if id == "ui.quit" {
                return quit(app, &params);
            }
            if let Some(e) = discard_refused(app, id, &params) {
                return err(e);
            }
            match app.execute(id, params) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }
        "engine.commands" => {
            let reg = app.session.registry.clone();
            let mut commands: Vec<Value> = reg
                .all()
                    .iter()
                    .map(|c| json!({"id": c.id, "label": c.label, "location": c.location, "shortcut": c.shortcut, "params": c.params, "enabled": app.session.why_disabled(c.id).is_none()}))
                    .collect();
            commands.extend(crate::printing::commands(app));
            commands.extend(crate::ui_commands::commands(app));
            commands.extend([
                json!({"id": "ui.printPage", "label": "Print Preview", "location": "File › Print", "shortcut": null,
                    "params": r#"{"preview"?: 0-based page, "range"?: "all|current|selection|custom", "pages"?: string, "parity"?: "all|odd|even", "zoom"?: 0.1–5 or null, "pagesPerSheet"?: 1|2|4|6|9|16|"booklet"|"bookletReverse", "paper"?: "none", a standard size ("A4", "Letter", "B5 (JIS)"…) or a paper of the printer (printerPapers)} -> {…, "pageCount", "sheetCount", "printerPapers": [{"name", "media", "mm": [short, long]}], "findingPapers": bool}"#, "enabled": true}),
                json!({"id": "ui.highlighter", "label": "Text Highlight Color", "location": "Home › Font", "shortcut": null,
                    "params": r#"{"value"?: bool, "color"?: string (a highlight colour name; default the last one)}"#, "enabled": crate::widgets::enabled(app, "ui.highlighter")}),
                json!({"id": "ui.recoveryReclaim", "label": "Reclaim recovery backups", "location": "File › Info", "shortcut": null,
                    "params": r#"{"answer"?: "reclaim|cancel"}"#, "enabled": app.session.recovery_ready() && !app.session.recovery_busy()}),
            ]);
            // `search`: every word in the id, the label or the place.
            if let Some(q) = s("search") {
                let words: Vec<String> = q.split_whitespace().map(str::to_lowercase).collect();
                commands.retain(|c| {
                    let text = ["id", "label", "location"].map(|k| c.get(k).and_then(Value::as_str).unwrap_or("")).join(" ").to_lowercase();
                    words.iter().all(|w| text.contains(w))
                });
            }
            ok(Value::Array(commands))
        }
        "document.inspect" => match tri!(other_document(app, p)) {
            Some(doc) => execute_on(app, doc, "document.inspect", p.clone()),
            None => match app.session.run("document.inspect", p) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            },
        },
        "ui.accessTree" => match app.control.tree.clone() {
            Some(t) => ok(crate::control_ui::access_tree(&t)),
            None => Outcome::NeedsTree,
        },
        "ui.dialog.inspect" => match crate::control_ui::inspect_dialog(app, p) {
            Ok(v) => ok(v),
            Err(e) => err(e),
        },
        "ui.dialog.set" | "ui.dialog.confirm" | "ui.dialog.cancel" => match crate::control_ui::dialog_job(app, ctx, &req.method, p) {
            Ok(job) => Outcome::Dialog(job),
            Err(e) => err(e),
        },
        "ui.closeWindow" => ok(tri!(close_window(app, ctx, p))),
        "ui.clipboard" => ok(tri!(set_clipboard(app, ctx, p))),
        "ui.replayAt" => {
            let Some(at) = f("at").filter(|v| (0.0..=1.0).contains(v)) else { return err("`at` must be a number from 0 to 1") };
            tri!(crate::ink::replay_at(app, at));
            ctx.request_repaint();
            ok(json!({"at": at}))
        }
        "ui.inspect" => ok(inspect(app, ctx)),
        "ui.parity" => ok(doc4me_engine::catalog::parity(&app.session.registry)),
        "ui.click" => {
            let button = tri!(button(p));
            let hold = p.get("hold").and_then(Value::as_bool).unwrap_or(false);
            let count = p.get("count").and_then(Value::as_u64).unwrap_or(1);
            if let Some(t) = tri!(crate::control_ui::target(app, p)) {
                if t.disabled {
                    return err("the control is disabled");
                }
                // A plain click is the node's own action, which works for a control scrolled out of
                // sight too; `control` places the pointer on it.
                if t.click && button == egui::PointerButton::Primary && count == 1 && !hold && mods(p).is_none() && p.get("control").is_none() {
                    app.synthetic.push(crate::control_ui::action(t.id, egui::accesskit::Action::Click, None));
                    return ok(json!({"queued": true}));
                }
            }
            let Some(pos) = tri!(point(app, p)) else { return err("missing x/y") };
            if hold {
                move_to(app, pos);
                press(app, pos, button, true, mods(p));
            } else {
                click_events(app, pos, button, count, mods(p));
            }
            ok(json!({"queued": true}))
        }
        "ui.clickText" => {
            let page = p.get("page").and_then(Value::as_u64).unwrap_or(0) as usize;
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let Some(pos) = crate::canvas::page_to_screen(app, page, x, y) else { return err("page not on screen") };
            let count = p.get("count").and_then(Value::as_u64).unwrap_or(1);
            click_events(app, pos, egui::PointerButton::Primary, count, mods(p));
            ok(json!({"screen": [pos.x, pos.y]}))
        }
        "ui.move" => {
            let rest = p.get("rest").filter(|v| !v.is_null());
            if rest.is_some_and(|v| !v.as_f64().is_some_and(|v| (0.0..=10.0).contains(&v))) {
                return err("`rest` must be 0 to 10 seconds");
            }
            let Some(pos) = tri!(point(app, p)) else { return err("missing x/y") };
            move_to(app, pos);
            ok(json!({"queued": true}))
        }
        "ui.press" => {
            let button = tri!(button(p));
            let Some(pos) = tri!(point(app, p)) else { return err("missing x/y") };
            move_to(app, pos);
            press(app, pos, button, true, mods(p));
            ok(json!({"queued": true}))
        }
        "ui.release" => {
            let at = tri!(point(app, p));
            let pos = at.or(app.control.pointer).or_else(|| ctx.input(|i| i.pointer.latest_pos())).unwrap_or_default();
            let m = mods(p);
            let given = |k: &str| p.get(k).is_some_and(|v| !v.is_null());
            let mut keys = Vec::new();
            let mut buttons = Vec::new();
            if given("key") {
                let Some(k) = s("key").and_then(key_from) else { return err("unknown key") };
                keys.push(k);
            }
            if given("button") {
                buttons.push(tri!(button(p)));
            }
            if !given("key") && !given("button") {
                // Everything `hold` keeps down; the primary button when nothing is known to be.
                keys.append(&mut app.control.held_keys);
                buttons.append(&mut app.control.held_buttons);
                if buttons.is_empty() && at.is_some() {
                    buttons.push(egui::PointerButton::Primary);
                }
            }
            if at.is_some() {
                move_to(app, pos);
            }
            for b in buttons {
                press(app, pos, b, false, m);
            }
            for k in keys {
                app.control.held_keys.retain(|h| *h != k);
                app.synthetic.push(egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m });
            }
            ok(json!({"queued": true}))
        }
        "ui.drag" => {
            let (from, to) = if p.get("from").is_some() || p.get("to").is_some() {
                let mut end = |k: &str| match p.get(k) {
                    Some(v) if v.is_object() => point(app, v)?.ok_or_else(|| format!("`{k}` needs x/y or a control")),
                    _ => Err(format!("`{k}` must be a point ({{x, y}} or {{control}})")),
                };
                (tri!(end("from")), tri!(end("to")))
            } else {
                let (Some(x), Some(y), Some(tx), Some(ty)) = (f("x"), f("y"), f("toX"), f("toY")) else { return err("missing x/y/toX/toY") };
                (egui::pos2(x, y), egui::pos2(tx, ty))
            };
            let button = tri!(button(p));
            let m = mods(p);
            let steps = p.get("steps").and_then(Value::as_u64).unwrap_or(8).clamp(1, 200);
            move_to(app, from);
            press(app, from, button, true, m);
            for i in 1..=steps {
                move_to(app, from + (to - from) * (i as f32 / steps as f32));
            }
            press(app, to, button, false, m);
            ok(json!({"queued": true}))
        }
        "ui.key" => {
            let Some(k) = s("key").and_then(key_from) else { return err("unknown key") };
            let m = mods(p);
            app.synthetic.push(egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m });
            app.control.held_keys.retain(|h| *h != k);
            if p.get("hold").and_then(Value::as_bool) == Some(true) {
                app.control.held_keys.push(k);
            } else {
                app.synthetic.push(egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m });
            }
            ok(json!({"queued": true}))
        }
        "ui.scroll" | "ui.wheel" => {
            // A wheel turn (points; positive y moves the content down) over `x`, `y`, by default
            // the middle of the document area.
            let at = tri!(point(app, p)).unwrap_or_else(|| app.canvas.canvas_rect.map_or(ctx.content_rect().center(), |r| r.center()));
            let delta = egui::vec2(f("dx").unwrap_or(0.0), f("dy").unwrap_or(0.0));
            if !(delta.x.is_finite() && delta.y.is_finite()) {
                return err("bad dx/dy");
            }
            let unit = if matches!(s("unit"), Some("line" | "lines")) { egui::MouseWheelUnit::Line } else { egui::MouseWheelUnit::Point };
            move_to(app, at);
            app.synthetic.push(egui::Event::MouseWheel {
                unit,
                delta,
                phase: egui::TouchPhase::Move,
                modifiers: mods(p),
                source: egui::MouseWheelSource::Unknown,
            });
            ok(json!({"queued": true}))
        }
        "ui.touch" => {
            // One finger (`id`) touching the screen, as a touchscreen reports it: the touch event,
            // and for the first finger down the pointer events egui-winit makes of it.
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let id = p.get("id").and_then(Value::as_u64).unwrap_or(0);
            let phase = match s("phase").unwrap_or("move") {
                "start" => egui::TouchPhase::Start,
                "move" => egui::TouchPhase::Move,
                "end" => egui::TouchPhase::End,
                "cancel" => egui::TouchPhase::Cancel,
                other => return err(format!("unknown touch phase `{other}`")),
            };
            let pos = egui::pos2(x, y);
            let force = f("force").filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0));
            app.synthetic.push(egui::Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(id), phase, pos, force });
            if app.touch_pointer.is_none_or(|t| t == id) {
                let button =
                    |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
                match phase {
                    egui::TouchPhase::Start => {
                        app.touch_pointer = Some(id);
                        app.synthetic.push(egui::Event::PointerMoved(pos));
                        app.synthetic.push(button(true));
                    }
                    egui::TouchPhase::Move => app.synthetic.push(egui::Event::PointerMoved(pos)),
                    egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                        app.touch_pointer = None;
                        app.synthetic.push(egui::Event::PointerMoved(pos));
                        app.synthetic.push(button(false));
                        app.synthetic.push(egui::Event::PointerGone);
                    }
                }
            }
            ok(json!({"queued": true}))
        }
        "ui.ime" => {
            let event = match (s("preedit"), s("commit")) {
                (Some(text), None) => {
                    let len = text.chars().count();
                    let cursor = match p.get("cursor").filter(|c| !c.is_null()) {
                        None => None,
                        Some(c) => {
                            let at = |i: usize| c.get(i).and_then(Value::as_u64).and_then(|v| usize::try_from(v).ok());
                            match (at(0), at(1)) {
                                (Some(a), Some(b)) if a <= b && b <= len => Some(a..b),
                                _ => return err("`cursor` must be [start, end] in the preedit's characters"),
                            }
                        }
                    };
                    egui::ImeEvent::Preedit { text: text.to_string(), active_range_chars: cursor }
                }
                (None, Some(text)) => egui::ImeEvent::Commit(text.to_string()),
                _ => return err("give `preedit` or `commit`"),
            };
            app.synthetic.push(egui::Event::Ime(event));
            ok(json!({"queued": true}))
        }
        "ui.drop" => {
            if cfg!(target_arch = "wasm32") {
                return err("files can't be dropped by path in the browser");
            }
            let paths: Option<Vec<std::path::PathBuf>> =
                p.get("paths").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(Into::into).collect());
            let Some(paths) = paths.filter(|v| !v.is_empty()) else { return err("missing `paths`") };
            for f in &paths {
                tri!(doc4me_engine::file_access::check_read(&f.to_string_lossy()));
            }
            if let Some(missing) = paths.iter().find(|f| !f.is_file()) {
                return err(format!("{}: no such file", missing.display()));
            }
            if let Some(pos) = tri!(point(app, p)) {
                move_to(app, pos);
            }
            if p.get("hover_only").and_then(Value::as_bool) == Some(true) {
                app.control.hover = paths;
            } else {
                app.control.hover.clear();
                app.control.drop = paths;
            }
            ok(json!({"queued": true}))
        }
        "ui.text" | "ui.type" => {
            let Some(t) = s("text") else { return err("missing text") };
            app.synthetic.push(egui::Event::Text(t.to_string()));
            ok(json!({"queued": true}))
        }
        "ui.screenshot" => {
            if app.active_window() != 0 {
                return err("only the first document window can be captured: make its document active first (view.switchWindows), or use ui.render");
            }
            let region = match p.get("region").filter(|v| !v.is_null()) {
                None => None,
                Some(v) => {
                    let n = |i: usize| v.get(i).and_then(Value::as_f64).map(|v| v as f32).filter(|v| v.is_finite());
                    match (n(0), n(1), n(2), n(3)) {
                        (Some(a), Some(b), Some(c), Some(d)) if c > a && d > b => Some(egui::Rect::from_min_max(egui::pos2(a, b), egui::pos2(c, d))),
                        _ => return err("`region` must be [x0, y0, x1, y1] in points, with x1 > x0 and y1 > y0"),
                    }
                }
            };
            Outcome::Screenshot { path: s("path").map(str::to_string), region }
        }
        "ui.render" => {
            let page = p.get("page").and_then(Value::as_u64).unwrap_or(1);
            let scale = f("scale").unwrap_or(2.0);
            if let Some(doc) = tri!(other_document(app, p)) {
                if let Some(path) = s("path") {
                    return execute_on(app, doc, "file.exportPng", json!({"path": path, "page": page, "scale": scale}));
                }
                let options = crate::print_page::preview_options(app);
                return match app.session.with_document(doc, |s| render_png(s, &options, page, scale)) {
                    Ok(Ok(v)) => ok(v),
                    Ok(Err(e)) => err(e),
                    Err(e) => err(e),
                };
            }
            match s("path") {
                Some(path) => match app.session.run("file.exportPng", &json!({"path": path, "page": page, "scale": scale})) {
                    Ok(v) => ok(v),
                    Err(e) => err(e),
                },
                // No path: the PNG travels in the reply. Never a fixed name in the shared
                // temporary folder, where another user could have planted a link to a file.
                None => match render_png(&app.session, &crate::print_page::preview_options(app), page, scale) {
                    Ok(v) => ok(v),
                    Err(e) => err(e),
                },
            }
        }
        "ui.resize" => {
            let (Some(w), Some(h)) = (f("width"), f("height")) else { return err("missing width/height") };
            // The window's surface is a GPU texture: no side may pass the largest one (#3734).
            let max_side = ctx.input(|i| i.max_texture_side) as f32 / ctx.pixels_per_point();
            let Some(size) = crate::window_geometry::requested_size(egui::vec2(w, h), max_side) else {
                return err("width and height must be positive numbers no larger than 3.4e38");
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
            ok(json!({"width": size.x, "height": size.y}))
        }
        "ui.focus" if crate::control_ui::names_control(p) => {
            let Some(t) = tri!(crate::control_ui::target(app, p)) else { return err("no such control") };
            if t.disabled || !t.focus {
                return err("the control can't take the keyboard");
            }
            app.synthetic.push(crate::control_ui::action(t.id, egui::accesskit::Action::Focus, None));
            ok(json!({"queued": true}))
        }
        "ui.focus" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            app.canvas.want_focus = true;
            ok(json!({}))
        }
        "app.quit" | "ui.quit" => quit(app, p),
        other => {
            // Anything else: a command id, held to the same unsaved-work guard.
            if let Some(e) = discard_refused(app, other, p) {
                return err(e);
            }
            match app.execute(other, p.clone()) {
                Ok(v) => ok(v),
                Err(e) => err(e),
            }
        }
    }
}

/// Quitting closes every document: unsaved work needs the same explicit `force`.
fn quit(app: &mut WordApp, params: &Value) -> Outcome {
    if let Some(e) = quit_refused(app, params) {
        return err(e);
    }
    app.quit_requested = true;
    ok(json!({}))
}

/// A page rendered by the engine, as base64 PNG in the reply (the same shape as the headless
/// MCP server's `ui.render`).
fn render_png(session: &doc4me_engine::Session, options: &doc4me_render::RenderOptions, page: u64, scale: f32) -> Result<Value, String> {
    let page = usize::try_from(page.max(1)).unwrap_or(usize::MAX).saturating_sub(1);
    let l = session.export_layout();
    let pg = l.pages.get(page).ok_or_else(|| format!("no page {}", page + 1))?;
    let img = doc4me_render::render_page(&session.doc, pg, scale.clamp(0.1, 8.0), options);
    let png = img.to_png();
    Ok(json!({"png": doc4me_engine::cmd::insert::base64_encode(&png), "width": img.width, "height": img.height, "pages": l.pages.len()}))
}

/// The part of a window picture `region` (in points) covers, held to the picture.
pub(crate) fn crop(image: &egui::ColorImage, region: egui::Rect, pixels_per_point: f32) -> Option<egui::ColorImage> {
    let [w, h] = image.size;
    let px = |v: f32, max: usize| ((v * pixels_per_point).round().max(0.0) as usize).min(max);
    let (x0, x1) = (px(region.left(), w), px(region.right(), w));
    let (y0, y1) = (px(region.top(), h), px(region.bottom(), h));
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let pixels: Vec<egui::Color32> =
        image.pixels.chunks(w.max(1)).take(y1).skip(y0).filter_map(|row| row.get(x0..x1)).flat_map(|row| row.iter().copied()).collect();
    (pixels.len() == (x1 - x0).saturating_mul(y1 - y0)).then(|| egui::ColorImage::new([x1 - x0, y1 - y0], pixels))
}

/// The window screenshot: written to `path` when one was given, else base64 PNG in the reply
/// (never a fixed name in the shared temporary folder).
pub fn save_screenshot(image: &egui::ColorImage, path: Option<&str>) -> Value {
    let [w, h] = image.size;
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
    let rendered = doc4me_render::Rendered { width: w as u32, height: h as u32, pixels: bytes };
    let png = rendered.to_png();
    let Some(path) = path else {
        return json!({"ok": true, "result": {"png": doc4me_engine::cmd::insert::base64_encode(&png), "width": w, "height": h}});
    };
    #[cfg(target_arch = "wasm32")]
    let _ = (&png, path);
    #[cfg(not(target_arch = "wasm32"))]
    {
        if !path.to_ascii_lowercase().ends_with(".png") {
            return json!({"ok": false, "error": format!("{path}: a screenshot path must end in .png")});
        }
        if let Err(e) = doc4me_engine::io::write_file(path, &png) {
            return json!({"ok": false, "error": e});
        }
    }
    json!({"ok": true, "result": {"path": path, "width": w, "height": h}})
}

#[cfg(test)]
mod screenshot_tests {
    use super::save_screenshot;

    struct Cleanup(std::path::PathBuf);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn screenshot_path_must_be_png_and_does_not_follow_symlinks() {
        let dir = std::env::temp_dir().join(format!("wc-shot-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let _cleanup = Cleanup(dir.clone());
        let img = egui::ColorImage::filled([2, 2], egui::Color32::RED);

        let txt = dir.join("shot.txt");
        let r = save_screenshot(&img, txt.to_str());
        assert_eq!(r["ok"], false);
        assert!(!txt.exists());

        let png = dir.join("shot.png");
        let r = save_screenshot(&img, png.to_str());
        assert_eq!(r["ok"], true);
        assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG"));

        #[cfg(unix)]
        {
            let victim = dir.join("victim.txt");
            std::fs::write(&victim, "keep").unwrap();
            let link = dir.join("link.png");
            std::os::unix::fs::symlink(&victim, &link).unwrap();
            let _ = save_screenshot(&img, link.to_str());
            assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
        }

        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        let roots = doc4me_engine::file_access::AutomationRoots::new(None, Some(&other)).unwrap();
        let outside = dir.join("outside.png");
        let r = doc4me_engine::file_access::confine(roots.as_ref(), || save_screenshot(&img, outside.to_str()));
        assert_eq!(r["ok"], false);
        assert!(!outside.exists());
    }
}
