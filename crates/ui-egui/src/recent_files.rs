//! Whether the documents on the recent list are still where they were, and when they were changed. A
//! worker thread looks, so a disk or mount that doesn't answer never holds up the window; only a file
//! that is certainly gone is reported.

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// How long an answer is good for, in seconds of the interface's clock.
const FRESH: f64 = 5.0;

/// What was found where a recent document was.
#[derive(Clone, Debug, PartialEq)]
enum Found {
    Nothing,
    /// A file, last changed at this time (`YYYY-MM-DD HH:MM`, on this computer's clock).
    Changed(String),
}

/// What the last look at the recent documents found.
#[derive(Default)]
pub(crate) struct RecentFiles {
    found: HashMap<String, Found>,
    looked: Option<(f64, Vec<String>)>,
    pending: Option<Receiver<HashMap<String, Found>>>,
}

/// What is at a local absolute path. Network shares aren't asked, and neither is
/// anything a folder limit for agents covers: an error other than "not found" says nothing.
fn look_at(path: &str) -> Option<Found> {
    let p = Path::new(path);
    if !p.is_absolute() || path.starts_with("//") || path.starts_with("\\\\") {
        return None;
    }
    match p.symlink_metadata() {
        Ok(file) if file.is_file() => {
            let changed = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
            Some(Found::Changed(doc4me_engine::cmd::local_minutes(changed)))
        }
        Ok(_) => None,
        Err(e) => (e.kind() == std::io::ErrorKind::NotFound).then_some(Found::Nothing),
    }
}

impl RecentFiles {
    /// Take in a finished look and start another when the list changed or the answer is old.
    pub(crate) fn update(&mut self, ctx: &egui::Context, paths: &[String]) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(found) => (self.found, self.pending) = (found, None),
                Err(TryRecvError::Disconnected) => self.pending = None,
                // Never a second thread beside one that hangs on a dead mount.
                Err(TryRecvError::Empty) => return,
            }
        }
        let now = ctx.input(|i| i.time);
        if self.looked.as_ref().is_some_and(|(at, of)| now - at < FRESH && of == paths) || paths.is_empty() || cfg!(target_arch = "wasm32") {
            return;
        }
        self.looked = Some((now, paths.to_vec()));
        let (tx, rx) = channel();
        let (ctx, paths) = (ctx.clone(), paths.to_vec());
        let look = move || {
            let _ = tx.send(paths.into_iter().filter_map(|p| look_at(&p).map(|found| (p, found))).collect());
            ctx.request_repaint();
        };
        if std::thread::Builder::new().name("recent files".into()).spawn(look).is_ok() {
            self.pending = Some(rx);
        }
    }

    pub(crate) fn is_missing(&self, path: &str) -> bool {
        self.found.get(path) == Some(&Found::Nothing)
    }

    /// When the file was last changed, once known.
    pub(crate) fn changed(&self, path: &str) -> Option<&str> {
        match self.found.get(path)? {
            Found::Changed(when) => Some(when),
            Found::Nothing => None,
        }
    }
}

/// The document at `path` as the recent list has it: the whole path, so that it opens again from another folder too.
/// `None` in the browser, where a picked file is only a name.
pub(crate) fn entry(path: &std::path::Path) -> Option<String> {
    std::path::absolute(path).ok().map(|path| path.to_string_lossy().into_owned())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// Deletion and restoration are both noticed, and a share or a relative path is never called missing.
    /// A file named from the folder the app was started in is listed by its whole path.
    #[test]
    fn a_relative_path_is_listed_whole() {
        let whole = std::env::current_dir().unwrap().join("notes.docx");
        assert_eq!(super::entry(std::path::Path::new("notes.docx")).as_deref(), whole.to_str());
        assert_eq!(super::entry(&whole).as_deref(), whole.to_str());
        assert_eq!(super::entry(std::path::Path::new("")), None);
    }

    #[test]
    fn a_deleted_document_is_missing_until_it_is_back() {
        let dir = std::env::temp_dir().join(format!("doc4me-recent-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("letter.docx").to_string_lossy().into_owned();
        let list = vec![path.clone(), "relative.docx".into(), "//server/share/a.docx".into()];
        let ctx = egui::Context::default();
        let mut files = RecentFiles::default();
        let look = |files: &mut RecentFiles| {
            files.looked = None;
            files.update(&ctx, &list);
            for _ in 0..500 {
                if files.pending.is_none() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
                files.update(&ctx, &list);
            }
            list.iter().map(|p| files.is_missing(p)).collect::<Vec<_>>()
        };
        assert_eq!(look(&mut files), [true, false, false]);
        assert_eq!(files.changed(&path), None);
        std::fs::write(&path, b"x").unwrap();
        assert_eq!(look(&mut files), [false; 3]);
        let changed = files.changed(&path).expect("when it was changed").to_string();
        let now = doc4me_engine::cmd::local_minutes(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs());
        assert!(changed.len() == 16 && changed <= now && changed[..10] <= now[..10], "{changed} {now}");
        assert!(files.changed("relative.docx").is_none() && files.changed("//server/share/a.docx").is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
