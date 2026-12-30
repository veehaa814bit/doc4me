//! Table rows and page ends: rows with a minimum or exact height, rows holding a picture, and
//! floating tables placed from the margin.

use std::sync::Arc;

use doc4me_doc::{Block, Document, ParaProps, Path, Pos, StoryRef, Table};

use super::tests::{lay, picture};
use crate::*;

const WRAP_TEST_FONT: &str = "Source Sans 3";
fn para_props(d: &mut Document, i: usize) -> &mut ParaProps {
    match d.body.get_mut(i).map(std::sync::Arc::make_mut) {
        Some(doc4me_doc::Block::Para(p)) => &mut p.props,
        _ => panic!("no paragraph {i}"),
    }
}

/// These pagination fixtures test physical boundaries, not the default font's widths.
/// Keep their explicit spacing local; ordinary document/layout defaults remain unchanged.
pub(super) fn pagination_fixture_document(text: &str) -> Document {
    let mut doc = Document::from_text(text);
    in_wrap_test_font(&mut doc);
    Arc::make_mut(&mut doc.styles).default_chr.size = Some(12.0);
    for block in &mut doc.body {
        if let Block::Para(para) = Arc::make_mut(block) {
            para.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(14.0));
            para.props.space_before = Some(0.0);
            para.props.space_after = Some(8.0);
        }
    }
    doc
}

/// Sets the document's default font to the fixed test font: for fixtures whose widths were calibrated
/// before Inter became the default document font.
pub(super) fn in_wrap_test_font(doc: &mut Document) {
    Arc::make_mut(&mut doc.styles).default_chr.font = Some(WRAP_TEST_FONT.into());
}

/// Preserve the 22 short filler paragraphs while giving the following row a measured boundary.
fn pagination_filler_leaving(room: f32) -> Document {
    let lines: Vec<String> = (1..=22).map(|i| format!("Filler {i}")).collect();
    let mut doc = pagination_fixture_document(&lines.join("\n"));
    let after = doc.last_section.text_height() - room - 22.0 * 14.0 - 21.0 * 8.0;
    assert!(after >= 8.0, "the last gap may add room-taking space, not remove filler content");
    doc.para_mut(StoryRef::Body, &Path::top(21)).unwrap().props.space_after = Some(after);
    let probe = lay(&doc);
    assert_eq!(probe.pages.len(), 1, "all filler must precede the row on page one");
    let lines: Vec<_> = probe.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Body, path, para, y, l0, l1, .. } if path.0.len() == 1 => Some((para, *y, l1 - l0)),
            _ => None,
        })
        .collect();
    assert_eq!(lines.len(), 22, "every filler paragraph remains");
    assert!(lines.iter().all(|(_, _, count)| *count == 1), "filler text must remain one line per paragraph");
    let (last, y, _) = lines.last().unwrap();
    let remaining = probe.pages[0].body.bottom() - y - last.height - last.rp.space_after;
    assert!((remaining - room).abs() < 0.02, "requested {room}pt of actual row room, got {remaining}pt");
    assert!(remaining > 0.0 && (remaining < 63.6) == (room < 63.6), "the measured room must be on the intended side of the row boundary");
    doc
}

/// #1742: a paragraph that leaves `room` points of the letter page's 648 pt body, then the table
/// `build` shapes (one 468 pt column, `rows` rows of one short line each); with `room` 648 the
/// table comes first, at the top of the page. Returns the layout and, per page, the table rows
/// that have a cell there.
fn at_least_rows(room: f32, rows: usize, build: impl Fn(&mut Table)) -> (DocLayout, Vec<Vec<usize>>) {
    let (mut d, at) = at_least_rows_filler(room);
    let mut t = Table::new(rows, 1, 468.0);
    build(&mut t);
    set_at_least_row_spacing(&mut t);
    d.insert_block(StoryRef::Body, &Path::top(at), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let trailing = at_least_rows_trailing(&l, at);
    assert_eq!(trailing.len(), 1, "the real paragraph before/after the table is retained exactly once");
    assert_eq!(d.para(StoryRef::Body, &Path::top(if at == 0 { 1 } else { 0 })).unwrap().text, "Text above the table");
    if at == 0 {
        assert_at_least_table_at_page_top(&l, &trailing);
    }
    let pages = at_least_rows_pages(&l);
    (l, pages)
}

/// The pages holding the real paragraph that remains before/after the table.
fn at_least_rows_trailing(l: &DocLayout, at: usize) -> Vec<usize> {
    l.pages
        .iter()
        .enumerate()
        .flat_map(|(page, p)| {
            p.items.iter().filter_map(move |it| match it {
                Placed::Lines { story: StoryRef::Body, path, .. } if path.0 == [if at == 0 { 1 } else { 0 }] => Some(page),
                _ => None,
            })
        })
        .collect()
}

/// The table rows that have a cell on each page.
fn at_least_rows_pages(l: &DocLayout) -> Vec<Vec<usize>> {
    l.pages
        .iter()
        .map(|p| {
            let mut rows: Vec<usize> =
                p.items.iter().filter_map(|i| if let Placed::Cell { row, cell: 0, .. } = i { Some(*row) } else { None }).collect();
            rows.dedup();
            rows
        })
        .collect()
}

/// Give every cell paragraph the fixture's exact one-line spacing.
fn set_at_least_row_spacing(t: &mut Table) {
    for row in &mut t.rows {
        for cell in &mut row.cells {
            for block in &mut cell.blocks {
                if let Block::Para(para) = Arc::make_mut(block) {
                    para.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(14.0));
                    para.props.space_before = Some(0.0);
                    para.props.space_after = Some(0.0);
                }
            }
        }
    }
}

/// Prove that the table begins at the page top and the retained paragraph follows it.
fn assert_at_least_table_at_page_top(l: &DocLayout, trailing: &[usize]) {
    let first_cell = l.pages[0]
        .items
        .iter()
        .find_map(|it| match it {
            Placed::Cell { row: 0, rect, .. } => Some(rect),
            _ => None,
        })
        .unwrap();
    assert!((first_cell.y - l.pages[0].body.y).abs() < 0.01, "the tested table really begins at the page top");
    let last_table_page = l.pages.iter().rposition(|p| p.items.iter().any(|it| matches!(it, Placed::Cell { .. }))).unwrap();
    assert!(trailing[0] >= last_table_page, "the retained paragraph follows the table");
}

/// Build the filler paragraph and insert-room setting for [`at_least_rows`].
fn at_least_rows_filler(room: f32) -> (Document, usize) {
    let mut d = pagination_fixture_document("Text above the table");
    let at = if room >= 648.0 { 0 } else { 1 };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.space_after = Some(if at == 0 { 0.0 } else { 648.0 - room - 14.0 });
    let before_table = lay(&d);
    assert_eq!(before_table.pages.len(), 1);
    if at == 1 {
        let (para, y) = before_table.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                Placed::Lines { story: StoryRef::Body, path, para, y, .. } if path.0 == [0] => Some((para, *y)),
                _ => None,
            })
            .unwrap();
        let remaining = before_table.pages[0].body.bottom() - y - para.height - para.rp.space_after;
        assert!((remaining - room).abs() < 0.02, "the measured filler leaves {remaining}pt, expected {room}pt");
    }
    (d, at)
}

fn lines_in_cell(n: usize, what: &str) -> Vec<std::sync::Arc<doc4me_doc::Block>> {
    (1..=n).map(|k| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&format!("{what} {k}"), Default::default()))).collect()
}

/// #4272: a filler leaving `room` points, then a three-column table: a one-line heading row and
/// a row at least `min` points tall (no minimum when 0) whose first cell holds only an inline picture `pic_h` points
/// tall (one line, single spacing) and whose other cells hold `lines` short lines each. Returns
/// the layout and, per page, the rows with a first cell there.
fn picture_row(room: f32, min: f32, pic_h: f32, lines: usize) -> (DocLayout, Vec<Vec<usize>>) {
    use doc4me_doc::props::{HeightRule, LineSpacing};
    let (mut d, at) = at_least_rows_filler(room);
    let mut t = Table::new(2, 3, 468.0);
    if min > 0.0 {
        t.rows[1].props.height = Some(min);
        t.rows[1].props.height_rule = HeightRule::AtLeast;
    }
    for cell in &mut t.rows[1].cells[1..3] {
        cell.blocks = lines_in_cell(lines, "N/A");
    }
    set_at_least_row_spacing(&mut t);
    let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
    p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p.insert_object(0, picture(114.0, pic_h, Default::default()), &Default::default()).unwrap();
    t.rows[1].cells[0].blocks = vec![doc4me_doc::para_block(p)];
    d.insert_block(StoryRef::Body, &Path::top(at), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let pages = at_least_rows_pages(&l);
    (l, pages)
}

/// The height of row `row`'s first cell on each page it has a part on.
fn picture_row_parts(l: &DocLayout, row: usize) -> Vec<f32> {
    l.pages
        .iter()
        .filter_map(|p| {
            p.items.iter().find_map(|i| if let Placed::Cell { rect, row: r, cell: 0, .. } = i { (*r == row).then_some(rect.h) } else { None })
        })
        .collect()
}

/// A paragraph gap uses up one of the two remaining rows. Only the next line wraps,
/// and a letter in the margin takes no room at all.
#[test]
fn short_drop_cap_wrap_accounts_for_spacing_and_position() {
    let mut d = pagination_fixture_document(&format!("Here\n{}", "The next paragraph fills several lines. ".repeat(10)));
    let first = para_props(&mut d, 0);
    first.drop_cap = Some(3);
    first.space_after = Some(14.0);
    for view in [ViewMode::Print, ViewMode::Web] {
        let opts = LayoutOptions { view, web_width: 360.0, ..Default::default() };
        let mut cache = LayoutCache::new();
        for margin in [false, true] {
            // Use an edit so the paragraph gets a new revision in the warm layout cache.
            let start = Pos::body(0, 0);
            d.format_paragraphs(&start, &start, &|p: &mut ParaProps| p.drop_cap_margin = Some(margin)).unwrap();
            let l = layout(&d, &mut cache, &opts);
            let next = l.pages[0]
                .items
                .iter()
                .find_map(|it| match it {
                    Placed::Lines { path, para, .. } if *path == Path::top(1) => Some(para),
                    _ => None,
                })
                .unwrap();
            assert!(next.lines.len() >= 2);
            for (i, line) in next.lines.iter().enumerate() {
                assert_eq!(line.left > 0.01, !margin && i == 0, "{view:?}, margin={margin}, line {i}");
            }
        }
    }
}

/// A 63.6 pt exact row moves whole to page two with only 50 pt left and stays on page one with
/// 90 pt.
#[test]
fn exact_row_moves_whole() {
    use doc4me_doc::props::HeightRule;
    let mut t = Table::new(1, 1, 400.0);
    t.rows[0].props.height = Some(63.6);
    t.rows[0].props.height_rule = HeightRule::Exact;
    for height in [40.0, 50.0] {
        let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
        p.insert_object(0, picture(30.0, height, Default::default()), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks.push(doc4me_doc::para_block(p));
    }
    // The same intact row moves with only 50pt left, and stays when 90pt is available.
    for (room, expected_page) in [(50.0, 1), (90.0, 0)] {
        assert_eq!(room < 63.6, expected_page == 1);
        let mut d = pagination_filler_leaving(room);
        let end = d.body.len();
        d.insert_block(StoryRef::Body, &Path::top(end), doc4me_doc::Block::Table(t.clone())).unwrap();
        let l = lay(&d);
        let row_pages: Vec<_> = l
            .pages
            .iter()
            .enumerate()
            .flat_map(|(page, p)| p.items.iter().filter_map(move |i| matches!(i, Placed::Cell { row: 0, .. }).then_some(page)))
            .collect();
        assert_eq!(row_pages, vec![expected_page], "Word keeps an exact row whole; available={room} height=63.6");
    }
}

/// A margin-anchored floating table is placed from the anchor page's margin even when a body
/// paragraph keeps trailing empty lines: all 24 preceding paragraphs stay on page one and every
/// table row is drawn exactly once there.
#[test]
fn a_floating_table_ignores_a_paragraphs_empty_lines() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::TableFloat;

    let mut doc = pagination_fixture_document(&[""; 9].join("\n"));
    // Visible's line breaks belong inside its paragraph, not separate body paragraphs.
    doc.body.push(doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Visible\n\n\n", Default::default())));
    doc.body.extend((0..14).map(|_| doc4me_doc::para_block(doc4me_doc::Paragraph::new())));
    for block in &mut doc.body {
        if let Block::Para(para) = Arc::make_mut(block) {
            para.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(14.0));
            para.props.space_before = Some(0.0);
            para.props.space_after = Some(8.0);
        }
    }
    let before_table = lay(&doc);
    assert_eq!(doc.body.len(), 24, "all original body paragraphs remain");
    assert_eq!(before_table.pages.len(), 1, "the table's preceding body/anchor must be on page zero");
    let preceding: Vec<_> = before_table.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Body, path, para, y, .. } if path.0.len() == 1 => Some((path.0[0], *y + para.height)),
            _ => None,
        })
        .collect();
    assert_eq!(preceding.iter().map(|(block, _)| *block).collect::<Vec<_>>(), (0..24).collect::<Vec<_>>());
    assert!(preceding.last().unwrap().1 < before_table.pages[0].body.bottom(), "the final preceding paragraph actually fits the anchor page");
    assert!(
        before_table.pages[0].items.iter().any(|it| matches!(it, Placed::Lines { path, para, .. } if path.0 == [9] && para.lines.len() == 4)),
        "the visible paragraph retains all three trailing empty lines"
    );
    let mut table = Table::new(12, 1, 300.0);
    for (i, row) in table.rows.iter_mut().enumerate() {
        row.cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&format!("Approval {i}"), Default::default()))];
    }
    table.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Margin, x: 100.0, y: 50.0, ..Default::default() });
    let at = doc.body.len();
    doc.insert_block(StoryRef::Body, &Path::top(at), doc4me_doc::Block::Table(table)).unwrap();

    let layout = lay(&doc);
    let cells: Vec<_> = layout
        .pages
        .iter()
        .flat_map(|page| &page.items)
        .filter_map(|it| match it {
            Placed::Cell { row, rect, .. } => Some((*row, *rect)),
            _ => None,
        })
        .collect();
    assert_eq!(cells.iter().map(|(row, _)| *row).collect::<Vec<_>>(), (0..12).collect::<Vec<_>>(), "every floating row remains once");
    assert!((cells[0].1.y - (before_table.pages[0].body.y + 50.0)).abs() < 0.01, "the table keeps its margin-relative 50pt anchor");
    let table_pages: Vec<usize> = layout
        .pages
        .iter()
        .enumerate()
        .flat_map(|(page, p)| {
            p.items.iter().filter_map(move |item| match item {
                Placed::Lines { story: StoryRef::Body, path, .. } if path.0.len() > 1 => Some(page),
                _ => None,
            })
        })
        .collect();
    assert!(
        !table_pages.is_empty() && table_pages.iter().all(|page| *page == 0),
        "table rows on pages {table_pages:?}; table_block={at} margin_anchor_y=50"
    );
}

/// With exactly 50 pt left, an eight-paragraph row without a minimum splits on page one, while
/// the same row with an at-least height of 63.6 pt moves to page two whole; all eight paragraphs
/// remain.
#[test]
fn a_row_with_less_room_than_its_minimum_height_moves_on_whole() {
    use doc4me_doc::props::HeightRule;
    // Exactly 50pt of measured room remains. The same eight paragraphs split without a minimum,
    // but an at-least height of 63.6pt moves the row to the next page whole.
    let first_row_line_page = |min: Option<f32>| {
        let mut d = pagination_filler_leaving(50.0);
        let mut t = Table::new(1, 1, 400.0);
        t.rows[0].props.height = min;
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[0].cells[0].blocks =
            (1..=8).map(|k| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&format!("Row line {k}"), Default::default()))).collect();
        let end = d.body.len();
        d.insert_block(StoryRef::Body, &Path::top(end), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let row_lines: Vec<_> = l
            .pages
            .iter()
            .enumerate()
            .flat_map(|(page, p)| {
                p.items.iter().filter_map(move |i| match i {
                    Placed::Lines { path, l0, l1, .. } if path.0.first() == Some(&(end as u32)) => Some((page, l1 - l0)),
                    _ => None,
                })
            })
            .collect();
        assert_eq!(row_lines.iter().map(|(_, count)| count).sum::<usize>(), 8, "all eight row paragraphs remain");
        row_lines.first().map(|(page, _)| *page)
    };
    let page = first_row_line_page(None);
    assert_eq!(page, Some(0), "a row without a minimum height splits");
    let page = first_row_line_page(Some(63.6));
    assert_eq!(page, Some(1), "a row with a minimum height that doesn't fit moves on; available=50 height=63.6");
}

#[test]
fn an_at_least_row_with_no_room_starts_the_next_page_whole_either_way_breaking_is_set() {
    use doc4me_doc::props::HeightRule;
    // Word for Mac 16.113, A4 with about 2.6 cm (74 pt) left: row 2, at least 8 cm (226.8 pt),
    // starts page 2 whole and row 1 stays on page 1, whether the row may break across pages or not.
    for cant_split in [false, true] {
        let (_, pages) = at_least_rows(74.0, 2, |t| {
            t.rows[1].props.height = Some(226.8);
            t.rows[1].props.height_rule = HeightRule::AtLeast;
            t.rows[1].props.cant_split = cant_split;
        });
        assert_eq!(pages, vec![vec![0], vec![1]], "cant_split {cant_split}");
    }
}

#[test]
fn an_at_least_row_with_centred_lines_moves_whole_and_centres_them_in_its_height() {
    use doc4me_doc::props::{HeightRule, VAlign};
    // Word: 10 short lines, centred vertically, in an "at least 8 cm" row with 2.6 cm left. The
    // lines would split there, but the whole row goes to page 2 and they sit in the middle of it.
    let (l, pages) = at_least_rows(74.0, 2, |t| {
        t.rows[1].props.height = Some(226.8);
        t.rows[1].props.height_rule = HeightRule::AtLeast;
        t.rows[1].cells[0].props.valign = Some(VAlign::Center);
        t.rows[1].cells[0].blocks = lines_in_cell(10, "Line");
    });
    assert_eq!(pages, vec![vec![0], vec![1]]);
    let page = &l.pages[1];
    let Some(cell) = page.items.iter().find_map(|i| if let Placed::Cell { rect, row: 1, .. } = i { Some(*rect) } else { None }) else {
        panic!("no cell on page 2")
    };
    assert!(cell.h >= 226.8 - 0.01 && cell.h < 226.8 + 1.5, "the row keeps its minimum height: {}", cell.h);
    let ys: Vec<f32> = page
        .items
        .iter()
        .filter_map(|i| if let Placed::Lines { y, path, .. } = i { (path.0.first() == Some(&1)).then_some(*y) } else { None })
        .collect();
    assert_eq!(ys.len(), 10, "all ten lines on page 2: {ys:?}");
    let (top, bottom) = (ys.iter().cloned().fold(f32::MAX, f32::min), ys.iter().cloned().fold(f32::MIN, f32::max));
    let (above, below) = (top - cell.y, cell.y + cell.h - bottom);
    assert!(above > 30.0 && below > 30.0, "the lines are centred in the row: {above} above, {below} below the line tops");
}

#[test]
fn an_at_least_row_taller_than_a_page_splits_from_the_top_of_the_next_page() {
    use doc4me_doc::props::HeightRule;
    // A row at least 700 pt tall (the body is 648 pt) holding 80 lines: it can't fit on any page,
    // so it splits, but it starts on a fresh page rather than in the 200 pt left under the text.
    let (_, pages) = at_least_rows(200.0, 1, |t| {
        t.rows[0].props.height = Some(700.0);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[0].cells[0].blocks = lines_in_cell(80, "Line");
    });
    assert_eq!(pages.first(), Some(&vec![]), "nothing of the row under the text: {pages:?}");
    assert!(pages.len() >= 3 && pages[1..].iter().all(|p| p == &vec![0]), "it splits from page 2 on: {pages:?}");
}

/// An at-least row taller than the page splits from the top of a fresh page instead of moving
/// on, keeps all 80 cell paragraphs, and pagination terminates.
#[test]
fn an_at_least_row_at_the_top_of_a_page_splits_instead_of_moving_on() {
    use doc4me_doc::props::HeightRule;
    // At the top of a page (or under the header rows repeated there) moving on gains nothing: a
    // row taller than the room splits, and pagination ends.
    let (l, pages) = at_least_rows(648.0, 1, |t| {
        t.rows[0].props.height = Some(700.0);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[0].cells[0].blocks = lines_in_cell(80, "Line");
    });
    assert!(
        pages.len() >= 2 && pages.iter().all(|p| p == &vec![0]),
        "{pages:?}; helper retains body block1 \"Text above the table\" after table block0"
    );
    let data_lines = |layout: &DocLayout, row: u32| {
        let mut paragraphs = std::collections::BTreeSet::new();
        let count = layout
            .pages
            .iter()
            .flat_map(|p| &p.items)
            .filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Body, path, l0, l1, .. } if path.0.len() == 4 && path.0[..3] == [0, row, 0] => {
                    paragraphs.insert(path.0[3]);
                    Some(l1 - l0)
                }
                _ => None,
            })
            .sum::<usize>();
        assert_eq!(paragraphs.into_iter().collect::<Vec<_>>(), (0..80).collect::<Vec<_>>(), "all eighty original cell paragraphs remain");
        assert_eq!(count, 80, "every short cell paragraph is drawn exactly once");
    };
    data_lines(&l, 0);
    // A 100 pt header row, then a row at least 600 pt with 80 lines: under the header only 548 pt
    // are left on each page, so the row splits there instead of running past the bottom margin.
    let (l, pages) = at_least_rows(648.0, 2, |t| {
        t.rows[0].props.header = true;
        t.rows[0].props.height = Some(100.0);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[1].props.height = Some(600.0);
        t.rows[1].props.height_rule = HeightRule::AtLeast;
        t.rows[1].cells[0].blocks = lines_in_cell(80, "Line");
    });
    assert!(pages.len() >= 3 && pages.iter().all(|p| p == &vec![0, 1]), "{pages:?}; repeated100pt header plus minimum600pt row");
    data_lines(&l, 1);
    for p in &l.pages {
        let bottom = p.items.iter().filter_map(|i| if let Placed::Cell { rect, .. } = i { Some(rect.y + rect.h) } else { None }).fold(0.0, f32::max);
        assert!(bottom <= 720.0 + 0.5, "a row part runs past the bottom margin to {bottom}");
    }
}

#[test]
fn repeated_header_moves_with_a_first_row_that_moves_on_whole() {
    use doc4me_doc::props::HeightRule;
    // A 20 pt header, then a row at least 200 pt holding eight lines, with 100 pt left: the row
    // moves on whole, so the header goes with it rather than staying alone at the foot of page 1.
    let (_, pages) = at_least_rows(100.0, 2, |t| {
        t.rows[0].props.header = true;
        t.rows[0].props.height = Some(20.0);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[1].props.height = Some(200.0);
        t.rows[1].props.height_rule = HeightRule::AtLeast;
        t.rows[1].cells[0].blocks = lines_in_cell(8, "Line");
    });
    assert_eq!(pages, vec![vec![], vec![0, 1]]);
}

#[test]
fn an_at_least_row_grown_by_its_picture_moves_on_whole_rather_than_leave_the_picture_behind() {
    // The report in #4272: a row at least 193.45 pt (3869 twips) with a 203 pt inline picture in
    // its first cell and "N/A" in the others, so the picture makes the row taller than its
    // minimum. With room for the minimum but not for the picture, the row used to split: the
    // "N/A" cells stayed beside an empty picture cell and the picture went on alone. The picture
    // is one line, which Word never splits, so the row moves on whole. The same goes for a row
    // with no minimum height.
    for min in [193.45, 0.0] {
        let (l, pages) = picture_row(214.0, min, 203.0, 1);
        assert_eq!(pages, vec![vec![0], vec![1]], "min {min}");
        assert_eq!(l.pages.len(), 2, "min {min}");
        let parts = picture_row_parts(&l, 1);
        assert_eq!(parts.len(), 1, "min {min}: the picture row is in one piece: {parts:?}");
        assert!(parts[0] >= 203.0, "min {min}: the row holds its picture: {parts:?}");
    }
}

#[test]
fn a_picture_row_too_tall_for_any_page_splits_from_the_top_of_the_next_one() {
    // A row of 60 lines beside a 700 pt picture (the body is 648 pt), under a heading row at the
    // top of page 1: like an at-least row taller than a page (#1742), it starts page 2 rather
    // than leave its picture cell empty under the heading, then splits from there, its text going
    // on over the pages (at the top of a page moving on would gain nothing).
    let (_, pages) = picture_row(648.0, 0.0, 700.0, 60);
    let rows: Vec<&Vec<usize>> = pages.iter().filter(|p| !p.is_empty()).collect();
    assert!(rows.len() >= 3 && rows[0] == &vec![0] && rows[1..].iter().all(|p| p == &&vec![1]), "{pages:?}");
}

#[test]
fn a_picture_row_that_fits_stays_and_text_rows_beside_a_short_picture_still_split() {
    // The same row with room for all of it stays on page 1.
    let (_, pages) = picture_row(260.0, 193.45, 203.0, 1);
    assert_eq!(pages, vec![vec![0, 1]]);
    // A row of 30 lines beside a 40 pt picture, at least 100 pt: with 225 pt left the picture
    // and the first lines fit, so the row still splits as before.
    let (_, pages) = picture_row(225.0, 100.0, 40.0, 30);
    assert_eq!(pages, vec![vec![0, 1], vec![1]]);
}

/// Lines each cell keeps on each page of a two-cell row with `room` left on its page: `text` in
/// `props` beside a four-line cell, both with 14 pt lines and no cell margins.
fn row_content_pieces(text: &str, props: &ParaProps, room: f32) -> Vec<(usize, usize)> {
    use doc4me_doc::Paragraph;
    use doc4me_doc::props::LineSpacing;
    let exact = |h| ParaProps {
        line_spacing: Some(LineSpacing::Exactly(h)),
        space_before: Some(0.0),
        space_after: Some(0.0),
        widow_control: Some(false),
        ..Default::default()
    };
    let br = doc4me_doc::para::LINE_BREAK.to_string();
    let mut d = Document::from_text("Filler");
    *para_props(&mut d, 0) = exact(d.last_section.text_height() - room);
    let mut table = Table::new(1, 2, 400.0);
    table.props.style = None;
    table.props.cell_margins = Some([0.0; 4]);
    let neighbor = ["First", "Second", "Third", "Fourth"].join(&br);
    for (cell, text, props) in [(0, text.replace('|', &br), props), (1, neighbor, &exact(14.0))] {
        let mut p = Paragraph::with_text(&text, Default::default());
        p.props = props.clone();
        table.rows[0].cells[cell].blocks = vec![doc4me_doc::para_block(p)];
    }
    d.body.push(Arc::new(Block::Table(table)));
    let count = |page: &Page, cell: u32| {
        page.items
            .iter()
            .filter_map(|item| match item {
                Placed::Lines { path, l0, l1, .. } if path.0 == [1, 0, cell, 0] => Some(l1 - l0),
                _ => None,
            })
            .sum::<usize>()
    };
    lay(&d).pages.iter().map(|page| (count(page, 0), count(page, 1))).collect()
}

fn piece_props(height: f32, before: f32, widow: bool) -> ParaProps {
    ParaProps {
        line_spacing: Some(doc4me_doc::props::LineSpacing::Exactly(height)),
        space_before: Some(before),
        space_after: Some(0.0),
        widow_control: Some(widow),
        ..Default::default()
    }
}

#[test]
fn row_split_respects_widows() {
    for (text, widow, room, expected) in [
        ("Top|Bottom", true, 18.0, [(0, 0), (2, 4)]),
        ("Top|Bottom", false, 18.0, [(1, 1), (1, 3)]),
        ("Top|Middle|Bottom", true, 32.0, [(0, 0), (3, 4)]),
        ("Top|Middle|Bottom", false, 32.0, [(2, 2), (1, 2)]),
    ] {
        assert_eq!(row_content_pieces(text, &piece_props(14.0, 0.0, widow), room), expected, "text={text:?}, widow={widow}, room={room}");
    }
}

#[test]
fn a_cell_whose_text_starts_below_the_page_end_does_not_move_the_row() {
    // 32 pt left. The page's end runs through a 40 pt line, so the row moves on whole rather than
    // leave that cell empty beside the other's text.
    assert_eq!(row_content_pieces("Label", &piece_props(40.0, 0.0, true), 32.0), [(0, 0), (1, 4)]);
    assert_eq!(row_content_pieces("Label", &piece_props(14.0, 24.0, true), 32.0), [(0, 0), (1, 4)]);
    // With 40 pt before it the line starts below the page's end: the other cell keeps its lines.
    assert_eq!(row_content_pieces("Label", &piece_props(14.0, 40.0, true), 32.0), [(0, 2), (1, 2)]);
}
