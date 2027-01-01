//! Doc4Me engine: the editing session and its commands.
//!
//! **Everything is a command.** Each user-visible action is a [`CommandSpec`] with a stable id
//! (`format.bold`, `insert.table`), a label, the ribbon/menu location, a default shortcut, a
//! params description and a `run` function. Menus, ribbon, shortcuts, the command palette, the
//! CLI, the JSON control channel and the MCP server all call [`Session::run`].
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod build_info;
pub mod catalog;
pub mod clip_transfer;
pub mod cmd;
pub mod custom_dict;
mod embed_fonts;
pub mod file_access;
pub mod ink_math;
pub mod io;
pub mod io_ext;
pub mod keymap;
mod locale;
pub mod malloc_tuning;
pub mod math_gallery;
pub mod model3d;
pub mod normal_template;
pub mod print;
pub mod qr;
pub mod recovery;
pub mod ribbon;
pub mod sample;
mod session;
pub mod speech;
pub mod strict;
pub mod thai_find;
pub mod thai_marks;

use std::collections::HashMap;

use serde_json::Value;

pub use doc4me_doc as doc;
pub use doc4me_geom::Region;
pub use doc4me_layout as layout;
pub use doc4me_proof as proof;
pub use doc4me_render as render;
pub use io::Password;
pub use keymap::KeyMap;
pub use locale::{set_bookmark_error, set_reference_error};
pub use ribbon::RibbonLayout;
pub use session::{
    ColumnBlock, DocInfo, DocState, EditSnapshot, FindKey, FindState, MAX_DOCUMENTS, MathEdit, PasteMode, Prefs, Preview, ReadLayout, ReadPageColor,
    Selection, Session, TableSelection, ViewState, WindowView, set_system_locale,
};

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum CmdError {
    #[error("unknown command `{0}`")]
    Unknown(String),
    #[error("bad parameters: {0}")]
    Params(String),
    #[error("not available: {0}")]
    Disabled(String),
    #[error("{0}")]
    Failed(String),
}

impl From<doc4me_doc::DocError> for CmdError {
    fn from(e: doc4me_doc::DocError) -> Self {
        CmdError::Failed(e.to_string())
    }
}

pub type CmdResult = Result<Value, CmdError>;

/// A registered command.
#[derive(Clone)]
pub struct CommandSpec {
    pub id: &'static str,
    pub label: &'static str,
    /// Where it lives in the UI: `Home › Font`, `Insert › Tables`, `File`…
    pub location: &'static str,
    /// Default shortcut in a portable form (`Mod+B`, `Mod+Shift+>`, `F7`). `Mod` = Ctrl, or ⌘ on macOS.
    pub shortcut: &'static str,
    /// Parameter description for agents (`{"size": number}`).
    pub params: &'static str,
    pub mutates: bool,
    /// `None` = enabled; `Some(reason)` = disabled.
    pub enabled: fn(&Session) -> Option<&'static str>,
    pub run: fn(&mut Session, &Value) -> CmdResult,
    /// For a command that changes an object: the objects it can change.
    pub objects: Option<ObjectTargets>,
}

/// The objects a command changes ([`CommandSpec::each`], [`CommandSpec::object`]).
#[derive(Clone, Copy)]
pub struct ObjectTargets {
    pub takes: fn(&doc4me_doc::para::InlineObject) -> bool,
    /// Every selected object, rather than the first.
    pub each: bool,
}

fn always(_: &Session) -> Option<&'static str> {
    None
}

impl CommandSpec {
    pub const fn new(id: &'static str, label: &'static str, location: &'static str, run: fn(&mut Session, &Value) -> CmdResult) -> Self {
        CommandSpec { id, label, location, shortcut: "", params: "{}", mutates: true, enabled: always, run, objects: None }
    }
    pub const fn key(mut self, s: &'static str) -> Self {
        self.shortcut = s;
        self
    }
    pub const fn params(mut self, p: &'static str) -> Self {
        self.params = p;
        self
    }
    /// Doesn't change the document (navigation, view, export).
    pub const fn pure(mut self) -> Self {
        self.mutates = false;
        self
    }
    /// Changes every selected object `takes` takes, one undo step in all, or the text box whose text
    /// the caret is in when no object is selected. `run` changes the selected one.
    pub const fn each(mut self, takes: fn(&doc4me_doc::para::InlineObject) -> bool) -> Self {
        self.objects = Some(ObjectTargets { takes, each: true });
        self
    }
    /// [`Self::each`] for a command that changes one object only.
    pub const fn object(mut self, takes: fn(&doc4me_doc::para::InlineObject) -> bool) -> Self {
        self.objects = Some(ObjectTargets { takes, each: false });
        self
    }
    pub const fn when(mut self, f: fn(&Session) -> Option<&'static str>) -> Self {
        self.enabled = f;
        self
    }
}

/// All commands by id.
pub struct Registry {
    specs: Vec<CommandSpec>,
    by_id: HashMap<&'static str, usize>,
}

impl Registry {
    pub fn new(specs: Vec<CommandSpec>) -> Self {
        let mut by_id = HashMap::new();
        for (i, s) in specs.iter().enumerate() {
            by_id.insert(s.id, i);
        }
        Registry { specs, by_id }
    }
    pub fn get(&self, id: &str) -> Option<&CommandSpec> {
        self.by_id.get(id).and_then(|i| self.specs.get(*i))
    }
    pub fn all(&self) -> &[CommandSpec] {
        &self.specs
    }
    /// Command list as JSON (for agents: `commands` / `list_commands`).
    pub fn describe(&self) -> Value {
        Value::Array(
            self.specs
                .iter()
                .map(|s| serde_json::json!({"id": s.id, "label": s.label, "location": s.location, "shortcut": s.shortcut, "params": s.params, "mutates": s.mutates}))
                .collect(),
        )
    }
    /// The command bound to a shortcut, if any.
    pub fn by_shortcut(&self, key: &str) -> Option<&CommandSpec> {
        self.specs.iter().find(|s| !s.shortcut.is_empty() && s.shortcut.split(" / ").any(|k| k.eq_ignore_ascii_case(key)))
    }
}

/// Parameter helpers.
pub mod p {
    use serde_json::Value;

    /// A 1-based page parameter as a 0-based index. A value that cannot fit in `usize` (32-bit
    /// and wasm) saturates instead of wrapping to page 1.
    pub fn page_index(page: u64) -> usize {
        usize::try_from(page.max(1)).unwrap_or(usize::MAX).saturating_sub(1)
    }

    use crate::CmdError;

    pub fn str<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
        v.get(k).and_then(Value::as_str)
    }
    /// Field text with the vertical tab many programs write for a manual line break turned into `\n`:
    /// the .docx writer cannot hold the vertical tab (#3383).
    pub fn line_feeds(text: &str) -> String {
        text.replace('\u{B}', "\n")
    }
    pub fn req_str<'a>(v: &'a Value, k: &str) -> Result<&'a str, CmdError> {
        str(v, k).ok_or_else(|| CmdError::Params(format!("`{k}` (string) is required")))
    }
    pub fn f32(v: &Value, k: &str) -> Option<f32> {
        v.get(k).and_then(Value::as_f64).map(|x| x as f32).filter(|x| x.is_finite())
    }
    pub fn req_f32(v: &Value, k: &str) -> Result<f32, CmdError> {
        f32(v, k).ok_or_else(|| CmdError::Params(format!("`{k}` (number) is required")))
    }
    pub fn u64(v: &Value, k: &str) -> Option<u64> {
        v.get(k).and_then(|x| x.as_u64().or_else(|| x.as_f64().filter(|f| *f >= 0.0 && f.is_finite()).map(|f| f as u64)))
    }
    pub fn bool(v: &Value, k: &str) -> Option<bool> {
        v.get(k).and_then(Value::as_bool)
    }
    /// Check the argument names before editing. A shortcut may supply null instead of an empty object.
    pub(crate) fn only_keys(v: &Value, allowed: &[&str]) -> Result<(), CmdError> {
        if v.is_null() {
            return Ok(());
        }
        let args = v.as_object().ok_or_else(|| CmdError::Params("expected a parameter object".into()))?;
        if let Some(key) = args.keys().find(|k| !allowed.contains(&k.as_str())) {
            return Err(CmdError::Params(format!("unknown parameter `{key}`")));
        }
        Ok(())
    }
    /// Read an optional properties object. Unknown non-null keys are refused: the parsed value is
    /// serialized back, and every non-null input key must be one the value can produce. `None` when
    /// `k` is absent. A known field set to `null` is accepted and keeps its current value (the
    /// overlay applies only `Some` fields); an unknown key set to `null` is still ignored.
    pub fn props<T>(v: &Value, k: &str) -> Result<Option<T>, CmdError>
    where
        T: serde::de::DeserializeOwned + serde::Serialize,
    {
        let Some(raw) = v.get(k) else { return Ok(None) };
        let parsed: T = serde_json::from_value(raw.clone()).map_err(|e| CmdError::Params(e.to_string()))?;
        let normalized = serde_json::to_value(&parsed).map_err(|e| CmdError::Params(e.to_string()))?;
        if let (Some(input), Some(output)) = (raw.as_object(), normalized.as_object()) {
            for (key, value) in input {
                if !value.is_null() && !output.contains_key(key) {
                    return Err(CmdError::Params(format!("unknown field `{key}` in `{k}`")));
                }
            }
        }
        Ok(Some(parsed))
    }
    /// The `value` param, or the first positional-ish string.
    pub fn value(v: &Value) -> Option<&Value> {
        v.get("value")
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_align;
#[cfg(test)]
mod tests_bidi;
#[cfg(test)]
mod tests_clip_transfer;
#[cfg(test)]
mod tests_define_bullet;
#[cfg(test)]
mod tests_dialog_state;
#[cfg(test)]
mod tests_drawing_details;
#[cfg(test)]
mod tests_fit_one_page;
#[cfg(test)]
mod tests_fonts;
#[cfg(test)]
mod tests_forms;
#[cfg(test)]
mod tests_frames;
#[cfg(test)]
mod tests_khiankrub;
#[cfg(test)]
mod tests_page_number_formats;
#[cfg(test)]
mod tests_page_setup;
#[cfg(test)]
mod tests_radio_groups;
#[cfg(test)]
mod tests_revision_checks;
#[cfg(test)]
mod tests_run_guard;
#[cfg(test)]
mod tests_saved_view;
#[cfg(test)]
mod tests_tables;
#[cfg(test)]
mod tests_typing;
#[cfg(test)]
mod tests_wordart;
#[cfg(test)]
mod tests_wordcraft_edges;

#[cfg(test)]
mod parity;
