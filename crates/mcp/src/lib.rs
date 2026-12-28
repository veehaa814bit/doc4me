//! Doc4Me's MCP server (Model Context Protocol, JSON-RPC 2.0 over stdio).
//!
//! Two backends: [`Headless`] runs an in-process editing session (no window); [`backend::Remote`]
//! talks to a running Doc4Me app through its control channel (`doc4me --control PORT`), so
//! agents can also click, type and screenshot the real UI.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod backend;
pub mod live;
pub mod server;
pub mod tools;

pub use backend::{Backend, Remote};
pub use live::{Live, LiveConfig};
pub use server::Server;

use std::sync::Arc;

use doc4me_engine::Session;
use doc4me_engine::file_access::{self, AutomationRoots};
use serde_json::{Value, json};

/// Methods that need the desktop app.
pub const NEEDS_APP: &str = "needs the desktop app: start `doc4me --control 7981` and run `doc4me-cli mcp --connect 127.0.0.1:7981`";

/// An in-process session.
pub struct Headless {
    pub session: Session,
    roots: Option<Arc<AutomationRoots>>,
}

impl Headless {
    /// Confine every file the session's commands read and write to `roots`
    /// (`doc4me-cli mcp --automation-read-root … --automation-write-root …`).
    pub fn with_automation_roots(mut self, roots: Option<Arc<AutomationRoots>>) -> Self {
        self.roots = roots;
        self
    }

    /// Answer `method`; one that works on a document runs on the open document `doc` names, and
    /// the active one stays active.
    fn answer(&mut self, method: &str, mut params: Value) -> Result<Value, String> {
        let doc = if matches!(method, "engine.execute" | "command" | "document.inspect" | "ui.render" | "render.page") {
            params.as_object_mut().and_then(|o| o.remove("doc")).filter(|v| !v.is_null())
        } else {
            None
        };
        let Some(doc) = doc else { return answer_on(&mut self.session, method, params) };
        let id = doc.as_u64().ok_or("`doc` must be the id of an open document (list_documents lists them)")?;
        self.session.with_document(id, |s| answer_on(s, method, params)).map_err(|e| e.to_string())?
    }
}

fn answer_on(session: &mut Session, method: &str, params: Value) -> Result<Value, String> {
    match method {
        "engine.execute" | "command" => {
            let id = params.get("command").and_then(Value::as_str).ok_or("missing `command`")?.to_string();
            let p = params.get("params").cloned().filter(|v| !v.is_null()).unwrap_or(json!({}));
            session.run(&id, &p).map_err(|e| e.to_string())
        }
        "engine.commands" => Ok(session.registry.describe()),
        "document.inspect" => session.run("document.inspect", &params).map_err(|e| e.to_string()),
        "ui.parity" => Ok(doc4me_engine::catalog::parity(&session.registry)),
        "ui.render" | "render.page" => {
            let page = doc4me_engine::p::page_index(params.get("page").and_then(Value::as_u64).unwrap_or(1));
            let scale = params.get("scale").and_then(Value::as_f64).unwrap_or(1.0).clamp(0.1, 4.0) as f32;
            let l = session.layout();
            let pg = l.pages.get(page).ok_or_else(|| format!("no page {}", page + 1))?;
            let img = doc4me_render::render_page(&session.doc, pg, scale, &Default::default());
            let png = img.to_png();
            Ok(json!({"png": doc4me_engine::cmd::insert::base64_encode(&png), "width": img.width, "height": img.height, "pages": l.pages.len()}))
        }
        m if m.starts_with("ui.") => Err(format!("`{m}` {NEEDS_APP}")),
        other => session.run(other, &params).map_err(|e| e.to_string()),
    }
}

impl Default for Headless {
    fn default() -> Self {
        Headless { session: Session::new(doc4me_doc::Document::new()), roots: None }
    }
}

impl Backend for Headless {
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let roots = self.roots.clone();
        file_access::confine(roots.as_ref(), || self.answer(method, params))
    }
    fn has_ui(&self) -> bool {
        false
    }
    fn describe(&self) -> String {
        "headless session (no window)".into()
    }
    fn agent_folders(&mut self) -> Result<Value, String> {
        let shown = |p: Option<&std::path::Path>| p.map(|p| p.to_string_lossy().into_owned());
        let roots = self.roots.as_deref();
        Ok(
            json!({"read_folder": shown(roots.and_then(AutomationRoots::read_root)), "write_folder": shown(roots.and_then(AutomationRoots::write_root))}),
        )
    }
}

#[cfg(test)]
mod tests;
