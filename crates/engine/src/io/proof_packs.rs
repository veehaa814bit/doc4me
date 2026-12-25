//! Install pinned WordCraft archives with the desktop host.

pub use doc4me_proof::packs::{DownloadPack, PACKS};

pub const INDEX_URL: &str = "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/index.json";
pub const INDEX_LIMIT: u64 = 128 << 10;

/// The release catalog is bundled. Refresh confirms the published index still matches it.
pub fn verify_index(bytes: &[u8]) -> Result<(), String> {
    const INDEX_SHA256: &str = "b35c7aef0591177f18233b551da16035dcd615549ff874e169ffd19f16fea74b";
    if bytes.len() as u64 > INDEX_LIMIT || checksum(bytes) != INDEX_SHA256 {
        return Err("the published language pack index does not match this build".into());
    }
    Ok(())
}

fn checksum(bytes: &[u8]) -> String {
    use sha2::Digest;
    sha2::Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Unpack only the dictionaries, patterns and licence texts of a pinned release.
#[cfg(not(target_arch = "wasm32"))]
fn unpack(pack: &DownloadPack, bytes: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    use std::io::Read;

    if bytes.len() as u64 != pack.size {
        return Err("the language pack does not match the published size".into());
    }
    if checksum(bytes) != pack.sha256 {
        return Err("the language pack does not match the published checksum".into());
    }

    let decoder = ruzstd::decoding::StreamingDecoder::new(bytes).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(decoder.take(96 << 20));
    let mut files = std::collections::BTreeMap::new();
    for (index, entry) in archive.entries().map_err(|e| e.to_string())?.enumerate() {
        if index >= 64 {
            return Err("the language pack has too many entries".into());
        }
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?;
        let Some(name) = path.to_str() else { continue };
        let cap = match name {
            "spelling.aff" | "spelling.dic" => 64 << 20,
            "hyphenation.pat" => doc4me_proof::hyphen::MAX_PACK_PATTERN_BYTES,
            "pack.toml" => 64 << 10,
            name if name
                .strip_prefix("LICENCES/")
                .is_some_and(|leaf| !leaf.is_empty() && leaf.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))) =>
            {
                256 << 10
            }
            _ => continue,
        };
        if !entry.header().entry_type().is_file() || entry.size() > cap {
            return Err("invalid language pack entry".into());
        }
        let name = name.replace('/', "_");
        let mut decoded = Vec::new();
        entry.take(cap + 1).read_to_end(&mut decoded).map_err(|e| e.to_string())?;
        if decoded.is_empty() || decoded.len() as u64 > cap || files.insert(name, decoded).is_some() {
            return Err("invalid or duplicate language pack entry".into());
        }
    }
    if !files.contains_key("spelling.aff") || !files.contains_key("spelling.dic") {
        return Err("the language pack does not contain a dictionary pair".into());
    }
    Ok(files)
}

/// Persist a verified pack in the app's own preferences directory. A failed install does not
/// replace anything that is already in use.
#[cfg(not(target_arch = "wasm32"))]
pub fn install(root: &std::path::Path, requested: &DownloadPack, bytes: &[u8]) -> Result<std::path::PathBuf, String> {
    let pack = PACKS.iter().find(|pack| pack.locale == requested.locale).ok_or("unknown language pack")?;
    let files = unpack(pack, bytes)?;
    let root = root.join("language-packs");
    crate::file_access::check_write(&root.to_string_lossy())?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let dir = root.join(format!("{}-{:016x}", pack.locale, u64::from_ne_bytes(nonce)));
    std::fs::create_dir(&dir).map_err(|e| e.to_string())?;
    for (name, data) in files {
        if let Err(error) = super::write_file(&dir.join(name).to_string_lossy(), &data) {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(error);
        }
    }
    Ok(dir)
}

/// Delete the folder [`install`] made for `locale`. A folder the person chose, or anything else
/// that isn't exactly `<root>/language-packs/<locale>-<16 hex digits>`, is left alone.
#[cfg(not(target_arch = "wasm32"))]
pub fn remove(root: &std::path::Path, locale: &str, folder: &std::path::Path) -> Result<bool, String> {
    let ours = folder.parent() == Some(root.join("language-packs").as_path())
        && folder
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_prefix(locale)?.strip_prefix('-'))
            .is_some_and(|n| n.len() == 16 && n.bytes().all(|b| b.is_ascii_hexdigit()));
    if !ours || !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return Ok(false);
    }
    crate::file_access::check_write(&folder.to_string_lossy())?;
    std::fs::remove_dir_all(folder).map_err(|e| e.to_string())?;
    Ok(true)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn only_folders_the_installer_made_are_deleted() {
        let mut nonce = [0u8; 8];
        getrandom::fill(&mut nonce).unwrap();
        let root = std::env::temp_dir().join(format!("doc4me-packs-{:016x}", u64::from_ne_bytes(nonce)));
        let packs = root.join("language-packs");
        let ours = packs.join("nl-0123456789abcdef");
        let kept = [root.join("nl-0123456789abcdef"), packs.join("nl"), packs.join("nl-0123456789abcdeg"), packs.join("de-0123456789abcdef")];
        for dir in kept.iter().chain([&ours]) {
            std::fs::create_dir_all(dir).unwrap();
            std::fs::write(dir.join("spelling.dic"), "1\nx\n").unwrap();
        }
        for dir in &kept {
            assert_eq!(remove(&root, "nl", dir), Ok(false));
            assert!(dir.join("spelling.dic").exists());
        }
        assert_eq!(remove(&root, "nl", &packs.join("../language-packs/nl-0123456789abcdef")), Ok(false));
        assert_eq!(remove(&root, "nl", &ours), Ok(true));
        assert!(!ours.exists());
        assert_eq!(remove(&root, "nl", &ours), Ok(false), "already gone");
        std::fs::remove_dir_all(&root).unwrap();
    }
    use sha2::Digest;

    #[test]
    fn only_verified_archives_supply_dictionary_files() {
        let mut archive = tar::Builder::new(Vec::new());
        for (name, contents) in [("spelling.aff", "SET UTF-8\n"), ("spelling.dic", "1\nword\n"), ("LICENCES/COPYING", "MIT")] {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o600);
            header.set_size(contents.len() as u64);
            archive.append_data(&mut header, name, contents.as_bytes()).unwrap();
        }
        let raw = archive.into_inner().unwrap();
        let mut bytes = ruzstd::encoding::compress_to_vec(raw.as_slice(), ruzstd::encoding::CompressionLevel::Fastest);
        let checksum: String = sha2::Sha256::digest(&bytes).iter().map(|byte| format!("{byte:02x}")).collect();
        let pack = DownloadPack { size: bytes.len() as u64, sha256: checksum.leak(), ..PACKS[0] };
        let files = unpack(&pack, &bytes).unwrap();
        assert_eq!(files.get("spelling.dic").map(Vec::as_slice), Some(b"1\nword\n".as_slice()));
        assert!(files.contains_key("LICENCES_COPYING"));
        bytes[0] ^= 1;
        assert!(unpack(&pack, &bytes).unwrap_err().contains("checksum"));
    }
}
