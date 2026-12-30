//! Pasted text whose colour can't be read where it lands (#8207): text copied from a dark web page
//! or application must not come out white on a white page.

use serde_json::{Value, json};

use doc4me_doc::{CharProps, Document, StoryRef};

use crate::Session;

fn s() -> Session {
    Session::new(Document::new())
}

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn props_at(s: &Session, off: usize) -> CharProps {
    s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).map(|p| p.props_of_char(off).clone()).unwrap_or_default()
}

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// Text copied from Dark Mode websites (e.g. Safari/ChatGPT) carries white or very light
/// foreground colours without a dark background; pasting onto a light page clears those
/// unreadable colours to automatic while keeping emphasis and intentional accents (#8207).
#[test]
fn pasting_dark_mode_html_without_background_clears_unreadable_text_color() {
    for (html, plain) in [
        (r#"<p style="color: rgb(255, 255, 255)"><b>Bold</b> and <i>italic</i></p>"#, "Bold and italic"),
        (r#"<span style="color: rgb(236, 236, 236)">ChatGPT response</span>"#, "ChatGPT response"),
        (
            r#"<body style="background-color: rgb(33, 33, 33); color: rgb(255, 255, 255)"><p style="color: rgb(236, 236, 236)">Nested white</p></body>"#,
            "Nested white",
        ),
        (r#"<span style="background-color: rgba(255, 255, 255, 0.1); color: rgb(236, 236, 236)">Inline code</span>"#, "Inline code"),
    ] {
        let mut s = self::s();
        run(&mut s, "edit.paste", json!({"text": plain, "html": html}));
        assert_eq!(text(&s), plain, "{html}");
        let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
        assert!(p.runs.iter().all(|r| r.props.color.is_none()), "unreadable dark-mode colour cleared: {html}");
        assert_eq!(p.mark.color, None, "paragraph mark colour cleared: {html}");
        let issues = crate::cmd::accessibility::check(&s.doc);
        assert!(!issues.iter().any(|i| i["rule"] == "contrast"), "no contrast warning after paste: {issues:?}");
    }
    // Emphasis survives alongside the colour normalisation.
    let mut s = self::s();
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Bold and italic",
            "html": r#"<p style="color: rgb(255, 255, 255)"><b>Bold</b> and <i>italic</i></p>"#,
        }),
    );
    let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p.props_of_char(0).bold, Some(true));
    assert_eq!(p.props_of_char(9).italic, Some(true));
}

/// Muted Dark Mode greys are only cleared when the pasted content shows a dark source, such as a
/// dark background elsewhere in the fragment; plain light-page greys such as `#999999` (2.85 on
/// white) and Office's `#A6A6A6` (2.43) are intentional and kept (#8207 review).
#[test]
fn paste_grey_text_is_cleared_only_with_a_dark_source_in_the_fragment() {
    use doc4me_doc::{Rgb, TextColor};
    let dark_div = r#"<div style="background-color:#1e1e1e;color:#ffffff"><p>dark</p></div>"#;
    for grey in ["#999999", "#A6A6A6"] {
        let mut s = self::s();
        let html = format!(r#"<p><span style="color:{grey}">Grey</span></p>"#);
        run(&mut s, "edit.paste", json!({"text": "Grey", "html": html}));
        let c = s.doc.body[0].as_para().unwrap().props_of_char(0).color;
        assert!(matches!(c, Some(TextColor::Rgb(_))), "light-page grey {grey} is kept: {c:?}");
    }
    // Same greys next to a dark background in the fragment: Dark Mode theme text, cleared.
    for grey in ["#9CA3AF", "#B4B4B4", "#A9B1D6", "rgba(235, 235, 245, 0.6)"] {
        let mut s = self::s();
        let html = format!(r#"<p><span style="color:{grey}">Grey</span></p>{dark_div}"#);
        run(&mut s, "edit.paste", json!({"text": "Grey\ndark", "html": html}));
        let c = s.doc.body[0].as_para().unwrap().props_of_char(0).color;
        assert_eq!(c, None, "dark-source grey {grey} is cleared on a white page");
    }
    // Whites below the 1.8 limit are cleared with or without a dark source.
    for white in ["#FFFFFF", "#ECECEC", "#D4D4D4"] {
        let mut s = self::s();
        let html = format!(r#"<p><span style="color:{white}">Pale</span></p>"#);
        run(&mut s, "edit.paste", json!({"text": "Pale", "html": html}));
        assert_eq!(s.doc.body[0].as_para().unwrap().props_of_char(0).color, None, "{white}");
    }
    // Light-page grey inside a pasted table's cell on a white page is kept too.
    let mut s = self::s();
    run(&mut s, "edit.paste", json!({"text": "Cell", "html": r#"<table><tr><td><span style="color:#999999">Cell</span></td></tr></table>"#}));
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    let c = t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color;
    assert_eq!(c, Some(TextColor::Rgb(Rgb(0x99, 0x99, 0x99))));
}

/// White text on its own coloured fill keeps its colour (the fill came with the text), whether
/// the fill is a table cell, a run shading or the pasted paragraph's own shading; black on a dark
/// source fill is still fixed (#8207 review).
#[test]
fn paste_keeps_white_text_on_its_own_coloured_fill() {
    use doc4me_doc::{Rgb, TextColor};
    let white = Some(TextColor::Rgb(Rgb::WHITE));
    for fill in ["#4CAF50", "#ED7D31", "#70AD47", "#5B9BD5"] {
        let hex = u32::from_str_radix(&fill[1..], 16).unwrap();
        // Table header cell, pasted into the body.
        let mut s = self::s();
        let html = format!(r#"<table><tr><td style="background-color:{fill};color:#ffffff">Head</td></tr></table>"#);
        run(&mut s, "edit.paste", json!({"text": "Head", "html": html}));
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, white, "cell {fill}");

        // Same table pasted over the cell of an existing table (paste_cells path).
        let mut s = self::s();
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        let html = format!(r#"<table><tr><td style="background-color:{fill};color:#ffffff">Head</td></tr></table>"#);
        run(&mut s, "edit.paste", json!({"text": "Head", "html": html}));
        let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
        assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, white, "cell overwrite {fill}");

        // Run shading.
        let mut s = self::s();
        let html = format!(r#"<p><span style="background-color:{fill};color:#ffffff">Chip</span></p>"#);
        run(&mut s, "edit.paste", json!({"text": "Chip", "html": html}));
        assert_eq!(s.doc.body[0].as_para().unwrap().props_of_char(0).color, white, "run shading {fill}");

        // The pasted paragraph's own shading (two blocks so the paragraph keeps its properties).
        let mut s = self::s();
        let html = format!(r#"<p style="background-color:{fill};color:#ffffff">one</p><p style="background-color:{fill};color:#ffffff">two</p>"#);
        run(&mut s, "edit.paste", json!({"text": "one\ntwo", "html": html}));
        for (i, b) in s.doc.body.iter().take(2).enumerate() {
            let p = b.as_para().unwrap();
            assert_eq!(p.props.shading, Some(Rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)), "paragraph {i} keeps its shading");
            assert_eq!(p.props_of_char(0).color, white, "paragraph shading {fill}");
        }
    }
    // The 1.8 limit still applies to source fills: black on a near-black cell is fixed.
    let mut s = self::s();
    run(
        &mut s,
        "edit.paste",
        json!({"text": "Hidden", "html": r#"<table><tr><td style="background-color:#111111;color:#000000">Hidden</td></tr></table>"#}),
    );
    let t = s.doc.body.iter().find_map(|b| b.as_table()).unwrap();
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, white, "black on black fixed");
}

/// Paste Special › Keep formatting adds the space after sentence punctuation that a plain paste
/// adds (#8207 review).
#[test]
fn paste_special_keep_formatting_adds_the_space_after_sentence_punctuation() {
    let mut texts = Vec::new();
    for cmd in ["edit.paste", "edit.pasteSpecial"] {
        let mut s = self::s();
        run(&mut s, "document.setText", json!({"text": "alpha"}));
        run(&mut s, "select.all", json!({}));
        run(&mut s, "edit.copy", json!({}));
        run(&mut s, "document.setText", json!({"text": "alpha Done."}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, cmd, if cmd == "edit.paste" { json!({}) } else { json!({"as": "formatted"}) });
        texts.push(text(&s));
    }
    assert_eq!(texts[0], "alpha Done. alpha");
    assert_eq!(texts[1], texts[0], "Keep formatting spaces the paste like Paste does");
}

/// Intentional colours with adequate contrast and dark-mode text inside a preserved dark
/// container are kept, while white text merged into an existing unshaded paragraph is cleared (#8207).
#[test]
fn paste_preserves_intentional_colors_and_checks_effective_destination_background() {
    // Saturated accent colours and medium greys stay intact on white pages.
    let mut s = self::s();
    let html = concat!(
        r#"<p>"#,
        r#"<span style="color: #ff0000">red</span> "#,
        r#"<span style="color: #58a6ff">link</span> "#,
        r#"<span style="color: #ffa500">orange</span> "#,
        r#"<span style="color: #808080">grey</span>"#,
        r#"</p>"#,
    );
    run(&mut s, "edit.paste", json!({"text": "red link orange grey", "html": html}));
    let p = s.doc.body.first().and_then(|b| b.as_para()).unwrap();
    assert_eq!(p.props_of_char(0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb(0xff, 0x00, 0x00))));
    assert_eq!(p.props_of_char(4).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb(0x58, 0xa6, 0xff))));
    assert_eq!(p.props_of_char(9).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb(0xff, 0xa5, 0x00))));
    assert_eq!(p.props_of_char(16).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb(0x80, 0x80, 0x80))));

    // Multi-block dark container pasted into an existing non-empty unshaded paragraph with its
    // own properties: multi-paragraph paste adopts the first paragraph's formatting (#3319), so
    // both paragraphs keep the dark shading and white text.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "Prefix "}));
    run(&mut s, "para.align", json!({"value": "left"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "one\ntwo",
            "html": r#"<div style="background-color:#1e1e1e;color:#ffffff"><p>one</p><p>two</p></div>"#,
        }),
    );
    assert_eq!(text(&s), "Prefix one\ntwo");
    let first = s.doc.body[0].as_para().unwrap();
    let second = s.doc.body[1].as_para().unwrap();
    assert_eq!(first.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    assert_eq!(first.props_of_char(7).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));
    assert_eq!(second.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    assert_eq!(second.props_of_char(0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));

    // Single-paragraph dark container pasted into a non-empty paragraph (even with empty props)
    // leaves destination unshaded and clears white text.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "Prefix "}));
    run(&mut s, "caret.docEnd", json!({}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "one",
            "html": r#"<div style="background-color:#1e1e1e;color:#ffffff">one</div>"#,
        }),
    );
    assert_eq!(text(&s), "Prefix one");
    let p = s.doc.body[0].as_para().unwrap();
    assert_eq!(p.props.shading, None);
    assert_eq!(p.props_of_char(7).color, None);

    // Selecting the entire paragraph before pasting leaves the destination empty, so the dark
    // container shading and white text are both kept.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "Replace me"}));
    run(&mut s, "select.all", json!({}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "dark",
            "html": r#"<div style="background-color:#1e1e1e;color:#ffffff">dark</div>"#,
        }),
    );
    let p = s.doc.body[0].as_para().unwrap();
    assert_eq!(p.props.shading, Some(doc4me_doc::Rgb(0x1e, 0x1e, 0x1e)));
    assert_eq!(p.props_of_char(0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));
}

/// RTF payloads and Paste Special (HTML/RTF) also normalise unreadable foreground colours, while
/// dark document pages, dark text boxes, and Doc4Me's own internal copy keep white text (#8207).
#[test]
fn rtf_paste_special_dark_destinations_and_internal_copy_contrast() {
    // RTF with white foreground and no background.
    let mut s = self::s();
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "White RTF",
            "rtf": r"{\rtf1\ansi{\colortbl;\red255\green255\blue255;}\cf1 White RTF}",
        }),
    );
    assert_eq!(text(&s), "White RTF");
    assert_eq!(props_at(&s, 0).color, None);

    // Paste Special as HTML.
    let mut s = self::s();
    run(
        &mut s,
        "edit.pasteSpecial",
        json!({
            "as": "html",
            "text": "Special",
            "html": r#"<span style="color:#ffffff">Special</span>"#,
        }),
    );
    assert_eq!(props_at(&s, 0).color, None);

    // Dark document page keeps white text and replaces unreadable black-on-black text with an
    // explicit contrasting colour (because Auto draws black without run shading).
    let mut s = self::s();
    s.doc.settings.page_color = Some(doc4me_doc::Rgb::BLACK);
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "White Black",
            "html": r#"<p><span style="color:#ffffff">White</span> <span style="color:#000000">Black</span></p>"#,
        }),
    );
    assert_eq!(props_at(&s, 0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));
    let Some(doc4me_doc::TextColor::Rgb(replaced)) = props_at(&s, 6).color else {
        panic!("black text on black page gets an explicit contrasting colour: {:?}", props_at(&s, 6).color);
    };
    let ratio = crate::cmd::accessibility::contrast_ratio(replaced, doc4me_doc::Rgb::BLACK);
    assert!(ratio >= 4.5, "replacement {replaced:?} on the black page: {ratio:.2}:1");
    let layout = s.layout();
    let draws = doc4me_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
    let drawn_colors: Vec<(&str, doc4me_doc::Rgb)> = draws
        .iter()
        .filter_map(|d| match d {
            doc4me_layout::display::Draw::Glyphs { text, color, .. } if !text.trim().is_empty() => Some((text.as_str(), *color)),
            _ => None,
        })
        .collect();
    assert_eq!(drawn_colors.iter().map(|(t, _)| *t).collect::<Vec<_>>(), ["White", "Black"]);
    for (word, color) in &drawn_colors {
        let ratio = crate::cmd::accessibility::contrast_ratio(*color, doc4me_doc::Rgb::BLACK);
        assert!(ratio >= 4.5, "{word} is drawn {color:?} on the black page: {ratio:.2}:1");
    }

    // Unshaded white page keeps automatic (`None`) drawing black for cleared white text.
    let mut s = self::s();
    run(&mut s, "edit.paste", json!({"text": "Auto", "html": r#"<span style="color:#ffffff">Auto</span>"#}));
    assert_eq!(props_at(&s, 0).color, None);
    let layout = s.layout();
    let draws = doc4me_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
    let white_page_colors: Vec<doc4me_doc::Rgb> = draws
        .iter()
        .filter_map(|d| match d {
            doc4me_layout::display::Draw::Glyphs { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert!(!white_page_colors.is_empty());
    for color in white_page_colors {
        let ratio = crate::cmd::accessibility::contrast_ratio(color, doc4me_doc::Rgb::WHITE);
        assert!(ratio >= 4.5, "the pasted text is drawn {color:?} on the white page: {ratio:.2}:1");
    }

    // Dark-filled text box preserves white text.
    let mut s = self::s();
    let tb = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    let obj = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().objects.last_mut().unwrap();
    let doc4me_doc::para::InlineObject::Shape { fill, .. } = obj else { panic!("expected shape") };
    *fill = Some(doc4me_doc::Rgb(0x18, 0x18, 0x18));
    run(&mut s, "caret.set", json!({"pos": {"story": {"part": tb}, "path": [0], "off": 0}}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Box",
            "html": r#"<span style="color:#ffffff">Box</span>"#,
        }),
    );
    let tb_para = s.doc.para(doc4me_doc::StoryRef::Part(tb), &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(tb_para.props_of_char(0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));

    // Solid-white text box clears white text so the inserted glyphs draw black.
    let mut s = self::s();
    let tb_white = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    let obj = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().objects.last_mut().unwrap();
    let doc4me_doc::para::InlineObject::Shape { fill, .. } = obj else { panic!("expected shape") };
    *fill = Some(doc4me_doc::Rgb::WHITE);
    run(&mut s, "caret.set", json!({"pos": {"story": {"part": tb_white}, "path": [0], "off": 0}}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Box",
            "html": r#"<span style="color:#ffffff">Box</span>"#,
        }),
    );
    let tb_para = s.doc.para(doc4me_doc::StoryRef::Part(tb_white), &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(tb_para.props_of_char(0).color, None);
    let layout = s.layout();
    let draws = doc4me_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
    let box_colors: Vec<doc4me_doc::Rgb> = draws
        .iter()
        .filter_map(|d| match d {
            doc4me_layout::display::Draw::Glyphs { text, color, .. } if text.contains("Box") => Some(*color),
            _ => None,
        })
        .collect();
    assert!(!box_colors.is_empty());
    for color in box_colors {
        let ratio = crate::cmd::accessibility::contrast_ratio(color, doc4me_doc::Rgb::WHITE);
        assert!(ratio >= 4.5, "the pasted text is drawn {color:?} in the white text box: {ratio:.2}:1");
    }

    // Pasting a dark HTML table into an unshaded Doc4Me table keeps the copied cell's dark shading
    // (#10266), so its white text stays readable on the fill it lands on; Paste as Nested Table keeps both too.
    for cmd in ["edit.paste", "edit.pasteNestedTable"] {
        let mut s = self::s();
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        run(
            &mut s,
            cmd,
            json!({
                "text": "Cell",
                "html": r#"<table><tr><td style="background-color:#111111;color:#ffffff">Cell</td></tr></table>"#,
            }),
        );
        let t = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        let (cell, cell_para) = match cmd {
            "edit.paste" => (&t.rows[0].cells[0], t.rows[0].cells[0].blocks[0].as_para().unwrap()),
            _ => {
                let inner = t.rows[0].cells[0].blocks.iter().find_map(|b| b.as_table()).unwrap();
                (&inner.rows[0].cells[0], inner.rows[0].cells[0].blocks[0].as_para().unwrap())
            }
        };
        assert_eq!(cell.props.shading, Some(doc4me_doc::Rgb(0x11, 0x11, 0x11)), "{cmd}");
        assert_eq!(cell_para.props_of_char(0).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)), "{cmd}");
    }

    // Doc4Me's own internal copy preserves intentionally white text.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "Mine"}));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "format.color", json!({"color": "FFFFFF"}));
    run(&mut s, "edit.copy", json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(props_at(&s, 4).color, Some(doc4me_doc::TextColor::Rgb(doc4me_doc::Rgb::WHITE)));
}

/// Every glyph run on the first page that contains `word` is drawn with at least 4.5:1 contrast
/// against `backdrop`.
fn assert_drawn_readable(s: &mut Session, word: &str, backdrop: doc4me_doc::Rgb) {
    let layout = s.layout();
    let draws = doc4me_layout::display::page_display(&s.doc, &layout.pages[0], &Default::default());
    let colors: Vec<doc4me_doc::Rgb> = draws
        .iter()
        .filter_map(|d| match d {
            doc4me_layout::display::Draw::Glyphs { text, color, .. } if text.contains(word) => Some(*color),
            _ => None,
        })
        .collect();
    assert!(!colors.is_empty(), "{word} is drawn");
    for color in colors {
        let ratio = crate::cmd::accessibility::contrast_ratio(color, backdrop);
        assert!(ratio >= 4.5, "{word} is drawn {color:?} on {backdrop:?}: {ratio:.2}:1");
    }
}

/// Edge cases for paste contrast normalisation (#8207 review):
/// - inherited character shading from destination paragraph style keeps white text readable;
/// - linked text boxes with disagreeing fills do not clear white text using only the first box;
/// - non-collapsed selection resolves destination paragraph properties after deleting selection;
/// - per-cell table-region style keeps direct white text from drawing white on an unshaded cell;
/// - a table pasted over a cell (cell overwrite) is normalised after the destination cells are kept;
/// - table-wide `t.props.shading` (not drawn by layout) is ignored so dark text stays intact.
#[test]
fn paste_contrast_edge_cases_match_layout_and_selection_deletion() {
    use doc4me_doc::props::{CharProps, Rgb, TextColor};
    use doc4me_doc::styles::{PartFormat, Style, StyleKind};
    use doc4me_doc::table_part::TablePart;

    // 1. Inherited character shading on destination paragraph style keeps white text readable.
    let mut s = self::s();
    let mut dark_style = Style {
        id: "DarkCharShade".into(),
        name: "DarkCharShade".into(),
        kind: StyleKind::Paragraph,
        based_on: Some("Normal".into()),
        ..Default::default()
    };
    dark_style.chr.shading = Some(Rgb::BLACK);
    std::sync::Arc::make_mut(&mut s.doc.styles).styles.push(dark_style);
    s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.style = Some("DarkCharShade".into());
    run(&mut s, "edit.paste", json!({"text": "White", "html": r#"<span style="color:#ffffff">White</span>"#}));
    assert_eq!(props_at(&s, 0).color, Some(TextColor::Rgb(Rgb::WHITE)));

    // 2. Linked text boxes: white box linked to black box treats story fill as unknown and keeps white.
    let mut s = self::s();
    let tb1 = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0], "off": 0}}));
    let tb2 = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    {
        let p = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        for obj in &mut p.objects {
            if let doc4me_doc::para::InlineObject::Shape { story: Some(id), fill, .. } = obj {
                if *id == tb1 {
                    *fill = Some(Rgb::WHITE);
                } else if *id == tb2 {
                    *fill = Some(Rgb::BLACK);
                }
            }
        }
        s.doc.parts.get_mut(&tb1).unwrap().body.next = Some(tb2);
    }
    run(&mut s, "caret.set", json!({"pos": {"story": {"part": tb1}, "path": [0], "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "Linked", "html": r#"<span style="color:#ffffff">Linked</span>"#}));
    let tb1_para = s.doc.para(doc4me_doc::StoryRef::Part(tb1), &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(tb1_para.props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));

    // 3. Selection from empty unshaded paragraph through end of black-shaded paragraph preserves white.
    let mut s = self::s();
    run(&mut s, "document.setText", json!({"text": "\nDark"}));
    s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(1)).unwrap().props.shading = Some(Rgb::BLACK);
    run(
        &mut s,
        "select.range",
        json!({
            "anchor": {"block": 0, "off": 0},
            "focus": {"block": 1, "off": 4},
        }),
    );
    run(&mut s, "edit.paste", json!({"text": "White", "html": r#"<span style="color:#ffffff">White</span>"#}));
    let p0 = s.doc.body[0].as_para().unwrap();
    assert_eq!(p0.props.shading, Some(Rgb::BLACK));
    assert_eq!(p0.props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));

    // 4. FirstRow table style with white text on unshaded cell forces `Some(TextColor::Auto)` instead of `None`.
    let mut s = self::s();
    let mut white_hdr = Style { id: "WhiteHeader".into(), name: "WhiteHeader".into(), kind: StyleKind::Table, ..Default::default() };
    white_hdr.set_table_part(
        TablePart::FirstRow,
        PartFormat { chr: CharProps { color: Some(TextColor::Rgb(Rgb::WHITE)), ..Default::default() }, ..Default::default() },
    );
    std::sync::Arc::make_mut(&mut s.doc.styles).styles.push(white_hdr);
    run(&mut s, "insert.table", json!({"rows": 2, "cols": 1}));
    {
        let t = s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        t.props.style = Some("WhiteHeader".into());
        t.props.look.header_row = true;
    }
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "Hdr", "html": r#"<span style="color:#ffffff">Hdr</span>"#}));
    assert_drawn_readable(&mut s, "Hdr", Rgb::WHITE);

    // 4b. Post-overwrite pass also uses FirstRow conditional style when overwriting a table cell.
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Over",
            "html": r#"<table><tr><td style="color:#ffffff">Over</td></tr></table>"#,
        }),
    );
    assert_drawn_readable(&mut s, "Over", Rgb::WHITE);

    // 5a/5b. A pasted cell keeps the copied cell's shading (#10266), so contrast is judged against that fill,
    // not against the destination cell's old shading.
    // 5a. White text in a black HTML cell pasted into a white Doc4Me cell: the cell turns black and the text stays.
    let mut s = self::s();
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().rows[0].cells[0].props.shading = Some(Rgb::WHITE);
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Cell",
            "html": r#"<table><tr><td style="background-color:#000000;color:#ffffff">Cell</td></tr></table>"#,
        }),
    );
    let t = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(t.rows[0].cells[0].props.shading, Some(Rgb::BLACK), "pasted cell keeps the copied cell's shading");
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));

    // 5b. White text in a white HTML cell pasted into a black Doc4Me cell: the cell turns white, so the text is cleared.
    let mut s = self::s();
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().rows[0].cells[0].props.shading = Some(Rgb::BLACK);
    run(
        &mut s,
        "edit.paste",
        json!({
            "text": "Cell",
            "html": r#"<table><tr><td style="background-color:#ffffff;color:#ffffff">Cell</td></tr></table>"#,
        }),
    );
    let t = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(t.rows[0].cells[0].props.shading, Some(Rgb::WHITE), "pasted cell keeps the copied cell's shading");
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, None, "white on the white fill it lands on is unreadable");

    // 6. Table-wide `t.props.shading` is not drawn by layout, so dark text in an unshaded cell stays intact.
    let mut s = self::s();
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.shading = Some(Rgb::BLACK);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "Dark", "html": r#"<span style="color:#1a1a2e">Dark</span>"#}));
    let t = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(t.rows[0].cells[0].blocks[0].as_para().unwrap().props_of_char(0).color, Some(TextColor::Rgb(Rgb(0x1a, 0x1a, 0x2e))));

    // 7. No-fill text box anchored inside a black-filled table cell inherits cell shading as background.
    let mut s = self::s();
    run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
    s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().rows[0].cells[0].props.shading = Some(Rgb::BLACK);
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [0, 0, 0, 0], "off": 0}}));
    let tb_in_cell = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    {
        let t = s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        if let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut t.rows[0].cells[0].blocks[0]) {
            for obj in &mut p.objects {
                if let doc4me_doc::para::InlineObject::Shape { story: Some(id), fill, .. } = obj
                    && *id == tb_in_cell
                {
                    *fill = None;
                }
            }
        }
    }
    run(&mut s, "caret.set", json!({"pos": {"story": {"part": tb_in_cell}, "path": [0], "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "InCell", "html": r#"<span style="color:#ffffff">InCell</span>"#}));
    let tb_para = s.doc.para(doc4me_doc::StoryRef::Part(tb_in_cell), &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(tb_para.props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));

    // 8. Destination paragraph style with white underline_color gets a readable dark override on paste.
    let mut s = self::s();
    let mut white_ul_style =
        Style { id: "WhiteUl".into(), name: "WhiteUl".into(), kind: StyleKind::Paragraph, based_on: Some("Normal".into()), ..Default::default() };
    white_ul_style.chr.underline_color = Some(Rgb::WHITE);
    std::sync::Arc::make_mut(&mut s.doc.styles).styles.push(white_ul_style);
    s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().props.style = Some("WhiteUl".into());
    run(&mut s, "edit.paste", json!({"text": "UL", "html": r#"<span style="text-decoration:underline">UL</span>"#}));
    let ul = props_at(&s, 0).underline_color;
    let ul = ul.expect("inherited white underline colour must be overridden by an explicit colour");
    let ratio = crate::cmd::accessibility::contrast_ratio(ul, Rgb::WHITE);
    assert!(ratio >= 4.5, "underline {ul:?} on the white page: {ratio:.2}:1");

    // 9. Paste as Nested Table at MAX_TABLE_DEPTH flattens the table before contrast normalization.
    let mut s = self::s();
    let max_depth = doc4me_doc::table::MAX_TABLE_DEPTH;
    for depth in 0..max_depth {
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        let path: Vec<usize> = std::iter::repeat_n([0usize, 0, 0], depth + 1).flatten().chain([0]).collect();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": path, "off": 0}}));
    }
    run(
        &mut s,
        "edit.pasteNestedTable",
        json!({
            "text": "Deep",
            "html": r#"<table><tr><td style="background-color:#000000;color:#ffffff">Deep</td></tr></table>"#,
        }),
    );
    let mut leaf = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    for _ in 0..max_depth - 1 {
        leaf = leaf.rows[0].cells[0].blocks[0].as_table().unwrap();
    }
    let flat_p = leaf.rows[0].cells[0].blocks[0].as_para().unwrap();
    assert_eq!(flat_p.props_of_char(0).color, None, "flattened cell text on white page clears white color");
}

/// A copied table too deep to nest becomes its paragraphs; as one pasted block it still leaves the
/// destination paragraph's own formatting alone, as an internal copy does (#8207 review).
#[test]
fn pasting_a_table_too_deep_to_nest_keeps_the_destination_paragraph_formatting() {
    let mut s = self::s();
    let max_depth = doc4me_doc::table::MAX_TABLE_DEPTH;
    for depth in 0..max_depth {
        run(&mut s, "insert.table", json!({"rows": 1, "cols": 1}));
        let path: Vec<usize> = std::iter::repeat_n([0usize, 0, 0], depth + 1).flatten().chain([0]).collect();
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": path, "off": 0}}));
    }
    let leaf_align = |s: &Session| {
        let mut t = s.doc.table(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        for _ in 0..max_depth - 1 {
            t = t.rows[0].cells[0].blocks[0].as_table().unwrap();
        }
        t.rows[0].cells[0].blocks[0].as_para().unwrap().props.align
    };
    // A destination paragraph with formatting of its own keeps it; an empty one would adopt the
    // pasted paragraph's.
    {
        let mut t = s.doc.table_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        for _ in 0..max_depth - 1 {
            t = match std::sync::Arc::make_mut(&mut t.rows[0].cells[0].blocks[0]) {
                doc4me_doc::Block::Table(inner) => inner,
                _ => panic!("expected a nested table"),
            };
        }
        let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut t.rows[0].cells[0].blocks[0]) else { panic!("expected a paragraph") };
        p.props.align = Some(doc4me_doc::Align::Right);
    }
    let before = leaf_align(&s);
    assert!(before.is_some());
    run(
        &mut s,
        "edit.pasteNestedTable",
        json!({"text": "Deep", "html": r#"<table><tr><td><p style="text-align:center">Deep</p></td></tr></table>"#}),
    );
    assert_eq!(leaf_align(&s), before, "the destination paragraph keeps its alignment");
}

/// Drawing Canvas fills propagate to no-fill members, inline nested text boxes inherit their
/// parent box's backdrop, and cyclic text box anchors skip color normalization (#8207).
#[test]
fn paste_contrast_canvas_and_nested_text_boxes() {
    use doc4me_doc::fill::{Gradient, GradientKind};
    use doc4me_doc::para::{CanvasStyle, GroupChild, InlineObject, Wrap};
    use doc4me_doc::props::{CharProps, Rgb, TextColor};
    use doc4me_doc::wordart::GradStop;

    // 1. Drawing Canvas passes a uniform fill to no-fill members, treats a gradient box as unknown,
    // and still respects each member's own opaque fill.
    let make_canvas_case = |canvas_fill: Option<Rgb>, member_fill: Option<Rgb>, member_gradient: Option<std::sync::Arc<Gradient>>| {
        let mut s = self::s();
        let tb = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
        let p = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        let mut member = p.objects.pop().unwrap();
        if let InlineObject::Shape { fill, extra, .. } = &mut member {
            *fill = member_fill;
            extra.gradient = member_gradient;
        }
        p.objects.push(InlineObject::Group {
            w: 200.0,
            h: 120.0,
            float: Default::default(),
            ch_w: 200.0,
            ch_h: 120.0,
            children: vec![GroupChild { x: 10.0, y: 10.0, obj: member }],
            canvas: Some(CanvasStyle { fill: canvas_fill, ..Default::default() }),
        });
        run(&mut s, "caret.set", json!({"pos": {"story": {"part": tb}, "path": [0], "off": 0}}));
        run(&mut s, "edit.paste", json!({"text": "Canvas", "html": r#"<span style="color:#ffffff">Canvas</span>"#}));
        s.doc.para(doc4me_doc::StoryRef::Part(tb), &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).color
    };

    assert_eq!(make_canvas_case(Some(Rgb::BLACK), None, None), Some(TextColor::Rgb(Rgb::WHITE)));
    assert_eq!(make_canvas_case(Some(Rgb::BLACK), Some(Rgb::WHITE), None), None);
    let grad = std::sync::Arc::new(Gradient {
        stops: vec![GradStop { pos: 0.0, color: Rgb::BLACK, transparency: 0.0 }, GradStop { pos: 100.0, color: Rgb::WHITE, transparency: 0.0 }],
        kind: GradientKind::Linear { angle: 0.0, scaled: false },
        tile: None,
        rot_with_shape: false,
        flip: Default::default(),
    });
    assert_eq!(make_canvas_case(None, Some(Rgb::WHITE), Some(grad)), Some(TextColor::Rgb(Rgb::WHITE)));

    // 2. Inline no-fill text box inside a parent text box inherits the parent's backdrop: white
    // text is kept in a black parent and cleared in a white one, so a black parent that was not
    // found (unknown backdrop, text kept) cannot pass for a resolved one.
    let nested_inline_case = |parent_fill: Rgb| {
        let mut s = self::s();
        let outer = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
        s.doc.body.push(doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("", CharProps::default())));
        run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 0}}));
        let inner = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
        let mut inner_obj = s.doc.body.pop().unwrap().as_para().unwrap().objects[0].clone();
        let body_p = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        if let InlineObject::Shape { fill, .. } = &mut body_p.objects[0] {
            *fill = Some(parent_fill);
        }
        if let InlineObject::Shape { fill, float, .. } = &mut inner_obj {
            *fill = None;
            float.wrap = Wrap::Inline;
        }
        let outer_end = s.doc.end_of(doc4me_doc::StoryRef::Part(outer));
        s.doc.insert_object(&outer_end, inner_obj, &CharProps::default()).unwrap();
        run(&mut s, "caret.set", json!({"pos": {"story": {"part": inner}, "path": [0], "off": 0}}));
        run(&mut s, "edit.paste", json!({"text": "Inner", "html": r#"<span style="color:#ffffff">Inner</span>"#}));
        s.doc.para(doc4me_doc::StoryRef::Part(inner), &doc4me_doc::Path::top(0)).unwrap().props_of_char(0).color
    };
    assert_eq!(nested_inline_case(Rgb::BLACK), Some(TextColor::Rgb(Rgb::WHITE)));
    assert_eq!(nested_inline_case(Rgb::WHITE), None);

    // 3. Cyclic pair of no-fill text boxes (`cyc_a` inside white `outer` and `cyc_b`, `cyc_b` inside `cyc_a`)
    // cannot establish a backdrop and skips clearing white without infinite recursion.
    let mut s = self::s();
    let outer = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    s.doc.body.push(doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("", CharProps::default())));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [1], "off": 0}}));
    let cyc_a = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    s.doc.body.push(doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("", CharProps::default())));
    run(&mut s, "caret.set", json!({"pos": {"story": "body", "path": [2], "off": 0}}));
    let cyc_b = run(&mut s, "insert.textBox", json!({"text": ""}))["story"].as_u64().unwrap() as u32;
    let mut obj_b = s.doc.body.pop().unwrap().as_para().unwrap().objects[0].clone();
    let mut obj_a = s.doc.body.pop().unwrap().as_para().unwrap().objects[0].clone();
    let body_p = s.doc.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    if let InlineObject::Shape { fill, .. } = &mut body_p.objects[0] {
        *fill = Some(Rgb::WHITE);
    }
    for obj in [&mut obj_a, &mut obj_b] {
        if let InlineObject::Shape { fill, float, .. } = obj {
            *fill = None;
            float.wrap = Wrap::Inline;
        }
    }
    let end_outer = s.doc.end_of(doc4me_doc::StoryRef::Part(outer));
    s.doc.insert_object(&end_outer, obj_a.clone(), &CharProps::default()).unwrap();
    let end_a = s.doc.end_of(doc4me_doc::StoryRef::Part(cyc_a));
    s.doc.insert_object(&end_a, obj_b, &CharProps::default()).unwrap();
    let end_b = s.doc.end_of(doc4me_doc::StoryRef::Part(cyc_b));
    s.doc.insert_object(&end_b, obj_a, &CharProps::default()).unwrap();
    run(&mut s, "caret.set", json!({"pos": {"story": {"part": cyc_b}, "path": [0], "off": 0}}));
    run(&mut s, "edit.paste", json!({"text": "Cycle", "html": r#"<span style="color:#ffffff">Cycle</span>"#}));
    let cyc_p = s.doc.para(doc4me_doc::StoryRef::Part(cyc_b), &doc4me_doc::Path::top(0)).unwrap();
    assert_eq!(cyc_p.props_of_char(0).color, Some(TextColor::Rgb(Rgb::WHITE)));
}
