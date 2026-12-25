//! Downloads the pinned proofing data through the host's existing online services.

use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use serde_json::{Value, json};

use crate::WordApp;
use crate::net::{self, FetchRequest, Pending};
use doc4me_engine::io::proof_packs::{self, DownloadPack};

pub(crate) struct Download {
    pack: DownloadPack,
    request: Pending,
    progress: Arc<AtomicU64>,
    roots: Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>,
}

impl Download {
    pub(crate) fn bytes(&self, locale: &str) -> Option<(u64, u64)> {
        (self.pack.locale == locale).then(|| (self.progress.load(Ordering::Relaxed), self.pack.size))
    }
}

pub(crate) fn command(app: &mut WordApp, id: &str, params: &Value) -> Option<Result<Value, String>> {
    match id {
        "proof.installPack" if params.get("folder").is_none() => Some(start(app, params.get("locale").and_then(Value::as_str).unwrap_or_default())),
        "proof.removePack" => {
            if app.language_pack_download.as_ref().is_some_and(|job| {
                params.get("locale").and_then(Value::as_str).and_then(doc4me_engine::proof::packs::install_locale) == Some(job.pack.locale)
            }) {
                app.language_pack_download = None;
            }
            Some(remove(app, params))
        }
        "proof.packs" => {
            let mut query = params.clone();
            if params.get("refresh").and_then(Value::as_bool) == Some(true) {
                if app.language_pack_refresh.is_none() {
                    if app.services.language_pack_root.is_none() {
                        return Some(Err(tl!("Language pack downloads require the desktop app.").into()));
                    }
                    let fetch = net::start(app, FetchRequest::get(proof_packs::INDEX_URL, proof_packs::INDEX_LIMIT));
                    match fetch {
                        Ok(rx) => {
                            app.language_pack_errors.remove("");
                            app.language_pack_refresh = Some(Pending::new(rx));
                        }
                        Err(error) => {
                            app.language_pack_errors.insert(String::new(), error.clone());
                            return Some(Err(error));
                        }
                    }
                }
                query = json!({});
            }
            let mut result = match app.session.run(id, &query) {
                Ok(result) => result,
                Err(error) => return Some(Err(error.to_string())),
            };
            result["network"] = json!(app.ui.online_services && app.services.fetch.is_some() && app.services.language_pack_root.is_some());
            if let Some(job) = &app.language_pack_download {
                result["installing"] = json!([{"locale": job.pack.locale, "done": job.progress.load(Ordering::Relaxed), "total": job.pack.size}]);
            }
            result["refreshing"] = json!(app.language_pack_refresh.is_some());
            result["errors"] = json!(app.language_pack_errors);
            Some(Ok(result))
        }
        _ => None,
    }
}

/// Unregister the pack, then delete its files if Doc4Me downloaded them.
fn remove(app: &mut WordApp, params: &Value) -> Result<Value, String> {
    let locale = params.get("locale").and_then(Value::as_str).and_then(doc4me_engine::proof::packs::install_locale);
    let folder = locale.and_then(|l| app.session.prefs.proof_packs.get(l).cloned());
    #[allow(unused_mut)]
    let mut result = app.session.run("proof.removePack", params).map_err(|e| e.to_string())?;
    #[cfg(not(target_arch = "wasm32"))]
    if let (Some(locale), Some(folder), Some(root)) = (locale, folder, app.services.language_pack_root.as_deref()) {
        match proof_packs::remove(root, locale, std::path::Path::new(&folder)) {
            Ok(deleted) => result["filesDeleted"] = json!(deleted),
            // The pack is out of use; its files are only taking up space.
            Err(error) => {
                app.language_pack_errors.insert(locale.into(), error);
                result["filesDeleted"] = json!(false);
            }
        }
    }
    #[cfg(target_arch = "wasm32")]
    let _ = folder;
    Ok(result)
}

fn start(app: &mut WordApp, locale: &str) -> Result<Value, String> {
    let pack = doc4me_engine::proof::packs::install_locale(locale)
        .and_then(doc4me_engine::proof::packs::find)
        .copied()
        .ok_or_else(|| tl!("This language pack is unavailable.").to_string())?;
    let root = app.services.language_pack_root.as_ref().ok_or_else(|| tl!("Language pack downloads require the desktop app.").to_string())?;
    let directory = root.join("language-packs");
    doc4me_engine::file_access::check_write(&directory.to_string_lossy())?;
    doc4me_engine::file_access::check_read(&directory.to_string_lossy())?;
    if app.session.prefs.proof_packs.contains_key(pack.locale) {
        return Ok(json!({"locale": pack.locale, "installed": true, "already": true}));
    }
    if app.language_pack_download.is_some() {
        return Err(tl!("A language pack is already downloading.").to_string());
    }
    let mut fetch = FetchRequest::get(pack.url, pack.size);
    let progress = Arc::new(AtomicU64::new(0));
    fetch.progress = Some(progress.clone());
    let request = match net::start(app, fetch) {
        Ok(rx) => Pending::new(rx),
        Err(error) => {
            app.language_pack_errors.insert(pack.locale.into(), error.clone());
            return Err(error);
        }
    };
    app.language_pack_errors.remove(pack.locale);
    app.language_pack_download = Some(Download { pack, request, progress, roots: doc4me_engine::file_access::current() });
    Ok(json!({"locale": pack.locale, "started": true}))
}

pub(crate) fn poll(app: &mut WordApp) {
    if let Some(answer) = app.language_pack_refresh.as_ref().and_then(Pending::poll) {
        app.language_pack_refresh = None;
        if let Err(error) = answer.and_then(|bytes| proof_packs::verify_index(&bytes)) {
            app.language_pack_errors.insert(String::new(), error.clone());
            app.status(error);
        }
    }
    let Some(job) = app.language_pack_download.as_ref() else { return };
    let Some(answer) = job.request.poll() else { return };
    let pack = job.pack;
    let roots = job.roots.clone();
    app.language_pack_download = None;
    let result = answer.and_then(|bytes| doc4me_engine::file_access::confine(roots.as_ref(), || install(app, &pack, &bytes)));
    match result {
        Ok(()) => app.status(tl!("Language pack installed.")),
        Err(error) => {
            app.language_pack_errors.insert(pack.locale.into(), error.clone());
            app.status(error);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn install(app: &mut WordApp, pack: &DownloadPack, bytes: &[u8]) -> Result<(), String> {
    let root = app.services.language_pack_root.as_deref().ok_or_else(|| "no language pack folder".to_string())?;
    let folder = doc4me_engine::io::proof_packs::install(root, pack, bytes)?;
    match app.session.run("proof.installPack", &json!({"locale": pack.locale, "folder": folder.to_string_lossy()})) {
        Ok(_) => Ok(()),
        Err(error) => {
            // The installer created this unique directory for this request.
            let _ = std::fs::remove_dir_all(folder);
            Err(error.to_string())
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn install(_: &mut WordApp, _: &DownloadPack, _: &[u8]) -> Result<(), String> {
    Err(tl!("Language pack downloads require the desktop app.").to_string())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn reports_download_bytes_and_index_errors_through_the_app() {
        let (keep, replies) = std::sync::mpsc::channel();
        let mailbox = std::cell::RefCell::new(Some(replies));
        let services = crate::Services {
            language_pack_root: Some(std::env::temp_dir()),
            fetch: Some(Box::new(move |req| {
                if let Some(progress) = req.progress {
                    progress.store(1200, Ordering::Relaxed);
                    mailbox.borrow_mut().take().unwrap()
                } else {
                    assert_eq!(req.url, proof_packs::INDEX_URL);
                    let (tx, rx) = std::sync::mpsc::channel();
                    tx.send(Ok(b"invalid index".to_vec())).unwrap();
                    rx
                }
            })),
            ..Default::default()
        };
        let mut app = WordApp::new(doc4me_engine::Session::new_blank(), services);
        app.ui.online_services = false;
        assert!(app.execute("proof.packs", json!({"refresh": true})).is_err());
        app.ui.online_services = true;
        app.execute("proof.installPack", json!({"locale": "af"})).unwrap();
        let list = app.execute("proof.packs", json!({})).unwrap();
        assert_eq!(list["installing"][0]["done"], 1200);
        assert_eq!(list["installing"][0]["total"], proof_packs::PACKS[0].size);
        let list = app.execute("proof.packs", json!({"refresh": true})).unwrap();
        assert_eq!(list["refreshing"], true);
        keep.send(Err("test download failed".into())).unwrap();
        poll(&mut app);
        let list = app.execute("proof.packs", json!({})).unwrap();
        assert_eq!(list["errors"]["af"], "test download failed");
        assert!(list["errors"][""].as_str().unwrap().contains("does not match"));
        assert_eq!(list["installing"], json!([]));
        assert_eq!(list["refreshing"], false);
    }

    #[test]
    fn removing_a_pack_deletes_only_what_was_downloaded() {
        let root = std::env::temp_dir().join(format!("doc4me-remove-pack-{}", std::process::id()));
        let ours = root.join("language-packs").join("nl-0123456789abcdef");
        let own = root.join("my dictionaries");
        for dir in [&ours, &own] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let services = crate::Services { language_pack_root: Some(root.clone()), ..Default::default() };
        let mut app = WordApp::new(doc4me_engine::Session::new_blank(), services);
        for (dir, deleted) in [(&own, false), (&ours, true)] {
            app.session.prefs.proof_packs.insert("nl".into(), dir.to_string_lossy().into_owned());
            assert_eq!(app.execute("proof.removePack", json!({"locale": "nl"})).unwrap()["filesDeleted"], deleted);
            assert_eq!(dir.exists(), !deleted);
            assert!(app.session.prefs.proof_packs.is_empty());
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
