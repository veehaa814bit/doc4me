//! Whether the documents on the recent list are still where they were. A worker thread looks, so a
//! disk or mount that doesn't answer never holds up the window; only a file that is certainly gone
//! is reported.

use std::collections::HashSet;
use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// How long an answer is good for, in seconds of the interface's clock.
const FRESH: f64 = 5.0;

/// What the last look at the recent documents found.
#[derive(Default)]
pub(crate) struct RecentFiles {
    missing: HashSet<String>,
    looked: Option<(f64, Vec<String>)>,
    pending: Option<Receiver<HashSet<String>>>,
}

/// A local absolute path where there is nothing. Network shares aren't asked, and neither is
/// anything a folder limit for agents covers: an error other than "not found" says nothing.
fn is_missing(path: &str) -> bool {
    let p = Path::new(path);
    if !p.is_absolute() || path.starts_with("//") || path.starts_with("\\\\") {
        return false;
    }
    p.symlink_metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

impl RecentFiles {
    /// Take in a finished look and start another when the list changed or the answer is old.
    pub(crate) fn update(&mut self, ctx: &egui::Context, paths: &[String]) {
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(missing) => (self.missing, self.pending) = (missing, None),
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
            let _ = tx.send(paths.into_iter().filter(|p| is_missing(p)).collect());
            ctx.request_repaint();
        };
        if std::thread::Builder::new().name("recent files".into()).spawn(look).is_ok() {
            self.pending = Some(rx);
        }
    }

    pub(crate) fn is_missing(&self, path: &str) -> bool {
        self.missing.contains(path)
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// Deletion and restoration are both noticed, and a share or a relative path is never called missing.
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
        std::fs::write(&path, b"x").unwrap();
        assert_eq!(look(&mut files), [false; 3]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
