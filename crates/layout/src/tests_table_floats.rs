//! Floating tables in the header and footer, table grids with unusable widths, and rows that share
//! a border.

use std::sync::Arc;

use doc4me_doc::props::{Border, BorderStyle, Borders, ParaProps};
use doc4me_doc::{Block, Document, Paragraph, Path, Pos, StoryRef, Table};

use crate::tests::lay;
use crate::{DocLayout, Placed};

#[test]
fn a_floating_table_in_the_footer_leaves_the_footer_where_it_is() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::TableFloat;
    let footer_y = |float: bool| {
        let mut d = Document::from_text("Body");
        let mut t = Table::new(1, 1, 100.0);
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Float", Default::default()))];
        if float {
            t.props.float = Some(TableFloat { h_rel: Anchor::Page, v_rel: Anchor::Page, y: 720.0, ..Default::default() });
        }
        let blocks = vec![
            doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Footer", Default::default())),
            std::sync::Arc::new(doc4me_doc::Block::Table(t)),
        ];
        let id = d.add_part(doc4me_doc::PartKind::Footer, blocks);
        d.last_section.footers.default = Some(id);
        let l = lay(&d);
        l.pages[0].footer.iter().find_map(|it| if let Placed::Lines { y, path, .. } = it { (path.0 == [0]).then_some(*y) } else { None }).unwrap()
    };
    // A floating table in the footer doesn't push the footer's text up.
    assert!(footer_y(true) >= footer_y(false) - 0.01, "footer text at {} with the float, {} without", footer_y(true), footer_y(false));
}

fn absolute_footer(text: &str, height: f32) -> Document {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::TableFloat;
    let para = |text| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(text, Default::default()));
    let mut table = Table::new(1, 1, 468.0);
    table.props.float = Some(TableFloat { y: 650.0, h_rel: Anchor::Page, v_rel: Anchor::Page, ..Default::default() });
    table.rows[0].props.height = Some(height);
    table.rows[0].props.height_rule = doc4me_doc::props::HeightRule::AtLeast;
    table.rows[0].cells[0].blocks = vec![para(text)];
    let mut doc = Document::from_text("Body");
    let id = doc.add_part(doc4me_doc::PartKind::Footer, vec![para("Footer label"), Arc::new(Block::Table(table)), para("")]);
    doc.last_section.footers.default = Some(id);
    doc
}

#[test]
fn footer_absolute_height() {
    let mut base = absolute_footer("", 20.0);
    let id = base.last_section.footers.default.unwrap();
    base.parts.get_mut(&id).unwrap().blocks.remove(1);
    let footer_y = |doc: &Document| {
        lay(doc).pages[0]
            .footer
            .iter()
            .find_map(|item| match item {
                Placed::Lines { path, y, .. } if *path == Path::top(0) => Some(*y),
                _ => None,
            })
            .unwrap()
    };
    let expected = footer_y(&base);
    // Native original controls keep this anchor with both empty and text-bearing floats.
    for text in ["", "Decoration"] {
        for height in [20.0, 60.0, 100.0] {
            let doc = absolute_footer(text, height);
            let actual = footer_y(&doc);
            assert!((actual - expected).abs() < 0.01, "{text:?}, height {height}: {actual}, expected {expected}");
            let layout = lay(&doc);
            let top = layout.pages[0]
                .footer
                .iter()
                .find_map(|item| match item {
                    Placed::Cell { table, rect, .. } if *table == Path::top(1) => Some(rect.y),
                    _ => None,
                })
                .unwrap();
            assert!((top - 650.0).abs() < 0.01, "absolute position must survive: {top}");
        }
    }
}

#[test]
fn footer_float_wraps_body() {
    use doc4me_doc::props::LineSpacing;
    const FLOAT_TOP: f32 = 100.0;
    const FLOAT_RIGHT: f32 = 468.0;
    for text in ["", "Decoration"] {
        for height in [20.0, 60.0, 100.0] {
            let mut doc = absolute_footer(text, height);
            let id = doc.last_section.footers.default.unwrap();
            let Block::Table(table) = Arc::make_mut(&mut doc.parts.get_mut(&id).unwrap().blocks[1]) else { panic!("table") };
            table.props.float.as_mut().unwrap().y = FLOAT_TOP;
            table.props.float.as_mut().unwrap().x = 0.0;
            doc.body = (0..17)
                .map(|i| {
                    let mut p = doc4me_doc::Paragraph::with_text(&format!("Body row {i:02}: original footer wrapping control."), Default::default());
                    p.props = ParaProps {
                        space_before: Some(0.0),
                        space_after: Some(0.0),
                        line_spacing: Some(LineSpacing::Exactly(24.0)),
                        ..Default::default()
                    };
                    doc4me_doc::para_block(p)
                })
                .collect();
            let layout = lay(&doc);
            assert_eq!(layout.pages.len(), 1, "a page float must not cap every body's bottom");
            for i in 0..17 {
                let lines = line_boxes(&layout, 0, i, doc.last_section.margin_left);
                assert!(!lines.is_empty(), "body row {i} vanished");
                for &(left, top, right, bottom) in &lines {
                    if bottom > FLOAT_TOP + 0.01 && top < FLOAT_TOP + height - 0.01 {
                        assert!(left >= FLOAT_RIGHT - 0.01 || right <= 0.01, "body crosses footer table: {lines:?}");
                    }
                }
            }
            let after = layout.caret(&Pos::body(16, 0)).unwrap();
            assert!((after.x - doc.last_section.margin_left).abs() < 0.01, "body must return below the float");
            assert!(after.top > FLOAT_TOP + height);
        }
    }
}

#[test]
fn footer_table_wrap_bounds() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::{HeightRule, LineSpacing, TableFloat};
    const FLOAT_TOP: f32 = 100.0;
    const ROW_HEIGHT: f32 = 40.0;
    const TABLE_WIDTH: f32 = 468.0;
    let mut doc = Document::from_text(&format!("Anchor\n{}", "Original body words ".repeat(60)));
    for block in &mut doc.body {
        let Block::Para(p) = Arc::make_mut(block) else { panic!("paragraph") };
        p.props = ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(24.0)), ..Default::default() };
    }
    let mut table = Table::new(2, 2, TABLE_WIDTH);
    table.props.cell_margins = Some([0.0; 4]);
    table.props.float = Some(TableFloat { y: FLOAT_TOP, h_rel: Anchor::Page, v_rel: Anchor::Page, ..Default::default() });
    for row in &mut table.rows {
        row.props.height = Some(ROW_HEIGHT);
        row.props.height_rule = HeightRule::AtLeast;
    }
    table.rows[1].cells.truncate(1);
    table.rows[1].props.grid_after = 1;
    let id = doc.add_part(doc4me_doc::PartKind::Footer, vec![Arc::new(Block::Table(table))]);
    doc.last_section.footers.default = Some(id);
    let layout = lay(&doc);
    let lines = line_boxes(&layout, 0, 1, doc.last_section.margin_left);
    let beside: Vec<_> = lines.iter().filter(|(_, top, _, bottom)| *bottom > FLOAT_TOP + ROW_HEIGHT && *top < FLOAT_TOP + ROW_HEIGHT * 2.0).collect();
    assert!(!beside.is_empty());
    assert!(beside.iter().all(|(left, _, _, _)| *left >= TABLE_WIDTH - 0.01), "omitted cells must not open a hole in table wrapping: {beside:?}");
}

#[test]
fn header_table_collision() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::{HeightRule, TableFloat};

    for (overlap, expected) in [(false, 140.0), (true, 100.0)] {
        let mut doc = Document::new();
        doc.settings.compat_mode = 15;
        let table = |y, height| {
            let mut t = Table::new(1, 2, 300.0);
            t.props.cell_margins = Some([0.0; 4]);
            t.props.float = Some(TableFloat { h_rel: Anchor::Page, v_rel: Anchor::Page, x: 72.0, y, overlap, ..Default::default() });
            t.rows[0].props.height = Some(height);
            t.rows[0].props.height_rule = HeightRule::Exact;
            t
        };
        let id = doc.add_part(doc4me_doc::PartKind::Header, vec![Arc::new(Block::Table(table(60.0, 80.0)))]);
        doc.last_section.headers.default = Some(id);
        doc.body = vec![Arc::new(Block::Table(table(100.0, 48.0)))];
        let laid = lay(&doc);
        assert_eq!(laid.pages.len(), 1);
        for page in &laid.pages {
            let top = |items: &[Placed]| {
                items
                    .iter()
                    .filter_map(|it| match it {
                        Placed::Cell { rect, .. } => Some(rect.y),
                        _ => None,
                    })
                    .fold(f32::MAX, f32::min)
            };
            assert!((top(&page.header) - 60.0).abs() < 0.01);
            assert!((top(&page.items) - expected).abs() < 0.01, "overlap={overlap}: body top {} expected {expected}", top(&page.items));
        }
    }
}

#[test]
fn invalid_grid_keeps_fallback() {
    for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut d = Document::new();
        let mut table = Table::new(1, 2, 300.0);
        table.props.fixed = true;
        table.props.width = Some(300.0);
        table.grid = vec![width; 2];
        for cell in &mut table.rows[0].cells {
            cell.props.width = None;
        }
        d.body = vec![Arc::new(Block::Table(table))];
        let l = lay(&d);
        let widths: Vec<_> = l.pages[0]
            .items
            .iter()
            .filter_map(|item| match item {
                Placed::Cell { rect, .. } => Some(rect.w),
                _ => None,
            })
            .collect();
        assert_eq!(widths, [150.0, 150.0], "grid {width}");
    }
}

#[test]
fn tiny_grid_scales_to_width() {
    for unit in [0.05, 0.25, 0.5, f32::MIN_POSITIVE, f32::from_bits(1)] {
        for ratio in [1.0, 3.0] {
            let mut d = Document::new();
            let mut table = Table::new(1, 2, 300.0);
            table.props.fixed = true;
            table.props.width = Some(300.0);
            table.grid = vec![unit, unit * ratio];
            for cell in &mut table.rows[0].cells {
                cell.props.width = None;
            }
            d.body = vec![Arc::new(Block::Table(table))];
            let l = lay(&d);
            let widths: Vec<_> = l.pages[0]
                .items
                .iter()
                .filter_map(|item| match item {
                    Placed::Cell { rect, .. } => Some(rect.w),
                    _ => None,
                })
                .collect();
            let first = 300.0 / (1.0 + ratio);
            assert_eq!(widths.len(), 2);
            for (width, want) in widths.iter().zip([first, 300.0 - first]) {
                assert!(width.is_finite() && (width - want).abs() < 0.001, "unit {unit}, ratio {ratio}: {widths:?}");
            }
        }
    }
}

/// #1374: every line of body paragraph `block` drawn on page `page` whose x is `col_x` (one column):
/// its page box (left, top, right, bottom).
fn line_boxes(l: &DocLayout, page: usize, block: u32, col_x: f32) -> Vec<(f32, f32, f32, f32)> {
    let mut v = Vec::new();
    for it in &l.pages[page].items {
        let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, y, .. } = it else { continue };
        if path.0 != [block] || (x - col_x).abs() > 1.0 {
            continue;
        }
        let first = &para.lines[*l0];
        for line in &para.lines[*l0..*l1] {
            let top = y + (line.top - first.top);
            v.push((x + line.left, top, x + line.right, top + line.height));
        }
    }
    v
}

const SHARED_BAND: f32 = 2.0;

#[derive(Clone, Copy)]
enum KeepAfter {
    Next,
    Separate,
}

fn band_row_table(top: Option<Border>) -> Table {
    use doc4me_doc::props::{HeightRule, LineSpacing};
    let line = Border { style: BorderStyle::Single, width: SHARED_BAND, color: None, space: 0.0 };
    let mut table = Table::new(4, 1, 200.0);
    table.props.style = None;
    table.props.borders = Some(Borders::default());
    table.props.cell_margins = Some([0.0; 4]);
    for (i, row) in table.rows.iter_mut().enumerate() {
        row.props.height = Some(20.0);
        row.props.height_rule = HeightRule::AtLeast;
        row.props.cant_split = true;
        row.cells[0].props.borders = Some(Borders { top: if i == 0 { Some(line) } else { top }, bottom: Some(line), ..Default::default() });
        let mut para = Paragraph::with_text("Original cell", Default::default());
        para.props =
            ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(10.0)), ..Default::default() };
        row.cells[0].blocks = vec![doc4me_doc::para_block(para)];
    }
    table
}

#[test]
fn shared_band_carries_heading() {
    use doc4me_doc::props::{HeightRule, LineSpacing};
    for (page_height, heading_page) in [(150.0, 1), (156.0, 0)] {
        let mut doc = Document::new();
        doc.last_section.page_h = page_height;
        doc.last_section.margin_top = 20.0;
        doc.last_section.margin_bottom = 20.0;
        let para = |text: &str, height, keep: KeepAfter| {
            let mut p = Paragraph::with_text(text, Default::default());
            p.props = ParaProps {
                space_before: Some(0.0),
                space_after: Some(0.0),
                line_spacing: Some(LineSpacing::Exactly(height)),
                keep_next: Some(matches!(keep, KeepAfter::Next)),
                ..Default::default()
            };
            doc4me_doc::para_block(p)
        };
        let mut next = Table::new(1, 1, 200.0);
        next.props.style = None;
        next.props.borders = Some(Borders::default());
        next.props.cell_margins = Some([0.0; 4]);
        next.rows[0].props.height = Some(60.0);
        next.rows[0].props.height_rule = HeightRule::Exact;
        doc.body = vec![
            std::sync::Arc::new(Block::Table(band_row_table(None))),
            para("", 5.0, KeepAfter::Separate),
            para("Heading", 10.0, KeepAfter::Next),
            para("", 8.0, KeepAfter::Separate),
            std::sync::Arc::new(Block::Table(next)),
        ];
        let laid = lay(&doc);
        assert_eq!(laid.pages.len(), 2);
        assert_eq!(laid.caret(&Pos::body(2, 0)).unwrap().page, heading_page);
        assert!(laid.pages[1].items.iter().any(|it| matches!(it, Placed::Cell { table, .. } if *table == Path::top(4))));
    }
}

#[test]
fn shared_band_exact_rows() {
    let mut table = band_row_table(None);
    for row in &mut table.rows {
        row.props.height_rule = doc4me_doc::props::HeightRule::Exact;
    }
    let mut doc = Document::new();
    doc.body = vec![std::sync::Arc::new(Block::Table(table))];
    let laid = lay(&doc);
    let heights: Vec<_> = laid.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Cell { rect, .. } => Some(rect.h),
            _ => None,
        })
        .collect();
    assert_eq!(heights, [20.0; 4]);
}

#[test]
fn shared_band_borderless() {
    let mut table = band_row_table(None);
    for row in &mut table.rows {
        row.cells[0].props.borders = Some(Borders::default());
    }
    let mut doc = Document::new();
    doc.body = vec![std::sync::Arc::new(Block::Table(table))];
    let laid = lay(&doc);
    let heights: Vec<_> = laid.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Cell { rect, .. } => Some(rect.h),
            _ => None,
        })
        .collect();
    assert_eq!(heights, [20.0; 4]);
    assert!(!laid.pages[0].items.iter().any(|it| matches!(it, Placed::Rule { .. })));
}
