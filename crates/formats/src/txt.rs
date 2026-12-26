//! Plain text: UTF-8 (with or without BOM), UTF-16 LE/BE (BOM or sniffed), else the legacy encoding the
//! bytes look like (Thai, Chinese, Japanese, Korean, Windows code pages…), Windows-1252 when
//! nothing fits better.
//! Export writes UTF-8 with CRLF line ends; list paragraphs get their label and a tab, table
//! cells are separated by tabs; footnotes and endnotes follow the text as `[mark] note`.

use craft_flow::{FBlock, FlowOpts, Fmt, Inline, ListCounter, from_doc_with, part_flow};
use doc4me_doc::{Document, Paragraph, para_block};

pub use doc4me_doc::encoding::cp1252;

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

/// A document with one paragraph per line, with vertical tabs as manual line breaks.
pub fn import(bytes: &[u8]) -> Document {
    let text = decode(bytes);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let clean: String = text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\u{000B}' | '\u{000C}' | '\u{000E}')).collect();
    let mut doc = Document::new();
    doc.body = clean
        .split('\n')
        .map(|line| {
            let paragraph = if line.contains('\u{000B}') {
                Paragraph::with_text(&line.replace('\u{000B}', "\n"), Default::default())
            } else {
                Paragraph::with_text(line, Default::default())
            };
            para_block(paragraph)
        })
        .collect();
    doc
}

/// [`import`] onto `page`: plain text gives no page size.
pub fn import_on(bytes: &[u8], page: &doc4me_doc::SectionProps) -> Document {
    let mut doc = import(bytes);
    doc.last_section = page.clone();
    doc
}

/// `starts` (body level only) says which of `blocks` begin a paragraph of the document rather
/// than continue one after a page break inside it.
fn blocks_text(blocks: &[FBlock], starts: &[bool], out: &mut Vec<String>, lists: &mut ListCounter, depth: usize) {
    for (i, b) in blocks.iter().enumerate() {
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
                let text = p.shown_text();
                if depth == 0 {
                    // A column break stays the U+000E `import` reads as one.
                    line.push_str(&text.replace('\n', "\r\n").replace('\u{000C}', ""));
                    // A page break is the form feed `import` reads as one. One inside a paragraph
                    // stays inside its line, so the paragraph it split comes back whole; one
                    // between paragraphs starts the next line, keeping them apart.
                    if p.page_break {
                        line.insert(0, '\u{000C}');
                        if !starts.get(i).copied().unwrap_or(true)
                            && let Some(prev) = out.last_mut()
                        {
                            prev.push_str(&line);
                            continue;
                        }
                    }
                } else {
                    line.push_str(&text.replace('\u{000C}', ""));
                }
                out.push(line);
            }
            FBlock::Table(t) => {
                lists.reset();
                let cols = t.cols();
                for row in &t.rows {
                    let mut cells: Vec<String> = Vec::new();
                    for c in row {
                        if c.covered || depth > 8 {
                            cells.push(String::new());
                        } else {
                            let mut parts = Vec::new();
                            blocks_text(&c.blocks, &[], &mut parts, &mut ListCounter::default(), depth + 1);
                            parts.retain(|part| !part.is_empty());
                            // Flatten structural separators while preserving spaces typed in the cell.
                            cells.push(
                                parts
                                    .join(" ")
                                    .replace("\r\n", " ")
                                    .replace(['\t', '\r', '\n', '\u{000B}', '\u{000E}', '\u{0085}', '\u{2028}', '\u{2029}'], " "),
                            );
                        }
                        for _ in 1..c.colspan.clamp(1, 63) {
                            cells.push(String::new());
                        }
                    }
                    cells.resize(cols, String::new());
                    out.push(cells.join("\t"));
                }
            }
        }
    }
}

/// A note's text on one line: its paragraphs and cells apart by a space.
fn note_text(blocks: &[FBlock]) -> String {
    let mut lines = Vec::new();
    blocks_text(blocks, &[], &mut lines, &mut ListCounter::default(), 1);
    let text = lines.join(" ").replace('\u{000E}', " ");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Puts the mark of each note reference in the text as `[mark]` and adds its `[mark] note` line to
/// `notes`. Footnotes and endnotes share one numbering, so no two automatic marks are the same; a
/// custom mark takes a number too, as in the layout.
fn mark_notes(blocks: &mut [FBlock], notes: &mut Vec<String>) {
    for b in blocks {
        match b {
            FBlock::Para(p) => {
                for i in &mut p.inlines {
                    if let Inline::Note { custom, blocks, .. } = i {
                        // A reference whose note isn't in the document (a copied fragment has only
                        // the body) has no text to show: it leaves no mark and no note.
                        let mark = if blocks.is_empty() {
                            String::new()
                        } else {
                            let mark = if custom.is_empty() { format!("[{}]", notes.len() + 1) } else { format!("[{custom}]") };
                            notes.push(format!("{mark} {}", note_text(blocks)));
                            mark
                        };
                        *i = Inline::Text(mark, Fmt::default());
                    }
                }
            }
            FBlock::Table(t) => {
                for c in t.rows.iter_mut().flatten().filter(|c| !c.covered) {
                    mark_notes(&mut c.blocks, notes);
                }
            }
        }
    }
}

/// UTF-8 text, CRLF line ends; a page break is a form feed and a column break U+000E. The notes
/// follow the text after an empty line.
pub fn export(doc: &Document) -> Vec<u8> {
    let Ok(shared) = crate::shared::to_shared(doc) else {
        // Not expected; the text alone is better than an empty file.
        return doc.plain_text(doc4me_doc::StoryRef::Body).replace('\n', "\r\n").into_bytes();
    };
    let opts = FlowOpts { notes: true, ..Default::default() };
    let mut flow = from_doc_with(&shared, opts);
    // The flow splits a paragraph at each page break inside it, the same as two paragraphs with a
    // break starting the second: which flow paragraphs start one of the document's tells them apart.
    let starts: Vec<bool> = shared
        .body
        .iter()
        .flat_map(|b| {
            let pieces = match &**b {
                craft_wordmodel::Block::Para(_) => part_flow(&shared, &vec![b.clone()], opts).len().max(1),
                craft_wordmodel::Block::Table(_) => 1,
            };
            std::iter::once(true).chain(std::iter::repeat_n(false, pieces - 1))
        })
        .collect();
    let starts = if starts.len() == flow.blocks.len() { starts } else { Vec::new() };
    let mut notes = Vec::new();
    mark_notes(&mut flow.blocks, &mut notes);
    let mut lines = Vec::new();
    blocks_text(&flow.blocks, &starts, &mut lines, &mut ListCounter::default(), 0);
    if !notes.is_empty() {
        lines.push(String::new());
        lines.extend(notes);
    }
    lines.join("\r\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use craft_flow::{Cell, Para};
    use doc4me_doc::para::{COLUMN_BREAK, LINE_BREAK, PAGE_BREAK};
    use doc4me_doc::{Block, CharProps, Paragraph, SectionProps, Table, para_block};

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

    #[test]
    fn utf32_marks_one_incomplete_trailing_unit() {
        for (bom, label, scalar) in [(UTF32_LE_BOM, "utf-32le", 0x1f30d_u32.to_le_bytes()), (UTF32_BE_BOM, "utf-32be", 0x1f30d_u32.to_be_bytes())] {
            let bytes = [bom, &scalar].concat();
            assert_eq!(decode(&bytes), "🌍");
            for len in 1..=3 {
                let truncated = [bytes.as_slice(), &scalar[..len]].concat();
                assert_eq!(decode(&truncated), "🌍�");
                assert_eq!(decode_as(&truncated[4..], label).as_deref(), Some("🌍�"));
            }
        }
    }

    #[test]
    fn test_utf32_bom_decode_and_sniffing() {
        let mut u32le = vec![0xFF, 0xFE, 0x00, 0x00];
        for c in "Hello 🦀".chars() {
            u32le.extend((c as u32).to_le_bytes());
        }
        assert!(is_text(&u32le));
        assert_eq!(decode(&u32le), "Hello 🦀");
        assert_eq!(decode_as(&u32le, "utf-32"), Some("Hello 🦀".into()));
        assert_eq!(decode_as(&u32le, "utf-32le"), Some("Hello 🦀".into()));
        assert_eq!(decode_as(&u32le[4..], "utf-32"), Some("Hello 🦀".into()));

        let mut u32be = vec![0x00, 0x00, 0xFE, 0xFF];
        for c in "World 🌍".chars() {
            u32be.extend((c as u32).to_be_bytes());
        }
        assert!(is_text(&u32be));
        assert_eq!(decode(&u32be), "World 🌍");
        assert_eq!(decode_as(&u32be, "utf-32"), Some("World 🌍".into()));
        assert_eq!(decode_as(&u32be, "utf-32be"), Some("World 🌍".into()));
    }

    #[test]
    fn test_import_preserves_soft_breaks() {
        let page = SectionProps { page_w: 432.0, ..Default::default() };
        let doc = import_on(b"A\x0BB\nC\x0CD\x0EE\r\nF", &page);
        let first = format!("A{LINE_BREAK}B");
        let second = format!("C{PAGE_BREAK}D{COLUMN_BREAK}E");
        assert_eq!(doc.body.len(), 3);
        assert_eq!(doc.body[0].as_para().map(|p| p.text.as_str()), Some(first.as_str()));
        assert_eq!(doc.body[1].as_para().map(|p| p.text.as_str()), Some(second.as_str()));
        assert_eq!(doc.body[2].as_para().map(|p| p.text.as_str()), Some("F"));
        assert_eq!(doc.last_section, page);
    }

    /// A page break was saved as a paragraph end and a column break was dropped, so a
    /// .txt opened and saved lost both breaks.
    #[test]
    fn page_and_column_breaks_survive_a_plain_text_save_and_reopen() {
        let doc = import(b"A\x0CB\nC\x0ED\nE");
        let reopened = import(&export(&doc));
        let texts = |d: &Document| d.body.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>();
        assert_eq!(texts(&reopened), texts(&doc));
    }

    /// A form feed starting a line is a page break between two paragraphs: saved, it stays on
    /// its own line rather than joining the paragraph before it.
    #[test]
    fn a_page_break_between_paragraphs_keeps_them_apart_on_save() {
        let doc = import(b"A\n\x0CB");
        let reopened = import(&export(&doc));
        let texts = |d: &Document| d.body.iter().filter_map(|b| b.as_para().map(|p| p.text.clone())).collect::<Vec<_>>();
        assert_eq!(texts(&reopened), texts(&doc));
    }

    #[test]
    fn test_txt_export_preserves_spaces_inside_table_cells() {
        let paragraph = |text| para_block(Paragraph::with_text(text, CharProps::default()));
        let mut table = Table::new(2, 2, 200.0);
        table.rows[0].cells[0].blocks = vec![paragraph("  A\u{00A0}B  C\tD\nE\u{000E}F"), paragraph("G\u{2009}H  ")];
        table.rows[0].cells[1].blocks = vec![paragraph("Right")];
        table.rows[1].cells[1].blocks = vec![paragraph("Last")];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];

        assert_eq!(export(&doc), "  A\u{00A0}B  C D E F G\u{2009}H  \tRight\r\n\tLast".as_bytes());
    }

    #[test]
    fn txt_table_export_flattens_record_separators_without_adding_spaces_for_empty_paragraphs() {
        let paragraph = |text| para_block(Paragraph::with_text(text, CharProps::default()));
        let mut nested = Table::new(1, 2, 40.0);
        nested.rows[0].cells[0].blocks = vec![paragraph("p")];
        nested.rows[0].cells[1].blocks = vec![paragraph("q")];
        let mut table = Table::new(2, 3, 200.0);
        table.rows[0].cells[0].blocks = vec![paragraph("A"), paragraph(""), paragraph("B"), paragraph("")];
        table.rows[0].cells[1].blocks = vec![paragraph("X"), std::sync::Arc::new(Block::Table(nested)), paragraph("")];
        table.rows[0].cells[2].blocks = vec![paragraph("  C\u{00A0}D  E\u{0085}F\u{2028}G\u{2029}H\tI\nJ\u{000E}K  ")];
        table.rows[1].cells[1].blocks = vec![paragraph("L"), paragraph("  "), paragraph("R")];
        table.rows[1].cells[2].blocks = vec![paragraph("End")];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];

        assert_eq!(export(&doc), "A B\tX p q\t  C\u{00A0}D  E F G H I J K  \r\n\tL    R\tEnd".as_bytes());
    }

    #[test]
    fn test_table_export_colspan_covered_and_newline_cleaning() {
        let mut t = craft_flow::FTable::default();
        let mut c1 = Cell { colspan: 2, ..Default::default() };
        let mut p1 = Para::default();
        p1.push_text("Merged\r\nHeader\tItem\rWith\u{000B}Breaks", &Fmt::default());
        c1.blocks.push(FBlock::Para(p1));

        let mut c2 = Cell::default();
        let mut p2 = Para::default();
        p2.push_text("Col 3", &Fmt::default());
        c2.blocks.push(FBlock::Para(p2));

        let c3 = Cell { covered: true, ..Default::default() };

        let mut c4 = Cell::default();
        let mut p4 = Para::default();
        p4.push_text("Row 2 Col 2", &Fmt::default());
        c4.blocks.push(FBlock::Para(p4));

        let mut c5 = Cell::default();
        let mut p5 = Para::default();
        p5.push_text("Row 2 Col 3", &Fmt::default());
        c5.blocks.push(FBlock::Para(p5));

        t.rows.push(vec![c1, c2]);
        t.rows.push(vec![c3, c4, c5]);

        let mut out = Vec::new();
        let blocks = vec![FBlock::Table(t)];
        blocks_text(&blocks, &[], &mut out, &mut ListCounter::default(), 0);

        assert_eq!(out.len(), 2);
        // The second field pads the two-column span of the first cell.
        assert_eq!(out[0], "Merged Header Item With Breaks\t\tCol 3");
        // Row 2: Covered cell is empty -> "\tRow 2 Col 2\tRow 2 Col 3"
        assert_eq!(out[1], "\tRow 2 Col 2\tRow 2 Col 3");
    }
}
