//! AI agents in the open window: File › Options › Agents › Let AI agents use this window.
//!
//! While the person lets them in, the host serves a second control channel ([`Server`]) that
//! `doc4me-cli mcp` finds by itself. Its requests, and the frames that play the input they queued,
//! open and save files only in the agent folders ([`AutomationRoots`]); a `--control` port a script
//! was given is not confined. Only the person changes these settings: they have no command, and a
//! click or key an automation client sends can turn agents off but never let them in further.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use doc4me_engine::file_access::{self, AutomationRoots};
use egui::Ui;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::control::ControlRequest;
use crate::theme::Tokens;
use crate::{WordApp, i18n};

/// Frames after an agent's last input that still count as its own: a dialog or list it opened lays
/// itself out and answers a few frames later.
const AFTER_INPUT: u8 = 8;
/// Longest folder setting taken.
const MAX_FOLDER: usize = 4096;

/// What `doc4me-cli mcp` does while Doc4Me is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WhenClosed {
    #[default]
    Open,
    Headless,
    Ask,
}

impl WhenClosed {
    const ALL: [Self; 3] = [Self::Open, Self::Headless, Self::Ask];

    fn label(self) -> &'static str {
        match self {
            Self::Open => "Open Doc4Me",
            Self::Headless => "Work without a window",
            Self::Ask => "Ask to open Doc4Me",
        }
    }
}

/// A running agent channel.
pub struct Server {
    pub port: u16,
    pub requests: Receiver<ControlRequest>,
    /// Stops it: no further connections, and none of the open ones is answered.
    pub stop: Box<dyn FnOnce()>,
}

/// Starts the agent channel.
pub type Start = Box<dyn Fn(&egui::Context) -> Result<Server, String>>;

/// The host's part and where the channel stands.
pub struct Agents {
    start: Start,
    /// The folder agents work in unless the person chose others.
    default_folder: Option<PathBuf>,
    server: Option<Server>,
    roots: Arc<AutomationRoots>,
    /// The settings in effect: let in, folder to open from, folder to save to.
    applied: Option<(bool, String, String)>,
    /// Why agents can't connect, or can't use files.
    problem: Option<String>,
}

impl Agents {
    pub fn new(start: Start, default_folder: Option<PathBuf>) -> Self {
        Self { start, default_folder, server: None, roots: AutomationRoots::none(), applied: None, problem: None }
    }

    /// The folder for a setting: the person's own, or the default, which is created when used.
    fn folder(&self, chosen: &str) -> Result<Option<PathBuf>, String> {
        let chosen = chosen.trim();
        if !chosen.is_empty() {
            return Ok(Some(PathBuf::from(chosen)));
        }
        let Some(d) = &self.default_folder else { return Ok(None) };
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        Ok(Some(d.clone()))
    }

    /// The roots for these folders. Folders that can't be used grant nothing, with the reason, so
    /// agents are refused rather than left unconfined.
    fn roots_for(&self, read: &str, write: &str) -> (Arc<AutomationRoots>, Option<String>) {
        let open = || {
            let (read, write) = (self.folder(read)?, self.folder(write)?);
            AutomationRoots::new(read.as_deref(), write.as_deref())
        };
        match open() {
            Ok(Some(r)) => (r, None),
            Ok(None) => (AutomationRoots::none(), None),
            Err(e) => (AutomationRoots::none(), Some(i18n::fmt(tl!("Agents can't open or save files: {error}"), &[("error", &i18n::reason(&e))]))),
        }
    }

    fn stop(&mut self) {
        if let Some(s) = self.server.take() {
            (s.stop)();
        }
    }
}

impl WordApp {
    /// Lets agents into this window once the person says so.
    pub fn with_agents(mut self, agents: Agents) -> Self {
        self.agents = Some(agents);
        self
    }

    /// Bring the agent channel in line with File › Options › Agents.
    pub(crate) fn sync_agents(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.agents.take() else { return };
        let want = (self.ui.agents_allowed, self.ui.agents_read_folder.clone(), self.ui.agents_write_folder.clone());
        if a.applied.as_ref() != Some(&want) {
            a.problem = None;
            if want.0 {
                (a.roots, a.problem) = a.roots_for(&want.1, &want.2);
                if a.server.is_none() {
                    match (a.start)(ctx) {
                        Ok(s) => a.server = Some(s),
                        Err(e) => a.problem = Some(i18n::fmt(tl!("Agents can't connect: {error}"), &[("error", &i18n::reason(&e))])),
                    }
                }
            } else if a.server.is_some() {
                a.stop();
                a.roots = AutomationRoots::none();
                // What an agent began goes no further.
                if self.acting.take().is_some() {
                    self.synthetic.clear();
                    if !self.control.held_buttons.is_empty() {
                        self.synthetic.push(egui::Event::PointerGone);
                    }
                    self.control = Default::default();
                }
            }
            a.applied = Some(want);
        }
        self.agents = Some(a);
    }

    /// The next request of an agent's, confined to the agent folders.
    pub(crate) fn agent_request(&self) -> Option<(ControlRequest, Arc<AutomationRoots>)> {
        let a = self.agents.as_ref()?;
        Some((a.server.as_ref()?.requests.try_recv().ok()?, a.roots.clone()))
    }

    /// What this frame may read and write: the agent folders while it plays an agent's input. A
    /// click of the person's in the same frame is confined too, which errs on the safe side.
    pub(crate) fn frame_roots(&self) -> Option<Arc<AutomationRoots>> {
        self.acting.as_ref().map(|(r, _)| r.clone())
    }

    /// Once a frame, after the requests were read: an agent's turn ends a few frames after its last
    /// input was drawn.
    pub(crate) fn settle_agent(&mut self, ctx: &egui::Context) {
        let busy = self.control.busy() || crate::control_ui::input_waiting(self, ctx);
        if let Some((_, left)) = &mut self.acting {
            *left = if busy { AFTER_INPUT } else { left.saturating_sub(1) };
            if *left == 0 {
                self.acting = None;
            } else {
                ctx.request_repaint();
            }
        }
    }

    pub(crate) fn begin_agent(&mut self, roots: Arc<AutomationRoots>) {
        self.acting = Some((roots, AFTER_INPUT));
    }

    /// Stop the agent channel: the app is closing.
    pub fn stop_agents(&mut self) {
        if let Some(a) = &mut self.agents {
            a.stop();
        }
    }

    /// For `ui.inspect`: whether agents may use the window, where, and the folders they are kept to.
    pub(crate) fn agents_json(&self) -> Value {
        let Some(a) = &self.agents else { return Value::Null };
        let shown = |p: Option<&Path>| p.map(|p| p.to_string_lossy().into_owned());
        json!({
            "allowed": self.ui.agents_allowed,
            "port": a.server.as_ref().map(|s| s.port),
            "readFolder": shown(a.roots.read_root()),
            "writeFolder": shown(a.roots.write_root()),
            "problem": a.problem,
        })
    }
}

/// Run `f` as an agent's when `roots` are given.
pub(crate) fn confined<T>(roots: Option<&Arc<AutomationRoots>>, f: impl FnOnce() -> T) -> T {
    file_access::confine(roots, f)
}

/// File › Options › Agents.
pub(crate) fn page(app: &mut WordApp, ui: &mut Ui) {
    if app.agents.is_none() {
        ui.label(tl!(
            "Every command is available to scripts and AI agents: run `doc4me-cli mcp` for an MCP server, or start the app with `--control <port>` for the JSON control channel."
        ));
        return;
    }
    // Input an automation client sent, an agent's or a script's, was played in this frame or just before.
    let automated = app.automated();
    let refused = egui::Id::unique("agents_page_refused");
    let before = (app.ui.agents_allowed, app.ui.agents_read_folder.clone(), app.ui.agents_write_folder.clone(), app.ui.agents_when_closed);
    let (mut allowed, mut read, mut write, mut when_closed) = before.clone();
    ui.checkbox(&mut allowed, tl!("Let AI agents use this window"));
    crate::options::note(
        ui,
        "AI apps on this computer can open, edit and save documents in this window through `doc4me-cli mcp`. They open and save files only in the folders below.",
    );
    if app.ui.agents_allowed
        && let Some(a) = &app.agents
    {
        if let Some(s) = &a.server {
            ui.label(i18n::fmt(tl!("Agents can connect on 127.0.0.1:{port}."), &[("port", &s.port.to_string())]));
        }
        if let Some(p) = &a.problem {
            ui.colored_label(Tokens::get(ui.ctx()).red, p);
        }
    }
    ui.add_space(8.0);
    let default = app.agents.as_ref().and_then(|a| a.default_folder.as_ref()).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    crate::rtl::Grid::new("options_agents").num_columns(3).spacing(egui::vec2(8.0, 6.0)).show(ui, |ui| {
        for (label, folder) in [("Folder agents can open from", &mut read), ("Folder agents can save to", &mut write)] {
            let name = ui.label(tl!(label));
            let id = ui.scope_id().with(("agent_folder", label));
            let mut buf: String = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| folder.clone());
            let typed = buf.clone();
            let line = crate::widgets::text_line(&mut buf).desired_width(320.0).char_limit(MAX_FOLDER).hint_text(default.as_str());
            let resp = ui.add(line).labelled_by(name.id);
            // Text an automation client types doesn't stay for the person to confirm unseen.
            if automated && buf != typed {
                buf = typed;
                ui.data_mut(|d| d.insert_temp(refused, app.frames));
            }
            if resp.lost_focus() {
                *folder = buf.trim().to_string();
            } else if !resp.has_focus() {
                buf = folder.clone();
            }
            ui.data_mut(|d| d.insert_temp(id, buf));
            if ui.add_enabled(!folder.is_empty(), egui::Button::new(tl!("Reset"))).clicked() {
                folder.clear();
            }
            ui.end_row();
        }
        ui.label(tl!("When Doc4Me is closed"));
        egui::ComboBox::from_id_salt("agents_when_closed").selected_text(tl!(when_closed.label())).width(200.0).show_ui(
            ui,
            crate::rtl::inside(|ui| {
                for w in WhenClosed::ALL {
                    if ui.selectable_label(w == when_closed, tl!(w.label())).clicked() {
                        when_closed = w;
                    }
                }
            }),
        );
        ui.end_row();
    });
    let after = (allowed, read, write, when_closed);
    if after != before {
        if automated {
            // Turning agents off always counts, so an agent that keeps sending input can't keep the
            // person from it.
            app.ui.agents_allowed &= after.0;
            if app.ui.agents_allowed == before.0 {
                ui.data_mut(|d| d.insert_temp(refused, app.frames));
            }
        } else {
            (app.ui.agents_allowed, app.ui.agents_read_folder, app.ui.agents_write_folder, app.ui.agents_when_closed) = after;
            ui.data_mut(|d| d.remove::<u64>(refused));
        }
        ui.ctx().request_repaint();
    }
    // The notice stays while the page stays open.
    if let Some(at) = ui.data(|d| d.get_temp::<u64>(refused)) {
        if at + 2 >= app.frames {
            ui.data_mut(|d| d.insert_temp(refused, app.frames));
            ui.add_space(6.0);
            ui.colored_label(
                Tokens::get(ui.ctx()).red,
                tl!("Only you can change these settings: a click or key an automation client sends doesn't count."),
            );
        } else {
            ui.data_mut(|d| d.remove::<u64>(refused));
        }
    }
}

#[cfg(test)]
#[path = "agents_tests.rs"]
mod tests;
