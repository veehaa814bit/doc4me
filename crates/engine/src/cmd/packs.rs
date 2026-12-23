//! Locally supplied proofing packs, using the same Hunspell engines as system dictionaries.

use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("proof.packs", "Language Packs", "File › Options › Language", |s, v| {
            if v.get("refresh").is_some_and(|flag| !flag.is_boolean()) {
                return Err(CmdError::Params("refresh must be a boolean".into()));
            }
            if p::bool(v, "refresh") == Some(true) {
                return Err(CmdError::Disabled("refreshing the language pack index requires the desktop host".into()));
            }
            let installed = &s.prefs.proof_packs;
            Ok(json!({
                "packs": doc4me_proof::packs::PACKS.iter().map(|pack| {
                    let locale = pack.locale;
                    let installed = installed.contains_key(locale) || (locale == "pt-br" && installed.contains_key("pt"));
                    json!({
                        "locale": locale, "name": pack.name, "size": pack.size, "licence": pack.licence, "class": pack.class, "source": pack.source,
                        "archive": pack.url, "installed": installed, "spelling": pack.spelling, "providesHyphenation": pack.hyphenation,
                        "hyphenation": installed && doc4me_proof::hyphen::has_pack_patterns(locale)
                    })
                }).collect::<Vec<_>>(),
                "installed": installed.iter().map(|(locale, folder)| json!({"locale": locale, "folder": folder})).collect::<Vec<_>>(),
                "available": !cfg!(target_arch = "wasm32"),
                "network": false,
                "installing": [],
                "refreshing": false,
                "errors": {},
                "index_override": Value::Null,
                "downloads": crate::io::proof_packs::PACKS,
            }))
        })
        .params(r#"{"refresh"?: bool (desktop only; requests the pinned catalog through online services)}"#)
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

fn locale(v: &Value) -> Result<&'static str, CmdError> {
    doc4me_proof::packs::install_locale(p::req_str(v, "locale")?).ok_or_else(|| CmdError::Params("unsupported local spelling pack locale".into()))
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
    let (aff, dic) = doc4me_proof::pack_files(locale, folder).ok_or_else(|| CmdError::Params(format!("no matching Hunspell pair for {locale}")))?;
    let read = |file: &std::path::Path| crate::io::read_file_capped(&file.to_string_lossy(), 64 << 20, "dictionary file").map_err(CmdError::Failed);
    doc4me_proof::packs::parse_dictionary(locale, &read(&aff)?, &read(&dic)?).map_err(CmdError::Failed)?;
    let patterns = folder.join("hyphenation.pat");
    if patterns.exists() {
        let bytes = crate::io::read_file_capped(&patterns.to_string_lossy(), doc4me_proof::hyphen::MAX_PACK_PATTERN_BYTES, "hyphenation patterns")
            .map_err(CmdError::Failed)?;
        std::str::from_utf8(&bytes).map_err(|_| CmdError::Params("hyphenation patterns must be UTF-8".into()))?;
    }
    if locale == "pt-br" {
        s.prefs.proof_packs.remove("pt");
    }
    s.prefs.proof_packs.insert(locale.into(), folder.to_string_lossy().into_owned());
    doc4me_proof::set_local_packs(s.prefs.proof_packs.clone());
    s.relayout();
    Ok(json!({"locale": locale, "installed": true}))
}

fn remove(s: &mut Session, v: &Value) -> CmdResult {
    let locale = locale(v)?;
    let removed = s.prefs.proof_packs.remove(locale).is_some();
    let removed_legacy = locale == "pt-br" && s.prefs.proof_packs.remove("pt").is_some();
    if removed || removed_legacy {
        doc4me_proof::set_local_packs(s.prefs.proof_packs.clone());
        s.relayout();
    }
    Ok(json!({"locale": locale, "installed": false}))
}
