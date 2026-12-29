//! Round trips through every format, malformed input and fuzzing.

use std::sync::Arc;

use doc4me_doc::para::InlineObject;
use doc4me_doc::{Align, Block, CharProps, Document, Paragraph, Table, para_block};

use crate::model::{self, FBlock, Kind};
use crate::{export, import};

/// A small PNG made with the image crate.
fn png() -> Vec<u8> {
    let img = image::RgbaImage::from_fn(8, 4, |x, _| image::Rgba([(x * 30) as u8, 80, 160, 255]));
    let mut buf = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png).unwrap();
    buf
}

/// Headings, formatted runs, a link, nested lists, a table, a quote, code and a picture.
fn sample() -> Document {
    let mut d = Document::new();
    d.core.title = "Sample Title".into();
    d.core.creator = "Ada Writer".into();
    let mut blocks = Vec::new();
    blocks.push(para_block(Paragraph::with_text("Main Heading", CharProps::default()).styled("Heading1")));
    let mut p = Paragraph::with_text("Plain ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "bold", &CharProps { bold: Some(true), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, " and ", &CharProps::default()).unwrap();
    let n = p.len();
    p.insert_text(n, "italic", &CharProps { italic: Some(true), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, " then ", &CharProps::default()).unwrap();
    let n = p.len();
    p.insert_text(n, "a link", &CharProps { link: Some("https://example.com/x".into()), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, ".", &CharProps::default()).unwrap();
    blocks.push(para_block(p));
    blocks.push(para_block(Paragraph::with_text("Second Level", CharProps::default()).styled("Heading2")));
    let bul = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    let num = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    for (t, nm, lvl) in [("first bullet", bul, 0u8), ("second bullet", bul, 0), ("nested bullet", bul, 1)] {
        let mut q = Paragraph::with_text(t, CharProps::default()).styled("ListParagraph");
        q.props.numbering = Some(doc4me_doc::props::NumRef { num: nm, level: lvl });
        blocks.push(para_block(q));
    }
    blocks.push(para_block(Paragraph::with_text("Between lists", CharProps::default())));
    for t in ["step one", "step two"] {
        let mut q = Paragraph::with_text(t, CharProps::default()).styled("ListParagraph");
        q.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        blocks.push(para_block(q));
    }
    let mut t = Table::new(2, 2, 400.0);
    for (r, c, s) in [(0, 0, "Name"), (0, 1, "Value"), (1, 0, "alpha"), (1, 1, "42")] {
        t.rows[r].cells[c].blocks = vec![para_block(Paragraph::with_text(s, CharProps::default()))];
    }
    blocks.push(Arc::new(Block::Table(t)));
    blocks.push(para_block(Paragraph::with_text("A wise quote", CharProps::default()).styled("Quote")));
    let mut c = Paragraph::with_text("Centered text", CharProps::default());
    c.props.align = Some(Align::Center);
    blocks.push(para_block(c));
    let key = d.add_media(png(), "png");
    let mut ip = Paragraph::with_text("Picture: ", CharProps::default());
    let n = ip.len();
    ip.insert_object(
        n,
        InlineObject::Image { media: key, w: 60.0, h: 30.0, alt: "tiny".into(), float: Default::default(), crop: [0.0; 4], ole: None, video: None },
        &CharProps::default(),
    )
    .unwrap();
    blocks.push(para_block(ip));
    blocks.push(para_block(Paragraph::with_text("The end", CharProps::default())));
    d.body = blocks;
    d
}

fn flat(doc: &Document) -> Vec<FBlock> {
    model::from_doc(doc).blocks
}

fn para_texts(doc: &Document) -> Vec<String> {
    fn walk(b: &[FBlock], out: &mut Vec<String>) {
        for x in b {
            match x {
                FBlock::Para(p) => {
                    let t = p.text();
                    if !t.trim().is_empty() {
                        out.push(t.trim().to_string());
                    }
                }
                FBlock::Table(t) => {
                    for r in &t.rows {
                        for c in r {
                            walk(&c.blocks, out);
                        }
                    }
                }
            }
        }
    }
    let mut v = Vec::new();
    walk(&flat(doc), &mut v);
    v
}

fn find_para<'a>(b: &'a [FBlock], text: &str) -> Option<&'a model::Para> {
    b.iter().find_map(|x| match x {
        FBlock::Para(p) if p.text().trim() == text => Some(p),
        _ => None,
    })
}

/// "Kerning for fonts" survives RTF and ODT: the size from which pairs are kerned (RTF `\kerning`,
/// half-points; ODF only says on or off) and an explicit "off".
#[test]
fn kerning_round_trips_through_rtf_and_odt() {
    let kern_of = |d: &Document, text: &str| {
        let blocks = flat(d);
        let p = blocks.iter().find_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).expect("a paragraph");
        p.inlines.iter().find_map(|i| if let model::Inline::Text(t, f) = i { t.contains(text).then_some(f.kern) } else { None }).expect("a span")
    };
    let mut d = Document::new();
    let mut p = Paragraph::with_text("plain ", CharProps::default());
    let n = p.len();
    p.insert_text(n, "kerned", &CharProps { kern: Some(12.0), ..Default::default() }).unwrap();
    let n = p.len();
    p.insert_text(n, " off", &CharProps { kern: Some(0.0), ..Default::default() }).unwrap();
    d.body = vec![para_block(p)];
    for (ext, kerned) in [("rtf", 12.0), ("odt", 1.0)] {
        let bytes = export(ext, &d).expect("handled").expect("export");
        let back = import(ext, &bytes).expect("handled").unwrap_or_else(|e| panic!("{ext}: {e}"));
        assert_eq!(kern_of(&back, "plain"), None, "{ext}: untouched text stays at the default");
        assert_eq!(kern_of(&back, "kerned"), Some(kerned), "{ext}");
        // An ODT whose default is no kerning says nothing about text that turns it off.
        assert_eq!(kern_of(&back, "off").unwrap_or(0.0), 0.0, "{ext}");
    }
}

fn check_round_trip(ext: &str, rich: bool) {
    let d = sample();
    let bytes = export(ext, &d).expect("handled").expect("export");
    let back = import(ext, &bytes).expect("handled").unwrap_or_else(|e| panic!("{ext}: {e}"));
    let texts = para_texts(&back);
    for want in [
        "Main Heading",
        "Second Level",
        "first bullet",
        "second bullet",
        "nested bullet",
        "step one",
        "step two",
        "Name",
        "Value",
        "alpha",
        "42",
        "A wise quote",
        "Centered text",
        "The end",
    ] {
        assert!(texts.iter().any(|t| if rich { t.ends_with(want) } else { t.contains(want) }), "{ext}: missing {want:?} in {texts:?}");
    }
    let joined = texts.join("\n");
    assert!(joined.contains("Plain bold and italic then a link."), "{ext}: {joined}");
    if !rich {
        return;
    }
    let b = flat(&back);
    assert_eq!(find_para(&b, "Main Heading").map(|p| p.kind), Some(Kind::Heading(1)), "{ext}");
    assert_eq!(find_para(&b, "Second Level").map(|p| p.kind), Some(Kind::Heading(2)), "{ext}");
    assert_eq!(find_para(&b, "A wise quote").map(|p| p.kind), Some(Kind::Quote), "{ext}");
    if ext != "md" {
        assert_eq!(find_para(&b, "Centered text").and_then(|p| p.align), Some(Align::Center), "{ext}");
    }
    let fb = find_para(&b, "first bullet").and_then(|p| p.list).expect("list");
    assert!(!fb.ordered && fb.level == 0, "{ext}");
    let nb = find_para(&b, "nested bullet").and_then(|p| p.list).expect("nested");
    assert_eq!(nb.level, 1, "{ext}");
    let s1 = find_para(&b, "step one").and_then(|p| p.list).expect("numbered");
    assert!(s1.ordered, "{ext}");
    assert!(find_para(&b, "Between lists").is_some_and(|p| p.list.is_none()), "{ext}");
    let body = find_para(&b, "Plain bold and italic then a link.").expect("para");
    let has = |t: &str, f: &dyn Fn(&model::Fmt) -> bool| body.inlines.iter().any(|i| matches!(i, model::Inline::Text(x, fm) if x == t && f(fm)));
    assert!(has("bold", &|f| f.bold && !f.italic), "{ext}: {:?}", body.inlines);
    assert!(has("italic", &|f| f.italic && !f.bold), "{ext}");
    assert!(has("a link", &|f| f.link.as_deref() == Some("https://example.com/x")), "{ext}: {:?}", body.inlines);
    let table = b.iter().find_map(|x| if let FBlock::Table(t) = x { Some(t) } else { None }).expect("table");
    assert_eq!(table.rows.len(), 2, "{ext}");
    assert_eq!(table.rows[1].iter().map(|c| c.text()).collect::<Vec<_>>(), vec!["alpha", "42"], "{ext}");
}

/// Two bullets directly followed by two numbered items.
fn bullets_then_numbers() -> Document {
    let mut d = Document::new();
    let bul = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    let num = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let mut blocks = Vec::new();
    for (t, nm) in [("dot one", bul), ("dot two", bul), ("num one", num), ("num two", num)] {
        let mut q = Paragraph::with_text(t, CharProps::default()).styled("ListParagraph");
        q.props.numbering = Some(doc4me_doc::props::NumRef { num: nm, level: 0 });
        blocks.push(para_block(q));
    }
    d.body = blocks;
    d
}

#[test]
fn numbered_list_after_bullets_keeps_its_kind() {
    let d = bullets_then_numbers();
    for ext in ["odt", "rtf"] {
        let bytes = export(ext, &d).expect("handled").expect("export");
        let back = import(ext, &bytes).expect("handled").expect("import");
        let b = flat(&back);
        let kind = |t: &str| find_para(&b, t).and_then(|p| p.list).map(|l| l.ordered);
        assert_eq!(kind("dot two"), Some(false), "{ext}");
        assert_eq!(kind("num one"), Some(true), "{ext}");
        assert_eq!(kind("num two"), Some(true), "{ext}");
    }
    let md = String::from_utf8(export("md", &d).expect("handled").expect("export")).unwrap();
    assert!(md.contains("1. num one") && md.contains("2. num two"), "{md}");
}

#[test]
fn markdown_list_items_that_start_like_blocks_keep_their_text() {
    for text in ["---", "--", "1. Intro", "# Agenda", "ordinary item"] {
        let mut d = Document::new();
        let bul = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
        let mut p = Paragraph::with_text(text, CharProps::default()).styled("ListParagraph");
        p.props.numbering = Some(doc4me_doc::props::NumRef { num: bul, level: 0 });
        d.body = vec![para_block(p)];
        let bytes = export("md", &d).unwrap().unwrap();
        let blocks = flat(&import("md", &bytes).unwrap().unwrap());
        let [FBlock::Para(p)] = blocks.as_slice() else { panic!("{text}: {}", String::from_utf8_lossy(&bytes)) };
        assert_eq!((p.text().as_str(), p.kind, p.list), (text, Kind::Normal, Some(model::ListInfo { ordered: false, level: 0 })));
    }
}

#[test]
fn markdown_round_trip() {
    check_round_trip("md", true);
}

/// A code line of backticks must not be mistaken for the closing fence when the file comes
/// back: the writer's fence has to be one backtick longer than any content line.
#[test]
fn markdown_code_fence_outgrows_its_content() {
    let line = "`".repeat(100);
    let doc = import("md", format!("    {line}\n").as_bytes()).unwrap().unwrap();
    assert_eq!(doc.plain_text(Default::default()).trim(), line);
    let out = export("md", &doc).unwrap().unwrap();
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains(&"`".repeat(101)), "the fence is longer than the content: {text}");
    let back = import("md", text.as_bytes()).unwrap().unwrap();
    assert_eq!(back.plain_text(Default::default()).trim(), line, "the code line survives a round trip");
}

#[test]
fn html_round_trip() {
    check_round_trip("html", true);
    let html = String::from_utf8(export("html", &sample()).unwrap().unwrap()).unwrap();
    assert!(html.contains("data:image/png;base64,"));
    let back = import("html", html.as_bytes()).unwrap().unwrap();
    assert_eq!(back.media.len(), 1, "picture survives");
    assert_eq!(back.core.title, "Sample Title");
}

#[test]
fn html_mark_round_trips_separately_from_background_shading() {
    use doc4me_doc::props::Highlight;
    let src = br#"<p><span style="background-color:#123456"><mark>both</mark></span><span style="background-color:#123456">background</span><mark style="background-color:#00ff00">green</mark></p>"#;
    let doc = import("html", src).unwrap().unwrap();
    let properties = |doc: &Document| doc.body[0].as_para().unwrap().run_ranges().map(|(_, c)| (c.highlight, c.shading)).collect::<Vec<_>>();
    let original = properties(&doc);
    assert_eq!(original[0].0, Some(Highlight::Yellow));
    assert_eq!(original[1].0, None);
    assert!(original[0].1.is_some());
    assert_eq!(original[1].1, original[0].1);
    assert_eq!(original[2], (Some(Highlight::BrightGreen), None));
    let html = export("html", &doc).unwrap().unwrap();
    assert!(std::str::from_utf8(&html).unwrap().contains("<mark>"));
    assert_eq!(properties(&import("html", &html).unwrap().unwrap()), original);
}

#[test]
fn rtf_round_trip() {
    check_round_trip("rtf", true);
    let back = import("rtf", &export("rtf", &sample()).unwrap().unwrap()).unwrap().unwrap();
    assert_eq!(back.media.len(), 1, "picture survives");
    assert_eq!(back.core.title, "Sample Title");
    assert_eq!(back.core.creator, "Ada Writer");
}

#[test]
fn odt_round_trip() {
    check_round_trip("odt", true);
    let bytes = export("odt", &sample()).unwrap().unwrap();
    assert!(bytes.starts_with(b"PK"));
    assert_eq!(bytes.get(30..38), Some(&b"mimetype"[..]), "mimetype is the first entry");
    let back = import("odt", &bytes).unwrap().unwrap();
    assert_eq!(back.media.len(), 1, "picture survives");
    assert_eq!(back.core.title, "Sample Title");
    assert_eq!(back.core.creator, "Ada Writer");
}

#[test]
fn latex_round_trip() {
    check_round_trip("tex", true);
    let tex = String::from_utf8(export("tex", &sample()).unwrap().unwrap()).unwrap();
    assert!(tex.starts_with("% Written by Doc4Me") && tex.contains("\\documentclass{article}"), "{tex}");
    assert!(tex.contains("\\section*{Main Heading}") && tex.contains("\\subsection*{Second Level}"), "{tex}");
    assert!(tex.contains("\\textbf{bold}") && tex.contains("\\textit{italic}"), "{tex}");
    assert!(tex.contains("\\href{https://example.com/x}{a link}"), "{tex}");
    assert!(tex.contains("\\begin{itemize}") && tex.contains("\\begin{enumerate}") && tex.contains("\\begin{quote}"), "{tex}");
    assert!(tex.contains("\\begin{tabular}") && tex.contains("\\begin{center}"), "{tex}");
    assert!(tex.contains("\\textit{[Picture: tiny]}"), "pictures leave their alternative text: {tex}");
    assert!(tex.contains("pdftitle={Sample Title}") && tex.contains("pdfauthor={Ada Writer}"), "{tex}");
    assert!(tex.trim_end().ends_with("\\end{document}"));
    // Exported LaTeX parses back to the same metadata.
    let back = import("tex", tex.as_bytes()).unwrap().unwrap();
    assert_eq!(back.core.title, "", "pdftitle isn't \\title");
    for ext in ["tex", "latex", "ltx", ".TEX"] {
        assert!(import(ext, b"x").is_some() && export(ext, &Document::new()).is_some(), "{ext}");
    }
}

#[test]
fn page_break_char_splits_paragraph() {
    let mut d = Document::new();
    d.body = vec![para_block(Paragraph::with_text("num two\u{c}Page two", CharProps::default()))];
    let b = flat(&d);
    assert!(matches!(&b[..], [FBlock::Para(a), FBlock::Para(c)] if a.text() == "num two" && !a.page_break && c.text() == "Page two" && c.page_break));
    let txt = String::from_utf8(export("txt", &d).unwrap().unwrap()).unwrap();
    assert!(!txt.contains("twoPage"), "{txt:?}");
    let odt = import("odt", &export("odt", &d).unwrap().unwrap()).unwrap().unwrap();
    let b = flat(&odt);
    assert!(b.iter().any(|x| matches!(x, FBlock::Para(p) if p.text().trim() == "Page two" && p.page_break)));
}

#[test]
fn txt_round_trip() {
    check_round_trip("txt", false);
    let d = import("txt", "a\r\nb\nc".as_bytes()).unwrap().unwrap();
    assert_eq!(d.plain_text(doc4me_doc::StoryRef::Body), "a\nb\nc");
    // UTF-16 LE with BOM, UTF-16 without BOM, Windows-1252.
    let mut u16le = vec![0xFF, 0xFE];
    for u in "héllo".encode_utf16() {
        u16le.extend(u.to_le_bytes());
    }
    assert_eq!(import("txt", &u16le).unwrap().unwrap().plain_text(Default::default()), "héllo");
    let raw: Vec<u8> = "hello world".encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    assert_eq!(import("txt", &raw).unwrap().unwrap().plain_text(Default::default()), "hello world");
    assert_eq!(import("txt", &[0x63, 0x61, 0x66, 0xE9, 0x80]).unwrap().unwrap().plain_text(Default::default()), "café€");
}

/// #569: a file with an extension we don't know opens as text when it is text (a playlist), and
/// a binary file is told apart.
#[test]
fn text_sniffing() {
    use crate::txt::is_text;
    assert!(is_text(b""));
    assert!(is_text(b"#EXTM3U\r\n#EXTINF:123,Artist - Title\r\nC:\\Music\\song.mp3\r\n"));
    assert!(is_text("#EXTM3U\n#EXTINF:-1,Мелодия — ünïcødé\nhttp://x/y.mp3\n".as_bytes()));
    assert!(is_text(&[0x23, 0x45, 0x58, 0x54, 0xE9, 0x0D, 0x0A, 0x1A])); // Windows-1252, DOS ^Z
    assert!(is_text(&[0xEF, 0xBB, 0xBF, b'a']));
    let u16le: Vec<u8> = "#EXTM3U\r\n".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    assert!(is_text(&u16le));
    assert!(!is_text(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"));
    assert!(!is_text(b"PK\x03\x04\x14\0\x06\0"));
    assert!(!is_text(b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n"));
    assert!(!is_text(&[0x7F, b'E', b'L', b'F', 2, 1, 1, 3, 4, 5, 6, 7, 8]));
    // Odd-length bytes with zeros mixed in: binary, not UTF-16.
    assert!(!is_text(&[1, 0, 2, 0, 3]));
}

#[test]
fn dispatch_unknown() {
    assert!(import("xyz", b"").is_none());
    assert!(export("docx", &Document::new()).is_none());
    assert!(import(".MD", b"# x").is_some());
}

#[test]
fn rtf_merged_cells_and_lists() {
    let mut d = Document::new();
    let mut t = Table::new(3, 2, 300.0);
    t.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("tall", CharProps::default()))];
    t.rows[0].cells[0].props.vmerge = doc4me_doc::props::VMerge::Restart;
    t.rows[1].cells[0].props.vmerge = doc4me_doc::props::VMerge::Continue;
    d.body = vec![Arc::new(Block::Table(t))];
    d.ensure_nonempty();
    for ext in ["rtf", "html", "odt"] {
        let back = import(ext, &export(ext, &d).unwrap().unwrap()).unwrap().unwrap();
        let Some(Block::Table(bt)) = back.body.first().map(|b| &**b) else { panic!("{ext}: no table") };
        assert_eq!(bt.rows.len(), 3, "{ext}");
        assert_eq!(bt.rows[0].cells[0].props.vmerge, doc4me_doc::props::VMerge::Restart, "{ext}");
        assert_eq!(bt.rows[1].cells[0].props.vmerge, doc4me_doc::props::VMerge::Continue, "{ext}");
    }
}

#[test]
fn markdown_text_shapes() {
    let md = String::from_utf8(export("md", &sample()).unwrap().unwrap()).unwrap();
    assert!(md.contains("# Main Heading"));
    assert!(md.contains("**bold**") && md.contains("*italic*"));
    assert!(md.contains("[a link](https://example.com/x)"));
    assert!(md.contains("- first bullet") && md.contains("    - nested bullet") && md.contains("1. step one"));
    assert!(md.contains("| Name | Value |"));
    assert!(md.contains("> A wise quote"));
    assert!(md.contains("![tiny]("));
}

#[test]
fn code_blocks_and_rules() {
    let d = import("md", b"```\nfn main() {}\n  indented\n```\n\n***\n\nafter").unwrap().unwrap();
    let b = flat(&d);
    assert!(matches!(&b[0], FBlock::Para(p) if p.kind == Kind::Code && p.text() == "fn main() {}"));
    assert!(matches!(&b[1], FBlock::Para(p) if p.kind == Kind::Code && p.text() == "  indented"));
    assert!(matches!(&b[2], FBlock::Para(p) if p.kind == Kind::Rule));
    for ext in ["md", "html", "rtf", "odt", "tex"] {
        let back = import(ext, &export(ext, &d).unwrap().unwrap()).unwrap().unwrap();
        let bb = flat(&back);
        assert!(bb.iter().any(|x| matches!(x, FBlock::Para(p) if p.kind == Kind::Code && p.text() == "  indented")), "{ext}: {bb:?}");
        assert!(bb.iter().any(|x| matches!(x, FBlock::Para(p) if p.kind == Kind::Rule)), "{ext}: {bb:?}");
    }
}

#[test]
fn deep_nesting_is_bounded() {
    let html = "<div><table><tr><td>".repeat(5000) + "x";
    let d = import("html", html.as_bytes()).unwrap().unwrap();
    assert!(d.plain_text(Default::default()).contains('x'));
    let rtf = format!("{{\\rtf1 {}x{}}}", "{\\b ".repeat(100_000), "}".repeat(100_000));
    let d = import("rtf", rtf.as_bytes()).unwrap().unwrap();
    assert!(d.plain_text(Default::default()).contains('x'));
    let md = ">".repeat(10_000) + " deep";
    assert!(import("md", md.as_bytes()).unwrap().is_ok());
    let md = (0..200).map(|i| format!("{}- item", "  ".repeat(i))).collect::<Vec<_>>().join("\n");
    assert!(import("md", md.as_bytes()).unwrap().is_ok());
    let md = "[".repeat(5000) + &"](x)".repeat(5000);
    assert!(import("md", md.as_bytes()).unwrap().is_ok());
    let md = "*a ".repeat(20_000);
    assert!(import("md", md.as_bytes()).unwrap().is_ok());
    let tex = "{\\textbf{".repeat(50_000) + "x";
    assert!(import("tex", tex.as_bytes()).unwrap().unwrap().plain_text(Default::default()).contains('x'));
    let tex = "\\begin{itemize}\\item ".repeat(10_000) + "deep";
    assert!(import("tex", tex.as_bytes()).unwrap().unwrap().plain_text(Default::default()).contains("deep"));
    let tex = "\\begin{tabular}{l}".repeat(2_000) + "cell";
    assert!(import("tex", tex.as_bytes()).unwrap().is_ok());
    let tex = format!("${}x{}$", "\\frac{".repeat(10_000), "}".repeat(10_000));
    assert!(import("tex", tex.as_bytes()).unwrap().is_ok());
    // `*{n}{…}` column specs: nested 100k deep (the repeat recursed without a limit and overflowed
    // the stack), and repeats multiplying past what a table holds (64^30 columns).
    let tex = format!("\\begin{{tabular}}{{{}l{}}}x\\end{{tabular}}", "*{1}{".repeat(100_000), "}".repeat(100_000));
    assert!(import("tex", tex.as_bytes()).unwrap().unwrap().plain_text(Default::default()).contains('x'));
    let tex = format!("\\begin{{tabular}}{{{}p{{1cm}}{}}}x\\end{{tabular}}", "*{64}{".repeat(30), "}".repeat(30));
    assert!(import("tex", tex.as_bytes()).unwrap().unwrap().plain_text(Default::default()).contains('x'));
    // An equation of unmatched `(`: finding each group rescanned to the end of the input, so
    // exporting it was quadratic (50k took seconds; 200k would take minutes).
    let started = std::time::Instant::now();
    let latex = crate::latex::linear_to_latex(&"(".repeat(200_000));
    assert_eq!(latex.len(), 200_000);
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
    // Brackets that do match, nested 100k deep: each group was copied out before looking for
    // the `/` of a fraction, which was quadratic as well.
    let started = std::time::Instant::now();
    let nested = format!("{}x{}", "(".repeat(100_000), ")".repeat(100_000));
    assert_eq!(crate::latex::linear_to_latex(&nested).len(), 200_001);
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
    assert_eq!(crate::latex::linear_to_latex("(a)/(b)"), "\\frac{a}{b}");
    assert_eq!(crate::latex::linear_to_latex("((a)/(b))/(c)"), "\\frac{\\frac{a}{b}}{c}");
    // `\begin{` never closed: the name was looked for through the whole rest of the file.
    let started = std::time::Instant::now();
    let tex = "\\begin{".repeat(300_000);
    assert!(import("tex", tex.as_bytes()).unwrap().is_ok());
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
}

/// An equation inserted or edited in Doc4Me stores this crate's linear text, which writes a script
/// on a script as `〖a^b〗^c`. LaTeX export turns that into a TeX group; the brackets
/// themselves can't be set by the export's preamble.
#[test]
fn a_script_on_a_script_exports_as_a_tex_group() {
    use doc4me_doc::math::{MNode, MRun, ScriptKind, to_linear};
    let run = |t: &str| vec![MNode::Run(MRun::new(t))];
    let sup = |base, s| MNode::Script { kind: ScriptKind::Sup, base, sub: Vec::new(), sup: s };
    let linear = to_linear(&[sup(vec![sup(run("a"), run("b"))], run("c"))]);
    assert_eq!(crate::latex::linear_to_latex(&linear), "{a^b}^c", "{linear}");
    assert_eq!(crate::latex::linear_to_latex("√(〖x_i〗^2)+〖⊗〗_i"), "\\sqrt{{x_i}^2}+{\\otimes}_i");
    assert_eq!(crate::latex::linear_to_latex("a〗+〖b"), "a+b", "a half of a pair is not set");
    assert_eq!(crate::latex::linear_to_latex(&"〖".repeat(200_000)), "");
    // The same through a whole `.tex` export of a document holding that equation: the stored
    // linear text comes out as a TeX group, with no `〖`/`〗` left for pdflatex to stop on.
    let mut p = Paragraph::with_text("See ", CharProps::default());
    let n = p.len();
    p.insert_object(n, InlineObject::Equation { linear: linear.clone(), display: false, math: Default::default() }, &CharProps::default()).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    let tex = String::from_utf8(export("tex", &d).unwrap().unwrap()).unwrap();
    assert!(tex.contains("{a^b}^c") && !tex.contains('〖') && !tex.contains('〗'), "{tex}");
}

/// What a document says in an equation or a bookmark name is not written to the exported file as
/// TeX commands: compiling the export must not read files or run programs the document names.
#[test]
fn latex_export_carries_no_commands_from_the_document() {
    let tex = crate::latex::linear_to_latex("\\input secret.txt \\immediate\\write18\\bgroup id\\egroup \\csname x\\endcsname");
    for cmd in ["\\input", "\\immediate", "\\write", "\\bgroup", "\\egroup", "\\csname", "\\endcsname"] {
        assert!(!tex.contains(cmd), "{cmd} in {tex}");
    }
    assert!(tex.contains("\\backslash input"), "{tex}");
    // `^^5c` is how TeX spells a backslash: two carets never come out side by side.
    for linear in ["a^^5cinput secret.txt ", "a^^^^5cinput", "x^(^^5cinput)", "^^5cinput"] {
        assert!(!crate::latex::linear_to_latex(linear).contains("^^"), "{linear}");
    }
    let deep = format!("{}^^5cinput x{}", "x^(".repeat(40), ")".repeat(40));
    assert!(!crate::latex::linear_to_latex(&deep).contains("^^"));
    // Symbols, functions and font switches are still commands.
    assert_eq!(crate::latex::linear_to_latex("\\alpha+\\sin x+\\mathbb R"), "\\alpha+\\sin x+\\mathbb R");
    assert_eq!(crate::latex::linear_to_latex("x^2^3"), "x^2^3");
    // The same through a whole file, and for a bookmark name.
    let d = crate::latex::import("Text $\\input secret.txt $ and \\hypertarget{^^5cinput secret.txt ^^5c}{here}.".as_bytes());
    let out = String::from_utf8(export("tex", &d).unwrap().unwrap()).unwrap();
    assert!(!out.contains("\\input") && !out.contains("^^"), "{out}");
}

/// Many labels in a row, with or without spaces between, are read in linear time (looking back
/// past them for the last text made a megabyte of labels take tens of seconds), and labels
/// separated by text are all kept.
#[test]
fn latex_labels_in_a_row_are_read_in_linear_time() {
    let started = std::time::Instant::now();
    for src in ["\\label{a} ".repeat(100_000) + "x", "\\label{a}".repeat(100_000) + "x", "\\hypertarget{a}{} ".repeat(100_000)] {
        let d = crate::latex::import(src.as_bytes());
        assert!(d.body.len() <= 2);
    }
    assert!(started.elapsed() < std::time::Duration::from_secs(10), "{:?}", started.elapsed());
    let d = crate::latex::import("\\label{one}First \\label{two}second \\label{three}third.".as_bytes());
    let p = d.para_at(&doc4me_doc::Pos::body(0, 0)).unwrap();
    let names: Vec<&str> =
        p.objects.iter().filter_map(|o| if let doc4me_doc::InlineObject::BookmarkStart { name } = o { Some(name.as_str()) } else { None }).collect();
    assert_eq!(names, ["one", "two", "three"]);
    assert_eq!(d.plain_text(doc4me_doc::StoryRef::Body).replace('\u{FFFC}', ""), "First second third.");
}

#[test]
fn garbage_never_panics() {
    let mut seed = 0x2545_F491_4F6C_DD1Du64;
    for len in [0usize, 1, 7, 64, 513, 4096] {
        let bytes: Vec<u8> = (0..len)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed as u8
            })
            .collect();
        for ext in ["txt", "md", "html", "rtf", "odt", "tex"] {
            let _ = import(ext, &bytes);
        }
        let mut rtf = b"{\\rtf1".to_vec();
        rtf.extend(&bytes);
        let _ = import("rtf", &rtf);
        let mut odt = b"PK\x03\x04".to_vec();
        odt.extend(&bytes);
        let _ = import("odt", &odt);
    }
    // A zip that is not an ODF text document.
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    z.start_file("mimetype", zip::write::SimpleFileOptions::default()).unwrap();
    std::io::Write::write_all(&mut z, b"application/zip").unwrap();
    let bytes = z.finish().unwrap().into_inner();
    assert!(import("odt", &bytes).unwrap().is_err());
}

#[test]
fn hostile_rtf_bits() {
    for s in [
        &b"{\\rtf1 \\u-1? \\u99999999999? \\'zz \\bin999999999 }"[..],
        b"{\\rtf1{\\pict\\pngblip 89504e47zz}}",
        b"{\\rtf1\\trowd\\cellx-5 \\intbl a\\cell\\row\\row\\cell}",
        b"{\\rtf1 }}}}}}{{{{",
        b"{\\rtf1\\fs-99999 \\cf999 \\f-3 x\\par}",
    ] {
        let _ = import("rtf", s).unwrap();
    }
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig { cases: 128, ..Default::default() })]

    #[test]
    fn fuzz_markdown(s in "[ -~\\n\\t*_`#>|\\[\\]()!~-]{0,300}") {
        let d = import("md", s.as_bytes()).unwrap().unwrap();
        let _ = export("md", &d).unwrap().unwrap();
    }

    #[test]
    fn fuzz_html(s in "(<(/)?(p|b|i|ul|ol|li|table|tr|td|th|pre|blockquote|a href=x|img src=data:,|br|h2|span style='color:red')>|[a-z &;#<>\"'=]){0,120}") {
        let d = import("html", s.as_bytes()).unwrap().unwrap();
        let _ = export("html", &d).unwrap().unwrap();
    }

    #[test]
    fn fuzz_rtf(s in "(\\{|\\}|\\\\[a-z]{1,8}-?[0-9]{0,4} ?|\\\\'[0-9a-f]{2}|\\\\\\*|[a-z ;]){0,150}") {
        let src = format!("{{\\rtf1 {s}");
        let d = import("rtf", src.as_bytes()).unwrap().unwrap();
        let _ = export("rtf", &d).unwrap().unwrap();
    }

    #[test]
    fn fuzz_latex(s in "(\\\\(begin|end)\\{(itemize|tabular|verbatim|quote|center|x)\\}|\\\\[a-zA-Z]{1,8}\\*?|\\\\[^a-zA-Z]|[{}\\[\\]$&%~^_#]|\n\n|[a-z ]){0,150}") {
        let d = import("tex", s.as_bytes()).unwrap().unwrap();
        let _ = export("tex", &d).unwrap().unwrap();
    }

    #[test]
    fn latex_text_round_trips(words in proptest::collection::vec("[a-zA-Z0-9{}$&%#_~^\\\\<>|`'.!-]{1,8}", 1..8)) {
        let text = words.join(" ");
        let d = Document::from_text(&text);
        let tex = export("tex", &d).unwrap().unwrap();
        let back = import("tex", &tex).unwrap().unwrap();
        let got = back.plain_text(Default::default());
        proptest::prop_assert_eq!(got.trim(), text.trim(), "tex: {}", String::from_utf8_lossy(&tex));
    }

    #[test]
    fn markdown_text_round_trips(words in proptest::collection::vec("[a-zA-Z0-9*_`\\[\\]<>#.!-]{1,8}", 1..8)) {
        let text = words.join(" ");
        let d = Document::from_text(&text);
        let md = export("md", &d).unwrap().unwrap();
        let back = import("md", &md).unwrap().unwrap();
        let got = back.plain_text(Default::default());
        proptest::prop_assert_eq!(got.trim(), text.trim(), "md: {}", String::from_utf8_lossy(&md));
    }
}

#[test]
fn html_img_sources_go_through_the_loader() {
    // Issue #98: an `img` named by a relative path was dropped, leaving only its alt text.
    let html = r#"<p><img src="logo.png" alt="Sample Logo" width="120" height="40"></p><p><img src="gone.png" alt="Missing"></p><p>Text after.</p>"#;
    let pic = png();
    let seen = std::cell::RefCell::new(Vec::new());
    let d = crate::html::import_with(html, &|src| {
        seen.borrow_mut().push(src.to_string());
        (src == "logo.png").then(|| std::sync::Arc::new(pic.clone()))
    });
    assert_eq!(*seen.borrow(), ["logo.png", "gone.png"]);
    assert_eq!(d.media.len(), 1);
    let text = d.plain_text(doc4me_doc::StoryRef::Body);
    assert!(text.contains("Missing") && !text.contains("Sample Logo"), "{text:?}");
    // Without a loader only data: URIs load.
    assert!(import("html", html.as_bytes()).unwrap().unwrap().media.is_empty());
}

#[test]
fn chart_alt_text_is_an_image_alt_never_body_text() {
    let mut p = Paragraph::with_text("See below", CharProps::default());
    let chart = InlineObject::Graphic { w: 100.0, h: 50.0, alt: "Sales".into(), float: Default::default(), graphic: Arc::new(Default::default()) };
    p.insert_object(4, chart, &CharProps::default()).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];
    let text = |ext: &str| String::from_utf8(export(ext, &d).unwrap().unwrap()).unwrap();
    assert!(text("html").contains(r#"<img alt="Sales">"#), "{}", text("html"));
    assert!(text("md").contains("![Sales]()"), "{}", text("md"));
    for ext in ["txt", "rtf", "tex"] {
        assert!(!text(ext).contains("Sales"), "{ext}: {}", text(ext));
    }
    assert_eq!(para_texts(&d), ["See below"]);
}

/// Hostile Markdown and HTML that rescanned the rest of the text from every `[`, `![`, `<` or `&`
/// took quadratic time: a few hundred KB froze the importer for tens of seconds.
#[test]
fn hostile_importer_input_takes_linear_time() {
    use std::time::{Duration, Instant};
    let cases: [(&str, String); 5] = [
        ("md", "*[".repeat(50_000)),
        ("md", "![a](b".repeat(100_000)),
        ("md", "[a](".repeat(100_000)),
        ("md", "<a".repeat(200_000)),
        ("html", "&#".repeat(500_000)),
    ];
    for (ext, text) in cases {
        let t = Instant::now();
        let d = import(ext, text.as_bytes()).unwrap().unwrap();
        let _ = d.plain_text(Default::default());
        assert!(t.elapsed() < Duration::from_secs(5), "{ext} {:?}... took {:?}", &text[..8], t.elapsed());
    }
}

/// Backtick runs that never close, each a different length, sent every code span and every link
/// bracket scan over them looking for a closing run through the rest of the text: superlinear
/// time on hostile Markdown.
#[test]
fn unmatched_backtick_runs_take_linear_time() {
    use std::time::{Duration, Instant};
    // Runs of 1, 2, … 2000 backticks (2 MB), none of them closed.
    let runs = (1..=2000).map(|n| "`".repeat(n)).collect::<Vec<_>>().join(" ");
    let cases = [runs.clone(), format!("{}{runs}{}", "[".repeat(8), "]".repeat(8)), format!("[{runs}")];
    for text in cases {
        let t = Instant::now();
        let d = import("md", text.as_bytes()).unwrap().unwrap();
        let plain = d.plain_text(Default::default());
        let elapsed = t.elapsed();
        eprintln!("{:?}... took {elapsed:?}", &text[..4]);
        assert!(elapsed < Duration::from_secs(5), "{:?}... took {elapsed:?}", &text[..4]);
        assert_eq!(plain.matches('`').count(), text.matches('`').count(), "every backtick stays text");
    }
}

/// Code spans and brackets around backticks read as before the backtick runs were indexed.
#[test]
fn code_spans_and_links_around_backticks_read_as_before() {
    // An escaped backtick before a span, a span holding a shorter run, a run nothing closes, a `]`
    // inside a code span in link text, and link text with a backtick that nothing closes.
    let flow = crate::markdown::parse("\\``e` `` a ` b `` then ``` and `c` [x `]` y](http://a.org) [p ` q](http://b.org) ``f");
    let FBlock::Para(p) = &flow.blocks[0] else { panic!("{:?}", flow.blocks) };
    let spans: Vec<(String, bool, Option<String>)> = p
        .inlines
        .iter()
        .filter_map(|i| if let model::Inline::Text(t, f) = i { Some((t.clone(), f.code, f.link.as_deref().map(str::to_string))) } else { None })
        .collect();
    let code: Vec<&str> = spans.iter().filter(|s| s.1).map(|s| s.0.as_str()).collect();
    assert_eq!(code, ["e", "a ` b", "c", "]"], "{spans:?}");
    let linked = |url: &str| spans.iter().filter(|s| s.2.as_deref() == Some(url)).map(|s| s.0.as_str()).collect::<String>();
    assert_eq!(linked("http://a.org"), "x ] y");
    assert_eq!(linked("http://b.org"), "p ` q");
    assert_eq!(p.text(), "`e a ` b then ``` and c x ] y p ` q ``f");
}

/// A `[` nothing closes, bracketed text that is not a link and links themselves used up the bracket
/// scans' budget as if each had read the rest of the text: later links in the paragraph were plain
/// text.
#[test]
fn brackets_do_not_turn_later_links_into_text() {
    let links = |md: &str| {
        let flow = crate::markdown::parse(md);
        let FBlock::Para(p) = &flow.blocks[0] else { panic!("{:?}", flow.blocks) };
        let mut urls: Vec<String> =
            p.inlines.iter().filter_map(|i| if let model::Inline::Text(_, f) = i { f.link.as_deref().map(str::to_string) } else { None }).collect();
        urls.dedup();
        urls
    };
    // An interval nothing closes, before a link.
    assert_eq!(links("Intervals [0, 1) and [docs](http://x.org)"), ["http://x.org"]);
    // References early in a long paragraph, a link at its end.
    let refs = (1..=12).map(|n| format!("[{n}]")).collect::<Vec<_>>().join(" ");
    assert_eq!(links(&format!("{refs} {}[docs](http://x.org)", "word ".repeat(4000))), ["http://x.org"]);
    // Many links through one paragraph.
    let urls: Vec<String> = (0..60).map(|n| format!("http://x.org/{n}")).collect();
    assert_eq!(links(&urls.iter().map(|u| format!("[link]({u}) {}", "word ".repeat(20))).collect::<String>()), urls);
}

/// The bounded scans must not change how ordinary links, images, tags and entities read.
#[test]
fn bounded_scans_keep_ordinary_markdown_and_entities() {
    let md =
        import("md", b"See [the *docs*](https://example.com/a(b) and ![alt](x.png) & &amp; <b>bold</b> <https://example.com>.\n").unwrap().unwrap();
    let text = md.plain_text(Default::default());
    assert!(text.contains("the docs"), "{text}");
    assert!(text.contains("& &"), "{text}");
    let html = import("html", "<p>&lt;&amp;&#65;&eacute; &nosuchentity; &#x41;</p>".as_bytes()).unwrap().unwrap();
    assert_eq!(html.plain_text(Default::default()).trim(), "<&Aé &nosuchentity; A");
    // An entity name longer than the scan window is left alone, as before.
    let long = format!("<p>&{};</p>", "a".repeat(40));
    let t = import("html", long.as_bytes()).unwrap().unwrap().plain_text(Default::default());
    assert!(t.contains(&"a".repeat(40)), "{t}");
}

/// A document's hyperlink can be `javascript:` (Doc4Me refuses to follow it); the exported
/// HTML and Markdown must not hand it to a browser either. Web, mail, bookmark and relative links
/// still export as links.
#[test]
fn exported_links_keep_only_safe_targets() {
    let links = [
        ("script", "javascript:alert(1)"),
        ("split", "java\nscript:alert(1)"),
        ("vb", "vbscript:MsgBox(1)"),
        ("data", "data:text/html,<b>x</b>"),
        ("web", "https://ok.example/x"),
        ("mail", "mailto:a@b.example"),
        ("bookmark", "#top"),
        ("relative", "other.html"),
    ];
    let mut d = Document::new();
    let mut p = Paragraph::with_text("", CharProps::default());
    for (text, l) in links {
        let n = p.len();
        p.insert_text(n, text, &CharProps { link: Some(l.to_string()), ..Default::default() }).unwrap();
        let n = p.len();
        p.insert_text(n, " ", &CharProps::default()).unwrap();
    }
    d.body = vec![para_block(p)];
    let html = String::from_utf8(export("html", &d).unwrap().unwrap()).unwrap();
    let md = String::from_utf8(export("md", &d).unwrap().unwrap()).unwrap();
    for bad in ["javascript", "vbscript", "data:"] {
        assert!(!html.to_ascii_lowercase().contains(bad), "html: {html}");
        assert!(!md.to_ascii_lowercase().replace('\n', "").contains(bad), "md: {md}");
    }
    for (text, _) in links {
        assert!(html.contains(text), "html keeps the text {text:?}: {html}");
        assert!(md.contains(text), "md keeps the text {text:?}: {md}");
    }
    for (text, l) in &links[4..] {
        assert!(html.contains(&format!("<a href=\"{l}\">{text}</a>")), "html: {html}");
        assert!(md.contains(&format!("[{text}]({l})")), "md: {md}");
    }
    for text in ["script", "split", "vb", "data"] {
        assert!(!html.contains(&format!(">{text}</a>")), "html: {html}");
        assert!(!md.contains(&format!("[{text}](")), "md: {md}");
    }
}

/// A link target with any whitespace (a no-break or ideographic space too) is written in `<…>`,
/// so the reader, which ends a bare destination at the first whitespace, reads it back whole.
#[test]
fn markdown_link_targets_with_unicode_spaces_read_back() {
    for l in ["https://e.com/a\u{a0}b", "https://e.com/a\u{3000}b", "https://e.com/a b"] {
        let mut d = Document::new();
        let mut p = Paragraph::with_text("", CharProps::default());
        p.insert_text(0, "go", &CharProps { link: Some(l.to_string()), ..Default::default() }).unwrap();
        d.body = vec![para_block(p)];
        let md = String::from_utf8(export("md", &d).unwrap().unwrap()).unwrap();
        let sp = spans(&crate::markdown::parse(&md));
        assert_eq!(sp.iter().find(|(t, _)| t == "go").and_then(|(_, f)| f.link.as_deref()), Some(l), "md: {md}");
    }
}

/// Every text span of the flow, with its formatting.
fn spans(flow: &model::Flow) -> Vec<(String, model::Fmt)> {
    flow.blocks
        .iter()
        .filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None })
        .flat_map(|p| p.inlines.iter())
        .filter_map(|i| if let model::Inline::Text(t, f) = i { Some((t.clone(), f.clone())) } else { None })
        .collect()
}

/// A font name or link target too long for any real one is dropped, its text kept: every run
/// carried its own copy, so one long name times many runs was gigabytes (WordCraft #3713).
#[test]
fn overlong_font_names_and_links_are_dropped() {
    let long = "x".repeat(1 << 20);
    let rtf = format!("{{\\rtf1{{\\fonttbl{{\\f0 Arial;}}{{\\f1 {long};}}}}\\f1 {}}}", "{\\b a}a".repeat(1000));
    let flow = crate::rtf::parse(rtf.as_bytes()).unwrap();
    let sp = spans(&flow);
    assert!(sp.iter().map(|s| s.0.len()).sum::<usize>() >= 2000);
    assert!(sp.iter().all(|(_, f)| f.font.is_none()), "an overlong RTF font name is no font");
    // A real one still is.
    let flow = crate::rtf::parse(b"{\\rtf1{\\fonttbl{\\f0 Arial;}{\\f1 Georgia;}}\\f1 a}").unwrap();
    assert_eq!(spans(&flow)[0].1.font.as_deref(), Some("Georgia"));

    let html =
        format!("<p><span style=\"font-family:'{long}'\"><a href=\"https://e.com/{long}\">kept</a></span> <font face=\"{long}\">too</font></p>");
    let sp = spans(&crate::html::parse(&html));
    assert!(sp.iter().any(|(t, _)| t.contains("kept")) && sp.iter().any(|(t, _)| t.contains("too")));
    assert!(sp.iter().all(|(_, f)| f.font.is_none() && f.link.is_none()), "{:?}", sp.iter().map(|s| &s.0).collect::<Vec<_>>());

    let sp = spans(&crate::markdown::parse(&format!("[kept](https://e.com/{long})")));
    assert_eq!(sp.len(), 1);
    assert_eq!((sp[0].0.as_str(), sp[0].1.link.is_none()), ("kept", true));
}

/// Every span of a link keeps its target.
#[test]
fn spans_keep_their_link_target() {
    let dest = format!("https://e.com/{}", "x".repeat(4000));
    let html = format!("<a href=\"{dest}\">{}</a>", "<b>a</b>a".repeat(1000));
    let sp = spans(&crate::html::parse(&html));
    assert!(sp.len() >= 2000);
    let first = sp[0].1.link.clone().unwrap();
    assert!(sp.iter().all(|(_, f)| f.link.as_ref() == Some(&first)));
}

/// The document's runs own their link and font strings; past a budget further runs keep their
/// text but lose them, so a flow of shared names can't expand into gigabytes (WordCraft #3713).
#[test]
fn run_link_and_font_copies_are_budgeted() {
    let link: Arc<str> = format!("https://e.com/{}", "x".repeat(model::MAX_LINK - 20)).into();
    let mut p = model::Para::default();
    for i in 0..20_000 {
        let f = model::Fmt { bold: i % 2 == 0, link: Some(link.clone()), ..Default::default() };
        p.push_text("a", &f);
    }
    let doc = model::to_doc(&model::Flow { blocks: vec![FBlock::Para(p)], ..Default::default() });
    let paras: Vec<_> = doc.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p) } else { None }).collect();
    assert_eq!(paras.iter().map(|p| p.text.len()).sum::<usize>(), 20_000, "all text kept");
    let runs: Vec<_> = paras.iter().flat_map(|p| p.runs.iter()).collect();
    let kept: usize = runs.iter().filter_map(|r| r.props.link.as_ref()).map(String::len).sum();
    assert!(kept > 0 && kept <= 64 << 20, "{kept}");
}

#[test]
fn a_semicolon_in_an_rtf_font_name_round_trips() {
    // `;` ends a `\fonttbl` entry, so it is written `\'3b` and read back as part of the name
    // (WordCraft #3740); control characters, which would be written as `\line`, are dropped.
    let fonts = [("one", "Semi;Colon"), ("two", "Semi;Other"), ("three", "Tail;"), ("four", "Line\nBreak")];
    let mut p = model::Para::default();
    for (t, font) in fonts {
        p.push_text(t, &model::Fmt { font: Some(font.into()), ..Default::default() });
    }
    let doc = model::to_doc(&model::Flow { blocks: vec![FBlock::Para(p)], ..Default::default() });
    let rtf = String::from_utf8(export("rtf", &doc).unwrap().unwrap()).unwrap();
    assert!(rtf.contains(r"Semi\'3bColon;") && !rtf.contains(r"Line\line"), "{rtf}");
    let sp = spans(&crate::rtf::parse(rtf.as_bytes()).unwrap());
    for (t, font) in fonts {
        let f = sp.iter().find(|(s, _)| s.contains(t)).map(|(_, f)| f.font.as_deref().map(str::to_string));
        assert_eq!(f, Some(Some(font.replace('\n', ""))), "{t}: {rtf}");
    }
    // A Unicode escape is part of the name too; a literal `;` ends it.
    let sp = spans(&crate::rtf::parse(br"{\rtf1\ansi{\fonttbl{\f0 A\u59?B;}{\f1 C\'3bD;}}\f0 x {\f1 y}\par}").unwrap());
    let font = |t: &str| sp.iter().find(|(s, _)| s.contains(t)).and_then(|(_, f)| f.font.as_deref().map(str::to_string));
    assert_eq!((font("x").as_deref(), font("y").as_deref()), (Some("A;B"), Some("C;D")));
    // Escaped semicolons stop at the name limit like other characters, and the name is dropped.
    let long = format!(r"{{\rtf1{{\fonttbl{{\f0 {};}}}}\f0 x\par}}", r"\'3b".repeat(model::MAX_FONT_NAME + 1));
    assert_eq!(spans(&crate::rtf::parse(long.as_bytes()).unwrap())[0].1.font, None);
}

#[test]
fn odt_text_s_spaces_have_a_budget_for_the_whole_document() {
    // Each `<text:s text:c="1000"/>` is a thousand spaces from 25 bytes of XML: a document-wide
    // budget stops many of them from expanding a small file into gigabytes (WordCraft #3862).
    let spaces = r#"<text:s text:c="1000"/>"#.repeat(10_000);
    let xml = format!(
        r#"<office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:text><text:p>a{spaces}b</text:p></office:text></office:body></office:document-content>"#
    );
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let o = zip::write::SimpleFileOptions::default();
    z.start_file("mimetype", o).unwrap();
    std::io::Write::write_all(&mut z, b"application/vnd.oasis.opendocument.text").unwrap();
    z.start_file("content.xml", o).unwrap();
    std::io::Write::write_all(&mut z, xml.as_bytes()).unwrap();
    let bytes = z.finish().unwrap().into_inner();
    let doc = import("odt", &bytes).unwrap().unwrap();
    let text = doc.plain_text(doc4me_doc::StoryRef::Body);
    assert!(text.starts_with('a') && text.ends_with('b'), "the text around the spaces is kept");
    assert!(text.len() <= (4 << 20) + 10_000 + 2, "{}", text.len());
    assert!(text.len() > 4 << 20, "spaces up to the budget are kept");
}

/// Container `background-color` imports and round-trips as paragraph shading (including mixed
/// inline highlights and blank lines), while an inline `<span style="background-color:...">` stays
/// character shading and a `<mark>` is a yellow highlighter mark, as Word reads it.
#[test]
fn html_container_shading_is_paragraph_shading_while_inline_highlight_stays_on_runs() {
    let html = concat!(
        r#"<div style="background-color:#1e1e1e"><p><span style="color:#569cd6">const</span> x = 1;</p></div>"#,
        r#"<p><span style="background-color:#ffff00">highlighted</span></p>"#,
        r#"<p><mark>marked</mark></p>"#,
        r#"<div style="background-color:#1e1e1e"><p>text <code style="background-color:#eeeeee">x</code></p></div>"#,
        r#"<div style="background-color:#1e1e1e"><div>a</div><div>&nbsp;</div><div>b</div></div>"#,
    );
    let doc = crate::html::import(html);
    assert_eq!(doc.body.len(), 7);

    let Block::Para(code) = &*doc.body[0] else { panic!("expected code paragraph") };
    assert_eq!(code.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    assert!(code.runs.iter().all(|r| r.props.shading.is_none()), "container background must not leak to runs");

    let Block::Para(span_hl) = &*doc.body[1] else { panic!("expected highlighted paragraph") };
    assert_eq!(span_hl.props.shading, None, "inline span highlight must not become paragraph shading");
    assert_eq!(span_hl.runs.first().and_then(|r| r.props.shading), Some(doc4me_doc::Rgb(0xff, 0xff, 0x00)));

    let Block::Para(mark_hl) = &*doc.body[2] else { panic!("expected mark paragraph") };
    assert_eq!(mark_hl.props.shading, None, "inline <mark> must not become paragraph shading");
    assert_eq!(mark_hl.runs.first().and_then(|r| r.props.shading), None, "<mark> is a highlight, not run shading");
    assert_eq!(mark_hl.runs.first().and_then(|r| r.props.highlight), Some(doc4me_doc::props::Highlight::Yellow));

    let Block::Para(mixed) = &*doc.body[3] else { panic!("expected mixed paragraph") };
    assert_eq!(mixed.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    assert_eq!(mixed.props_of_char(0).shading, None, "unhighlighted text in shaded container has no run shading");
    assert_eq!(mixed.props_of_char(5).shading, Some(doc4me_doc::Rgb(0xee, 0xee, 0xee)), "inline <code> keeps its own run shading");

    for idx in [4, 5, 6] {
        let Block::Para(line) = &*doc.body[idx] else { panic!("expected block {idx}") };
        assert_eq!(line.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)), "line {idx} (blank included) keeps container shading");
    }

    let exported = crate::html::export(&doc).unwrap();
    let back = crate::html::import(&exported);
    let Block::Para(p0) = &*back.body[0] else { panic!("expected paragraph 0") };
    let Block::Para(p1) = &*back.body[1] else { panic!("expected paragraph 1") };
    let Block::Para(p2) = &*back.body[2] else { panic!("expected paragraph 2") };
    assert_eq!(p0.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)), "{exported}");
    assert!(p0.runs.iter().all(|r| r.props.shading.is_none()), "{exported}");
    assert_eq!(p1.props.shading, None, "{exported}");
    assert_eq!(p1.runs.first().and_then(|r| r.props.shading), Some(doc4me_doc::Rgb(0xff, 0xff, 0x00)), "{exported}");
    assert_eq!(p2.props.shading, None, "<p><mark>x</mark></p> round-trips as a highlight: {exported}");
    assert_eq!(p2.runs.first().and_then(|r| r.props.shading), None, "{exported}");
    assert_eq!(p2.runs.first().and_then(|r| r.props.highlight), Some(doc4me_doc::props::Highlight::Yellow), "{exported}");
}

/// A list item's own background leaves the items inside it alone, code keeps one, a page's isn't
/// the text's, and a block's reaches the cells of a table in it.
#[test]
fn html_block_backgrounds_stay_on_their_own_paragraphs() {
    let grey = Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e));
    let shades =
        |d: &Document| -> Vec<_> { d.body.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.props.shading) } else { None }).collect() };
    let mut doc = crate::html::import(
        r#"<body style="background:#1e1e1e"><ul><li><p style="background:#1e1e1e">a</p><ul><li>b</li></ul></li></ul><pre style="background-color:#1e1e1e">c</pre><pre>d</pre></body>"#,
    );
    for nested in [None, grey] {
        // Saved, the first item's background is its `li`'s, which paints the items inside it too.
        assert_eq!(shades(&doc), [grey, nested, grey, None]);
        assert!(doc.body.iter().all(|b| b.as_para().is_none_or(|p| p.runs.iter().all(|r| r.props.shading.is_none()))));
        doc = crate::html::import(&crate::html::export(&doc).unwrap());
    }
    let doc = crate::html::import(r#"<div style="background:#1e1e1e"><table><tr><td>x</td></tr></table></div>"#);
    let table = doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!(table.rows[0].cells[0].props.shading, grey);
}

/// A page saved in a legacy encoding opens with the one its `meta` names.
#[test]
fn html_uses_the_charset_the_page_declares() {
    let thai = b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-874\"></head><p>\xCA\xC7\xD1\xCA\xB4\xD5</p>";
    assert!(crate::html::decode(thai).contains("สวัสดี"));
    let utf8 = "<meta charset='tis-620'><p>สวัสดี</p>";
    assert!(crate::html::decode(utf8.as_bytes()).contains("สวัสดี"), "text that is UTF-8 stays UTF-8");
    assert!(crate::html::decode(b"<meta charset=nonsense><p>caf\xE9</p>").contains("caf"));
}

/// Bytes of an RTF file read in the encoding of the font they are in, else in the file's code page.
#[test]
fn rtf_reads_text_in_its_fonts_encoding() {
    let text = |rtf: &[u8]| crate::rtf::import(rtf).unwrap().plain_text(doc4me_doc::StoryRef::Body);
    // Thai: by the font (Word), by the code page (WordPad), as raw bytes, and beside Western text.
    assert_eq!(
        text(b"{\\rtf1\\ansi\\ansicpg1252\\deff0{\\fonttbl{\\f0\\fcharset0 Arial;}{\\f1\\fcharset222 Cordia New;}}\\f1 \\'ca\\'c7\\'d1\\'ca\\'b4\\'d5\\f0  caf\\'e9}"),
        "สวัสดี café"
    );
    assert_eq!(text(b"{\\rtf1\\ansi\\ansicpg874{\\fonttbl{\\f0 Tahoma;}}\\f0 \\'ca\\'c7 \xD1\xCA}"), "สว ัส");
    // Characters of two bytes, the second as it is or escaped, and one cut short.
    assert_eq!(text(b"{\\rtf1\\ansi\\ansicpg932 \\'83A\\'83\\'41\\'83\\b x}"), "アア\u{FFFD}x");
    // The text after `\\u` for programs without Unicode is still skipped.
    assert_eq!(text(b"{\\rtf1\\ansi\\ansicpg874\\uc1 \\u3626\\'ca\\u3623\\'c7}"), "สว");
    // `\\pard` ends the paragraph's formatting, not the font's: Thai goes on as Thai.
    assert_eq!(
        text(b"{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0\\fcharset0 Arial;}{\\f1\\fcharset222 X;}}\\pard\\f1 \\'a1\\par\\pard\\qc \\'a2\\par}").trim_end(),
        "ก\nข"
    );
    // `\\plain` goes back to the default font.
    assert_eq!(text(b"{\\rtf1\\ansi\\deff0{\\fonttbl{\\f0\\fcharset0 Arial;}{\\f1\\fcharset222 X;}}{\\f1 \\'a1\\plain \\'e9}\\'e9}"), "กéé");
}

/// Tracked insertions and deletions in an RTF file stay tracked, with who made them and when.
#[test]
fn rtf_keeps_tracked_changes() {
    use doc4me_doc::RevisionKind::{Delete, Insert};
    let doc = crate::rtf::import(
        b"{\\rtf1\\ansi\\ansicpg1252{\\*\\revtbl {Unknown;}{Alice;}{Zo\\'eb;}}kept {\\revised\\revauth1\\revdttm118006686 new }{\\deleted\\revauthdel2\\revdttmdel0 gone} {\\revised\\revauth1\\revdttm118006686 too}}",
    )
    .unwrap();
    let p = doc.body[0].as_para().unwrap();
    assert_eq!(p.text, "kept new gone too");
    let at = |needle: &str| {
        let c = p.props_at(p.text.find(needle).unwrap() + 1);
        (c.ins, c.del)
    };
    assert_eq!((at("kept"), at("new"), at("gone"), at("too")), ((None, None), (Some(0), None), (None, Some(1)), (Some(0), None)));
    let who: Vec<_> = doc.revisions.iter().map(|r| (r.kind, r.author.as_str())).collect();
    assert_eq!(who, [(Insert, "Alice"), (Delete, "Zoë")]);
    assert_eq!(doc.revisions[0].date, "2012-08-20T14:30:00Z");
    assert_eq!(doc.revisions[1].date, "", "no date given");
}

fn txt_of(d: &Document) -> String {
    String::from_utf8(export("txt", d).unwrap().unwrap()).unwrap()
}

/// Puts a note of `kind` with the paragraphs `text` at offset `at` of the first paragraph of `d`.
fn add_note(d: &mut Document, at: usize, kind: doc4me_doc::para::NoteKind, custom: &str, text: Vec<Paragraph>) {
    let part = match kind {
        doc4me_doc::para::NoteKind::Footnote => doc4me_doc::PartKind::Footnote,
        doc4me_doc::para::NoteKind::Endnote => doc4me_doc::PartKind::Endnote,
    };
    let id = d.add_part(part, text.into_iter().map(para_block).collect());
    d.insert_object(&doc4me_doc::Pos::body(0, at), InlineObject::NoteRef { kind, id, custom: custom.into() }, &Default::default()).unwrap();
}

/// plain text kept neither the reference mark of a footnote or endnote nor its text.
#[test]
fn plain_text_keeps_footnotes_and_endnotes() {
    use doc4me_doc::para::NoteKind;
    let para = |t: &str| Paragraph::with_text(t, CharProps::default());
    let mut d = Document::from_text("Main sentence.");
    add_note(&mut d, 14, NoteKind::Footnote, "", vec![para("Note text."), para("More.")]);
    assert_eq!(txt_of(&d), "Main sentence.[1]\r\n\r\n[1] Note text. More.");
    add_note(&mut d, 4, NoteKind::Footnote, "*", vec![para("Custom.")]);
    add_note(&mut d, 0, NoteKind::Endnote, "", vec![para("End text.")]);
    assert_eq!(txt_of(&d), "[1]Main[*] sentence.[3]\r\n\r\n[1] End text.\r\n[*] Custom.\r\n[3] Note text. More.");
}

/// A copied fragment's document has the body blocks but not the note parts: no mark and no note.
#[test]
fn plain_text_leaves_out_notes_without_a_part() {
    let mut d = Document::from_text("Main sentence.");
    add_note(&mut d, 14, doc4me_doc::para::NoteKind::Footnote, "", vec![Paragraph::with_text("Note text.", CharProps::default())]);
    let mut copy = Document::new();
    copy.body = d.body.clone();
    assert_eq!(txt_of(&copy), "Main sentence.");
}

/// A note's text goes through the body's run filter: hidden and tracked-deleted runs stay out.
#[test]
fn plain_text_note_skips_hidden_and_deleted_runs() {
    let mut d = Document::from_text("Main sentence.");
    d.revisions.push(doc4me_doc::Revision::new(doc4me_doc::RevisionKind::Delete, "Bob", "2024-03-15T10:30:00Z"));
    let mut p = Paragraph::with_text("Seen", CharProps::default());
    for (text, props) in [
        (" secret", CharProps { hidden: Some(true), ..Default::default() }),
        (" gone", CharProps { del: Some(0), ..Default::default() }),
        (" kept", CharProps::default()),
    ] {
        let n = p.len();
        p.insert_text(n, text, &props).unwrap();
    }
    add_note(&mut d, 14, doc4me_doc::para::NoteKind::Footnote, "", vec![p]);
    assert_eq!(txt_of(&d), "Main sentence.[1]\r\n\r\n[1] Seen kept");
}

/// A note reference alone before a page break is text of its own: the paragraph the break splits
/// still comes back as one line.
#[test]
fn plain_text_note_before_a_page_break_keeps_the_paragraph_whole() {
    let mut d = Document::from_text("\u{000C}after");
    add_note(&mut d, 0, doc4me_doc::para::NoteKind::Footnote, "", vec![Paragraph::with_text("Note text.", CharProps::default())]);
    assert_eq!(txt_of(&d), "[1]\u{000C}after\r\n\r\n[1] Note text.");
}

/// "Left", a positional tab, then "Right", in a paragraph indented by `indents` (left, right).
fn ptab_para(align: doc4me_doc::para::PTabAlign, base: doc4me_doc::para::PTabBase, indents: (f32, f32)) -> Arc<Block> {
    let mut p = Paragraph::with_text("Left", CharProps::default());
    let n = p.len();
    p.insert_object(n, InlineObject::PositionalTab { align, relative_to: base, leader: doc4me_doc::props::TabLeader::Dot }, &CharProps::default())
        .unwrap();
    let n = p.len();
    p.insert_text(n, "Right", &CharProps::default()).unwrap();
    (p.props.indent_left, p.props.indent_right) = (Some(indents.0), Some(indents.1));
    para_block(p)
}

/// The tab stops of the first paragraph of `blocks`.
fn first_tabs(blocks: &[Arc<Block>]) -> Vec<doc4me_doc::props::TabStop> {
    blocks.first().and_then(|b| b.as_para()).and_then(|p| p.props.tabs.clone()).unwrap_or_default()
}

/// ODF has no positional tab, so an ODT save writes a plain tab with a stop where the positional
/// tab lands, keeping its alignment and leader: at the right margin, or midway between
/// the indents, not at the next default stop.
#[test]
fn odt_export_gives_positional_tabs_a_stop_where_they_land() {
    use doc4me_doc::para::{PTabAlign, PTabBase};
    use doc4me_doc::props::{TabAlign, TabLeader};
    let mut d = Document::new();
    d.body = vec![ptab_para(PTabAlign::Right, PTabBase::Margin, (0.0, 0.0)), ptab_para(PTabAlign::Center, PTabBase::Indent, (72.0, 144.0))];
    let width = d.last_section.text_width();
    let back = import("odt", &export("odt", &d).unwrap().unwrap()).unwrap().unwrap();
    let right = first_tabs(&back.body);
    assert!(right.iter().any(|t| (t.pos - width).abs() < 1.0 && t.align == TabAlign::Right && t.leader == TabLeader::Dot), "{right:?}");
    let centre = first_tabs(&back.body[1..]);
    let mid = (72.0 + width - 144.0) / 2.0;
    assert!(centre.iter().any(|t| (t.pos - mid).abs() < 1.0 && t.align == TabAlign::Center && t.leader == TabLeader::Dot), "{centre:?}");
}

#[test]
fn rtf_comment_round_trip_with_author_and_date() {
    let rtf = br"{\rtf1\ansi
\pard Before {\*\atrfstart 7}commented words{\*\atrfend 7}{\*\atnid AK}{\*\atnauthor Ada Kline}\chatn{\*\annotation{\*\atnref 7}{\*\atndate \yr2026\mo3\dy9\hr14\min5}\pard\plain Please \b check\b0  this.\par} after.\par
\pard Second {\*\atrfstart 8}one{\*\atrfend 8}{\*\atnid BX}{\*\atnauthor Bo}\chatn{\*\annotation{\*\atnref 8}\pard\plain Fine.\par}\par}";
    let d = import("rtf", rtf).unwrap().unwrap();
    assert_eq!(d.comments.len(), 2);
    let c = d.comments.values().next().unwrap();
    assert_eq!((c.author.as_str(), c.initials.as_str(), c.date.as_str()), ("Ada Kline", "AK", "2026-03-09T14:05:00Z"));
    assert_eq!(rtf_notes(&d).1, ["Please check this.", "Fine."]);
    let p = d.body.iter().find_map(|b| b.as_para()).unwrap();
    assert_eq!(p.plain_text().trim(), "Before commented words after.");
    // The range wraps exactly the commented words.
    let (s, e) = (p.object_offsets()[0], p.object_offsets()[1]);
    assert!(matches!(p.object_at(s), Some(InlineObject::CommentStart { .. })) && matches!(p.object_at(e), Some(InlineObject::CommentEnd { .. })));
    assert_eq!(p.text.get(s + 3..e), Some("commented words"));
    let out = String::from_utf8(export("rtf", &d).unwrap().unwrap()).unwrap();
    assert!(out.contains("\\atrfstart") && out.contains("\\atnauthor Ada Kline") && out.contains("\\annotation"), "{out}");
    let d2 = import("rtf", out.as_bytes()).unwrap().unwrap();
    assert_eq!(d2.comments.len(), 2);
    let (a, b) = (d.comments.values().next().unwrap(), d2.comments.values().next().unwrap());
    assert_eq!((&a.author, &a.initials, &a.date), (&b.author, &b.initials, &b.date));
    assert_eq!(rtf_notes(&d2).1, ["Please check this.", "Fine."]);
    let p2 = d2.body.iter().find_map(|b| b.as_para()).unwrap();
    assert_eq!(p2.objects.len(), 2);
}

#[test]
fn rtf_notes_comments_tracked_changes_and_sections_work_together() {
    // Two sections; the second holds a footnote, a comment and a tracked insertion, and has its
    // own footer. A `\sect` inside the footnote's text must not end a section.
    let rtf = br"{\rtf1\ansi{\fonttbl{\f0 Arial;}}{\*\revtbl {Unknown;}{Alice;}}
\sectd{\footerr \pard Foot one\par}\pard First section.\par \sect
\sectd\lndscpsxn{\footerr \pard Foot two\par}\pard Second{\super\chftn}{\footnote \pard\plain {\super\chftn} Note text\sect\par} {\*\atrfstart 3}section{\*\atrfend 3}{\*\atnid AB}{\*\atnauthor Ann}\chatn{\*\annotation{\*\atnref 3}{\*\atndate 1000}\pard Remark\par}{\revised\revauth1\revdttm-1480361314  added}.\par}";
    let d = import("rtf", rtf).unwrap().unwrap();
    assert_eq!(d.sections().len(), 2);
    let check = |d: &Document| {
        let (notes, comments) = rtf_notes(d);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes[0].contains("Note text"), "{notes:?}");
        assert_eq!(comments.len(), 1, "{comments:?}");
        assert!(comments[0].contains("Remark"), "{comments:?}");
        let ins = d.body.iter().filter_map(|b| b.as_para()).any(|p| p.plain_text().contains("added"));
        assert!(ins);
    };
    check(&d);
    let out = String::from_utf8(export("rtf", &d).unwrap().unwrap()).unwrap();
    assert!(out.contains("\\revised") && out.contains("\\footnote") && out.contains("\\atrfstart"), "{out}");
    let d2 = import("rtf", out.as_bytes()).unwrap().unwrap();
    check(&d2);
}

#[test]
fn html_ruby_round_trip() {
    // a phonetic guide exports as `<ruby>` and opens back as one ruby object, its base
    // text still in the paragraph.
    let props = CharProps::default();
    let mut p = Paragraph::with_text("I read ", props.clone());
    let n = p.len();
    let ruby_obj = |base: &str, ruby: &str, base_size: f32| InlineObject::Ruby {
        base: base.into(),
        ruby: ruby.into(),
        align: Default::default(),
        size: base_size * 0.5,
        raise: base_size,
        base_size,
        lang: String::new(),
        props: Box::default(),
    };
    p.insert_object(n, ruby_obj("漢字", "かんじ", 20.0), &props).unwrap();
    let n = p.len();
    p.insert_text(n, " daily.", &props).unwrap();
    let mut d = Document::new();
    d.body = vec![para_block(p)];

    let html = String::from_utf8(export("html", &d).unwrap().unwrap()).unwrap();
    assert!(html.contains("<ruby>漢字<rt>かんじ</rt></ruby>"), "{html}");
    let back = import("html", html.as_bytes()).unwrap().unwrap();
    assert_eq!(back.plain_text(Default::default()), "I read 漢字 daily.");
    let ruby = back.body.iter().find_map(|b| match &**b {
        Block::Para(p) => p.objects.iter().find_map(|o| match o {
            InlineObject::Ruby { base, ruby, .. } => Some((base.as_str(), ruby.as_str())),
            _ => None,
        }),
        _ => None,
    });
    assert_eq!(ruby, Some(("漢字", "かんじ")));
}

/// The note and comment texts of `d` as `(kind, text)` strings, and the references in the body.
fn rtf_notes(d: &Document) -> (Vec<String>, Vec<String>) {
    use doc4me_doc::PartKind;
    let story = |bl: &doc4me_doc::Blocks| {
        bl.iter().filter_map(|b| if let Block::Para(p) = &**b { Some(p.plain_text().trim().to_string()) } else { None }).collect::<Vec<_>>().join("|")
    };
    let notes = d
        .parts
        .values()
        .filter(|p| matches!(p.kind, PartKind::Footnote | PartKind::Endnote))
        .map(|p| format!("{:?}:{}", p.kind, story(&p.blocks)))
        .collect();
    let comments = d.comments.values().filter_map(|c| d.parts.get(&c.part)).map(|p| story(&p.blocks)).collect();
    (notes, comments)
}

/// A cell's own borders, vertical alignment, fill and width are read from HTML and survive RTF
/// and OpenDocument.
#[test]
fn cell_borders_alignment_and_width_survive_every_table_format() {
    use doc4me_doc::props::{Border, BorderStyle, Borders, VAlign};
    use doc4me_doc::{Block, Document, Rgb, Table};
    let red = Border { style: BorderStyle::Double, width: 1.5, color: Some(Rgb(0xC0, 0, 0)), space: 0.0 };
    let mut t = Table::new(2, 2, 300.0);
    t.grid = vec![100.0, 200.0];
    for r in &mut t.rows {
        for (c, w) in r.cells.iter_mut().zip([100.0, 200.0]) {
            c.props.width = Some(w);
        }
    }
    let cell = &mut t.rows[0].cells[1].props;
    cell.valign = Some(VAlign::Bottom);
    cell.shading = Some(Rgb(0xFF, 0xEE, 0));
    cell.borders = Some(Borders { top: Some(red), bottom: Some(red), left: Some(red), right: Some(red), ..Default::default() });
    t.rows[1].cells[0].props.valign = Some(VAlign::Center);
    let mut d = Document::from_text("");
    d.body.insert(0, std::sync::Arc::new(Block::Table(t)));
    let html = crate::html::import(
        "<table><tr><td style='width:100pt'>a</td><td style='width:200pt;vertical-align:bottom;background:#FFEE00;border:1.5pt double #C00000'>b</td></tr>\
         <tr><td valign=middle>c</td><td>d</td></tr></table>",
    );
    let rtf = crate::rtf::import(crate::rtf::export(&d).unwrap().as_bytes()).unwrap();
    let odt = crate::odt::import(&crate::odt::export(&d).unwrap()).unwrap();
    for (name, back) in [("html", html), ("rtf", rtf), ("odt", odt)] {
        let t = back.body.iter().find_map(|b| b.as_table()).unwrap_or_else(|| panic!("{name}: no table"));
        let c = &t.rows[0].cells[1].props;
        assert_eq!((c.valign, c.shading), (Some(VAlign::Bottom), Some(Rgb(0xFF, 0xEE, 0))), "{name}");
        let b = c.borders.unwrap_or_else(|| panic!("{name}: no borders"));
        for e in [b.top, b.bottom, b.left, b.right] {
            assert_eq!(e.map(|e| (e.style, e.color)), Some((red.style, red.color)), "{name}: {b:?}");
            assert!(e.is_some_and(|e| (e.width - 1.5).abs() < 0.3), "{name}: {e:?}");
        }
        assert_eq!(t.rows[1].cells[0].props.valign, Some(VAlign::Center), "{name}");
        assert!((t.grid[0] - 100.0).abs() < 2.0 && (t.grid[1] - 200.0).abs() < 2.0, "{name}: {:?}", t.grid);
    }
}
