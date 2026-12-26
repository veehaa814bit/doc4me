//! Page pictures, horizontal rules, arrowheads, dashes, picture brightness, link details and the
//! other small things a file says: read, kept by the model, and written back the same.

use std::io::{Read, Write};

use doc4me_doc::connector::{ArrowKind, ArrowSize, LineDash};
use doc4me_doc::para::ShapeKind;
use doc4me_doc::props::{Align, BreakClear, LinkHistory, Underline};
use doc4me_doc::{Document, InlineObject};

/// A 1 × 1 picture.
const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1F, 0x15, 0xC4,
    0x89, 0, 0, 0, 13, b'I', b'D', b'A', b'T', 0x78, 0x9C, 0x63, 0xF8, 0xCF, 0xC0, 0xF0, 0x1F, 0, 5, 0, 1, 0xFF, 0x89, 0x99, 0x3D, 0x1D, 0, 0, 0, 0,
    b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
];

fn docx(head: &str, body: &str, settings: &str) -> Vec<u8> {
    let root = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/settings" Target="settings.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/bg.png"/><Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/hyperlink" Target="https://example.org/" TargetMode="External"/></Relationships>"#;
    let types = r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Default Extension="png" ContentType="image/png"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#;
    let ns = concat!(
        r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" "#,
        r#"xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office" "#,
        r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" "#,
        r#"xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#
    );
    let document = format!("<w:document {ns}>{head}<w:body>{body}<w:sectPr/></w:body></w:document>");
    let settings = format!("<w:settings {ns}>{settings}</w:settings>");
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in [
        ("[Content_Types].xml", types.as_bytes()),
        ("_rels/.rels", root.as_bytes()),
        ("word/document.xml", document.as_bytes()),
        ("word/_rels/document.xml.rels", rels.as_bytes()),
        ("word/settings.xml", settings.as_bytes()),
        ("word/media/bg.png", PNG),
    ] {
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(bytes).unwrap();
    }
    zip.finish().unwrap().into_inner()
}

fn part(bytes: &[u8], name: &str) -> String {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut xml = String::new();
    zip.by_name(name).unwrap().read_to_string(&mut xml).unwrap();
    xml
}

/// The document, and what it reads as after a save.
fn both(bytes: &[u8]) -> [Document; 2] {
    let d = doc4me_docx::read(bytes).unwrap();
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    [d, again]
}

fn first_object(d: &Document) -> &InlineObject {
    d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).next().expect("an object")
}

fn shape(sppr: &str) -> String {
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="1" name="s"/><a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm>{sppr}</wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

#[test]
fn a_page_picture_is_kept_over_the_page_color() {
    let head = r##"<w:background w:color="FFEEDD"><v:background id="b" o:bwmode="white"><v:fill r:id="rId2" o:title="Paper" recolor="t" type="tile"/></v:background></w:background>"##;
    let bytes = docx(head, "<w:p/>", "<w:displayBackgroundShape/>");
    for d in both(&bytes) {
        let pic = d.settings.page_picture.as_ref().expect("the page picture");
        assert_eq!((pic.fill_type.as_str(), pic.title.as_str()), ("tile", "Paper"));
        assert_eq!(d.media.get(&pic.media).map(|b| b.as_slice()), Some(PNG));
        assert!(d.settings.page_color.is_some());
    }
    // A picture alone turns the background on, and one taken away leaves nothing behind.
    let mut d = doc4me_docx::read(&bytes).unwrap();
    d.settings.page_color = None;
    let out = doc4me_docx::write(&d).unwrap();
    assert!(part(&out, "word/settings.xml").contains("w:displayBackgroundShape"));
    d.settings.page_picture = None;
    let out = doc4me_docx::write(&d).unwrap();
    assert!(!part(&out, "word/document.xml").contains("w:background"));
}

#[test]
fn a_horizontal_rule_keeps_its_share_of_the_line() {
    let rule = |attrs: &str, width: &str| {
        docx(
            "",
            &format!(
                r##"<w:p><w:r><w:pict><v:rect id="r" style="width:{width};height:1.5pt" {attrs} fillcolor="#a0a0a0" stroked="f"/></w:pict></w:r></w:p>"##
            ),
            "",
        )
    };
    let hr = |d: &Document| match first_object(d) {
        InlineObject::Shape { extra, fill, .. } => (extra.hr.expect("a rule"), *fill),
        o => panic!("{o:?}"),
    };
    for d in both(&rule(r#"o:hr="t" o:hrpct="500" o:hralign="center" o:hrstd="t""#, "0")) {
        let (h, fill) = hr(&d);
        assert_eq!((h.pct, h.align, h.standard), (50.0, Align::Center, true));
        assert!(fill.is_some());
        assert_eq!(h.width(400.0, 0.0), 200.0);
        assert_eq!(h.left(10.0, 400.0, 200.0), 110.0);
    }
    // No percentage and no width: the whole line; a width alone: that width.
    assert_eq!(hr(&both(&rule(r#"o:hr="t""#, "0"))[1]).0.pct, 100.0);
    let own = hr(&both(&rule(r#"o:hr="t" o:hrpct="0" o:hralign="right""#, "120pt"))[1]).0;
    assert_eq!((own.pct, own.align, own.width(400.0, 120.0)), (0.0, Align::Right, 120.0));
    // Junk percentages are the default, not a crash.
    assert_eq!(hr(&both(&rule(r#"o:hr="t" o:hrpct="NaN""#, "0"))[1]).0.pct, 100.0);
}

#[test]
fn arrowheads_keep_their_kind_and_size() {
    let line = shape(
        r#"<a:prstGeom prst="straightConnector1"><a:avLst/></a:prstGeom><a:ln w="12700"><a:solidFill><a:srgbClr val="FF0000"/></a:solidFill><a:headEnd type="oval" w="sm" len="lg"/><a:tailEnd type="stealth"/></a:ln>"#,
    );
    for d in both(&docx("", &line, "")) {
        let InlineObject::Shape { extra, .. } = first_object(&d) else { panic!() };
        assert!(extra.arrow_start && extra.arrow_end);
        assert_eq!((extra.start_style.kind, extra.end_style.kind), (ArrowKind::Oval, ArrowKind::Stealth));
        assert_eq!((extra.start_style.width, extra.start_style.length), (ArrowSize::Small, ArrowSize::Large));
    }
}

#[test]
fn shapes_keep_their_own_presets() {
    for (prst, kind) in [
        ("frame", ShapeKind::Frame),
        ("rtTriangle", ShapeKind::RightTriangle),
        ("leftArrow", ShapeKind::ArrowLeft),
        ("upArrow", ShapeKind::ArrowUp),
        ("downArrow", ShapeKind::ArrowDown),
        ("flowChartOr", ShapeKind::FlowchartOr),
    ] {
        let body = shape(&format!(r#"<a:prstGeom prst="{prst}"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#));
        for d in both(&docx("", &body, "")) {
            let InlineObject::Shape { kind: got, .. } = first_object(&d) else { panic!() };
            assert_eq!(*got, kind, "{prst}");
        }
    }
    let body = shape(
        r#"<a:prstGeom prst="frame"><a:avLst><a:gd name="adj1" fmla="val 30000"/></a:avLst></a:prstGeom><a:solidFill><a:srgbClr val="00FF00"/></a:solidFill>"#,
    );
    for d in both(&docx("", &body, "")) {
        let InlineObject::Shape { extra, .. } = first_object(&d) else { panic!() };
        assert_eq!(extra.corner, Some(30_000));
    }
}

#[test]
fn custom_dashes_and_outline_gradients_survive() {
    let body = shape(
        r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:ln w="12700"><a:gradFill><a:gsLst><a:gs pos="0"><a:srgbClr val="FF0000"/></a:gs><a:gs pos="100000"><a:srgbClr val="0000FF"/></a:gs></a:gsLst><a:lin ang="5400000"/></a:gradFill><a:custDash><a:ds d="200000" sp="150000"/><a:ds d="50%" sp="100%"/></a:custDash></a:ln>"#,
    );
    for d in both(&docx("", &body, "")) {
        let InlineObject::Shape { extra, stroke, .. } = first_object(&d) else { panic!() };
        assert_eq!(extra.dash, LineDash::Custom(vec![(200_000, 150_000), (50_000, 100_000)]));
        assert_eq!(&*extra.dash.pattern(), &[2.0, 1.5, 0.5, 1.0]);
        let g = extra.line_gradient.as_ref().expect("the outline's gradient");
        assert_eq!(g.stops.len(), 2);
        assert_eq!(Some(g.main_color()), *stroke, "the colour drawn stands for the gradient");
    }
    // A pattern that goes nowhere, or a hostile one, is bounded.
    assert!(LineDash::Custom(vec![(0, 0)]).pattern().is_empty());
    assert!(LineDash::Custom(vec![(u32::MAX, u32::MAX); 500]).pattern().iter().all(|v| *v <= 1000.0));
}

#[test]
fn vml_fills_fade_and_dash() {
    let rect = |attrs: &str, inner: &str| {
        docx("", &format!(r##"<w:p><w:r><w:pict><v:rect style="width:90pt;height:40pt" {attrs}>{inner}</v:rect></w:pict></w:r></w:p>"##), "")
    };
    let look = |d: &Document| match first_object(d) {
        InlineObject::Shape { extra, .. } => extra.clone(),
        o => panic!("{o:?}"),
    };
    let bytes =
        rect(r##"fillcolor="#ff0000""##, r##"<v:fill type="gradient" color2="blue" focus="50%"/><v:stroke dashstyle="dash" opacity=".25"/>"##);
    for d in both(&bytes) {
        let e = look(&d);
        let g = e.gradient.as_ref().expect("a gradient");
        assert_eq!(
            g.stops.iter().map(|s| (s.pos, s.color.hex())).collect::<Vec<_>>(),
            [(0.0, "FF0000".into()), (50.0, "0000FF".into()), (100.0, "FF0000".into())]
        );
        assert_eq!(e.dash, LineDash::MediumDash);
        assert_eq!(e.line_transparency.round(), 75.0);
    }
    let e = look(&both(&rect(r##"fillcolor="#ff0000""##, r#"<v:fill opacity="32768f"/><v:stroke dashstyle="2 1 0 1"/>"#))[1]);
    assert_eq!(e.fill_transparency.round(), 50.0);
    assert_eq!(e.dash, LineDash::Custom(vec![(200_000, 100_000), (0, 100_000)]));
    // Junk is a solid line and a plain fill.
    let e = look(
        &both(&rect(
            r#"fillcolor="red""#,
            r#"<v:fill type="gradient" color2="??" colors="x;y" angle="NaN" focus="wide"/><v:stroke dashstyle="1 nan 9e99"/>"#,
        ))[0],
    );
    assert_eq!(e.dash, LineDash::Solid);
}

#[test]
fn picture_brightness_contrast_and_fade_survive() {
    let body = r#"<w:p><w:r><w:drawing><wp:inline><wp:extent cx="1270000" cy="635000"/><wp:docPr id="1" name="p"/><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="p"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed="rId2"><a:alphaModFix amt="40000"/><a:lum bright="20000" contrast="-30000"/></a:blip><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1270000" cy="635000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let [d, again] = both(&docx("", body, ""));
    let fx = |d: &Document| match first_object(d) {
        InlineObject::Image { float, .. } => float.pic_fx,
        o => panic!("{o:?}"),
    };
    assert_ne!(fx(&d), Default::default());
    assert_eq!(fx(&d), fx(&again));
    assert!((fx(&d).opacity() - 0.4).abs() < 1e-3);
    assert!(fx(&d).changes_pixels());
}

#[test]
fn hyperlinks_keep_their_screentip_location_and_history() {
    let body = r#"<w:p><w:hyperlink r:id="rId3" w:tooltip="Read &amp; enjoy" w:docLocation="part2" w:history="0"><w:r><w:t>one</w:t></w:r></w:hyperlink><w:hyperlink r:id="rId3"><w:r><w:t>two</w:t></w:r></w:hyperlink><w:hyperlink r:id="rId3" w:history="1"><w:r><w:t>three</w:t></w:r></w:hyperlink></w:p>"#;
    let bytes = docx("", body, "");
    for d in both(&bytes) {
        let p = d.body[0].as_para().unwrap();
        let info = |off: usize| p.props_of_char(off).link_info.clone();
        let one = info(0).expect("details");
        assert_eq!(p.props_of_char(0).link_tooltip(), Some("Read & enjoy"));
        assert_eq!((one.location.as_deref(), one.history), (Some("part2"), Some(LinkHistory::Off)));
        assert_eq!(info(3).unwrap().history, Some(LinkHistory::Omitted));
        assert_eq!(info(6), None);
    }
    let out = part(&doc4me_docx::write(&doc4me_docx::read(&bytes).unwrap()).unwrap(), "word/document.xml");
    assert_eq!(out.matches("<w:hyperlink ").count(), 3, "links that differ in more than their target stay apart: {out}");
}

#[test]
fn line_breaks_keep_what_they_clear() {
    let body =
        r#"<w:p><w:r><w:t>a</w:t><w:br w:type="textWrapping" w:clear="all"/><w:t>b</w:t><w:br w:clear="left"/><w:br/><w:t>c</w:t></w:r></w:p>"#;
    for d in both(&docx("", body, "")) {
        let p = d.body[0].as_para().unwrap();
        assert_eq!(p.text, "a\nb\n\nc");
        let clears: Vec<_> = [0, 1, 2, 3, 4, 5].map(|o| p.props_of_char(o).break_clear).to_vec();
        assert_eq!(clears, [None, Some(BreakClear::All), None, Some(BreakClear::Left), None, None]);
    }
}

#[test]
fn heavy_and_long_underlines_keep_their_style() {
    for (name, u) in [
        ("dottedHeavy", Underline::DottedHeavy),
        ("dashedHeavy", Underline::DashHeavy),
        ("dashLong", Underline::LongDash),
        ("dashLongHeavy", Underline::LongDashHeavy),
        ("dashDotHeavy", Underline::DotDashHeavy),
        ("dashDotDotHeavy", Underline::DotDotDashHeavy),
        ("wavyHeavy", Underline::WaveHeavy),
        ("wavyDouble", Underline::DoubleWave),
    ] {
        let body = format!(r#"<w:p><w:r><w:rPr><w:u w:val="{name}"/></w:rPr><w:t>x</w:t></w:r></w:p>"#);
        for d in both(&docx("", &body, "")) {
            assert_eq!(d.body[0].as_para().unwrap().props_of_char(0).underline, Some(u), "{name}");
        }
    }
}

#[test]
fn page_and_compatibility_switches_are_read_written_and_turned_off() {
    let settings = r#"<w:gutterAtTop/><w:hideSpellingErrors/><w:hideGrammaticalErrors/><w:rsids><w:rsidRoot w:val="00A1"/></w:rsids><w:compat><w:doNotExpandShiftReturn/><w:useFELayout/><w:allowSpaceOfSameStyleInTable/><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="14"/></w:compat>"#;
    let bytes = docx("", "<w:p/>", settings);
    let on = |s: &doc4me_doc::Settings| {
        [s.gutter_at_top, s.hide_spelling_errors, s.hide_grammar_errors, s.do_not_expand_shift_return, s.allow_space_of_same_style_in_table]
    };
    for d in both(&bytes) {
        assert_eq!(on(&d.settings), [true; 5]);
    }
    let mut d = doc4me_docx::read(&bytes).unwrap();
    let xml = part(&doc4me_docx::write(&d).unwrap(), "word/settings.xml");
    for name in ["w:gutterAtTop", "w:hideSpellingErrors", "w:doNotExpandShiftReturn", "w:useFELayout", "w:allowSpaceOfSameStyleInTable"] {
        assert_eq!(xml.matches(&format!("<{name}")).count(), 1, "{name}: {xml}");
    }
    assert!(xml.find("<w:doNotExpandShiftReturn") < xml.find("<w:useFELayout"), "{xml}");
    let s = &mut d.settings;
    (s.gutter_at_top, s.hide_spelling_errors, s.hide_grammar_errors) = (false, false, false);
    (s.do_not_expand_shift_return, s.allow_space_of_same_style_in_table) = (false, false);
    let out = doc4me_docx::write(&d).unwrap();
    assert_eq!(on(&doc4me_docx::read(&out).unwrap().settings), [false; 5]);
    assert!(part(&out, "word/settings.xml").contains("w:useFELayout"), "what the model doesn't hold stays");
}

#[test]
fn corporate_authors_and_translators_survive() {
    let mut d = Document::new();
    d.sources.push(doc4me_doc::Source {
        tag: "Wor21".into(),
        kind: "report".into(),
        corporate: "World Health Organization".into(),
        translator: "Chen, Mei; Rivera, Alex".into(),
        title: "Hearing".into(),
        ..Default::default()
    });
    let again = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
    let s = &again.sources[0];
    assert_eq!((s.corporate.as_str(), s.author.as_str()), ("World Health Organization", ""));
    assert_eq!(s.translator, "Chen, Mei; Rivera, Alex");
}
