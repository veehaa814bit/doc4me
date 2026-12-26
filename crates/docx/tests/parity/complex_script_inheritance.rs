//! Independent complex-script formatting through style inheritance and DOCX round trips.
//! Synthetic packages, written here; no external documents or installed fonts are needed.

use doc4me_doc::props::CharProps;
use doc4me_doc::{Document, Paragraph, Run};

fn package(run: &str, defaults: &str, styles: &str, paragraph_style: &str) -> Vec<u8> {
    let ns = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let root = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#;
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="s1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>"#;
    let document = format!(
        r#"<w:document {ns}><w:body><w:p><w:pPr>{paragraph_style}<w:bidi/></w:pPr><w:r><w:rPr>{run}</w:rPr><w:t>שָׁלוֹם ABC 123</w:t></w:r></w:p></w:body></w:document>"#
    );
    let styles = format!("<w:styles {ns}><w:docDefaults><w:rPrDefault><w:rPr>{defaults}</w:rPr></w:rPrDefault></w:docDefaults>{styles}</w:styles>");
    let mut z = crate::craft_zip::Writer::new();
    for (name, data) in [
        ("_rels/.rels", root),
        ("word/_rels/document.xml.rels", rels),
        ("word/document.xml", document.as_str()),
        ("word/styles.xml", styles.as_str()),
    ] {
        z.add(name, data.as_bytes(), crate::craft_zip::Compression::Deflated).unwrap();
    }
    z.finish().unwrap()
}

fn paragraph(d: &Document) -> &Paragraph {
    d.body.iter().find_map(|b| b.as_para()).unwrap()
}

/// `runs` without run direction and bidi language (in the formatting change too), adjacent equal
/// runs merged.
fn undirected(runs: &[Run]) -> Vec<Run> {
    let strip = |c: &mut CharProps| {
        c.rtl = None;
        c.lang_bidi = None;
    };
    let mut out: Vec<Run> = Vec::new();
    for r in runs {
        let mut props = r.props.clone();
        strip(&mut props);
        if let Some(ch) = props.fmt_change.as_mut() {
            strip(&mut ch.old);
        }
        match out.last_mut() {
            Some(last) if last.props == props => last.len += r.len,
            _ => out.push(Run { len: r.len, props }),
        }
    }
    out
}

fn check_generations(bytes: &[u8], check: impl Fn(&Document)) {
    let mut d = doc4me_docx::read(bytes).unwrap();
    for generation in 0..3 {
        check(&d);
        let next = doc4me_docx::read(&doc4me_docx::write(&d).unwrap()).unwrap();
        assert_eq!(paragraph(&next).text, paragraph(&d).text);
        if generation == 0 {
            // The first save splits the mixed Hebrew/Latin run by direction and names the
            // Hebrew's language; apart from that nothing changes.
            assert_eq!(undirected(&paragraph(&next).runs), undirected(&paragraph(&d).runs));
        } else {
            assert_eq!(paragraph(&next).runs, paragraph(&d).runs);
        }
        assert_eq!(paragraph(&next).props.bidi, Some(true));
        d = next;
    }
}

#[test]
fn complex_script_runs_take_bold_and_italic_only_from_bcs_and_ics() {
    // Word draws Thai marked `w:cs` with `<w:b/><w:i/>` and no `w:bCs`/`w:iCs` neither bold nor
    // italic, through a style too; a run not marked `w:cs`, as older writers leave Hebrew, still
    // borrows the Latin values (Word draws such Hebrew bold). The Latin text of every run keeps
    // `w:b` and `w:i`. Measured in Word for Windows.
    let styles = r#"
<w:style w:type="paragraph" w:styleId="LatinBold"><w:name w:val="LatinBold"/><w:rPr><w:b/><w:i/></w:rPr></w:style>
<w:style w:type="paragraph" w:styleId="BothBold"><w:name w:val="BothBold"/><w:rPr><w:bCs/><w:iCs/></w:rPr></w:style>"#;
    let cases = [
        (r#"<w:b/><w:i/><w:cs/>"#, "", false),
        (r#"<w:cs/>"#, r#"<w:pStyle w:val="LatinBold"/>"#, false),
        (r#"<w:b/><w:i/><w:cs/>"#, r#"<w:pStyle w:val="BothBold"/>"#, true),
        (r#"<w:b/><w:bCs/><w:i/><w:iCs/><w:cs/>"#, "", true),
        (r#"<w:b/><w:i/>"#, "", true),
    ];
    for (run, style, complex) in cases {
        check_generations(&package(run, "", styles, style), |d| {
            let p = paragraph(d);
            let c = d.styles.resolve_char(p.props.style.as_deref(), &p.runs[0].props);
            let cs = c.complex();
            assert_eq!((cs.bold, cs.italic), (complex, complex), "{run} {style}");
            let latin = run.contains("<w:b/>") || style.contains("LatinBold");
            assert_eq!((c.bold, c.italic), (latin, latin), "Latin text: {run} {style}");
        });
    }
}

/// `(w:rtl, w:lang)` elements of a run's current `w:rPr` and of its `w:rPrChange` "before" copy.
fn direction_markup(run: &str) -> (String, String) {
    let pick = |rpr: &str| -> String {
        rpr.split('<').filter(|t| t.starts_with("w:rtl") || t.starts_with("w:lang")).map(|t| format!("<{t}")).collect::<Vec<_>>().join("")
    };
    let (now, change) = run.split_once("<w:rPrChange").unwrap_or((run, ""));
    (pick(now), pick(change))
}
