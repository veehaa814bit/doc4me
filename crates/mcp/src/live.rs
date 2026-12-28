//! `doc4me-cli mcp` without options: each call goes to the open Doc4Me window while the person lets
//! agents use it (File › Options › Agents), and otherwise to a session without a window.
//!
//! The window's file ([`AgentWindow`]) is read before every call, so Doc4Me may start, close or
//! start again while the MCP client stays connected, and the client's configuration holds no port
//! and no key. While agents are let in but Doc4Me is closed, the person's choice (or
//! `--when-closed`) decides: open it, work without a window in the agent folders, or ask for it to
//! be opened. A session that went on without a window stays without one, so documents don't move
//! under the agent.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use doc4me_control_key::agents::{AgentWindow, WhenClosed, agent_folder};
use doc4me_engine::file_access::AutomationRoots;
use serde_json::{Value, json};

use crate::{Backend, Headless, Remote};

/// Longest settings file read.
const MAX_SETTINGS: u64 = 16 << 20;
/// How often the window's file is looked for while Doc4Me starts.
const POLL: Duration = Duration::from_millis(200);

/// Starts the desktop app.
pub type Launch = Box<dyn Fn() -> Result<(), String> + Send>;

pub struct LiveConfig {
    /// The app's settings folder.
    pub settings: PathBuf,
    /// The folder agents work in unless the person chose others.
    pub default_folder: Option<PathBuf>,
    /// `--when-closed`: over the person's saved choice.
    pub when_closed: Option<WhenClosed>,
    pub launch: Option<Launch>,
    /// How long to wait for a Doc4Me that was just started.
    pub launch_wait: Duration,
}

/// File › Options › Agents as `ui.json` has it.
#[derive(Debug, Default, PartialEq)]
struct Saved {
    allowed: bool,
    read: String,
    write: String,
    when_closed: WhenClosed,
}

impl Saved {
    fn read(settings: &Path) -> Self {
        let path = settings.join("ui.json");
        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= MAX_SETTINGS);
        let v: Value = std::fs::read(path).ok().filter(|_| small).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let text = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        Self {
            allowed: v.get("agentsAllowed").and_then(Value::as_bool).unwrap_or(false),
            read: text("agentsReadFolder"),
            write: text("agentsWriteFolder"),
            when_closed: WhenClosed::from_code(&text("agentsWhenClosed")).unwrap_or_default(),
        }
    }
}

pub struct Live {
    cfg: LiveConfig,
    window: Option<(AgentWindow, Remote)>,
    headless: Option<Headless>,
    /// Agents were let in at some point: once they no longer are, calls are refused rather than
    /// answered by another, empty document.
    let_in: bool,
}

impl Live {
    pub fn new(cfg: LiveConfig) -> Self {
        Self { cfg, window: None, headless: None, let_in: false }
    }

    /// Connect to the open window, unless already connected. `false` when there is none.
    fn find_window(&mut self) -> bool {
        let Some(found) = AgentWindow::read(&self.cfg.settings) else {
            self.window = None;
            return false;
        };
        if self.window.as_ref().is_some_and(|(w, r)| *w == found && r.connected()) {
            return true;
        }
        // A file left by a Doc4Me that didn't close cleanly leads nowhere: as good as closed.
        self.window = Remote::window(found.port, &found.key).ok().map(|r| (found, r));
        self.window.is_some()
    }

    fn open_app(&mut self) -> Result<(), String> {
        let ask = "Doc4Me is closed: open it and try again";
        let launch = self.cfg.launch.as_ref().ok_or(ask)?;
        launch().map_err(|e| format!("{ask} (it could not be started: {e})"))?;
        let start = Instant::now();
        while start.elapsed() < self.cfg.launch_wait {
            std::thread::sleep(POLL);
            if self.find_window() {
                return Ok(());
            }
        }
        Err("Doc4Me was started but didn't let agents in: check File › Options › Agents, then try again".into())
    }

    /// The backend for the next call.
    fn route(&mut self) -> Result<&mut dyn Backend, String> {
        if self.headless.is_none() && !self.find_window() {
            let saved = Saved::read(&self.cfg.settings);
            if !saved.allowed {
                if self.let_in {
                    return Err("Doc4Me no longer lets agents use its window: the person turned it off in File › Options › Agents".into());
                }
                self.headless = Some(Headless::default());
            } else {
                self.let_in = true;
                match self.cfg.when_closed.unwrap_or(saved.when_closed) {
                    WhenClosed::Open => self.open_app()?,
                    WhenClosed::Ask => return Err("Doc4Me is closed: open it and try again".into()),
                    WhenClosed::Headless => self.headless = Some(self.make_headless(&saved)?),
                }
            }
        }
        if let Some(h) = &mut self.headless {
            return Ok(h);
        }
        self.let_in = true;
        self.window.as_mut().map(|(_, r)| r as &mut dyn Backend).ok_or_else(|| "Doc4Me closed: try again".into())
    }

    /// A session without a window, kept to the agent folders.
    fn make_headless(&self, saved: &Saved) -> Result<Headless, String> {
        let default = self.cfg.default_folder.as_deref();
        if (saved.read.trim().is_empty() || saved.write.trim().is_empty())
            && let Some(d) = default
        {
            std::fs::create_dir_all(d).map_err(|e| format!("cannot create the agent folder {}: {e}", d.display()))?;
        }
        let (read, write) = (agent_folder(&saved.read, default), agent_folder(&saved.write, default));
        let roots =
            AutomationRoots::new(read.as_deref(), write.as_deref())?.ok_or("there is no folder for agents: choose one in File › Options › Agents")?;
        Ok(Headless::default().with_automation_roots(Some(roots)))
    }
}

impl Backend for Live {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.route()?.call(method, params)
    }

    fn has_ui(&self) -> bool {
        self.window.is_some()
    }

    fn describe(&self) -> String {
        match (&self.headless, &self.window) {
            (Some(h), _) => h.describe(),
            (None, Some((_, r))) => r.describe(),
            (None, None) => "the open Doc4Me window while File › Options › Agents lets agents use it, otherwise a headless session".into(),
        }
    }

    fn agent_folders(&mut self) -> Result<Value, String> {
        if self.headless.is_some() || !self.find_window() {
            // Nothing is started to answer this: the folders the next call would work in.
            if let Some(h) = &mut self.headless {
                return h.agent_folders();
            }
            let saved = Saved::read(&self.cfg.settings);
            if !saved.allowed {
                return Ok(json!({"read_folder": null, "write_folder": null}));
            }
            let folder = |chosen: &str| agent_folder(chosen, self.cfg.default_folder.as_deref()).map(|p| p.to_string_lossy().into_owned());
            return Ok(json!({"read_folder": folder(&saved.read), "write_folder": folder(&saved.write)}));
        }
        let state = self.route()?.call("ui.inspect", json!({}))?;
        let folder = |k: &str| state.get("agents").and_then(|a| a.get(k)).cloned().unwrap_or(Value::Null);
        Ok(json!({"read_folder": folder("readFolder"), "write_folder": folder("writeFolder")}))
    }
}

/// How to start the desktop app that ships beside the program at `cli`; `None` without one.
pub fn launcher(cli: &Path) -> Option<Launch> {
    let app = cli.parent()?.join(if cfg!(windows) { "doc4me.exe" } else { "doc4me" });
    app.is_file().then(|| {
        Box::new(move || {
            use std::process::{Command, Stdio};
            let mut c = Command::new(&app);
            // Our own streams carry the MCP protocol, and the app outlives the MCP client.
            c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            #[cfg(unix)]
            std::os::unix::process::CommandExt::process_group(&mut c, 0);
            // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP
            #[cfg(windows)]
            std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0000_0208);
            c.spawn().map(drop).map_err(|e| e.to_string())
        }) as Launch
    })
}

#[cfg(test)]
#[path = "live_tests.rs"]
mod tests;
