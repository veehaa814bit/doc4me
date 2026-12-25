//! Keep with next: how long chains break, and what ends one (ported from WordCraft's tests).

use doc4me_doc::{Document, Pos, props::ParaProps};

use crate::{DocLayout, LayoutCache, LayoutOptions, layout};

fn lay(doc: &Document) -> DocLayout {
    layout(doc, &mut LayoutCache::new(), &LayoutOptions::default())
}

/// A keep-with-next chain longer than a page fills the page from the top and breaks at its
/// bottom, as an unkept run of the same lines would. Doc4Me broke it well short of
/// the bottom and carried the tail to the next page.
#[test]
fn keep_with_next_chain_longer_than_the_page_breaks_at_the_bottom() {
    let pages = |keep: bool| -> Vec<usize> {
        let mut d = Document::new();
        let plain = ParaProps {
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(doc4me_doc::props::LineSpacing::Multiple(1.0)),
            ..Default::default()
        };
        let para = |text: &str, p: &ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = p.clone();
            doc4me_doc::para_block(x)
        };
        let kept = ParaProps { keep_next: Some(keep), ..plain.clone() };
        d.body.push(para("Text on page 1.", &plain));
        d.body.push(para("Heading on page 2", &ParaProps { page_break_before: Some(true), ..kept.clone() }));
        d.body.extend((0..69).map(|i| para(&format!("Line {i}"), &kept)));
        d.body.push(para("Last line", &plain));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    let plain = pages(false);
    assert!(plain.contains(&2), "the run is longer than a page: {plain:?}");
    assert_eq!(pages(true), plain, "a chain too long for a page breaks where unkept lines do");
}

/// A kept heading starting a page, a kept list that fits below it,
/// then a picture too tall to share the page. The chain does not fit on one page, so Word keeps
/// the whole list below the heading and moves only the picture over; Doc4Me carried the last
/// items over with the picture. And a kept empty paragraph before the heading stays at the bottom
/// of its page: the heading starts a new page anyway, so nothing after it needs room there.
/// Doc4Me moved it, leaving it alone on a blank page.
#[test]
fn keep_with_next_chain_before_a_tall_picture_keeps_its_list_on_the_page() {
    // Pages of the body lines, the empty kept paragraph, the heading, each item and the picture.
    let pages = |body: usize| -> Vec<usize> {
        let mut d = Document::new();
        let plain = ParaProps {
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(doc4me_doc::props::LineSpacing::Exactly(12.0)),
            ..Default::default()
        };
        let kept = ParaProps { keep_next: Some(true), keep_lines: Some(true), ..plain.clone() };
        let para = |text: &str, p: &ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = p.clone();
            x
        };
        d.body = (0..body).map(|i| doc4me_doc::para_block(para(&format!("Body {i}"), &plain))).collect();
        d.body.push(doc4me_doc::para_block(para("", &kept)));
        d.body.push(doc4me_doc::para_block(para("Heading", &ParaProps { page_break_before: Some(true), ..kept.clone() })));
        d.body.extend((1..=30).map(|i| doc4me_doc::para_block(para(&format!("Item {i}"), &kept))));
        let mut pic = para("", &ParaProps { line_spacing: Some(doc4me_doc::props::LineSpacing::Multiple(1.0)), ..kept.clone() });
        pic.insert_object(0, super::tests::picture(400.0, 500.0, Default::default()), &Default::default()).unwrap();
        d.body.push(doc4me_doc::para_block(pic));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    let expect = |body: usize| -> Vec<usize> { [vec![0; body + 1], vec![1; 31], vec![2]].concat() };
    assert_eq!(pages(36), expect(36), "the empty kept paragraph stays on the first page");
    assert_eq!(pages(5), expect(5), "the list stays below its heading; the picture goes over");
}

/// A keep-with-next chain that fits on a fresh page once paragraph spacing collapses (merged
/// before/after gaps, contextual spacing, and dropped fresh-page space before) moves together
/// instead of being misclassified as overflowing. When spacing is additive and the chain
/// genuinely exceeds a page, it still breaks at the page bottom.
#[test]
fn keep_with_next_chain_that_fits_with_collapsed_spacing_moves_together() {
    use doc4me_doc::props::LineSpacing;
    let pages = |room: f32, filler_h: f32, contextual: bool, sum_spacing: bool| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = room + 100.0;
        d.settings.add_para_spacing = sum_spacing;
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            doc4me_doc::para_block(x)
        };
        let filler = ParaProps {
            style: Some("Heading 1".into()),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(LineSpacing::Exactly(filler_h)),
            ..Default::default()
        };
        let item = ParaProps {
            style: Some("Normal".into()),
            space_before: Some(10.0),
            space_after: Some(10.0),
            contextual_spacing: Some(contextual),
            line_spacing: Some(LineSpacing::Exactly(20.0)),
            ..Default::default()
        };
        let kept = ParaProps { keep_next: Some(true), ..item.clone() };
        d.body = vec![para("Filler", filler), para("A", kept.clone()), para("B", kept), para("C", item)];
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    // Merged spacing: A/B/C need 20 + 10 + 20 + 10 + 20 = 80 pt on a fresh page (110 pt if both
    // sides of each gap and A's space before were summed).
    assert_eq!(pages(100.0, 30.0, false, false), vec![0, 1, 1, 1], "merged gaps fit in 100 pt");
    // Fresh-page spacing drops A's 10 pt space before, so 80 pt fits in 85 pt (90 pt would not).
    assert_eq!(pages(85.0, 30.0, false, false), vec![0, 1, 1, 1], "fresh-page spacing drops leading space before");
    // Contextual spacing drops both sides of A-B and B-C, so A/B/C need 60 pt and fit in 70 pt.
    assert_eq!(pages(70.0, 20.0, true, false), vec![0, 1, 1, 1], "contextual spacing collapses same-style gaps");
    // Additive spacing: 20 + 20 + 20 + 20 + 20 = 100 pt genuinely overflows 95 pt, so A and B stay
    // on page 1 and only C goes over.
    assert_eq!(pages(95.0, 20.0, false, true), vec![0, 0, 0, 1], "additive spacing still breaks an overlong chain");
}

/// A keep-with-next chain of more than eight paragraphs that fits on a fresh page but not in what
/// is left of this one moves over whole: its first paragraph is not left alone at the bottom.
#[test]
fn keep_with_next_chain_longer_than_the_look_ahead_moves_whole() {
    use doc4me_doc::props::LineSpacing;
    // Pages of the filler and of the twelve chain paragraphs, kept with next but for the last.
    let pages = |fill: f32, keep: bool| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = 280.0; // 180 pt of room below the top margin
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            doc4me_doc::para_block(x)
        };
        let filler =
            ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(fill)), ..Default::default() };
        let item =
            ParaProps { space_before: Some(2.0), space_after: Some(2.0), line_spacing: Some(LineSpacing::Exactly(10.0)), ..Default::default() };
        let kept = ParaProps { keep_next: Some(keep), ..item.clone() };
        d.body = vec![para("Filler", filler)];
        d.body.extend((0..11).map(|i| para(&format!("P{i}"), kept.clone())));
        d.body.push(para("Last", item));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    // The chain fits on a fresh page, so it stays there.
    assert!(pages(1.0, true)[1..].iter().all(|&page| page == 0), "the chain fits on a fresh page");
    // A filler that leaves less room than the whole chain needs takes the whole chain over: no
    // filler height may leave the first paragraph behind.
    for fill in 1..=60 {
        let found = pages(fill as f32, true);
        assert!(found[1..].windows(2).all(|pair| pair[0] == pair[1]), "a filler of {fill} pt splits the chain: {found:?}");
    }
    assert!(pages(60.0, true)[1..].iter().all(|&page| page == 1), "a tall filler takes the whole chain over");
}

/// A keep-with-next chain ends at a kept paragraph that ends in a page break: what follows the
/// break is on the next page, and the paragraph's space after is not laid out above it here, so
/// neither takes room from the chain on this page. Counting them moved the chain's
/// first paragraph to the next page although the chain up to the break fitted.
#[test]
fn keep_with_next_chain_ends_at_a_page_break_in_a_kept_paragraph() {
    use doc4me_doc::props::LineSpacing;
    // Pages of the filler, the kept paragraph, the kept paragraph ending in a page break and the
    // paragraph after the break.
    let pages = |after: f32| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = 280.0; // 180 pt of room below the top margin
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            doc4me_doc::para_block(x)
        };
        let plain =
            |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
        let kept = ParaProps { keep_next: Some(true), ..plain(10.0) };
        d.body = vec![
            para("Filler", plain(100.0)),
            para("Kept", kept.clone()),
            para(&format!("Break{}", doc4me_doc::para::PAGE_BREAK), ParaProps { space_after: Some(after), ..kept }),
            para("After the break", plain(10.0)),
        ];
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    assert_eq!(pages(0.0), vec![0, 0, 0, 1], "the chain up to the break fits below the filler");
    assert_eq!(pages(60.0), pages(0.0), "the space after the break's paragraph takes no room here");
}

/// a kept paragraph ending in a page break keeps with nothing on its page, so it
/// stays where it fits even when the paragraph after the break would not.
#[test]
fn a_kept_paragraph_ending_in_a_page_break_stays_where_it_fits() {
    use doc4me_doc::props::LineSpacing;
    let mut d = Document::new();
    d.last_section.margin_top = 50.0;
    d.last_section.margin_bottom = 50.0;
    d.last_section.page_h = 280.0; // 180 pt of room below the top margin
    let para = |text: &str, props: ParaProps| {
        let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
        x.props = props;
        doc4me_doc::para_block(x)
    };
    let plain =
        |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
    let kept = ParaProps { keep_next: Some(true), ..plain(10.0) };
    // 45 pt left below the filler: room for both kept paragraphs, not for them and the next one too.
    d.body = vec![
        para("Filler", plain(135.0)),
        para("Kept", kept.clone()),
        para(&format!("Break{}", doc4me_doc::para::PAGE_BREAK), kept),
        para("After the break", plain(30.0)),
    ];
    let l = lay(&d);
    let pages: Vec<usize> = (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect();
    assert_eq!(pages, vec![0, 0, 0, 1], "the paragraph after the break starts the next page");
}

/// a keep-with-next chain starts again after a kept paragraph ending in a page
/// break, so one too long for a page is measured from there and breaks at the page bottom.
#[test]
fn a_keep_with_next_chain_after_a_kept_page_break_is_measured_from_the_break() {
    use doc4me_doc::props::LineSpacing;
    let mut d = Document::new();
    d.last_section.margin_top = 50.0;
    d.last_section.margin_bottom = 50.0;
    d.last_section.page_h = 200.0; // 100 pt of room: five of the 20 pt paragraphs
    let para = |text: &str, props: ParaProps| {
        let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
        x.props = props;
        doc4me_doc::para_block(x)
    };
    let plain =
        |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
    let kept = ParaProps { keep_next: Some(true), ..plain(20.0) };
    d.body = vec![para(&format!("Break{}", doc4me_doc::para::PAGE_BREAK), kept.clone())];
    d.body.extend((1..=5).map(|k| para(&format!("Kept {k}"), kept.clone())));
    d.body.push(para("Last", plain(20.0)));
    let l = lay(&d);
    let pages: Vec<usize> = (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect();
    assert_eq!(pages, vec![0, 1, 1, 1, 1, 1, 2], "the chain after the break fills its page and breaks at the bottom");
}

/// a kept paragraph in a frame placed at its page position is out of the flow, so a
/// short kept chain after it moves to the next page whole, as it does when the frame isn't kept.
#[test]
fn a_kept_page_positioned_frame_takes_no_room_in_a_keep_with_next_chain() {
    use doc4me_doc::props::{FrameProps, FrameWrap, LineSpacing};
    let pages = |frame_kept: bool| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = 200.0; // 100 pt of room: five of the 20 pt paragraphs
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            doc4me_doc::para_block(x)
        };
        let plain =
            |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
        let kept = ParaProps { keep_next: Some(true), ..plain(20.0) };
        // Taller than the page, in front of the text, so it takes no room from the body.
        let frame = FrameProps {
            y: 5.0,
            w: Some(40.0),
            h_rel: doc4me_doc::para::Anchor::Page,
            v_rel: doc4me_doc::para::Anchor::Page,
            wrap: FrameWrap::None,
            ..Default::default()
        };
        let framed = ParaProps { frame: Some(frame), keep_next: Some(frame_kept), ..plain(150.0) };
        // 40 pt left below the filler: not enough for the 80 pt chain, which fits on a page.
        d.body = vec![para("Filler", plain(60.0)), para("Frame", framed)];
        d.body.extend((0..3).map(|k| para(&format!("Kept {k}"), kept.clone())));
        d.body.push(para("Last", plain(20.0)));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    let unkept = pages(false);
    assert!(unkept[2] > unkept[0], "the chain moves to the next page: {unkept:?}");
    assert_eq!(pages(true), unkept, "the frame's keep with next doesn't count it in the chain");
}

/// a page break before on a paragraph in a frame placed at its page position
/// breaks nothing, so it doesn't start a keep-with-next chain: the kept paragraph before the frame
/// is still in the chain, which is too long for a page.
#[test]
fn a_page_break_before_on_a_page_positioned_frame_does_not_start_a_chain() {
    use doc4me_doc::props::{FrameProps, FrameWrap, LineSpacing};
    let pages = |break_before: bool| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = 200.0; // 100 pt of room: five of the 20 pt paragraphs
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            doc4me_doc::para_block(x)
        };
        let plain =
            |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
        let kept = ParaProps { keep_next: Some(true), ..plain(20.0) };
        let frame = FrameProps {
            y: 5.0,
            w: Some(40.0),
            h_rel: doc4me_doc::para::Anchor::Page,
            v_rel: doc4me_doc::para::Anchor::Page,
            wrap: FrameWrap::None,
            ..Default::default()
        };
        let framed = ParaProps { frame: Some(frame), keep_next: Some(true), page_break_before: Some(break_before), ..plain(20.0) };
        // The kept paragraph, the frame and four more kept ones, then the last: 120 pt in all, but
        // only 100 pt from the frame on.
        d.body = vec![para("Filler", plain(60.0)), para("Kept", kept.clone()), para("Frame", framed)];
        d.body.extend((0..4).map(|k| para(&format!("Kept {k}"), kept.clone())));
        d.body.push(para("Last", plain(20.0)));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    assert_eq!(pages(true), pages(false), "the frame's page break before changes nothing");
}

/// a kept-together paragraph ending a keep-with-next chain counts its bottom border
/// room, as it does when it is placed: the chain, which fits a page, moves whole instead of
/// leaving its first paragraph behind.
#[test]
fn a_chain_ending_in_a_kept_paragraph_with_a_bottom_border_moves_whole() {
    use doc4me_doc::props::{Border, Borders, LineSpacing};
    let mut d = Document::new();
    d.last_section.margin_top = 50.0;
    d.last_section.margin_bottom = 50.0;
    d.last_section.page_h = 200.0; // 100 pt of room
    let para = |text: &str, props: ParaProps| {
        let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
        x.props = props;
        doc4me_doc::para_block(x)
    };
    let plain =
        |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
    let border = Border { space: 10.0, ..Border::single(1.0) };
    let tail = ParaProps { keep_lines: Some(true), borders: Some(Borders { bottom: Some(border), ..Default::default() }), ..plain(40.0) };
    // 35 pt used: the 70 pt chain (20 + 40 + the border's room) fits a page but not the 65 pt left.
    d.body = vec![para("Filler", plain(35.0)), para("A", ParaProps { keep_next: Some(true), ..plain(20.0) }), para("B", tail)];
    let l = lay(&d);
    let page = |k: usize| l.caret(&Pos::body(k, 0)).unwrap().page;
    assert_eq!(page(1), page(2), "the chain stays together");
    assert!(page(1) > page(0), "and moves over whole");
}

/// a page break in hidden text doesn't break the page, so it doesn't end a
/// keep-with-next chain either: a chain too long for a page breaks at the page bottom, as it does
/// without the break, instead of leaving its first paragraph alone there.
#[test]
fn a_hidden_page_break_does_not_end_a_keep_with_next_chain() {
    use doc4me_doc::props::LineSpacing;
    let pages = |hidden_break: bool| -> Vec<usize> {
        let mut d = Document::new();
        d.last_section.margin_top = 50.0;
        d.last_section.margin_bottom = 50.0;
        d.last_section.page_h = 200.0; // 100 pt of room: five of the 20 pt paragraphs
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = props;
            x
        };
        let plain =
            |h: f32| ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(h)), ..Default::default() };
        let kept = ParaProps { keep_next: Some(true), ..plain(20.0) };
        let mut first = para("Kept 0", kept.clone());
        if hidden_break {
            let hidden = doc4me_doc::CharProps { hidden: Some(true), ..Default::default() };
            first.insert_text(first.len(), &doc4me_doc::para::PAGE_BREAK.to_string(), &hidden).unwrap();
        }
        // Five kept paragraphs and the one ending the chain: 120 pt, more than a page; from its
        // second paragraph on it would fit.
        d.body = vec![doc4me_doc::para_block(para("Filler", plain(40.0))), doc4me_doc::para_block(first)];
        d.body.extend((1..5).map(|k| doc4me_doc::para_block(para(&format!("Kept {k}"), kept.clone()))));
        d.body.push(doc4me_doc::para_block(para("Last", plain(20.0))));
        let l = lay(&d);
        (0..d.body.len()).map(|k| l.caret(&Pos::body(k, 0)).unwrap().page).collect()
    };
    let plain = pages(false);
    assert_eq!(plain[2], plain[1], "without the break the chain breaks at the page bottom: {plain:?}");
    assert_eq!(pages(true), plain, "the hidden break leaves the chain as it is");
}
