//! Doc4Me's own checks of what a .docx file keeps: table style bands and corner cells, a mail
//! merge's data source, font tables. Fixtures are synthetic, written from ECMA-376.
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};
use std::sync::Arc;

use doc4me_doc::styles::{PartFormat, Style, StyleKind, TableStyleParts, region_of};
use doc4me_doc::{Align, CharProps, Document, Rgb};

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
const RT: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/";

fn unzip(bytes: &[u8]) -> BTreeMap<String, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut s = String::new();
            let _ = f.read_to_string(&mut s);
            (f.name().unwrap().to_string(), s)
        })
        .collect()
}

fn package(parts: &[(&str, String)]) -> Vec<u8> {
    let rels = |list: &[(&str, &str)]| {
        let r: String =
            list.iter().enumerate().map(|(i, (k, t))| format!(r#"<Relationship Id="rId{}" Type="{RT}{k}" Target="{t}"/>"#, i + 1)).collect();
        format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">{r}</Relationships>"#)
    };
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let mut put = |name: &str, text: &str| {
        z.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(text.as_bytes()).unwrap();
    };
    put("_rels/.rels", &rels(&[("officeDocument", "word/document.xml"), ("extended-properties", "docProps/app.xml")]));
    put("word/_rels/document.xml.rels", &rels(&[("styles", "styles.xml"), ("settings", "settings.xml"), ("fontTable", "fontTable.xml")]));
    put("word/document.xml", &format!("<w:document {NS}><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p></w:body></w:document>"));
    for (name, text) in parts {
        put(name, text);
    }
    z.finish().unwrap().into_inner()
}

fn banded_style(sizes: &str) -> String {
    format!(
        r#"<w:styles {NS}><w:style w:type="table" w:styleId="B"><w:name w:val="B"/><w:tblPr>{sizes}</w:tblPr><w:tblStylePr w:type="band1Horz"><w:tcPr><w:shd w:val="clear" w:fill="FF0000"/></w:tcPr></w:tblStylePr></w:style></w:styles>"#
    )
}

fn sizes(parts: &[(&str, String)]) -> (Option<u32>, Option<u32>) {
    let d = doc4me_docx::read(&package(parts)).unwrap();
    let t = d.styles.get("B").unwrap().table.clone().unwrap();
    (t.band_size, t.col_band_size)
}

#[test]
fn bands_need_a_size_except_in_doc4me_s_older_files() {
    let app = |name: &str| {
        format!(
            r#"<Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Application>{name}</Application></Properties>"#
        )
    };
    let with = |s: &str, a: &str| sizes(&[("word/styles.xml", banded_style(s)), ("docProps/app.xml", app(a))]);
    // Word shows no bands for a style without a size.
    assert_eq!(with("", "Microsoft Office Word"), (None, None));
    // Doc4Me drew them, and left the size out: its older files look as they did.
    assert_eq!(with("", "Doc4Me"), (Some(1), None));
    assert_eq!(with(r#"<w:tblStyleRowBandSize w:val="2"/><w:tblStyleColBandSize w:val="0"/>"#, "Doc4Me"), (Some(2), Some(0)));
}

#[test]
fn built_in_table_styles_say_how_large_their_bands_are() {
    let files = unzip(&doc4me_docx::write(&Document::new()).unwrap());
    let styles = &files["word/styles.xml"];
    for (i, _) in styles.match_indices(r#"w:type="band1Horz""#) {
        let from = styles[..i].rfind("<w:style ").unwrap();
        assert!(styles[from..i].contains(r#"<w:tblStyleRowBandSize w:val="1"/>"#), "{}", &styles[from..i]);
    }
}

#[test]
fn even_bands_corner_cells_and_region_alignment_round_trip() {
    let part = |n: u8| PartFormat {
        fill: Some(Rgb(n, 0, 0)),
        chr: CharProps { italic: Some(true), italic_cs: Some(true), ..Default::default() },
        ..Default::default()
    };
    let parts = TableStyleParts {
        band_size: Some(1),
        col_band_size: Some(2),
        band2: part(1),
        col_band2: part(2),
        corners: [part(3), part(4), part(5), part(6)],
        aligns: [("firstRow".to_string(), Align::Center), ("band2Vert".to_string(), Align::Right)].into(),
        ..Default::default()
    };
    let mut d = Document::from_text("x");
    Arc::make_mut(&mut d.styles).upsert(Style {
        id: "T".into(),
        name: "T".into(),
        kind: StyleKind::Table,
        table: Some(parts.clone()),
        ..Default::default()
    });
    let r = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert_eq!(r.styles.get("T").unwrap().table.as_ref(), Some(&parts));
    // The top-left cell of a table with a header row and first column takes the corner's format.
    let mut t = doc4me_doc::Table::new(3, 3, 300.0);
    t.props.look.header_row = true;
    t.props.look.first_column = true;
    let st = r.styles.table_style("T").unwrap();
    let corner = region_of(&t, Some(&st), 0, 0, 1, 3);
    assert_eq!(st.parts.corner(corner).and_then(|c| c.fill), Some(Rgb(4, 0, 0)));
    assert_eq!(corner.parts().last(), Some("nwCell"));
}

fn merge_package(target: &str) -> Vec<u8> {
    let settings = format!(
        r#"<w:settings {NS}><w:zoom w:percent="100"/><w:mailMerge><w:mainDocumentType w:val="formLetters"/><w:dataType w:val="textFile"/><w:query w:val="SELECT * FROM people"/><w:dataSource r:id="rId7"/></w:mailMerge><w:trackRevisions/></w:settings>"#
    );
    let rels = format!(
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId7" Type="{RT}mailMergeSource" Target="{target}" TargetMode="External"/></Relationships>"#
    );
    package(&[("word/settings.xml", settings), ("word/_rels/settings.xml.rels", rels)])
}

#[test]
fn a_mail_merge_keeps_its_data_source() {
    let mut bytes = merge_package("file:///C:/lists/people.csv");
    for _ in 0..2 {
        let d = doc4me_docx::read(&bytes).unwrap();
        bytes = doc4me_docx::write(&d).unwrap();
        let files = unzip(&bytes);
        let (settings, rels) = (&files["word/settings.xml"], &files["word/_rels/settings.xml.rels"]);
        assert_eq!(settings.matches("<w:mailMerge").count(), 1, "{settings}");
        assert!(settings.contains("SELECT * FROM people") && rels.contains("file:///C:/lists/people.csv"), "{settings} {rels}");
        let id = settings.split("<w:dataSource r:id=\"").nth(1).and_then(|s| s.split('"').next()).unwrap();
        assert!(rels.contains(&format!("Id=\"{id}\"")), "{id}: {rels}");
        // In the schema's order.
        assert!(
            settings.find("<w:zoom") < settings.find("<w:mailMerge") && settings.find("<w:mailMerge") < settings.find("<w:trackRevisions"),
            "{settings}"
        );
    }
}

#[test]
fn a_mail_merge_without_its_source_is_left_out_whole() {
    let mut d = doc4me_docx::read(&merge_package("people.csv")).unwrap();
    d.passthrough.insert(doc4me_docx::MAIL_MERGE_RELS.into(), Arc::new(b"rId1\tmailMergeSource\tpeople.csv\n".to_vec()));
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    assert!(!files["word/settings.xml"].contains("mailMerge"), "{}", files["word/settings.xml"]);
    assert!(!files.get("word/_rels/settings.xml.rels").is_some_and(|r| r.contains("people.csv")));
}

#[test]
fn every_file_has_a_font_table_that_keeps_alternates_and_families() {
    let table = format!(
        r#"<w:fonts {NS}><w:font w:name="House Serif"><w:altName w:val="Georgia"/><w:family w:val="roman"/></w:font><w:font w:name="House Sans"><w:family w:val="swiss"/></w:font></w:fonts>"#
    );
    let d = doc4me_docx::read(&package(&[("word/fontTable.xml", table)])).unwrap();
    assert_eq!(d.settings.roman_fonts, ["House Serif"]);
    let files = unzip(&doc4me_docx::write(&d).unwrap());
    let out = &files["word/fontTable.xml"];
    assert!(out.contains(r#"<w:font w:name="House Serif"><w:altName w:val="Georgia"/><w:family w:val="roman"/>"#), "{out}");
    let new = unzip(&doc4me_docx::write(&Document::new()).unwrap());
    assert!(new["word/fontTable.xml"].contains(r#"<w:font w:name="Sarabun">"#), "{}", new["word/fontTable.xml"]);
}

/// Fonts the table classes as modern stay so, the East Asian ones (whose class says nothing about
/// their stand-in) aside.
#[test]
fn modern_fonts_are_read_and_written_back() {
    let table = format!(
        r#"<w:fonts {NS}><w:font w:name="House Fixed"><w:altName w:val="House Alt"/><w:charset w:val="00"/><w:family w:val="modern"/></w:font><w:font w:name="House Gothic"><w:charset w:val="80"/><w:family w:val="modern"/></w:font></w:fonts>"#
    );
    let d = doc4me_docx::read(&package(&[("word/fontTable.xml", table)])).unwrap();
    assert_eq!(d.settings.modern_fonts, ["House Fixed"]);
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    assert!(again.settings.modern_fonts.iter().any(|f| f == "House Fixed"), "{:?}", again.settings.modern_fonts);
}

/// Word 2003's indent rules are read from the compatibility settings and written once, whether the
/// file had them or the model turned them on.
#[test]
fn word_2003_indent_rules_round_trip() {
    let settings = |flag: &str| {
        format!(
            r#"<w:settings {NS}><w:compat><w:growAutofit/>{flag}<w:cachedColBalance/><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="11"/></w:compat></w:settings>"#
        )
    };
    for (flag, on) in [("<w:doNotSuppressIndentation/>", true), (r#"<w:doNotSuppressIndentation w:val="0"/>"#, false), ("", false)] {
        let mut d = doc4me_docx::read(&package(&[("word/settings.xml", settings(flag))])).unwrap();
        assert_eq!(d.settings.do_not_suppress_indentation, on, "{flag}");
        for want in [on, true, false] {
            d.settings.do_not_suppress_indentation = want;
            let bytes = doc4me_docx::write(&d).unwrap();
            let xml = unzip(&bytes)["word/settings.xml"].clone();
            assert!(xml.matches("<w:doNotSuppressIndentation").count() <= 1, "{xml}");
            assert_eq!(doc4me_docx::read(&bytes).unwrap().settings.do_not_suppress_indentation, want, "{flag} {want}: {xml}");
        }
    }
}
