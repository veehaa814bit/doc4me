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
//! - `ui.screenshot {path?}`: PNG of the window; `ui.render {path?, page?, scale?}`: page PNG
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
    Screenshot { path: Option<String> },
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
        "view": app.session.view,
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

fn click_events(app: &mut WordApp, pos: egui::Pos2, button: egui::PointerButton, count: u64, m: egui::Modifiers) {
    app.synthetic.push(egui::Event::PointerMoved(pos));
    for _ in 0..count.clamp(1, 3) {
        app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: true, modifiers: m });
        app.synthetic.push(egui::Event::PointerButton { pos, button, pressed: false, modifiers: m });
    }
}

/// Programmatic calls never open the Save Changes prompt, so a command that would close a
/// document with unsaved changes is refused: save first, or pass `"force": true` in the
/// command's params (only a real boolean true counts) to discard them.
fn discard_refused(app: &WordApp, id: &str, params: &Value) -> Option<&'static str> {
    if id == "file.exit" {
        return quit_refused(app, params);
    }
    if !app.session.dirty || !crate::discards_document(id, params) {
        return None;
    }
    // Close with `save` writes the document first, and stays open when that fails.
    if id == "file.close" && params.get("save").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    (params.get("force").and_then(Value::as_bool) != Some(true)).then_some(UNSAVED)
}

/// `app.quit` with unsaved changes: the interactive path asks, a programmatic call refuses.
pub(crate) fn quit_refused(app: &WordApp, params: &Value) -> Option<&'static str> {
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
    match req.method.as_str() {
        "engine.execute" | "command" => {
            let Some(id) = s("command").or(s("id")) else { return err("missing `command`") };
            let params = p.get("params").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}));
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
                    "params": r#"{"preview"?: 0-based page, "range"?: "all|current|selection|custom", "pages"?: string, "parity"?: "all|odd|even", "zoom"?: 0.1–5 or null, "pagesPerSheet"?: 1|2|4|6|9|16|"booklet"|"bookletReverse", "paper"?: "none|A3|A4|A5|B5|Letter|Legal"}"#, "enabled": true}),
                json!({"id": "view.interfaceTheme", "label": "Interface Theme", "location": "File › Options", "shortcut": null,
                    "params": r#"{"value"?: "light|dark|system"}"#, "enabled": true}),
                json!({"id": "ui.highlighter", "label": "Text Highlight Color", "location": "Home › Font", "shortcut": null,
                    "params": r#"{"value"?: bool, "color"?: string (a highlight colour name; default the last one)}"#, "enabled": crate::widgets::enabled(app, "ui.highlighter")}),
                json!({"id": "ui.recoveryReclaim", "label": "Reclaim recovery backups", "location": "File › Info", "shortcut": null,
                    "params": r#"{"answer"?: "reclaim|cancel"}"#, "enabled": app.session.recovery_ready() && !app.session.recovery_busy()}),
            ]);
            ok(Value::Array(commands))
        }
        "document.inspect" => match app.session.run("document.inspect", p) {
            Ok(v) => ok(v),
            Err(e) => err(e),
        },
        "ui.inspect" => ok(inspect(app, ctx)),
        "ui.parity" => ok(doc4me_engine::catalog::parity(&app.session.registry)),
        "ui.click" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let button = match s("button") {
                Some("right") => egui::PointerButton::Secondary,
                _ => egui::PointerButton::Primary,
            };
            let count = p.get("count").and_then(Value::as_u64).unwrap_or(1);
            click_events(app, egui::pos2(x, y), button, count, mods(p));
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
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            app.synthetic.push(egui::Event::PointerMoved(egui::pos2(x, y)));
            ok(json!({"queued": true}))
        }
        "ui.press" | "ui.release" => {
            let (Some(x), Some(y)) = (f("x"), f("y")) else { return err("missing x/y") };
            let pos = egui::pos2(x, y);
            app.synthetic.push(egui::Event::PointerMoved(pos));
            app.synthetic.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: req.method == "ui.press",
                modifiers: mods(p),
            });
            ok(json!({"queued": true}))
        }
        "ui.drag" => {
            let (Some(x), Some(y), Some(tx), Some(ty)) = (f("x"), f("y"), f("toX"), f("toY")) else { return err("missing x/y/toX/toY") };
            let m = mods(p);
            let steps = p.get("steps").and_then(Value::as_u64).unwrap_or(8).clamp(1, 100);
            app.synthetic.push(egui::Event::PointerMoved(egui::pos2(x, y)));
            app.synthetic.push(egui::Event::PointerButton {
                pos: egui::pos2(x, y),
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: m,
            });
            for i in 1..=steps {
                let k = i as f32 / steps as f32;
                app.synthetic.push(egui::Event::PointerMoved(egui::pos2(x + (tx - x) * k, y + (ty - y) * k)));
            }
            app.synthetic.push(egui::Event::PointerButton {
                pos: egui::pos2(tx, ty),
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: m,
            });
            ok(json!({"queued": true}))
        }
        "ui.key" => {
            let Some(k) = s("key").and_then(key_from) else { return err("unknown key") };
            let m = mods(p);
            app.synthetic.push(egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m });
            app.synthetic.push(egui::Event::Key { key: k, physical_key: None, pressed: false, repeat: false, modifiers: m });
            ok(json!({"queued": true}))
        }
        "ui.scroll" => {
            // A wheel turn (points; positive y moves the content down) over `x`, `y`, by default
            // the middle of the document area.
            let at = match (f("x"), f("y")) {
                (Some(x), Some(y)) => egui::pos2(x, y),
                _ => app.canvas.canvas_rect.map_or(ctx.content_rect().center(), |r| r.center()),
            };
            let delta = egui::vec2(f("dx").unwrap_or(0.0), f("dy").unwrap_or(0.0));
            if !(delta.x.is_finite() && delta.y.is_finite()) {
                return err("bad dx/dy");
            }
            let unit = if s("unit") == Some("line") { egui::MouseWheelUnit::Line } else { egui::MouseWheelUnit::Point };
            app.synthetic.push(egui::Event::PointerMoved(at));
            app.synthetic.push(egui::Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: mods(p) });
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
        "ui.text" => {
            let Some(t) = s("text") else { return err("missing text") };
            app.synthetic.push(egui::Event::Text(t.to_string()));
            ok(json!({"queued": true}))
        }
        "ui.screenshot" => Outcome::Screenshot { path: s("path").map(str::to_string) },
        "ui.render" => {
            let page = p.get("page").and_then(Value::as_u64).unwrap_or(1);
            let scale = f("scale").unwrap_or(2.0);
            match s("path") {
                Some(path) => match app.session.run("file.exportPng", &json!({"path": path, "page": page, "scale": scale})) {
                    Ok(v) => ok(v),
                    Err(e) => err(e),
                },
                // No path: the PNG travels in the reply. Never a fixed name in the shared
                // temporary folder, where another user could have planted a link to a file.
                None => match render_png(app, page, scale) {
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
        "ui.focus" => {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            app.canvas.want_focus = true;
            ok(json!({}))
        }
        "app.quit" => {
            // Quitting closes the document: unsaved work needs the same explicit `force`.
            if let Some(e) = quit_refused(app, p) {
                return err(e);
            }
            app.quit_requested = true;
            ok(json!({}))
        }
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

/// A page rendered by the engine, as base64 PNG in the reply (the same shape as the headless
/// MCP server's `ui.render`).
fn render_png(app: &WordApp, page: u64, scale: f32) -> Result<Value, String> {
    let page = usize::try_from(page.max(1)).unwrap_or(usize::MAX).saturating_sub(1);
    let l = app.session.export_layout();
    let pg = l.pages.get(page).ok_or_else(|| format!("no page {}", page + 1))?;
    let img = doc4me_render::render_page(&app.session.doc, pg, scale.clamp(0.1, 8.0), &crate::print_page::preview_options(app));
    let png = img.to_png();
    Ok(json!({"png": doc4me_engine::cmd::insert::base64_encode(&png), "width": img.width, "height": img.height, "pages": l.pages.len()}))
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
