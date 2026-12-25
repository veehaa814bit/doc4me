//! Plain text: UTF-8 (with or without BOM), UTF-16 LE/BE (BOM or sniffed), else the legacy encoding the
//! bytes look like (Thai, Chinese, Japanese, Korean, Windows code pages…), Windows-1252 when
//! nothing fits better.
//! Export writes UTF-8 with CRLF line ends; list paragraphs get their label and a tab, table
//! cells are separated by tabs.

use doc4me_doc::Document;

pub use doc4me_doc::encoding::cp1252;

use crate::model::{FBlock, ListCounter, from_doc};

fn utf16(b: &[u8], le: bool) -> String {
    let units: Vec<u16> = b.as_chunks::<2>().0.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
    String::from_utf16_lossy(&units)
}

const UTF32_LE_BOM: &[u8] = &[0xFF, 0xFE, 0x00, 0x00];
const UTF32_BE_BOM: &[u8] = &[0x00, 0x00, 0xFE, 0xFF];

fn utf32(b: &[u8], le: bool) -> String {
    let (units, tail) = b.as_chunks::<4>();
    units
        .iter()
        .map(|c| {
            let u = if le { u32::from_le_bytes(*c) } else { u32::from_be_bytes(*c) };
            char::from_u32(u).unwrap_or('\u{FFFD}')
        })
        .chain((!tail.is_empty()).then_some(char::REPLACEMENT_CHARACTER))
        .collect()
}

fn decode_utf32_bom(b: &[u8]) -> Option<String> {
    if let Some(rest) = b.strip_prefix(UTF32_LE_BOM) {
        return Some(utf32(rest, true));
    }
    b.strip_prefix(UTF32_BE_BOM).map(|rest| utf32(rest, false))
}

/// UTF-16 without a BOM, told by its zero bytes: `Some(true)` little-endian, `Some(false)`
/// big-endian.
fn unmarked_utf16(b: &[u8]) -> Option<bool> {
    if b.len() < 4 || !b.len().is_multiple_of(2) {
        return None;
    }
    let sample = b.get(..b.len().min(512))?;
    let even_zero = sample.iter().step_by(2).filter(|x| **x == 0).count();
    let odd_zero = sample.iter().skip(1).step_by(2).filter(|x| **x == 0).count();
    let half = sample.len() / 2;
    if odd_zero * 10 >= half * 4 && even_zero * 10 < half {
        return Some(true);
    }
    if even_zero * 10 >= half * 4 && odd_zero * 10 < half {
        return Some(false);
    }
    None
}

/// Does `b` look like plain text, so a file with an extension Doc4Me doesn't know (a
/// playlist, a log, a config file…) can open as text the way Word's text import opens it?
///
/// Text has a BOM, or reads as UTF-16 by its zero bytes, or has no NUL byte and next to no
/// other control characters in its first 64 KB. PDFs are refused by their signature (they
/// start as text). An empty file is text.
pub fn is_text(b: &[u8]) -> bool {
    if b.starts_with(UTF32_BE_BOM) || b.starts_with(&[0xEF, 0xBB, 0xBF]) || b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) {
        return true;
    }
    if b.starts_with(b"%PDF-") {
        return false;
    }
    let sample = b.get(..b.len().min(64 << 10)).unwrap_or(b);
    // Tab, line feed, form feed, carriage return, DOS end-of-file (^Z) and escape appear in text;
    // other controls in more than 1 of 100 characters mean binary.
    let odd = |c: u32| c == 0 || (c < 0x20 && !matches!(c, 0x09 | 0x0A | 0x0C | 0x0D | 0x1A | 0x1B)) || c == 0x7F;
    if let Some(le) = unmarked_utf16(sample) {
        let units = sample.as_chunks::<2>().0;
        let n = units.iter().filter(|c| odd(u32::from(if le { u16::from_le_bytes(**c) } else { u16::from_be_bytes(**c) }))).count();
        return n.saturating_mul(100) <= units.len();
    }
    if sample.contains(&0) {
        return false;
    }
    sample.iter().filter(|c| odd(u32::from(**c))).count().saturating_mul(100) <= sample.len()
}

/// How much of a file the encoding detector reads.
const DETECT_BYTES: usize = 1 << 20;

/// Fewest bytes beyond ASCII worth guessing an encoding from: fewer say too little, and are read
/// as Windows-1252.
const MIN_LEGACY_BYTES: usize = 6;

/// Text in the legacy encoding its bytes look like; `None` for Windows-1252 and anything unclear.
fn legacy(b: &[u8]) -> Option<String> {
    let sample = b.get(..b.len().min(DETECT_BYTES)).unwrap_or(b);
    if sample.iter().filter(|c| !c.is_ascii()).count() < MIN_LEGACY_BYTES {
        return None;
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    detector.feed(sample, sample.len() == b.len());
    let enc = detector.guess(None, chardetng::Utf8Detection::Deny);
    if enc == encoding_rs::WINDOWS_1252 {
        return None;
    }
    let (text, _, bad) = enc.decode(b);
    // A guess the bytes don't bear out is worse than Windows-1252, which keeps every letter.
    (!bad).then(|| text.into_owned())
}

/// Decode bytes in a named encoding (a WHATWG label such as `windows-874`, `tis-620`, `gbk`, `gb18030`, `big5`,
/// `shift_jis`, `euc-kr`, `utf-16le`, `windows-1251`); `None` when the label isn't known.
/// The generic `utf-32` label honors either BOM and defaults to little-endian without one.
pub fn decode_as(b: &[u8], label: &str) -> Option<String> {
    let clean = label.trim().to_ascii_lowercase();
    match clean.as_str() {
        "utf-32" => return Some(decode_utf32_bom(b).unwrap_or_else(|| utf32(b, true))),
        "utf-32le" => return Some(utf32(b.strip_prefix(UTF32_LE_BOM).unwrap_or(b), true)),
        "utf-32be" => return Some(utf32(b.strip_prefix(UTF32_BE_BOM).unwrap_or(b), false)),
        _ => {}
    }
    let enc = encoding_rs::Encoding::for_label(clean.as_bytes())?;
    Some(enc.decode(b).0.into_owned())
}

/// Decode text bytes: BOMs first, then UTF-16 without BOM (by its zero bytes), UTF-8, the legacy
/// encoding they look like, and Windows-1252 as the last resort.
pub fn decode(b: &[u8]) -> String {
    // Before UTF-16: a little-endian UTF-32 mark starts with UTF-16's.
    if let Some(text) = decode_utf32_bom(b) {
        return text;
    }
    if let Some(rest) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = b.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(rest, true);
    }
    if let Some(rest) = b.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(rest, false);
    }
    if let Some(le) = unmarked_utf16(b) {
        return utf16(b, le);
    }
    match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => legacy(b).unwrap_or_else(|| b.iter().map(|c| cp1252(*c)).collect()),
    }
}

/// A document with one paragraph per line.
pub fn import(bytes: &[u8]) -> Document {
    let text = decode(bytes);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\u{000C}')).collect();
    Document::from_text(&clean)
}

/// Import plain text on the supplied page; text files contain no page-size information.
pub fn import_on(bytes: &[u8], page: &doc4me_doc::section::SectionProps) -> Document {
    let mut doc = import(bytes);
    doc.last_section = page.clone();
    doc
}

fn blocks_text(blocks: &[FBlock], out: &mut Vec<String>, lists: &mut ListCounter, depth: usize) {
    for b in blocks {
        match b {
            FBlock::Para(p) => {
                let mut line = String::new();
                match p.list {
                    Some(li) => {
                        line.push_str(&"\t".repeat(li.level as usize));
                        line.push_str(&lists.label(li));
                        line.push('\t');
                    }
                    None => lists.reset(),
                }
                line.push_str(&p.shown_text().replace('\n', "\r\n").replace(['\u{000C}', '\u{000E}'], ""));
                out.push(line);
            }
            FBlock::Table(t) => {
                lists.reset();
                for row in &t.rows {
                    let cells: Vec<String> = row
                        .iter()
                        .map(|c| {
                            if depth > 8 {
                                return String::new();
                            }
                            let mut v = Vec::new();
                            blocks_text(&c.blocks, &mut v, &mut ListCounter::default(), depth + 1);
                            v.join(" ")
                        })
                        .collect();
                    out.push(cells.join("\t"));
                }
            }
        }
    }
}

/// UTF-8 text, CRLF line ends.
pub fn export(doc: &Document) -> Vec<u8> {
    let flow = from_doc(doc);
    let mut lines = Vec::new();
    blocks_text(&flow.blocks, &mut lines, &mut ListCounter::default(), 0);
    lines.join("\r\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_encodings_are_recognised() {
        let thai = "ชื่อ,ที่อยู่\nสมชาย ใจดี,กรุงเทพมหานคร\nสมหญิง รักเรียน,เชียงใหม่\n";
        let (tis, _, bad) = encoding_rs::WINDOWS_874.encode(thai);
        assert!(!bad);
        assert_eq!(decode(&tis), thai);
        assert_eq!(decode_as(&tis, "TIS-620").as_deref(), Some(thai));
        for (enc, text) in [
            (encoding_rs::GBK, "姓名,城市\n王小明,北京市海淀区中关村大街\n李华,上海市浦东新区世纪大道\n"),
            (encoding_rs::SHIFT_JIS, "氏名,住所\n山田太郎,東京都千代田区\n鈴木花子,大阪府大阪市\n"),
        ] {
            let (b, _, _) = enc.encode(text);
            assert_eq!(decode(&b), text, "{}", enc.name());
        }
        assert!(decode_as(&tis, "klingon").is_none());
    }

    #[test]
    fn western_text_stays_windows_1252() {
        assert_eq!(decode(b"caf\xe9 \x93ok\x94"), "café \u{201C}ok\u{201D}");
        let (b, _, _) = encoding_rs::WINDOWS_1252.encode("Müller, Straße, façade, naïve, déjà vu, señor, coöperate, Ærø");
        assert_eq!(decode(&b), "Müller, Straße, façade, naïve, déjà vu, señor, coöperate, Ærø");
        // Nothing here panics or loses the file.
        for n in 0..=255u8 {
            let _ = decode(&[n; 9]);
        }
    }
}
