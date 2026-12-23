//! Downloads the pinned proofing data through the host's existing online services.

use serde_json::{Value, json};

use crate::WordApp;
use crate::net::{self, FetchRequest, Pending};
use doc4me_engine::io::proof_packs::DownloadPack;

pub(crate) struct Download {
    pack: DownloadPack,
    request: Pending,
    roots: Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>,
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
            None
        }
        "proof.packs" => {
            let mut result = match app.session.run(id, params) {
                Ok(result) => result,
                Err(error) => return Some(Err(error.to_string())),
            };
            result["network"] = json!(app.ui.online_services && app.services.fetch.is_some() && app.services.language_pack_root.is_some());
            result["installing"] = json!(app.language_pack_download.as_ref().map(|job| vec![json!({"locale": job.pack.locale})]).unwrap_or_default());
            Some(Ok(result))
        }
        _ => None,
    }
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
    let request = Pending::new(net::start(app, FetchRequest::get(pack.url, pack.size))?);
    app.language_pack_download = Some(Download { pack, request, roots: doc4me_engine::file_access::current() });
    Ok(json!({"locale": pack.locale, "started": true}))
}

pub(crate) fn poll(app: &mut WordApp) {
    let Some(job) = app.language_pack_download.as_ref() else { return };
    let Some(answer) = job.request.poll() else { return };
    let pack = job.pack;
    let roots = job.roots.clone();
    app.language_pack_download = None;
    let result = answer.and_then(|bytes| doc4me_engine::file_access::confine(roots.as_ref(), || install(app, &pack, &bytes)));
    match result {
        Ok(()) => app.status(tl!("Language pack installed.")),
        Err(error) => app.status(error),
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
