//! What the app and `doc4me-cli mcp` agree on when the person lets AI agents use the open window
//! (File › Options › Agents): the file that says where the window listens, the folders agents are
//! kept to, and what to do while Doc4Me is closed.

use std::path::{Path, PathBuf};

/// Where the open window listens for agents, and the key its requests need. Written by the app to
/// `<settings>/agent-window` (mode 0600) while agents may use it, removed when they may not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentWindow {
    pub port: u16,
    pub key: String,
}

/// Longest file read: a port and a key take far less.
const MAX_FILE: u64 = 1024;

impl AgentWindow {
    pub fn path(settings: &Path) -> PathBuf {
        settings.join("agent-window")
    }

    /// The file's contents.
    pub fn text(&self) -> String {
        format!("{}\n{}\n", self.port, self.key)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines().map(str::trim);
        let port = lines.next()?.parse::<u16>().ok().filter(|p| *p != 0)?;
        let key = lines.next()?.to_string();
        (!key.is_empty() && key.bytes().all(|b| b.is_ascii_hexdigit())).then_some(Self { port, key })
    }

    /// The window that listens now, going by its file in `settings`.
    pub fn read(settings: &Path) -> Option<Self> {
        let path = Self::path(settings);
        if std::fs::metadata(&path).ok()?.len() > MAX_FILE {
            return None;
        }
        Self::parse(&std::fs::read_to_string(path).ok()?)
    }
}

/// What `doc4me-cli mcp` does while agents may use the window but Doc4Me is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhenClosed {
    /// Open Doc4Me and wait for it.
    #[default]
    Open,
    /// Work without a window, in the agent folders.
    Headless,
    /// Answer with an error that asks to open it.
    Ask,
}

impl WhenClosed {
    pub const ALL: [Self; 3] = [Self::Open, Self::Headless, Self::Ask];

    /// The name in `ui.json` and for `--when-closed`.
    pub fn code(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Headless => "headless",
            Self::Ask => "ask",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.code() == code)
    }
}

/// The folder agents work in unless the person chose others: `Doc4Me Agents` in Documents.
pub fn default_agent_folder() -> Option<PathBuf> {
    documents_dir().map(|d| d.join("Doc4Me Agents"))
}

/// The folder in effect for a setting: the person's own, or the default for an empty one.
pub fn agent_folder(chosen: &str, default: Option<&Path>) -> Option<PathBuf> {
    let chosen = chosen.trim();
    if chosen.is_empty() { default.map(Path::to_path_buf) } else { Some(PathBuf::from(chosen)) }
}

/// The user's Documents folder. `None` without a home folder.
fn documents_dir() -> Option<PathBuf> {
    let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|h| h.is_absolute())?;
    if cfg!(all(unix, not(target_os = "macos"))) {
        let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|c| c.is_absolute()).unwrap_or_else(|| home.join(".config"));
        if let Some(d) = std::fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|t| xdg_documents(&t, &home)) {
            return Some(d);
        }
    }
    Some(home.join("Documents"))
}

/// `XDG_DOCUMENTS_DIR="$HOME/…"` of a `user-dirs.dirs` file.
fn xdg_documents(text: &str, home: &Path) -> Option<PathBuf> {
    let value = text.lines().rev().find_map(|l| l.trim().strip_prefix("XDG_DOCUMENTS_DIR="))?.trim().trim_matches('"');
    let dir = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    dir.is_absolute().then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_file_survives_only_whole() {
        let w = AgentWindow { port: 50123, key: "0a1b".into() };
        assert_eq!(AgentWindow::parse(&w.text()), Some(w));
        for bad in ["", "50123", "50123\n", "0\nab\n", "99999\nab\n", "x\nab\n", "50123\nno key\n"] {
            assert_eq!(AgentWindow::parse(bad), None, "{bad:?}");
        }
        assert_eq!(AgentWindow::read(Path::new("/definitely/not/there")), None);
    }

    #[test]
    fn folders_fall_back_to_the_default() {
        let default = Path::new("/home/me/Documents/Doc4Me Agents");
        assert_eq!(agent_folder("  ", Some(default)).as_deref(), Some(default));
        assert_eq!(agent_folder(" /work ", Some(default)), Some("/work".into()));
        assert_eq!(agent_folder("", None), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_documents_folder_follows_xdg() {
        let home = Path::new("/home/me");
        assert_eq!(xdg_documents("# x\nXDG_DOCUMENTS_DIR=\"$HOME/เอกสาร\"\n", home), Some("/home/me/เอกสาร".into()));
        assert_eq!(xdg_documents("XDG_DOCUMENTS_DIR=\"/data/docs\"", home), Some("/data/docs".into()));
        assert_eq!(xdg_documents("XDG_DOCUMENTS_DIR=\"docs\"", home), None);
        assert_eq!(xdg_documents("XDG_MUSIC_DIR=\"$HOME/m\"", home), None);
    }

    #[test]
    fn closed_choices_have_names() {
        for w in WhenClosed::ALL {
            assert_eq!(WhenClosed::from_code(w.code()), Some(w));
        }
        assert_eq!(WhenClosed::from_code("later"), None);
    }
}
