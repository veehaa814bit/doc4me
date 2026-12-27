//! Locally supplied proofing packs, using the same Hunspell engines as system dictionaries.

use serde_json::{Value, json};

use doc4me_doc::StoryRef;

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
                "languages": languages(s),
                "available": !cfg!(target_arch = "wasm32"),
                "network": false,
                "installing": [],
                "refreshing": false,
                "errors": {},
                "index_override": Value::Null,
                "downloads": crate::io::proof_packs::PACKS,
            }))
        })
        .params(r#"{"refresh"?: bool (desktop only; requests the pinned catalog through online services)} → {"packs", "languages": [{"tags", "pack", "installed", "size", "proofing": "built_in|installed|own_dictionary|system_dictionary|install|grammar_built_in|not_available", "default"}] (the default language, American English, the document's languages and installed packs), "installed", "installing", "refreshing", "errors", "network", "available"}"#)
        .pure(),
        CommandSpec::new("proof.installPack", "Install Language Pack", "File › Options › Language", install)
            .params(r#"{"locale": string, "folder": absolute local folder containing a matching Hunspell .aff and .dic pair and optional hyphenation.pat; the desktop app also takes the locale alone: it downloads the pack in the background, answers {"started": true}, and proof.packs says how it goes}"#)
            .when(native)
            .pure(),
        CommandSpec::new("proof.removePack", "Remove Language Pack", "File › Options › Language", remove)
            .params(r#"{"locale": string} — unregister the pack and restore normal dictionary lookup; the desktop app also deletes the files it downloaded ("filesDeleted")"#)
            .when(native)
            .pure(),
    ]
}

/// Paragraphs read for the document's languages, and most languages listed.
const MAX_PARAGRAPHS: usize = 20_000;
const MAX_LANGUAGES: usize = 64;

/// The languages the body's text is written in (text marked "don't check" doesn't count).
fn document_languages(s: &Session) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body).into_iter().take(MAX_PARAGRAPHS) {
        let Some(para) = s.doc.para(StoryRef::Body, &path) else { continue };
        for (range, c) in para.run_ranges() {
            if !para.text.get(range).is_some_and(|t| t.chars().any(char::is_alphabetic)) {
                continue;
            }
            let run = s.doc.styles.resolve_char_in(para.props.style.as_deref(), None, c);
            let tag = run.lang.unwrap_or_else(|| "en-US".into());
            if !run.no_proof && !out.contains(&tag) {
                out.push(tag);
                if out.len() >= MAX_LANGUAGES {
                    return out;
                }
            }
        }
    }
    out
}

/// The pack that proofs `tag`: its own region's, else its language's.
fn pack_for(tag: &str) -> Option<&'static str> {
    let primary = tag.split(['-', '_']).next().unwrap_or_default();
    doc4me_proof::packs::install_locale(tag).or_else(|| doc4me_proof::packs::install_locale(primary))
}

/// How text in `tag` is proofed on this computer now.
fn proofing(s: &Session, tag: &str, pack: Option<&str>) -> &'static str {
    use doc4me_proof::ProofLang as L;
    let lang = L::from_tag(Some(tag));
    if matches!(lang, L::En | L::Th) {
        return "built_in";
    }
    if pack.is_some_and(|l| s.prefs.proof_packs.contains_key(l)) {
        return "installed";
    }
    let own = s.prefs.dictionaries_folder.as_deref().map(std::path::Path::new);
    if pack.is_some_and(|l| own.is_some_and(|dir| doc4me_proof::pack_files(l, dir).is_some())) {
        return "own_dictionary";
    }
    if doc4me_proof::installed_dictionaries().iter().any(|(l, file)| *l == lang && file.is_some()) {
        return "system_dictionary";
    }
    match (matches!(lang, L::Pack(_) | L::Other), pack) {
        (false, _) => "grammar_built_in",
        (true, Some(_)) => "install",
        (true, None) if doc4me_proof::has_grammar(lang) => "grammar_built_in",
        (true, None) => "not_available",
    }
}

/// Options › Language › Your languages: one row per pack or English variant.
fn languages(s: &Session) -> Vec<Value> {
    let default = s.prefs.default_language.clone().or_else(|| s.doc.styles.default_chr.lang.clone()).unwrap_or_else(|| "en-US".into());
    let mut rows: Vec<(Vec<String>, Option<&'static str>)> = Vec::new();
    for tag in [default.clone(), "en-US".into()].into_iter().chain(document_languages(s)) {
        if doc4me_proof::lang::normalize_tag(&tag).is_none() || rows.iter().any(|r| r.0.iter().any(|t| t.eq_ignore_ascii_case(&tag))) {
            continue;
        }
        let pack = pack_for(&tag);
        match rows.iter_mut().find(|r| pack.is_some() && r.1 == pack) {
            Some(row) => row.0.push(tag),
            None => rows.push((vec![tag], pack)),
        }
    }
    for locale in s.prefs.proof_packs.keys() {
        if let Some(pack) = doc4me_proof::packs::install_locale(locale)
            && !rows.iter().any(|r| r.1 == Some(pack))
        {
            rows.push((Vec::new(), Some(pack)));
        }
    }
    rows.into_iter()
        .map(|(tags, pack)| {
            json!({
                "pack": pack,
                "installed": pack.is_some_and(|l| s.prefs.proof_packs.contains_key(l)),
                "size": pack.and_then(doc4me_proof::packs::find).map_or(0, |p| p.size),
                "proofing": proofing(s, tags.first().map(String::as_str).or(pack).unwrap_or_default(), pack),
                "default": tags.iter().any(|t| t.eq_ignore_ascii_case(&default)),
                "tags": tags,
            })
        })
        .collect()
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
