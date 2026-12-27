//! List items, merged cells, page-anchored frames and Link to Previous.

use super::{run, s};
use crate::Session;
use doc4me_doc::{Block, Path, Pos, StoryRef};
use serde_json::json;

/// "Intro" and a 3×3 table A1…C3.
fn table3_doc() -> Session {
    let mut s = s();
    run(&mut s, "document.setText", json!({"text": "Intro"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.table", json!({"rows": 3, "cols": 3}));
    for (i, t) in ["A1", "B1", "C1", "A2", "B2", "C2", "A3", "B3", "C3"].iter().enumerate() {
        if i > 0 {
            run(&mut s, "text.tab", json!({}));
        }
        run(&mut s, "text.insert", json!({"text": t}));
    }
    s
}

fn cells(s: &Session) -> Vec<String> {
    let Some(t) = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t) } else { None }) else { return Vec::new() };
    t.rows.iter().flat_map(|r| &r.cells).map(|c| c.blocks.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect()).collect()
}

/// Cut empties the cells the copy took, no more and no fewer, when a merged cell is among them.
#[test]
fn cut_with_a_merged_cell_clears_what_was_copied() {
    let mut s = table3_doc();
    let tp = Path(vec![1]);
    let select =
        |s: &mut Session, cells: &[(usize, usize)]| crate::cmd::table::set_cell_selection(s, &tp, cells.iter().copied().collect(), false).unwrap();
    s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Body));
    select(&mut s, &[(0, 0), (0, 1)]);
    run(&mut s, "table.merge", json!({}));
    select(&mut s, &[(0, 0), (1, 0)]);
    run(&mut s, "edit.cut", json!({}));
    let left = cells(&s);
    assert_eq!(left.len(), 8, "one merged cell and seven others: {left:?}");
    assert!(left[0].is_empty() && left[2].is_empty(), "{left:?}");
    assert_eq!([&left[1], &left[4], &left[5], &left[6], &left[7]], ["C1", "C2", "A3", "B3", "C3"], "the rest stays");
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    let all = s.doc.plain_text(StoryRef::Body);
    for t in ["A1", "B1", "A2", "B2"] {
        assert_eq!(all.matches(t).count(), 1, "{t} is neither lost nor doubled: {all:?}");
    }
}

/// The first section has nothing before it: Link to Previous is refused there, its header and
/// footer stay, and Repeat doesn't take the refusal for the last command.
#[test]
fn link_to_previous_is_refused_in_the_first_section() {
    let mut s = s();
    run(&mut s, "text.insert", json!({"text": "body"}));
    let header = run(&mut s, "insert.header", json!({"text": "H"}))["story"].as_u64().map(|id| id as u32);
    let footer = run(&mut s, "insert.footer", json!({"text": "F"}))["story"].as_u64().map(|id| id as u32);
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
    run(&mut s, "layout.break", json!({"kind": "nextPage"}));
    for footer_too in [false, true] {
        for at in [StoryRef::Body, StoryRef::Part(header.unwrap_or_default())] {
            s.sel = crate::Selection::caret(s.doc.start_of(at));
            s.page_hint = 0;
            let before = s.last_command.clone();
            assert!(s.run("layout.linkToPrevious", &json!({"footer": footer_too})).is_err(), "refused in {at:?}");
            assert_eq!(s.last_command, before);
        }
    }
    assert_eq!(s.doc.sections()[0].1.headers.default, header);
    assert_eq!(s.doc.sections()[0].1.footers.default, footer);
    s.sel = crate::Selection::caret(s.doc.end_of(StoryRef::Body));
    assert!(s.why_disabled("layout.linkToPrevious").is_none(), "available in a later section");
    run(&mut s, "layout.linkToPrevious", json!({}));
}

const NS: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;

fn flat(body: &str) -> Vec<u8> {
    format!(r#"<?xml version="1.0" encoding="UTF-8"?><office:document {NS} office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.text">{body}</office:document>"#).into_bytes()
}

/// A frame anchored to a page of an OpenDocument text keeps its page number while it stays there,
/// and loses it when it is moved.
#[test]
fn an_odt_frame_keeps_its_page_number_until_it_is_moved() {
    let odt = flat(
        r#"<office:body><office:text><draw:frame text:anchor-type="page" text:anchor-page-number="3" svg:x="5cm" svg:y="5cm" svg:width="4cm" svg:height="2cm"><draw:text-box><text:p>On it</text:p></draw:text-box></draw:frame><text:p>One</text:p><text:p>Two</text:p></office:text></office:body>"#,
    );
    let open = || {
        let mut s = Session::new(crate::io::open_bytes("t.fodt", &odt).unwrap());
        let o = s.layout().find_object(0, |o| o.text_box.is_some()).unwrap();
        let end = Pos { off: o.off + 3, ..o.pos() };
        run(&mut s, "select.range", json!({"anchor": o.pos(), "focus": end}));
        s
    };
    let frame = |s: &Session| {
        let c = String::from_utf8(doc4me_formats::odt::export_flat(&s.doc).unwrap()).unwrap();
        c.split("<draw:frame").nth(1).and_then(|t| t.split('>').next()).unwrap_or_default().to_string()
    };
    let mut s = open();
    assert!(frame(&s).contains(r#"text:anchor-page-number="3""#), "opened: {}", frame(&s));
    run(&mut s, "arrange.bounds", json!({"width": 150, "height": 80}));
    assert!(frame(&s).contains(r#"text:anchor-page-number="3""#), "resized: {}", frame(&s));
    let mut s = open();
    run(&mut s, "arrange.bounds", json!({"page": 0, "x": 200, "y": 300}));
    let tag = frame(&s);
    assert!(!tag.contains("anchor-page-number") && !tag.contains(r#"text:anchor-type="page""#), "moved: {tag}");
    // Moved, then placed by the margins: the file's page number is gone, not only hidden.
    run(&mut s, "arrange.position", json!({"preset": "topLeft"}));
    assert!(!frame(&s).contains("anchor-page-number"), "moved, then placed: {}", frame(&s));
}

/// A list item's second paragraph stays in the item: the next item goes on with the same list.
#[test]
fn a_later_paragraph_of_an_odt_list_item_stays_in_it() {
    let doc = doc4me_formats::odt::import_flat(&flat(
        r#"<office:automatic-styles><text:list-style style:name="L1"><text:list-level-style-number text:level="1" style:num-format="1"/></text:list-style></office:automatic-styles><office:body><office:text><text:list text:style-name="L1"><text:list-item><text:p>One</text:p><text:p>Still one</text:p></text:list-item><text:list-item><text:p>Two</text:p></text:list-item></text:list></office:text></office:body>"#,
    ))
    .unwrap();
    let html = doc4me_formats::html::export(&doc).unwrap();
    assert_eq!(html.matches("<ol").count(), 1, "one list, not restarted: {html}");
    let (one, still, two) = (html.find("One").unwrap(), html.find("Still one").unwrap(), html.find("Two").unwrap());
    assert!(one < still && still < two, "{html}");
    assert!(!html[one..still].contains("</li>"), "the later paragraph left item 1: {html}");
    // Saved and opened again, in OpenDocument and Markdown too.
    let again = doc4me_formats::odt::import_flat(&doc4me_formats::odt::export_flat(&doc).unwrap()).unwrap();
    assert_eq!(doc4me_formats::html::export(&again).unwrap().matches("<ol").count(), 1);
    let md = doc4me_formats::markdown::export(&doc).unwrap();
    assert!(md.contains("2. Two"), "{md}");
}

/// Markdown opened from a file keeps its reference links, its lists' numbers and the paragraphs of
/// their items, and writes them again when it is saved, after an edit in the item too.
#[test]
fn a_markdown_file_keeps_links_numbers_and_item_paragraphs() {
    let src = "3. สาม\n\n   **ย่อหน้าต่อ** [เว็บ][w]\n\n4. สี่\n\n[w]: https://e.com/\n";
    let mut s = Session::new(doc4me_formats::markdown::import(src));
    // Typed in, split and undone, the further paragraph stays in its item.
    s.sel = crate::Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![1]), off: 0 });
    run(&mut s, "text.newParagraph", json!({}));
    let md = doc4me_formats::markdown::export(&s.doc).unwrap();
    assert!(md.contains("3. สาม") && md.contains("4. สี่") && md.contains("https://e.com/"), "{md}");
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc.body.len(), 3);
}
