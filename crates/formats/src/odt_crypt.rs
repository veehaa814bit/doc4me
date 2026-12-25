//! Password-protected OpenDocument packages (ODF 1.3 Part 2 §3.4 and §4.8).
//!
//! Every file of the package except `mimetype` and `META-INF/*` is deflated, padded, encrypted
//! with AES-256-CBC and stored; the manifest keeps each file's initialisation vector, a checksum
//! of its first kilobyte and how the key comes from the password: SHA-256 of the UTF-8 password,
//! then PBKDF2 with HMAC-SHA-1. Written from the specification. Older Blowfish packages and the
//! newer whole-package AES-GCM form are reported as unsupported, never misread.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};

use aes::cipher::{BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use base64::Engine as _;
use hmac::Mac;
use quick_xml::XmlVersion;
use quick_xml::events::Event;
use sha2::Digest;

/// Largest entry we decrypt, inflated.
const MAX_ENTRY: usize = 256 << 20;
/// Most bytes one package may hold once decrypted.
const MAX_TOTAL: usize = 512 << 20;
const BLOCK: usize = 16;
/// How many PBKDF2 rounds a new file uses.
const ROUNDS: u32 = 100_000;
/// Most PBKDF2 rounds a file may ask for, over all its keys: some seconds of work.
const MAX_ROUNDS: u64 = 10_000_000;
/// The checksum covers this much of the compressed data.
const CHECKED: usize = 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CryptError {
    WrongPassword,
    /// Encrypted in a way this reader doesn't know.
    Unsupported(String),
    Malformed(String),
}

impl std::fmt::Display for CryptError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WrongPassword => write!(f, "ODT: the password is wrong"),
            Self::Unsupported(what) => write!(f, "ODT: this kind of encryption isn't supported ({what})"),
            Self::Malformed(why) => write!(f, "ODT: {why}"),
        }
    }
}

fn bad(why: impl std::fmt::Display) -> CryptError {
    CryptError::Malformed(why.to_string())
}

/// How one file of the package is encrypted.
#[derive(Clone, Debug, Default)]
struct Entry {
    path: String,
    algorithm: String,
    iv: Vec<u8>,
    checksum_type: String,
    checksum: Vec<u8>,
    derivation: String,
    key_size: usize,
    rounds: u32,
    salt: Vec<u8>,
    start_key: String,
    encrypted: bool,
}

fn open(bytes: &[u8]) -> Result<zip::ZipArchive<Cursor<&[u8]>>, CryptError> {
    doc4me_doc::zip_guard::check(bytes, crate::MAX_ZIP_ENTRIES).map_err(bad)?;
    zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| bad(format!("not a valid package ({e})")))
}

fn read(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str, limit: usize) -> Result<Vec<u8>, CryptError> {
    let f = z.by_name(name).map_err(|e| bad(format!("{name}: {e}")))?;
    let mut out = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut out).map_err(|e| bad(format!("{name}: {e}")))?;
    if out.len() > limit { Err(bad(format!("{name} is too large"))) } else { Ok(out) }
}

/// The names of the package's files; one that can't be read as text is left out.
fn names(z: &zip::ZipArchive<Cursor<&[u8]>>) -> Vec<String> {
    z.file_names().flatten().map(|n| n.into_owned()).collect()
}

/// The manifest's files, in order, with how each is encrypted.
fn entries(manifest: &[u8]) -> Vec<Entry> {
    let mut out: Vec<Entry> = Vec::new();
    let mut reader = quick_xml::Reader::from_reader(manifest);
    loop {
        let e = match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) => e,
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => continue,
        };
        let name = e.local_name().as_ref().to_vec();
        if name == b"file-entry" {
            out.push(Entry::default());
        }
        let Some(last) = out.last_mut() else { continue };
        for a in e.attributes().flatten() {
            let value = a.normalized_value(XmlVersion::Explicit1_0).map(|v| v.into_owned()).unwrap_or_default();
            let b64 = || base64::engine::general_purpose::STANDARD.decode(value.trim()).unwrap_or_default();
            match (name.as_slice(), a.key.local_name().as_ref()) {
                (b"file-entry", b"full-path") => last.path = value,
                (b"encryption-data", b"checksum-type") => last.checksum_type = value,
                (b"encryption-data", b"checksum") => last.checksum = b64(),
                (b"algorithm", b"algorithm-name") => last.algorithm = value,
                (b"algorithm", b"initialisation-vector") => last.iv = b64(),
                (b"key-derivation", b"key-derivation-name") => last.derivation = value,
                (b"key-derivation", b"key-size") => last.key_size = value.parse().unwrap_or_default(),
                (b"key-derivation", b"iteration-count") => last.rounds = value.parse().unwrap_or_default(),
                (b"key-derivation", b"salt") => last.salt = b64(),
                (b"start-key-generation", b"start-key-generation-name") => last.start_key = value,
                _ => {}
            }
        }
        last.encrypted |= name == b"encryption-data";
    }
    out
}

/// Is this OpenDocument package password-protected?
pub fn is_encrypted(bytes: &[u8]) -> bool {
    open(bytes).and_then(|mut z| read(&mut z, "META-INF/manifest.xml", 16 << 20)).is_ok_and(|m| entries(&m).iter().any(|e| e.encrypted))
}

/// The last part of an algorithm's URI: `…xmlenc#aes256-cbc` → `aes256-cbc`.
fn short(uri: &str) -> &str {
    uri.rsplit(['#', ':']).next().unwrap_or(uri)
}

fn pbkdf2(start: &[u8], salt: &[u8], rounds: u32, len: usize) -> Result<Vec<u8>, CryptError> {
    let mac = hmac::Hmac::<sha1::Sha1>::new_from_slice(start).map_err(bad)?;
    let mut key = Vec::with_capacity(len + 20);
    let mut n = 1u32;
    while key.len() < len {
        let mut m = mac.clone();
        m.update(salt);
        m.update(&n.to_be_bytes());
        let mut u = m.finalize().into_bytes();
        let mut t = u;
        for _ in 1..rounds {
            let mut m = mac.clone();
            m.update(&u);
            u = m.finalize().into_bytes();
            t.iter_mut().zip(&u).for_each(|(a, b)| *a ^= b);
        }
        key.extend_from_slice(&t);
        n = n.saturating_add(1);
    }
    key.truncate(len);
    Ok(key)
}

enum Aes {
    A128(aes::Aes128),
    A192(aes::Aes192),
    A256(aes::Aes256),
}

impl Aes {
    fn new(key: &[u8]) -> Result<Aes, CryptError> {
        match key.len() {
            16 => aes::Aes128::new_from_slice(key).map(Aes::A128).map_err(bad),
            24 => aes::Aes192::new_from_slice(key).map(Aes::A192).map_err(bad),
            _ => aes::Aes256::new_from_slice(key).map(Aes::A256).map_err(bad),
        }
    }

    fn decrypt(&self, block: &mut [u8; BLOCK]) {
        match self {
            Aes::A128(c) => c.decrypt_block(block.into()),
            Aes::A192(c) => c.decrypt_block(block.into()),
            Aes::A256(c) => c.decrypt_block(block.into()),
        }
    }

    fn encrypt(&self, block: &mut [u8; BLOCK]) {
        match self {
            Aes::A128(c) => c.encrypt_block(block.into()),
            Aes::A192(c) => c.encrypt_block(block.into()),
            Aes::A256(c) => c.encrypt_block(block.into()),
        }
    }
}

/// CBC, padding included.
fn cbc_decrypt(cipher: &Aes, iv: [u8; BLOCK], data: &mut [u8]) {
    let mut previous = iv;
    for block in data.as_chunks_mut::<BLOCK>().0 {
        let sealed = *block;
        cipher.decrypt(block);
        block.iter_mut().zip(previous).for_each(|(a, b)| *a ^= b);
        previous = sealed;
    }
}

/// CBC with XML Encryption's padding: the last byte says how many were added.
fn cbc_encrypt(cipher: &Aes, iv: [u8; BLOCK], data: &mut Vec<u8>) {
    let pad = BLOCK - data.len() % BLOCK;
    data.resize(data.len() + pad, 0);
    if let Some(last) = data.last_mut() {
        *last = pad as u8;
    }
    let mut previous = iv;
    for block in data.as_chunks_mut::<BLOCK>().0 {
        block.iter_mut().zip(previous).for_each(|(a, b)| *a ^= b);
        cipher.encrypt(block);
        previous = *block;
    }
}

fn checksum(kind: &str, data: &[u8]) -> Option<Vec<u8>> {
    let first = data.get(..CHECKED).unwrap_or(data);
    match kind {
        "sha256-1k" => Some(sha2::Sha256::digest(first).to_vec()),
        "sha1-1k" => Some(sha1::Sha1::digest(first).to_vec()),
        "SHA1" | "sha1" => Some(sha1::Sha1::digest(data).to_vec()),
        "sha256" => Some(sha2::Sha256::digest(data).to_vec()),
        _ => None,
    }
}

fn start_key(kind: &str, password: &str) -> Result<Vec<u8>, CryptError> {
    match short(kind) {
        // SHA-1 is the default of the older versions, whose manifests don't name it.
        "" | "SHA1" | "sha1" => Ok(sha1::Sha1::digest(password).to_vec()),
        "sha256" => Ok(sha2::Sha256::digest(password).to_vec()),
        other => Err(CryptError::Unsupported(other.to_string())),
    }
}

/// The package without its encryption. A wrong password is an error, never garbled files.
pub fn decrypt(bytes: &[u8], password: &str) -> Result<Vec<u8>, CryptError> {
    let mut z = open(bytes)?;
    let manifest = read(&mut z, "META-INF/manifest.xml", 16 << 20)?;
    let mut sealed: HashMap<String, Entry> = entries(&manifest).into_iter().filter(|e| e.encrypted).map(|e| (e.path.clone(), e)).collect();
    let names: Vec<String> = names(&z);
    let mut keys: HashMap<(String, Vec<u8>, u32, usize), Vec<u8>> = HashMap::new();
    let (mut work, mut total) = (0u64, 0usize);
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let mut seen = HashSet::new();
    for name in names {
        if name.ends_with('/') || !seen.insert(name.clone()) {
            continue;
        }
        let mut data = read(&mut z, &name, MAX_ENTRY)?;
        if let Some(e) = sealed.remove(&name) {
            let key_size = match short(&e.algorithm) {
                "aes256-cbc" => 32,
                "aes192-cbc" => 24,
                "aes128-cbc" => 16,
                other => return Err(CryptError::Unsupported(other.to_string())),
            };
            if short(&e.derivation) != "PBKDF2" && short(&e.derivation) != "pbkdf2" {
                return Err(CryptError::Unsupported(e.derivation));
            }
            if e.key_size != 0 && e.key_size != key_size {
                return Err(bad(format!("{name}: the key size doesn't fit the cipher")));
            }
            let iv: [u8; BLOCK] = e.iv.as_slice().try_into().map_err(|_| bad(format!("{name}: a damaged initialisation vector")))?;
            if e.rounds == 0 || data.is_empty() || !data.len().is_multiple_of(BLOCK) {
                return Err(bad(format!("{name}: damaged encryption data")));
            }
            let id = (e.start_key.clone(), e.salt.clone(), e.rounds, key_size);
            let key = match keys.get(&id) {
                Some(k) => k.clone(),
                None => {
                    work = work.saturating_add(u64::from(e.rounds));
                    if work > MAX_ROUNDS {
                        return Err(bad("the key asks for too much work"));
                    }
                    let k = pbkdf2(&start_key(&e.start_key, password)?, &e.salt, e.rounds, key_size)?;
                    keys.insert(id, k.clone());
                    k
                }
            };
            cbc_decrypt(&Aes::new(&key)?, iv, &mut data);
            let padded = data.len();
            let pad = data.last().copied().map(usize::from).unwrap_or(0);
            if pad == 0 || pad > BLOCK {
                return Err(CryptError::WrongPassword);
            }
            // Some writers take the checksum over the padding of a short file too.
            let ok = |d: &[u8]| checksum(short(&e.checksum_type), d).map(|c| c == e.checksum);
            let whole = ok(&data);
            data.truncate(padded - pad);
            match (ok(&data), whole) {
                (None, _) => return Err(CryptError::Unsupported(e.checksum_type)),
                (Some(true), _) | (_, Some(true)) => {}
                _ => return Err(CryptError::WrongPassword),
            }
            data = miniz_oxide::inflate::decompress_to_vec_with_limit(&data, MAX_ENTRY).map_err(|e| bad(format!("{name}: {e}")))?;
        }
        total = total.saturating_add(data.len());
        if total > MAX_TOTAL {
            return Err(bad("the package is too large"));
        }
        out.start_file(name.as_str(), stored).map_err(bad)?;
        out.write_all(&data).map_err(bad)?;
    }
    Ok(out.finish().map_err(bad)?.into_inner())
}

fn random<const N: usize>() -> Result<[u8; N], CryptError> {
    let mut v = [0u8; N];
    getrandom::fill(&mut v).map_err(|e| bad(format!("no secure random numbers available ({e})")))?;
    Ok(v)
}

fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;")
}

/// `bytes`, a plain package, with every file but `mimetype` and `META-INF/*` encrypted.
pub fn encrypt(bytes: &[u8], password: &str) -> Result<Vec<u8>, CryptError> {
    if password.is_empty() {
        return Err(bad("the password is empty"));
    }
    let b64 = |d: &[u8]| base64::engine::general_purpose::STANDARD.encode(d);
    let mut z = open(bytes)?;
    // The media types come from the plain manifest.
    let manifest = read(&mut z, "META-INF/manifest.xml", 16 << 20)?;
    let types = media_types(&manifest);
    let mime = String::from_utf8_lossy(&read(&mut z, "mimetype", 1024)?).into_owned();
    // One key for the package; every file has its own initialisation vector.
    let salt = random::<16>()?;
    let key = pbkdf2(&start_key("#sha256", password)?, &salt, ROUNDS, 32)?;
    let cipher = Aes::new(&key)?;
    let mut list = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">\n<manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{}\"/>\n",
        escaped(&mime)
    );
    let mut files = Vec::new();
    let names: Vec<String> = names(&z).into_iter().filter(|n| n != "mimetype" && !n.starts_with("META-INF/") && !n.ends_with('/')).collect();
    for name in names {
        let plain = read(&mut z, &name, MAX_ENTRY)?;
        let mut data = miniz_oxide::deflate::compress_to_vec(&plain, 6);
        let sum = checksum("sha256-1k", &data).unwrap_or_default();
        let iv = random::<BLOCK>()?;
        cbc_encrypt(&cipher, iv, &mut data);
        list.push_str(&format!(
            "<manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{}\" manifest:size=\"{}\"><manifest:encryption-data manifest:checksum-type=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0#sha256-1k\" manifest:checksum=\"{}\"><manifest:algorithm manifest:algorithm-name=\"http://www.w3.org/2001/04/xmlenc#aes256-cbc\" manifest:initialisation-vector=\"{}\"/><manifest:key-derivation manifest:key-derivation-name=\"PBKDF2\" manifest:key-size=\"32\" manifest:iteration-count=\"{ROUNDS}\" manifest:salt=\"{}\"/><manifest:start-key-generation manifest:start-key-generation-name=\"http://www.w3.org/2000/09/xmldsig#sha256\" manifest:key-size=\"32\"/></manifest:encryption-data></manifest:file-entry>\n",
            escaped(&name),
            escaped(types.get(&name).map(String::as_str).unwrap_or_default()),
            plain.len(),
            b64(&sum),
            b64(&iv),
            b64(&salt),
        ));
        files.push((name, data));
    }
    list.push_str("</manifest:manifest>\n");
    let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let option = |method| zip::write::SimpleFileOptions::default().compression_method(method);
    out.start_file("mimetype", option(zip::CompressionMethod::Stored)).map_err(bad)?;
    out.write_all(mime.as_bytes()).map_err(bad)?;
    for (name, data) in &files {
        out.start_file(name.as_str(), option(zip::CompressionMethod::Stored)).map_err(bad)?;
        out.write_all(data).map_err(bad)?;
    }
    out.start_file("META-INF/manifest.xml", option(zip::CompressionMethod::Deflated)).map_err(bad)?;
    out.write_all(list.as_bytes()).map_err(bad)?;
    Ok(out.finish().map_err(bad)?.into_inner())
}

fn media_types(manifest: &[u8]) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let mut reader = quick_xml::Reader::from_reader(manifest);
    loop {
        match reader.read_event() {
            Ok(Event::Start(e) | Event::Empty(e)) if e.local_name().as_ref() == b"file-entry" => {
                let get = |key: &[u8]| {
                    let a = e.attributes().flatten().find(|a| a.key.local_name().as_ref() == key)?;
                    a.normalized_value(XmlVersion::Explicit1_0).ok().map(|v| v.into_owned())
                };
                if let (Some(path), Some(kind)) = (get(b"full-path"), get(b"media-type")) {
                    out.insert(path, kind);
                }
            }
            Ok(Event::Eof) | Err(_) => return out,
            Ok(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(b: &[u8]) -> String {
        b.iter().map(|x| format!("{x:02x}")).collect()
    }

    fn package() -> Vec<u8> {
        crate::odt::export(&doc4me_doc::Document::from_text("Private notes ก ข ค")).unwrap()
    }

    fn part(bytes: &[u8], name: &str) -> Vec<u8> {
        read(&mut open(bytes).unwrap(), name, MAX_ENTRY).unwrap()
    }

    /// `bytes` with the manifest changed.
    fn with_manifest(bytes: &[u8], change: impl Fn(String) -> String) -> Vec<u8> {
        let mut z = open(bytes).unwrap();
        let names: Vec<String> = names(&z);
        let mut out = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for n in names {
            let mut d = read(&mut z, &n, MAX_ENTRY).unwrap();
            if n == "META-INF/manifest.xml" {
                d = change(String::from_utf8(d).unwrap()).into_bytes();
            }
            out.start_file(n, stored).unwrap();
            out.write_all(&d).unwrap();
        }
        out.finish().unwrap().into_inner()
    }

    #[test]
    fn pbkdf2_matches_rfc_6070() {
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 1, 20).unwrap()), "0c60c80f961f0e71f3a9b524af6012062fe037a6");
        assert_eq!(hex(&pbkdf2(b"password", b"salt", 4096, 20).unwrap()), "4b007901b765489abead49d926f721d065a429c1");
        assert_eq!(
            hex(&pbkdf2(b"passwordPASSWORDpassword", b"saltSALTsaltSALTsaltSALTsaltSALTsalt", 4096, 25).unwrap()),
            "3d2eec4fe41c849b80c8d83662c0e44a8b291a964cf2f07038"
        );
    }

    #[test]
    fn a_package_round_trips_and_hides_its_text() {
        let plain = package();
        assert!(!is_encrypted(&plain));
        let sealed = encrypt(&plain, "hunter2 รหัส").unwrap();
        assert!(is_encrypted(&sealed));
        assert_ne!(part(&sealed, "content.xml"), part(&plain, "content.xml"));
        assert_eq!(part(&sealed, "mimetype"), part(&plain, "mimetype"));
        assert!(!String::from_utf8_lossy(&sealed).contains("Private"));
        let opened = decrypt(&sealed, "hunter2 รหัส").unwrap();
        for name in ["content.xml", "styles.xml", "meta.xml"] {
            assert_eq!(part(&opened, name), part(&plain, name), "{name}");
        }
        for wrong in ["", "hunter2", "hunter2 รหัส "] {
            assert_eq!(decrypt(&sealed, wrong).unwrap_err(), CryptError::WrongPassword, "{wrong:?}");
        }
        assert!(encrypt(&plain, "").is_err() && encrypt(b"junk", "x").is_err() && decrypt(b"junk", "x").is_err());
    }

    #[test]
    fn damaged_and_unknown_encryption_is_an_error() {
        let sealed = encrypt(&package(), "pw").unwrap();
        let change = |from: &'static str, to: &'static str| with_manifest(&sealed, move |m| m.replace(from, to));
        let e = decrypt(&change("xmlenc#aes256-cbc", "Blowfish CFB"), "pw").unwrap_err();
        assert!(matches!(e, CryptError::Unsupported(_)), "{e}");
        assert!(matches!(decrypt(&change("\"PBKDF2\"", "\"urn:argon2id\""), "pw"), Err(CryptError::Unsupported(_))));
        assert!(matches!(decrypt(&change("sha256-1k", "crc"), "pw"), Err(CryptError::Unsupported(_))));
        for (from, to) in [
            ("iteration-count=\"100000\"", "iteration-count=\"4000000000\""),
            ("iteration-count=\"100000\"", "iteration-count=\"0\""),
            ("iteration-count=\"100000\"", "iteration-count=\"-1\""),
            ("manifest:initialisation-vector=\"", "manifest:initialisation-vector=\"AAAA"),
            ("PBKDF2\" manifest:key-size=\"32\"", "PBKDF2\" manifest:key-size=\"99999999999\""),
            ("PBKDF2\" manifest:key-size=\"32\"", "PBKDF2\" manifest:key-size=\"16\""),
        ] {
            assert!(decrypt(&change(from, to), "pw").is_err(), "{to}");
        }
    }
}
