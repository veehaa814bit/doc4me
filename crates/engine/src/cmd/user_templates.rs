//! Personal templates (#2852): the `.dotx`/`.dotm` files in the user templates folder, which
//! File › New lists next to the built-in templates.
//!
//! The folder is the user's own (File › Options › Advanced › File locations, else the app's
//! `Templates` folder, which the front end passes as `dir`). As in Word, the templates at its top
//! level are listed, and each folder directly inside it is a category of the templates it holds;
//! deeper folders are not looked into. A template is named by its file name, as in Word's
//! gallery; its title (the core properties' `dc:title`), when it has one, comes along for search
//! (a template saved from a document often keeps that document's title, so it can't be the name).
//!
//! Everything read here comes from the disk, so it is bounded: the number of entries looked at,
//! of categories and of templates listed, the size of a template whose title is read and of the
//! part it is read from. A file that can't be read is listed by its name or skipped, never an
//! error. A network folder (`\\host\share`) is refused, as attached templates are
//! ([`super::templates`]), and the automation read root applies to the folder and each file.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session};

/// Most templates one listing returns.
pub const MAX_TEMPLATES: usize = 500;
/// Most category folders looked into.
pub const MAX_CATEGORIES: usize = 64;
/// Most directory entries looked at in one folder.
#[cfg(not(target_arch = "wasm32"))]
const MAX_ENTRIES: usize = 10_000;
/// Longest folder path taken, in bytes.
const MAX_DIR: usize = 32 * 1024;
/// Largest template whose title is read (bigger ones are listed by file name).
#[cfg(not(target_arch = "wasm32"))]
const MAX_TITLE_FILE: u64 = 64 << 20;
/// Most bytes of the core properties part read for the title.
#[cfg(not(target_arch = "wasm32"))]
const MAX_CORE_XML: u64 = 64 << 10;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.listTemplates", "Personal Templates", "File › New", list)
            .params(r#"{"dir"?: string (the user templates folder; default: the one saved in File › Options)} → {"dir", "templates": [{"label" (the file name without its extension), "title": string|null (dc:title), "path", "category" ("" at the top level, else the subfolder's name), "modified": ISO-8601|null}] (.dotx and .dotm, at most 500, by category then label), "truncated": bool}; a network folder is refused"#)
            .pure(),
    ]
}

/// One template in the folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonalTemplate {
    /// Its file name without the extension.
    pub label: String,
    /// The title in its core properties, if any.
    pub title: Option<String>,
    pub path: String,
    /// The subfolder it is in; empty at the top level.
    pub category: String,
    /// When the file last changed (ISO-8601, UTC), if the system says.
    pub modified: Option<String>,
}

/// What [`list_templates`] found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    pub templates: Vec<PersonalTemplate>,
    /// Some were left out (a cap was reached).
    pub truncated: bool,
}

fn list(s: &mut Session, v: &Value) -> CmdResult {
    let dir = match v.get("dir") {
        None | Some(Value::Null) => {
            s.prefs.user_templates_folder.clone().ok_or_else(|| CmdError::Params("give `dir`: no user templates folder is saved".into()))?
        }
        Some(Value::String(d)) => d.clone(),
        Some(_) => return Err(CmdError::Params("`dir` must be a folder path".into())),
    };
    let found = list_templates(&dir)?;
    Ok(json!({
        "dir": dir,
        "templates": found.templates.iter().map(|t| json!({"label": t.label, "title": t.title, "path": t.path, "category": t.category, "modified": t.modified})).collect::<Vec<_>>(),
        "truncated": found.truncated,
    }))
}

/// Check that `dir` may be listed: a full local path, not too long, not on another machine.
pub fn check_dir(dir: &str) -> Result<(), CmdError> {
    let d = dir.trim();
    if d.is_empty() {
        return Err(CmdError::Params("`dir` is empty".into()));
    }
    if d.len() > MAX_DIR || d.chars().any(char::is_control) {
        return Err(CmdError::Params("`dir` isn't a folder path".into()));
    }
    // A folder on another machine: listing it would make Windows authenticate to that host.
    if super::templates::is_network_path(d) {
        return Err(CmdError::Params("templates aren't listed from a network folder".into()));
    }
    if !std::path::Path::new(d).is_absolute() {
        return Err(CmdError::Params(format!("`dir`: {d:?} isn't a full path")));
    }
    Ok(())
}

/// The personal templates in `dir` (see the module docs).
#[cfg(not(target_arch = "wasm32"))]
pub fn list_templates(dir: &str) -> Result<Listing, CmdError> {
    use std::path::Path;
    check_dir(dir)?;
    let dir = dir.trim();
    crate::file_access::check_read(dir).map_err(CmdError::Failed)?;
    let root = Path::new(dir);
    if !root.is_dir() {
        return Err(CmdError::Failed(format!("no folder at {dir}")));
    }
    let mut out = Listing::default();
    let (files, folders, cut) = entries(root);
    out.truncated |= cut;
    let mut found: Vec<(String, crate::io::DirEntry)> = files.into_iter().map(|f| (String::new(), f)).collect();
    let mut folders = folders;
    folders.sort();
    if folders.len() > MAX_CATEGORIES {
        folders.truncate(MAX_CATEGORIES);
        out.truncated = true;
    }
    for folder in folders {
        let Some(category) = folder.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
        if crate::file_access::check_read(&folder.to_string_lossy()).is_err() {
            continue;
        }
        let (files, _, cut) = entries(&folder);
        out.truncated |= cut;
        found.extend(files.into_iter().map(|f| (category.clone(), f)));
    }
    // The cap applies to what is listed; titles are read only for those.
    found.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then_with(|| a.1.path.cmp(&b.1.path)));
    if found.len() > MAX_TEMPLATES {
        found.truncate(MAX_TEMPLATES);
        out.truncated = true;
    }
    for (category, e) in found {
        let title = title_of(&e.path);
        let modified = e.modified.map(super::iso_from_unix_secs);
        out.templates.push(PersonalTemplate { label: label_of(&e.name), title, path: e.path.to_string_lossy().into_owned(), category, modified });
    }
    // Two templates of one category that would show the same name (`Memo.dotx`, `Memo.dotm`)
    // show their file names instead, so they can be told apart.
    let key = |t: &PersonalTemplate| (t.category.to_lowercase(), t.label.to_lowercase());
    let mut seen = std::collections::HashMap::<(String, String), usize>::new();
    for t in &out.templates {
        *seen.entry(key(t)).or_default() += 1;
    }
    for t in &mut out.templates {
        if seen.get(&key(t)).is_some_and(|n| *n > 1)
            && let Some(name) = std::path::Path::new(&t.path).file_name()
        {
            t.label = name.to_string_lossy().into_owned();
        }
    }
    // The top level first, then each category; by label within them.
    out.templates.sort_by_cached_key(|t| (!t.category.is_empty(), t.category.to_lowercase(), t.label.to_lowercase(), t.path.clone()));
    Ok(out)
}

#[cfg(target_arch = "wasm32")]
pub fn list_templates(dir: &str) -> Result<Listing, CmdError> {
    check_dir(dir)?;
    Err(CmdError::Failed("templates folders can't be listed on the web".into()))
}

/// The template files and the folders directly in `dir` (hidden ones left out), and whether the
/// entry cap cut the listing short. An unreadable folder has none.
#[cfg(not(target_arch = "wasm32"))]
fn entries(dir: &std::path::Path) -> (Vec<crate::io::DirEntry>, Vec<std::path::PathBuf>, bool) {
    let Ok(list) = std::fs::read_dir(dir) else { return (Vec::new(), Vec::new(), false) };
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    let mut cut = false;
    for (index, entry) in list.enumerate() {
        if index >= MAX_ENTRIES {
            cut = true;
            break;
        }
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.starts_with("~$") {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            folders.push(entry.path());
        } else if kind.is_file() && is_template_name(&name) {
            let path = entry.path();
            let Ok(metadata) = entry.metadata() else { continue };
            let modified = metadata.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|t| t.as_secs());
            files.push(crate::io::DirEntry { path, name, is_dir: false, is_file: true, len: metadata.len(), modified });
        }
    }
    (files, folders, cut)
}

/// The name a template shows: its file name without the template extension, every one of them
/// (`Contract.dotm.dotx`, as older Save as Template made, is `Contract`); the whole name if
/// nothing would be left.
#[cfg(not(target_arch = "wasm32"))]
fn label_of(name: &str) -> String {
    let mut label = name;
    while is_template_name(label) {
        let Some(stem) = label.get(..label.len().saturating_sub(5)) else { break };
        label = stem;
    }
    let label = label.trim_end();
    if label.is_empty() { name.to_string() } else { label.to_string() }
}

/// A Word template by its name: `.dotx` or `.dotm`, in any case.
pub fn is_template_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.ends_with(".dotx") || lower.ends_with(".dotm")) && lower.len() > 5
}

/// The template's title from its core properties, read from the package's directory and at most
/// [`MAX_CORE_XML`] bytes of the part; `None` for anything else.
#[cfg(not(target_arch = "wasm32"))]
fn title_of(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    crate::file_access::check_read(&path.to_string_lossy()).ok()?;
    if std::fs::metadata(path).ok()?.len() > MAX_TITLE_FILE {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut package = zip::ZipArchive::new(file).ok()?;
    let mut core = package.by_name("docProps/core.xml").ok()?;
    if core.size() > MAX_CORE_XML {
        return None;
    }
    let mut xml = Vec::new();
    core.take(MAX_CORE_XML + 1).read_to_end(&mut xml).ok()?;
    if xml.len() as u64 > MAX_CORE_XML {
        return None;
    }
    let mut reader = quick_xml::Reader::from_reader(xml.as_slice());
    reader.config_mut().trim_text(true);
    let mut in_title = false;
    let mut raw_title = String::new();
    loop {
        match reader.read_event().ok()? {
            quick_xml::events::Event::Start(e) => {
                in_title = e.name().as_ref().ends_with(b":title");
            }
            quick_xml::events::Event::Text(t) if in_title => {
                let decoded = t.decode().ok()?;
                raw_title.push_str(quick_xml::escape::unescape(&decoded).ok()?.as_ref());
            }
            quick_xml::events::Event::CData(t) if in_title => raw_title.push_str(&t.decode().ok()?),
            quick_xml::events::Event::End(e) if in_title && e.name().as_ref().ends_with(b":title") => break,
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
        if raw_title.chars().count() > 200 {
            break;
        }
    }
    let title = raw_title;
    // One line of a sensible length for a gallery caption.
    let title: String = title.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    let title = title.trim();
    (!title.is_empty()).then(|| title.to_string())
}
