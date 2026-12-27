//! Objects anchored in table cells but placed on the page (Layout in table cell off), and the
//! text colour a text box's shape style gives. Ported with their tests from WordCraft
//! (MIT OR Apache-2.0).

use std::sync::Arc;

use super::tests::{lay, page_float, rect_shape, shapes, text_box};
use super::*;
use doc4me_doc::Table;
use doc4me_doc::props::Rgb;

fn first_line_top(items: &[Placed]) -> f32 {
    items.iter().find_map(|i| if let Placed::Lines { y, .. } = i { Some(*y) } else { None }).unwrap_or(f32::NAN)
}

/// A float laid out in its cell (`layoutInCell`) whose offset would take it out of the cell is
/// moved in to the cell's outer side (a letterhead logo anchored left of its header cell). One laid out on the page (`layoutInCell="0"`) keeps its offset.
#[test]
fn cell_floats_laid_out_in_the_cell_stay_in_it() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let cell_w = 234.0;
    let place = |x: f32, outside_cell: bool, wrap: Wrap| {
        let mut d = Document::from_text("Body text.");
        let mut t = Table::new(1, 2, 468.0);
        let mut cp = doc4me_doc::Paragraph::with_text("cell", Default::default());
        let f = Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, dist: 9.0, outside_cell, ..Default::default() };
        cp.insert_object(0, rect_shape(80.0, 48.0, f), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(cp)];
        d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
        let c = shapes(&lay(&d).pages[0].items);
        assert_eq!(c.len(), 1, "cell float drawn");
        c[0].x
    };
    // An offset inside the cell is kept: the cell's text starts 20 pt left of this one.
    let text_left = place(20.0, false, Wrap::Tight) - 20.0;
    assert!(text_left > 72.0 && text_left < 72.0 + 12.0, "the cell's text starts past its margin: {text_left}");
    let cell_left = text_left - 5.4;
    // Anchored 95 pt left of the column: moved in to the cell's outer left side.
    let left = place(-95.0, false, Wrap::Tight);
    assert!((left - cell_left).abs() < 0.5, "pulled in to the left side: {left} vs {text_left}");
    // Past the right side: moved in to it.
    let right = place(cell_w + 40.0, false, Wrap::Tight);
    // (within a point: the cell's border room is not split evenly between its two sides)
    assert!((right - (cell_left + cell_w - 80.0)).abs() < 1.0, "pulled in to the right side: {right}");
    // Not laid out in the cell: the offset is kept, off the cell or not.
    let out = place(-95.0, true, Wrap::Tight);
    assert!((out - (text_left - 95.0)).abs() < 0.5, "layoutInCell=0 keeps the offset: {out}");
    // Front-of-text shapes do not wrap and keep their offsets even with layoutInCell on.
    for offset in [-95.0, cell_w + 40.0] {
        let front = place(offset, false, Wrap::InFrontOfText);
        assert!((front - (text_left + offset)).abs() < 0.5, "front-of-text offset preserved: {front}");
    }
}

/// A picture watermark anchored in a header that starts with a table sits in a cell;
/// placed on the page (`o:allowincell="f"`, `layoutInCell="0"`), it's centred on the margins
/// behind the body text on every page, not drawn in the header's cell. One laid out in the cell
/// stays there.
#[test]
fn header_cell_float_placed_on_the_page() {
    use doc4me_doc::para::{Anchor, Float, FloatAlign, Wrap};
    let mut d = Document::from_text(&"Body text of the contract. ".repeat(400));
    let wm = |outside_cell: bool| Float {
        wrap: Wrap::BehindText,
        h_rel: Anchor::Margin,
        v_rel: Anchor::Margin,
        h_align: Some(FloatAlign::Center),
        v_align: Some(FloatAlign::Center),
        outside_cell,
        ..Default::default()
    };
    let header = |d: &mut Document, outside_cell: bool| {
        let mut t = Table::new(1, 2, 468.0);
        let mut cp = doc4me_doc::Paragraph::with_text("Right cell", Default::default());
        // This page-centering control keeps its header within the declared margin.
        cp.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(12.0));
        cp.props.space_before = Some(0.0);
        cp.props.space_after = Some(0.0);
        let tail = doc4me_doc::Paragraph { props: cp.props.clone(), ..Default::default() };
        cp.insert_object(0, rect_shape(360.0, 288.0, wm(outside_cell)), &Default::default()).unwrap();
        t.rows[0].cells[1].blocks = vec![doc4me_doc::para_block(cp)];
        let id = d.add_part(doc4me_doc::PartKind::Header, vec![std::sync::Arc::new(doc4me_doc::Block::Table(t)), doc4me_doc::para_block(tail)]);
        d.last_section.headers.default = Some(id);
    };
    header(&mut d, true);
    let l = lay(&d);
    assert!(l.pages.len() > 1);
    // Letter, 1" margins: the margins' box is 468 x 648 from (72, 72).
    let (x, y) = (72.0 + (468.0 - 360.0) / 2.0, 72.0 + (648.0 - 288.0) / 2.0);
    for (n, page) in l.pages.iter().enumerate() {
        let s = shapes(&page.header);
        assert_eq!(s.len(), 1, "page {n}: {s:?}");
        assert!((s[0].x - x).abs() < 0.01 && (s[0].y - y).abs() < 0.01, "page {n}: centred on the page, not in the cell: {:?}", s[0]);
        assert!(matches!(page.header.first(), Some(Placed::Shape { .. })), "page {n}: behind the header text");
        let o = page.header.iter().find_map(|i| if let Placed::Object { rect, .. } = i { Some(*rect) } else { None }).unwrap();
        assert!((o.x - x).abs() < 0.01 && (o.y - y).abs() < 0.01, "page {n}: its area for selection: {o:?}");
        assert!(first_line_top(&page.items) < 80.0, "page {n}: the body isn't pushed down");
    }
    // Laid out in the cell: it stays centred on the right cell (centre x 72 + 234 + 117), at the
    // top of the page.
    header(&mut d, false);
    let s = shapes(&lay(&d).pages[0].header);
    assert_eq!(s.len(), 1);
    assert!((s[0].x + 180.0 - 423.0).abs() < 1.0 && s[0].y < 72.0, "in the cell: {:?}", s[0]);
}

fn boundary_header_para() -> Paragraph {
    let mut p = Paragraph::with_text("One\nTwo\nThree\nFour\nFive", Default::default());
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(10.0));
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p
}

#[test]
fn header_boundary_pinned() {
    use doc4me_doc::para::{Anchor, Float, FloatAlign, Wrap};
    for anchor in [Anchor::Margin, Anchor::Page, Anchor::TopMargin] {
        for align in [None, Some(FloatAlign::Center)] {
            let mut doc = Document::from_text("Body");
            doc.last_section.margin_top = 60.0;
            doc.last_section.header = 36.0;
            let mut cell = Paragraph::with_text("Cell", Default::default());
            let float = Float {
                wrap: Wrap::BehindText,
                h_rel: Anchor::Page,
                v_rel: anchor,
                v_align: align,
                outside_cell: true,
                x: 300.0,
                y: -20.0,
                ..Default::default()
            };
            cell.insert_object(0, rect_shape(40.0, 10.0, float), &Default::default()).unwrap();
            let mut table = Table::new(1, 1, 40.0);
            table.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(cell)];
            let header = doc
                .add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(boundary_header_para()), Arc::new(Block::Table(table.clone()))]);
            let footer = doc.add_part(doc4me_doc::PartKind::Footer, vec![Arc::new(Block::Table(table))]);
            doc.last_section.headers.default = Some(header);
            doc.last_section.footers.default = Some(footer);
            let laid = lay(&doc);
            let page = &laid.pages[0];
            assert!(page.body.y > doc.last_section.margin_top);
            for (items, margin) in [(&page.header, page.body.y), (&page.footer, doc.last_section.margin_top)] {
                let (start, extent) = match anchor {
                    Anchor::Margin => (margin, doc.last_section.page_h - margin - doc.last_section.margin_bottom),
                    Anchor::TopMargin => (0.0, doc.last_section.margin_top),
                    _ => (0.0, doc.last_section.page_h),
                };
                let expected = match align {
                    Some(FloatAlign::Center) => start + (extent - 10.0) / 2.0,
                    _ => start - 20.0,
                };
                let rects = shapes(items);
                assert_eq!(rects.len(), 1);
                assert!((rects[0].y - expected).abs() < 0.01, "{anchor:?} {align:?}: {:?}, expected {expected}, body {:?}", rects[0], page.body);
                let hit = items
                    .iter()
                    .find_map(|item| match item {
                        Placed::Object { rect, .. } => Some(rect),
                        _ => None,
                    })
                    .unwrap();
                assert!((hit.y - expected).abs() < 0.01);
            }
        }
    }
}

/// Inside a text box whose shape style gives its text a colour (`a:fontRef`, typically white on
/// the accent fill), automatic text takes that colour instead of black; text with a colour of
/// its own keeps it (Word, observed with synthetic documents).
#[test]
fn automatic_text_in_a_styled_text_box_takes_the_box_s_colour() {
    let glyph_colors = |auto_color: Option<Rgb>| {
        let mut d = Document::from_text("Body");
        let id = text_box(&mut d, 4, "Auto", 200.0, 60.0, page_float(100.0, 300.0));
        if let Some(p) = d.parts.get_mut(&id) {
            p.body.auto_color = auto_color;
            if let Some(doc4me_doc::Block::Para(q)) = p.blocks.first_mut().map(std::sync::Arc::make_mut) {
                let mut own = doc4me_doc::Paragraph::with_text("Green", Default::default());
                own.runs[0].props.color = Some(doc4me_doc::props::TextColor::Rgb(Rgb(0, 0x80, 0)));
                q.text.push_str(&own.text);
                q.runs.extend(own.runs);
            }
        }
        let l = lay(&d);
        let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
        let color_of = |want: &str| {
            items.iter().find_map(|i| if let display::Draw::Glyphs { text, color, .. } = i { text.contains(want).then_some(*color) } else { None })
        };
        (color_of("Body"), color_of("Auto"), color_of("Green"))
    };
    let white = Rgb(0xFF, 0xFF, 0xFF);
    assert_eq!(glyph_colors(Some(white)), (Some(Rgb::BLACK), Some(white), Some(Rgb(0, 0x80, 0))));
    assert_eq!(glyph_colors(None), (Some(Rgb::BLACK), Some(Rgb::BLACK), Some(Rgb(0, 0x80, 0))));
}
