//! Fixed entries from the WordCraft language-packs-2 release index.
//! Index SHA-256: b35c7aef0591177f18233b551da16035dcd615549ff874e169ffd19f16fea74b.

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct DownloadPack {
    pub locale: &'static str,
    pub name: &'static str,
    pub url: &'static str,
    pub sha256: &'static str,
    pub size: u64,
    pub licence: &'static str,
}

pub const PACKS: &[DownloadPack] = &[
    DownloadPack {
        locale: "cs",
        name: "Čeština",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/cs.tar.zst",
        sha256: "6d3789e9908cdd114fa1eb4dad95a82149d3e49309acb537de48f67c87c027cf",
        size: 841476,
        licence: "GPL-2.0-only AND GPL-2.0-or-later",
    },
    DownloadPack {
        locale: "hr",
        name: "Hrvatski",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/hr.tar.zst",
        sha256: "f304e92b1b87348ec1919e412646be78fcf0b57174804276be57cde7066a1013",
        size: 222172,
        licence: "(GPL-2.0-only OR LGPL-2.1-only OR MPL-1.1) AND LPPL-1.3c",
    },
    DownloadPack {
        locale: "it",
        name: "Italiano",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/it.tar.zst",
        sha256: "e8117470e64f7dfcf6158d32f80235733ac1191bb3f73863633b3be41fd1a0d8",
        size: 325186,
        licence: "GPL-3.0-only AND MIT",
    },
    DownloadPack {
        locale: "pl",
        name: "Polski",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/pl.tar.zst",
        sha256: "41dcb6f74911776cdd284f91f6df3a67e2853a50db38821a2192c6b5a234b89f",
        size: 1118443,
        licence: "Apache-2.0 AND MIT",
    },
    DownloadPack {
        locale: "pt",
        name: "Português (Brasil)",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/pt-br.tar.zst",
        sha256: "14ce880350496c624ff277d7b855d43bb4fc90cf1b827249d09bfec16a6d7cab",
        size: 1183325,
        licence: "MPL-2.0 AND BSD-3-Clause",
    },
    DownloadPack {
        locale: "ru",
        name: "Русский",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/ru.tar.zst",
        sha256: "862bce34075d1e61b033ba7b519e0bbe5917de8138bca0b49ac7a435442061f5",
        size: 506685,
        licence: "LicenseRef-BSD-Lebedev AND LPPL-1.3c",
    },
    DownloadPack {
        locale: "tr",
        name: "Türkçe",
        url: "https://github.com/storytold/craft-i18n/releases/download/language-packs-2/tr.tar.zst",
        sha256: "056c2d156dbe2e4d02eae7bf991fc778fdfbe51afa44d071e9ac2336eb88ab5f",
        size: 1760692,
        licence: "MIT AND LPPL-1.3c",
    },
];

/// Unpack only the dictionaries, patterns and licence texts of a pinned release.
#[cfg(not(target_arch = "wasm32"))]
fn unpack(pack: &DownloadPack, bytes: &[u8]) -> Result<std::collections::BTreeMap<String, Vec<u8>>, String> {
    use sha2::Digest;
    use std::io::Read;

    if bytes.len() as u64 != pack.size {
        return Err("the language pack does not match the published size".into());
    }
    let sum = sha2::Sha256::digest(bytes);
    let hex: String = sum.iter().map(|byte| format!("{byte:02x}")).collect();
    if hex != pack.sha256 {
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
            "hyphenation.pat" => 512 << 10,
            "pack.toml" => 64 << 10,
            name if name.strip_prefix("LICENCES/").is_some_and(|leaf| {
                !leaf.is_empty() && leaf.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-')) && leaf.ends_with(".txt")
            }) =>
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

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use sha2::Digest;

    #[test]
    fn only_verified_archives_supply_dictionary_files() {
        let mut archive = tar::Builder::new(Vec::new());
        for (name, contents) in [("spelling.aff", "SET UTF-8\n"), ("spelling.dic", "1\nword\n"), ("LICENCES/MIT.txt", "MIT")] {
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
        assert!(files.contains_key("LICENCES_MIT.txt"));
        bytes[0] ^= 1;
        assert!(unpack(&pack, &bytes).unwrap_err().contains("checksum"));
    }
}
