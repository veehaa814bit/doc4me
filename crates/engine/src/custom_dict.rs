//! The file that keeps the user dictionary (`customDictionary` of `file.options`): plain text with
//! one word per line, such as Word's `CUSTOM.DIC`. It is read as UTF-16 or UTF-8 and written back
//! in the encoding it had, keeping the lines Doc4Me doesn't use and words another program added.

use std::collections::HashSet;
use std::path::Path;

use crate::CmdError;

/// Biggest dictionary file read, in bytes.
const MAX_BYTES: u64 = 4_000_000;
/// Most words one file may hold.
const MAX_WORDS: usize = 100_000;
/// Longest word, in characters.
const MAX_WORD_CHARS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Utf16Le,
    Utf16Be,
    Utf8Bom,
    Utf8,
}

/// The dictionary word a line holds, in lower case; `None` for a blank line, comment or phrase.
pub(crate) fn word(line: &str) -> Option<String> {
    let w = line.trim();
    let ok = !w.is_empty() && !w.starts_with('#') && w.chars().count() <= MAX_WORD_CHARS && !w.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then(|| w.to_lowercase())
}

fn decode(bytes: &[u8]) -> Result<(Encoding, String), String> {
    let utf16 = |b: &[u8], le: bool| {
        let (units, tail) = b.as_chunks::<2>();
        if !tail.is_empty() {
            return Err("half a character at its end".to_string());
        }
        let units = units.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) });
        char::decode_utf16(units).collect::<Result<String, _>>().map_err(|_| "damaged UTF-16 text".to_string())
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return Ok((Encoding::Utf16Le, utf16(rest, true)?));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return Ok((Encoding::Utf16Be, utf16(rest, false)?));
    }
    // UTF-16 without its mark, as some exports write it: Latin text has every second byte zero.
    if bytes.len() >= 4 && bytes.iter().skip(1).step_by(2).filter(|b| **b == 0).count() > bytes.len() / 4 {
        return Ok((Encoding::Utf16Le, utf16(bytes, true)?));
    }
    let (encoding, rest) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (Encoding::Utf8Bom, rest),
        None => (Encoding::Utf8, bytes),
    };
    if rest.contains(&0) {
        return Err("it isn't a text file".into());
    }
    let text = std::str::from_utf8(rest).map_err(|_| "it isn't UTF-8 or UTF-16 text".to_string())?;
    Ok((encoding, text.to_string()))
}

fn encode(lines: &[String], encoding: Encoding) -> Vec<u8> {
    let end = if matches!(encoding, Encoding::Utf16Le | Encoding::Utf16Be) { "\r\n" } else { "\n" };
    let text: String = lines.iter().flat_map(|l| [l.as_str(), end]).collect();
    match encoding {
        Encoding::Utf16Le => [0xFF, 0xFE].into_iter().chain(text.encode_utf16().flat_map(u16::to_le_bytes)).collect(),
        Encoding::Utf16Be => [0xFE, 0xFF].into_iter().chain(text.encode_utf16().flat_map(u16::to_be_bytes)).collect(),
        Encoding::Utf8Bom => [0xEF, 0xBB, 0xBF].into_iter().chain(text.bytes()).collect(),
        Encoding::Utf8 => text.into_bytes(),
    }
}

/// The file's encoding and lines; an empty UTF-8 one when there is no file yet.
fn read(path: &Path) -> Result<(Encoding, Vec<String>), CmdError> {
    let name = path.to_string_lossy();
    if !path.is_absolute() || name.chars().any(char::is_control) {
        return Err(CmdError::Params(format!("`customDictionary`: \"{name}\" isn't a full path to a file")));
    }
    crate::file_access::check_read(&name).map_err(CmdError::Failed)?;
    crate::file_access::check_write(&name).map_err(CmdError::Failed)?;
    if !path.exists() {
        if !path.parent().is_some_and(Path::is_dir) {
            return Err(CmdError::Failed(format!("no folder for {name}")));
        }
        return Ok((Encoding::Utf8, Vec::new()));
    }
    #[cfg(target_arch = "wasm32")]
    let bytes = Err::<Vec<u8>, _>(CmdError::Failed("dictionary files need the desktop app".into()))?;
    #[cfg(not(target_arch = "wasm32"))]
    let bytes = crate::io::read_file_capped(&name, MAX_BYTES, "dictionary").map_err(CmdError::Failed)?;
    let (encoding, text) = decode(&bytes).map_err(|e| CmdError::Failed(format!("{name}: {e}")))?;
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    if lines.len() > MAX_WORDS {
        return Err(CmdError::Failed(format!("{name}: more than {MAX_WORDS} words")));
    }
    Ok((encoding, lines))
}

/// Whether `path` can keep the user dictionary: saving replaces the file, so a symbolic link would
/// become a file of its own and a read-only one would lose every word added.
pub fn check_target(path: &Path) -> Result<(), CmdError> {
    crate::io::replaceable_file(&path.to_string_lossy()).map_err(|e| CmdError::Failed(format!("`customDictionary`: {e}")))
}

/// The words in the dictionary file at `path`; none when there is no file yet.
pub fn load(path: &Path) -> Result<Vec<String>, CmdError> {
    Ok(read(path)?.1.iter().filter_map(|l| word(l)).collect())
}

/// Add and remove words in the file at `path`, creating it when there is none. Everything else in
/// it stays, so words another program added are kept.
pub fn save(path: &Path, add: &[String], remove: &[String]) -> Result<(), CmdError> {
    let (encoding, mut lines) = read(path)?;
    let gone: HashSet<String> = remove.iter().filter_map(|w| word(w)).collect();
    lines.retain(|l| word(l).is_none_or(|w| !gone.contains(&w)));
    let mut known: HashSet<String> = lines.iter().filter_map(|l| word(l)).collect();
    for w in add {
        if let Some(k) = word(w)
            && known.insert(k)
        {
            lines.push(w.trim().to_string());
        }
    }
    let bytes = encode(&lines, encoding);
    if lines.len() > MAX_WORDS || u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_BYTES {
        return Err(CmdError::Failed(format!("{}: the dictionary is full", path.display())));
    }
    crate::io::write_file(&path.to_string_lossy(), &bytes).map_err(CmdError::Failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_encoding_and_foreign_lines() {
        let dir = std::env::temp_dir().join(format!("doc4me-dict-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (n, bytes) in [
            encode(&["Mameui".into(), "# note".into()], Encoding::Utf16Le),
            encode(&["Mameui".into(), "# note".into()], Encoding::Utf16Be),
            encode(&["Mameui".into(), "# note".into()], Encoding::Utf8Bom),
            encode(&["Mameui".into(), "# note".into()], Encoding::Utf8),
        ]
        .into_iter()
        .enumerate()
        {
            let path = dir.join(format!("{n}.dic"));
            std::fs::write(&path, &bytes).unwrap();
            assert_eq!(load(&path).unwrap(), ["mameui"]);
            save(&path, &["ภาษาไทย".into(), "MAMEUI".into(), "two words".into()], &[]).unwrap();
            assert_eq!(load(&path).unwrap(), ["mameui", "ภาษาไทย"]);
            let (encoding, lines) = read(&path).unwrap();
            assert_eq!(encoding, decode(&bytes).unwrap().0);
            assert_eq!(lines, ["Mameui", "# note", "ภาษาไทย"]);
            save(&path, &[], &["mameui".into()]).unwrap();
            assert_eq!(load(&path).unwrap(), ["ภาษาไทย"]);
        }
        // UTF-16 without its mark is read, and gets the mark when it's saved.
        let bare = dir.join("bare.dic");
        std::fs::write(&bare, "Mameui\r\n".encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>()).unwrap();
        assert_eq!(load(&bare).unwrap(), ["mameui"]);
        save(&bare, &["ภาษาไทย".into()], &[]).unwrap();
        assert_eq!(std::fs::read(&bare).unwrap().get(..2), Some(&[0xFF, 0xFE][..]));
        assert_eq!(load(&bare).unwrap(), ["mameui", "ภาษาไทย"]);
        // Damaged files are refused and left alone.
        let bad = dir.join("bad.dic");
        for bytes in [&[0xFF, 0xFE, 0x41][..], &[0xFF, 0xFE, 0x00, 0xD8], &[0x80, 0x81], b"a\0b"] {
            std::fs::write(&bad, bytes).unwrap();
            assert!(save(&bad, &["x".into()], &[]).is_err());
            assert_eq!(std::fs::read(&bad).unwrap(), bytes);
        }
        assert!(load(Path::new("relative.dic")).is_err());
        assert!(load(&dir.join("none/x.dic")).is_err());
        assert!(load(&dir.join("new.dic")).unwrap().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
