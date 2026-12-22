//! Locally supplied proofing packs, using the same Hunspell engines as system dictionaries.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("proof.packs", "Language Packs", "File › Options › Language", |s, _| {
            let installed = &s.prefs.proof_packs;
            Ok(json!({
                "packs": doc4me_proof::PACK_LOCALES.iter().map(|locale| {
                    json!({"locale": locale, "installed": installed.contains_key(*locale), "spelling": true, "hyphenation": installed.contains_key(*locale) && doc4me_proof::hyphen::has_pack_patterns(locale)})
                }).collect::<Vec<_>>(),
                "installed": installed.iter().map(|(locale, folder)| json!({"locale": locale, "folder": folder})).collect::<Vec<_>>(),
                "available": !cfg!(target_arch = "wasm32"),
                "network": false,
                "downloads": crate::io::proof_packs::PACKS,
            }))
        })
        .pure(),
        CommandSpec::new("proof.installPack", "Install Language Pack", "File › Options › Language", install)
            .params(r#"{"locale": string, "folder": absolute local folder containing a matching Hunspell .aff and .dic pair and optional hyphenation.pat}"#)
            .when(native)
            .pure(),
        CommandSpec::new("proof.removePack", "Remove Language Pack", "File › Options › Language", remove)
            .params(r#"{"locale": string} — unregister the pack and restore normal dictionary lookup"#)
            .when(native)
            .pure(),
    ]
}

fn native(_: &Session) -> Option<&'static str> {
    cfg!(target_arch = "wasm32").then_some("language packs require local files")
}

fn locale(v: &Value) -> Result<String, CmdError> {
    let locale = p::req_str(v, "locale")?.to_ascii_lowercase();
    if !doc4me_proof::PACK_LOCALES.contains(&locale.as_str()) {
        return Err(CmdError::Params("unsupported local spelling pack locale".into()));
    }
    Ok(locale)
}

#[cfg(target_arch = "wasm32")]
fn install(_: &mut Session, _: &Value) -> CmdResult {
    Err(CmdError::Disabled("language packs require local files".into()))
}

#[cfg(not(target_arch = "wasm32"))]
fn install(s: &mut Session, v: &Value) -> CmdResult {
    let locale = locale(v)?;
    let folder = p::req_str(v, "folder")?.trim();
    super::user_templates::check_dir(folder)?;
    crate::file_access::check_read(folder).map_err(CmdError::Failed)?;
    let folder = std::path::Path::new(folder);
    let (aff, dic) = doc4me_proof::pack_files(&locale, folder).ok_or_else(|| CmdError::Params(format!("no matching Hunspell pair for {locale}")))?;
    for file in [aff, dic] {
        let path = file.to_string_lossy();
        let bytes = crate::io::read_file_capped(&path, 64 << 20, "dictionary file").map_err(CmdError::Failed)?;
        if bytes.is_empty() {
            return Err(CmdError::Failed("dictionary files must be nonempty".into()));
        }
    }
    let patterns = folder.join("hyphenation.pat");
    if patterns.exists() {
        let bytes = crate::io::read_file_capped(&patterns.to_string_lossy(), 512 * 1024, "hyphenation patterns").map_err(CmdError::Failed)?;
        std::str::from_utf8(&bytes).map_err(|_| CmdError::Params("hyphenation patterns must be UTF-8".into()))?;
    }
    s.prefs.proof_packs.insert(locale.clone(), folder.to_string_lossy().into_owned());
    doc4me_proof::set_local_packs(s.prefs.proof_packs.clone());
    s.relayout();
    Ok(json!({"locale": locale, "installed": true}))
}

fn remove(s: &mut Session, v: &Value) -> CmdResult {
    let locale = locale(v)?;
    if s.prefs.proof_packs.remove(&locale).is_some() {
        doc4me_proof::set_local_packs(s.prefs.proof_packs.clone());
        s.relayout();
    }
    Ok(json!({"locale": locale, "installed": false}))
}
