//! Rules for what goes on to the next page or column at a page's end (kept rows, captions and
//! paragraphs, borders, split rows' cells) checked against the
//! behaviour of WordCraft (MIT OR Apache-2.0), whose tests these are adapted from. What they say
//! was measured in Word is WordCraft's measurement.

use super::tests::{lay, para_boxes, rect_shape};
use super::*;
use doc4me_doc::props::{BorderStyle, Borders, ParaProps};
use doc4me_doc::{Pos, Table};

/// Body paragraph `block`'s pieces in `l`: (page, x, top, line count).
fn pieces_of(l: &DocLayout, block: usize) -> Vec<(usize, f32, f32, usize)> {
    l.pages
        .iter()
        .enumerate()
        .flat_map(|(pi, pg)| {
            pg.items.iter().filter_map(move |it| match it {
                Placed::Lines { story: StoryRef::Body, path, l0, l1, x, y, .. } if path.0[..] == [block as u32] => Some((pi, *x, *y, l1 - l0)),
                _ => None,
            })
        })
        .collect()
}

/// #6829's case: Letter page, three columns, exact 14 pt lines. 135 one-line filler paragraphs,
/// then P (5 lines, kept with the next) with `space_after` after it, then Q, then a section after
/// Q starting continuously, so the columns of the section ending at Q are balanced.
fn continued_tail_doc(space_after: f32) -> (Document, usize) {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    let lb = doc4me_doc::para::LINE_BREAK;
    let filler = 135;
    let mut text: Vec<String> = (0..filler).map(|i| format!("F{i}")).collect();
    text.push("P1".into());
    text.push("Q".into());
    text.push("After".into());
    let mut d = Document::from_text(&text.join("\n"));
    for block in &mut d.body {
        if let Block::Para(para) = Arc::make_mut(block) {
            para.props.line_spacing = Some(LineSpacing::Exactly(14.0));
            para.props.space_before = Some(0.0);
            para.props.space_after = Some(0.0);
        }
    }
    let p = d.para_mut(StoryRef::Body, &Path::top(filler)).unwrap();
    p.insert_text(2, &format!("{lb}P2{lb}P3{lb}P4{lb}P5"), &Default::default()).unwrap();
    p.props.keep_next = Some(true);
    p.props.space_after = Some(space_after);
    let mut s = SectionProps::default();
    s.columns.count = 3;
    d.para_mut(StoryRef::Body, &Path::top(filler + 1)).unwrap().section = Some(Box::new(s));
    d.last_section.start = SectionStart::Continuous;
    (d, filler)
}

/// A table of `rows` one-line rows with `border`-wide borders after `fill` filler lines.
fn ruled_table(fill: usize, rows: usize, border: f32) -> Document {
    let mut d = Document::from_text("filler\n".repeat(fill).trim_end());
    let mut t = Table::new(rows, 1, 468.0);
    t.props.style = None;
    t.props.borders = Some(Borders::all(Border::single(border)));
    for row in &mut t.rows {
        row.cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("row", Default::default()))];
    }
    d.insert_block(StoryRef::Body, &Path::top(fill), doc4me_doc::Block::Table(t)).unwrap();
    d
}

/// The tops of the lines of each cell of a two-cell row split across pages, by page: the
/// first cell aligned with `valign` and `left` lines long, the second 30 lines long, every line a
/// paragraph with `after` points after it.
fn split_valign_lines(valign: doc4me_doc::props::VAlign, left: usize, after: f32) -> Vec<[Vec<f32>; 2]> {
    use doc4me_doc::props::LineSpacing;
    let plain = ParaProps {
        space_before: Some(0.0),
        space_after: Some(after),
        line_spacing: Some(LineSpacing::Exactly(12.0)),
        widow_control: Some(false),
        ..Default::default()
    };
    let para = |text: &str, props: ParaProps| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props = props;
        doc4me_doc::para_block(p)
    };
    let mut d = Document::new();
    d.last_section.page_w = 400.0;
    d.last_section.page_h = 360.0;
    d.last_section.margin_top = 36.0;
    d.last_section.margin_bottom = 36.0;
    d.last_section.margin_left = 36.0;
    d.last_section.margin_right = 36.0;
    let mut t = Table::new(1, 2, 328.0);
    t.props.style = None;
    t.props.cell_margins = Some([0.0; 4]);
    t.rows[0].cells[0].props.valign = Some(valign);
    t.rows[0].cells[0].blocks = (0..left).map(|i| para(&format!("Label {i}"), plain.clone())).collect();
    t.rows[0].cells[1].blocks = (0..30).map(|i| para(&format!("Line {i}"), plain.clone())).collect();
    d.body = vec![para("Filler", ParaProps { line_spacing: Some(LineSpacing::Exactly(100.0)), ..plain }), Arc::new(Block::Table(t))];
    lay(&d)
        .pages
        .iter()
        .map(|page| {
            let mut cells = [Vec::new(), Vec::new()];
            for item in &page.items {
                if let Placed::Lines { path, y, .. } = item
                    && path.0.len() == 4
                    && path.0[0] == 1
                {
                    cells[path.0[2] as usize].push(*y);
                }
            }
            cells
        })
        .collect()
}

/// Lays out a two-column table on a page whose body is 100 pt tall, its second column one
/// bottom-aligned merge over all `rows` (height, rule, keep with next), and returns the bottom of
/// the merge's label and of the rows on the first page.
fn merge_label_and_rows_bottom(rows: &[(f32, doc4me_doc::props::HeightRule, bool)]) -> (f32, f32) {
    use doc4me_doc::props::{VAlign, VMerge};
    let mut d = Document::new();
    d.last_section.margin_top = 36.0;
    d.last_section.margin_bottom = 36.0;
    d.last_section.page_h = 36.0 + 100.0 + 36.0;
    let mut t = Table::new(rows.len(), 2, 300.0);
    for (i, (row, &(height, rule, keep))) in t.rows.iter_mut().zip(rows).enumerate() {
        row.props.height = Some(height);
        row.props.height_rule = rule;
        let para = |text: &str| {
            let mut p = Paragraph::with_text(text, Default::default());
            p.props.keep_next = Some(keep);
            doc4me_doc::para_block(p)
        };
        // Word takes a row's keep flag from its first cell: the merge is in the second.
        row.cells[0].blocks = vec![para("row")];
        row.cells[1].blocks = vec![para(if i == 0 { "LABEL" } else { "" })];
        row.cells[1].props.vmerge = if i == 0 { VMerge::Restart } else { VMerge::Continue };
    }
    t.rows[0].cells[1].props.valign = Some(VAlign::Bottom);
    d.body = vec![std::sync::Arc::new(Block::Table(t)), doc4me_doc::para_block(Paragraph::with_text("after", Default::default()))];
    let l = lay(&d);
    let items = &l.pages[0].items;
    let rows_bottom = items
        .iter()
        .filter_map(|item| match item {
            Placed::Cell { rect, cell: 0, .. } => Some(rect.bottom()),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    let Some(Placed::Lines { para, l0, l1, y, .. }) = items.iter().find(|item| matches!(item, Placed::Lines { path, .. } if path.0 == [0, 0, 1, 0]))
    else {
        panic!("no label on the first page");
    };
    let label_bottom = y + para.lines[*l1 - 1].top + para.lines[*l1 - 1].height - para.lines[*l0].top;
    (label_bottom, rows_bottom)
}

/// The line tops on the first page of a row split across pages, by cell: a label aligned with
/// `valign`, 30 lines that split, and a 160 pt spacer above `note`.
fn split_row_beside_a_note(valign: doc4me_doc::props::VAlign, note: &ParaProps) -> [Vec<f32>; 3] {
    use doc4me_doc::props::LineSpacing;
    let plain = split_note_plain();
    let para = |text: &str, props: ParaProps| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props = props;
        doc4me_doc::para_block(p)
    };
    let mut d = Document::new();
    (d.last_section.page_w, d.last_section.page_h) = (400.0, 360.0);
    d.last_section.margin_top = 36.0;
    d.last_section.margin_bottom = 36.0;
    let mut t = Table::new(1, 3, 328.0);
    t.props.style = None;
    t.props.cell_margins = Some([0.0; 4]);
    t.rows[0].cells[0].props.valign = Some(valign);
    t.rows[0].cells[0].blocks = vec![para("Label", plain.clone())];
    t.rows[0].cells[1].blocks = (0..30).map(|i| para(&format!("Line {i}"), plain.clone())).collect();
    let spacer = ParaProps { line_spacing: Some(LineSpacing::Exactly(160.0)), ..plain.clone() };
    t.rows[0].cells[2].blocks = vec![para("Spacer", spacer), para("Note", note.clone())];
    d.body = vec![para("Filler", ParaProps { line_spacing: Some(LineSpacing::Exactly(100.0)), ..plain }), Arc::new(Block::Table(t))];
    let l = lay(&d);
    let tops = |cell: u32| -> Vec<f32> {
        l.pages[0]
            .items
            .iter()
            .filter_map(|item| match item {
                Placed::Lines { path, y, .. } if path.0.len() == 4 && path.0[0] == 1 && path.0[2] == cell => Some(*y),
                _ => None,
            })
            .collect()
    };
    let cells = [tops(0), tops(1), tops(2)];
    assert!(cells[1].len() > 5 && cells[1].len() < 30, "the row splits: {cells:?}");
    assert_eq!(cells[2].len(), 2, "the note stays on the page: {cells:?}");
    cells
}

/// Single 12 pt lines with no space around them.
fn split_note_plain() -> ParaProps {
    ParaProps {
        space_before: Some(0.0),
        space_after: Some(0.0),
        line_spacing: Some(doc4me_doc::props::LineSpacing::Exactly(12.0)),
        widow_control: Some(false),
        ..Default::default()
    }
}

#[test]
fn a_bottom_cell_of_a_split_row_ignores_a_dropped_space_after_beside_it() {
    use doc4me_doc::props::VAlign;
    // The note's space after (contextual 300 pt, or automatic) drops at the cell's end and would
    // otherwise reach below the split lines: a bottom label lines up with those, a middle one is
    // centred between their top and bottom.
    let plain = split_note_plain();
    let contextual = ParaProps { space_after: Some(300.0), contextual_spacing: Some(true), ..plain.clone() };
    let automatic = ParaProps { space_after_auto: Some(true), ..plain };
    for note in [contextual, automatic] {
        let [labels, lines, _] = split_row_beside_a_note(VAlign::Bottom, &note);
        assert_eq!(labels.last(), lines.last(), "{note:?}: labels {labels:?}, lines {lines:?}");
        let [labels, lines, _] = split_row_beside_a_note(VAlign::Center, &note);
        let (Some(&first), Some(&last), Some(&label)) = (lines.first(), lines.last(), labels.first()) else { panic!("{labels:?} {lines:?}") };
        let want = first + (last - first) / 2.0;
        assert!((label - want).abs() < 0.01, "{note:?}: centred label at {label}, want {want}");
    }
}

#[test]
fn a_bottom_cell_of_a_split_row_lines_up_with_a_kept_space_after_beside_it() {
    use doc4me_doc::props::VAlign;
    // A note that keeps its 14 pt after (no contextual spacing) still ends there: the bottom
    // label's line ends 14 pt below the note's.
    let note = ParaProps { space_after: Some(14.0), ..split_note_plain() };
    let [labels, lines, notes] = split_row_beside_a_note(VAlign::Bottom, &note);
    let (Some(&label), Some(&note_top), Some(&line)) = (labels.last(), notes.last(), lines.last()) else { panic!("{labels:?} {notes:?}") };
    assert!(note_top + 14.0 > line, "the note's space after reaches below the split lines: {notes:?} {lines:?}");
    assert!((label - (note_top + 14.0)).abs() < 0.01, "label at {label}, note at {note_top}");
}

/// A first row that can't split starts under a kept caption only where it fits with the border
/// below it, as placing it needs: otherwise the caption goes over with it instead of staying
/// alone at the foot of the page. Swept over the caption's space before in 1 pt steps, so the
/// room left lands between the row's height and its height with the border.
#[test]
fn a_caption_kept_with_an_unsplittable_row_counts_the_border_below_it() {
    for fill in 10..20 {
        for push in 0..24 {
            let mut d = ruled_table(fill, 3, 6.0);
            let Some(doc4me_doc::Block::Table(t)) = d.body.get_mut(fill).map(std::sync::Arc::make_mut) else { panic!("no table") };
            t.rows[0].props.cant_split = true;
            let mut caption = doc4me_doc::Paragraph::with_text("Caption", Default::default());
            caption.props.keep_next = Some(true);
            caption.props.space_before = Some(push as f32);
            // No space after: what a kept paragraph's space after adds is not this test's.
            caption.props.space_after = Some(0.0);
            d.insert_block(StoryRef::Body, &Path::top(fill), doc4me_doc::Block::Para(caption)).unwrap();
            let l = lay(&d);
            let page_of = |hit: &dyn Fn(&Placed) -> bool| l.pages.iter().position(|p| p.items.iter().any(hit)).unwrap();
            let caption = page_of(&|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(fill)));
            let row = page_of(&|it| matches!(it, Placed::Cell { row: 0, .. }));
            assert_eq!(caption, row, "{fill} filler lines, {push} pt before the caption: the caption stays on page {} alone", caption + 1);
        }
    }
}

/// The same at the hundredth of a point: where the room left under a kept caption is just short
/// of what the unsplittable first row takes, the caption goes over with the row, not staying
/// alone because the need and the caption's own check each took the 0.01 pt of slack.
/// Finds the caption's space before at which the row moves on, then steps past it.
#[test]
fn a_caption_kept_with_an_unsplittable_row_goes_over_at_the_exact_room() {
    let pages = |fill: usize, push: f32| {
        let mut d = ruled_table(fill, 3, 6.0);
        let Some(doc4me_doc::Block::Table(t)) = d.body.get_mut(fill).map(std::sync::Arc::make_mut) else { panic!("no table") };
        t.rows[0].props.cant_split = true;
        let mut caption = doc4me_doc::Paragraph::with_text("Caption", Default::default());
        caption.props.keep_next = Some(true);
        caption.props.space_before = Some(push);
        caption.props.space_after = Some(0.0);
        d.insert_block(StoryRef::Body, &Path::top(fill), doc4me_doc::Block::Para(caption)).unwrap();
        let l = lay(&d);
        let page_of = |hit: &dyn Fn(&Placed) -> bool| l.pages.iter().position(|p| p.items.iter().any(hit)).unwrap();
        let caption = page_of(&|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(fill)));
        (caption, page_of(&|it| matches!(it, Placed::Cell { row: 0, .. })))
    };
    for fill in [6, 9, 12] {
        // The least space before at which the row leaves the first page, to well under 0.001 pt.
        let (mut lo, mut hi) = (0.0f32, 600.0f32);
        assert_eq!(pages(fill, lo).1, 0, "{fill} filler lines: the row should start on the first page");
        assert!(pages(fill, hi).1 > 0, "{fill} filler lines: the row should move on");
        while hi - lo > 0.0002 {
            let mid = (lo + hi) / 2.0;
            if pages(fill, mid).1 > 0 { hi = mid } else { lo = mid }
        }
        for step in 0..16 {
            let push = hi + step as f32 * 0.001;
            let (caption, row) = pages(fill, push);
            assert_eq!(caption, row, "{fill} filler lines, {push} pt before the caption: the caption stays on page {} alone", caption + 1);
        }
    }
}

/// A kept heading before a kept paragraph that holds a break and is kept together
/// counts that paragraph's bottom border, as the paragraph does when it moves whole: the heading
/// goes over with it rather than staying alone at the foot of the page, at every place on the
/// page, for a page and a column break.
#[test]
fn a_kept_heading_counts_the_border_of_a_kept_paragraph_holding_a_break() {
    use doc4me_doc::props::LineSpacing;
    // Pages of the heading and of the break paragraph's first line.
    let pages = |fillers: usize, brk: char| {
        let mut d = Document::new();
        let para = |text: &str, props: ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(12.0)), ..props };
            doc4me_doc::para_block(x)
        };
        d.body = (0..fillers).map(|i| para(&format!("F{i}"), ParaProps::default())).collect();
        d.body.push(para("Heading", ParaProps { keep_next: Some(true), ..Default::default() }));
        let bottom = Some(Border { space: 10.0, ..Border::single(4.0) });
        let kept = ParaProps {
            keep_next: Some(true),
            keep_lines: Some(true),
            borders: Some(Borders { bottom, ..Borders::default() }),
            ..Default::default()
        };
        d.body.push(para(&format!("B{brk}tail"), kept));
        d.body.push(para("After", ParaProps::default()));
        let l = lay(&d);
        (l.caret(&Pos::body(fillers, 0)).unwrap().page, l.caret(&Pos::body(fillers + 1, 0)).unwrap().page)
    };
    for brk in ['\u{C}', '\u{E}'] {
        for n in 40..70 {
            let (heading, b) = pages(n, brk);
            assert_eq!(heading, b, "{n} fillers, break {brk:?}: the heading stays with B");
        }
    }
}

/// A merge's part on a page ends above rows that fit there but move on with the row they are kept
/// with, so its bottom-aligned label lines up with the last row that stays.
#[test]
fn a_merge_aligns_above_fitting_rows_that_move_on_with_a_kept_row() {
    use doc4me_doc::props::HeightRule::Exact;
    let (label, rows) = merge_label_and_rows_bottom(&[(40.0, Exact, false), (40.0, Exact, true), (100.0, Exact, false)]);
    assert!(rows < 60.0 + 36.0, "the kept rows should move on: the rows end at {rows}");
    assert!(label <= rows + 0.01, "the label ends at {label}, below the rows on the page, which end at {rows}");
}

#[test]
fn a_middle_or_bottom_cell_of_a_split_row_lines_up_on_the_first_page() {
    use doc4me_doc::props::VAlign;
    // Measured in Word: a centred or bottom cell whose text fits in the part of the row left on
    // the page is aligned within that part (as tall as the other cells' text there), not left
    // for the top of the next page.
    for (valign, left) in [(VAlign::Center, 1), (VAlign::Center, 3), (VAlign::Bottom, 1)] {
        let pages = split_valign_lines(valign, left, 0.0);
        let [labels, lines] = &pages[0];
        assert!(lines.len() > 5 && lines.len() < 30, "the row splits: {pages:?}");
        assert_eq!(labels.len(), left, "{valign:?} {left}: all the labels stay on the first page: {pages:?}");
        assert!(pages[1..].iter().all(|p| p[0].is_empty()), "{valign:?} {left}: nothing of the first cell moves on: {pages:?}");
        let (top, bottom) = (lines[0], lines[lines.len() - 1] + 12.0);
        let (first, last) = (labels[0], labels[left - 1] + 12.0);
        let want = match valign {
            VAlign::Bottom => bottom - 12.0 * left as f32,
            _ => top + (bottom - top - 12.0 * left as f32) / 2.0,
        };
        assert!((first - want).abs() < 0.5, "{valign:?} {left}: first label at {first}, want {want}: {pages:?}");
        assert!(last <= bottom + 0.01, "{valign:?} {left}: the labels end above the cut: {pages:?}");
    }
    // The other cells' text kept on the page ends with its last paragraph's space after: a bottom
    // cell's last line lines up with theirs.
    let pages = split_valign_lines(VAlign::Bottom, 1, 6.0);
    let [labels, lines] = &pages[0];
    assert_eq!(labels.last(), lines.last(), "{pages:?}");
    // Text that doesn't all fit runs from the top of the cell, with the rest on the next page.
    let pages = split_valign_lines(VAlign::Center, 25, 0.0);
    let [labels, lines] = &pages[0];
    assert_eq!(labels.first(), lines.first(), "a centred cell too long for the page starts at the top: {pages:?}");
    assert_eq!(labels.len(), lines.len(), "{pages:?}");
    assert_eq!(pages[1][0].len(), 25 - labels.len(), "{pages:?}");
}

/// A table whose rows can't split and are all kept with the next (keep with next on the
/// paragraphs of every row, the usual way to keep a short table on one page) moves to the next
/// page whole when it doesn't fit, its repeated header row with it: the header row is never left
/// alone at the foot of a page. Swept across the page break.
#[test]
fn a_repeated_header_moves_on_with_rows_kept_with_the_next() {
    let doc = |fillers: usize| {
        let mut d = Document::new();
        for i in 0..fillers {
            let mut p = doc4me_doc::Paragraph::with_text(&format!("Filler {i}"), Default::default());
            p.props.space_after = Some(0.0);
            d.body.push(doc4me_doc::para_block(p));
        }
        let mut t = Table::new(9, 2, 468.0);
        for (ri, row) in t.rows.iter_mut().enumerate() {
            row.props.header = ri == 0;
            row.props.cant_split = true;
            for cell in &mut row.cells {
                let mut p = doc4me_doc::Paragraph::with_text(&format!("Row {ri}"), Default::default());
                p.props.keep_next = Some(true);
                cell.blocks = vec![doc4me_doc::para_block(p)];
            }
        }
        d.insert_block(StoryRef::Body, &Path::top(d.body.len()), doc4me_doc::Block::Table(t)).unwrap();
        d
    };
    // The pages the table was found on, over the sweep.
    let mut on_pages = std::collections::BTreeSet::new();
    for fillers in 1..30 {
        let pages: Vec<Vec<usize>> = lay(&doc(fillers))
            .pages
            .iter()
            .map(|p| p.items.iter().filter_map(|i| if let Placed::Cell { row, cell: 0, .. } = i { Some(*row) } else { None }).collect())
            .collect();
        for (n, rows) in pages.iter().enumerate() {
            assert!(rows.is_empty() || rows.iter().any(|r| *r != 0), "{fillers} fillers: page {} holds only the header row: {pages:?}", n + 1);
        }
        let with_rows: Vec<usize> = (0..pages.len()).filter(|n| !pages[*n].is_empty()).collect();
        let [page] = with_rows[..] else { panic!("{fillers} fillers: the kept table stays on one page: {pages:?}") };
        assert_eq!(pages[page], (0..9).collect::<Vec<usize>>(), "{fillers} fillers: every row, once");
        on_pages.insert(page);
    }
    assert_eq!(on_pages.into_iter().collect::<Vec<_>>(), [0, 1], "the sweep moves the table across the page break");
}

/// A row that another row follows needs the border below it on the page too, as in Word: the
/// last row on a page ends at least that border's width above the bottom margin (a row ending
/// 0.05 pt short of the margin with a 0.5 pt border under it moves on). Swept over the filler
/// lines above the table, so the row nearest the margin lands at every offset from it.
#[test]
fn a_row_leaves_room_for_the_border_below_it() {
    for border in [0.5f32, 3.0] {
        for fill in 4..20 {
            let d = ruled_table(fill, 80, border);
            let l = lay(&d);
            let bottom = d.last_section.page_h - d.last_section.margin_bottom;
            let end = l.pages[0]
                .items
                .iter()
                .filter_map(|it| if let Placed::Cell { rect, .. } = it { Some(rect.bottom()) } else { None })
                .fold(0.0f32, f32::max);
            assert!(end + border <= bottom + 0.02, "border {border}, {fill} filler lines: the last row ends at {end}, the margin at {bottom}");
        }
    }
}

/// In balanced columns, the last lines of a paragraph begun on the page before stay with
/// the paragraph after it when the paragraph is kept with the next (Word 16.0, compatibility
/// mode 15: three columns, exact 14 pt lines, the tail P4–P5 and Q all in column 1).
#[test]
fn balanced_columns_keep_a_continued_tail_with_the_next_paragraph() {
    let (d, filler) = continued_tail_doc(0.0);
    let l = lay(&d);
    let pieces = pieces_of(&l, filler);
    assert_eq!(pieces.len(), 2, "P begins on page 1 and ends on page 2: {pieces:?}");
    let (tail_page, tail_x, tail_top, tail_lines) = pieces[1];
    assert_eq!((pieces[0].0, tail_page, tail_lines), (0, 1, 2), "P4 and P5 on page 2: {pieces:?}");
    let q = para_boxes(&l)[filler + 1];
    assert_eq!(q.0, 1, "Q on page 2: {q:?}");
    assert!((q.1 - tail_x).abs() < 0.5, "Q in the column of P4 and P5: Q {q:?}, P {pieces:?}");
    assert!((q.2 - (tail_top + 28.0)).abs() < 0.5, "Q right under P5: Q {q:?}, P {pieces:?}");
}

/// The space after the continued paragraph counts too. With 28 pt after P, leaving room
/// for P4–P5 and Q's first line alone takes Q past the end of the column, and the tail stays
/// behind while Q moves on. The tail must go over with Q, and the columns grow to hold both.
#[test]
fn balanced_columns_keep_a_continued_tail_with_the_space_after_it() {
    let (d, filler) = continued_tail_doc(28.0);
    let l = lay(&d);
    let pieces = pieces_of(&l, filler);
    assert_eq!(pieces.len(), 2, "P begins on page 1 and ends on page 2: {pieces:?}");
    let (tail_page, tail_x, tail_top, tail_lines) = pieces[1];
    assert_eq!((pieces[0].0, tail_page, tail_lines), (0, 1, 2), "P4 and P5 on page 2: {pieces:?}");
    let q = para_boxes(&l)[filler + 1];
    assert_eq!(q.0, 1, "Q on page 2: {q:?}");
    assert!((q.1 - tail_x).abs() < 0.5, "Q in the column of P4 and P5: Q {q:?}, P {pieces:?}");
    assert!((q.2 - (tail_top + 28.0 + 28.0)).abs() < 0.5, "Q under P5's space after: Q {q:?}, P {pieces:?}");
}

/// Before Word 2013 layout (compatibility mode 15, measured in Word for Mac in modes 12 and 14) a
/// row split across pages divides its cells' text at any line, the repeated header row may stay
/// alone at the foot of a page, and a caption kept with the table keeps with the header row only.
/// The caption's space before grows a point at a time under lines exactly 12 pt high, so it lands
/// at every offset from the foot of the page, whatever the font's metrics.
#[test]
fn before_word_2013_layout_a_kept_caption_goes_with_the_header_row_only() {
    let (mut one_line, mut header_alone) = (false, false);
    // 44 lines end 120 pt above the bottom margin.
    let fill = 44;
    for push in 0..120 {
        let mut d = Document::from_text(&format!("{}Caption", "filler\n".repeat(fill)));
        d.settings.compat_mode = doc4me_doc::LEGACY_COMPAT_MODE;
        d.format_paragraphs(&Pos::body(0, 0), &Pos::body(fill - 1, 0), &|p| {
            p.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(12.0));
            p.space_before = Some(0.0);
            p.space_after = Some(0.0);
        })
        .unwrap();
        // (No space after the caption: the table starts right under it.)
        d.format_paragraphs(&Pos::body(fill, 0), &Pos::body(fill, 0), &|p| {
            p.keep_next = Some(true);
            p.space_before = Some(push as f32);
            p.space_after = Some(0.0);
        })
        .unwrap();
        let mut t = Table::new(2, 1, 468.0);
        t.rows[0].props.header = true;
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Header", Default::default()))];
        t.rows[1].cells[0].blocks =
            vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&"first row words go on and on ".repeat(60), Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(fill + 1), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let page = l
            .pages
            .iter()
            .find(|p| p.items.iter().any(|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(fill))))
            .unwrap();
        let rows: Vec<usize> = page.items.iter().filter_map(|it| if let Placed::Cell { row, .. } = it { Some(*row) } else { None }).collect();
        let lines: usize = page
            .items
            .iter()
            .filter_map(|it| match it {
                Placed::Lines { path, l0, l1, .. } if path.0.len() > 1 && path.0.get(1) == Some(&1) => Some(l1 - l0),
                _ => None,
            })
            .sum();
        assert!(rows.contains(&0), "{push} pt before the caption: the caption is alone on its page");
        one_line |= lines == 1;
        header_alone |= !rows.contains(&1);
    }
    assert!(one_line && header_alone, "one line of the first row: {one_line}, the header row alone: {header_alone}");
}

/// A kept caption and an exact-height first row that together fill an empty page body exactly
/// go over together: the check against the next page's room takes the same 0.01 pt of slack as
/// the table's start need does, so the caption doesn't stay behind alone.
#[test]
fn a_caption_and_an_exact_row_that_fill_the_next_page_go_over_together() {
    use doc4me_doc::props::{HeightRule, LineSpacing};
    let para = |text: &str, keep_next: bool| {
        let mut p = doc4me_doc::Paragraph::with_text(text, Default::default());
        p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        p.props.keep_next = Some(keep_next);
        p
    };
    let mut d = Document::new();
    d.last_section.margin_top = 36.0;
    d.last_section.margin_bottom = 36.0;
    d.last_section.page_h = 36.0 + 120.0 + 36.0;
    let mut t = Table::new(1, 1, 300.0);
    t.props.style = None;
    let none = Some(Border { width: 0.0, style: BorderStyle::None, ..Default::default() });
    t.props.borders = Some(Borders { top: none, bottom: none, left: none, right: none, between: none, inside_v: none });
    t.props.cell_margins = Some([0.0; 4]);
    t.rows[0].props.height = Some(100.0);
    t.rows[0].props.height_rule = HeightRule::Exact;
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(para("row", false))];
    d.body = vec![doc4me_doc::para_block(para("Filler", false)), doc4me_doc::para_block(para("Caption", true)), std::sync::Arc::new(Block::Table(t))];
    let l = lay(&d);
    let page_of = |hit: &dyn Fn(&Placed) -> bool| l.pages.iter().position(|p| p.items.iter().any(hit)).unwrap();
    let caption = page_of(&|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(1)));
    let row = page_of(&|it| matches!(it, Placed::Cell { row: 0, .. }));
    assert!(row > 0, "the row should move on: it doesn't fit under the caption");
    assert_eq!(caption, row, "the caption stays on page {} alone", caption + 1);
}

/// A paragraph that closes a balanced section with `keep_next` must not reserve column
/// room in `kept_tail_end` for the next section's first paragraph.
#[test]
fn balanced_columns_do_not_keep_a_section_closing_tail_with_the_next_section() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    let lb = doc4me_doc::para::LINE_BREAK;
    let filler = 135;
    let make_doc = |keep_next: bool| {
        let mut text: Vec<String> = (0..filler).map(|i| format!("F{i}")).collect();
        text.push("P1".into());
        text.push("Q".into());
        let mut d = Document::from_text(&text.join("\n"));
        for block in &mut d.body {
            if let Block::Para(para) = Arc::make_mut(block) {
                para.props.line_spacing = Some(LineSpacing::Exactly(14.0));
                para.props.space_before = Some(0.0);
                para.props.space_after = Some(0.0);
            }
        }
        let mut s = SectionProps::default();
        s.columns.count = 3;
        let p = d.para_mut(StoryRef::Body, &Path::top(filler)).unwrap();
        let rest: String = (2..=12).map(|i| format!("{lb}P{i}")).collect();
        p.insert_text(2, &rest, &Default::default()).unwrap();
        p.props.keep_next = Some(keep_next);
        p.section = Some(Box::new(s));
        d.last_section.start = SectionStart::Continuous;
        d
    };

    let without = lay(&make_doc(false));
    let with_keep = lay(&make_doc(true));
    assert_eq!(pieces_of(&with_keep, filler), pieces_of(&without, filler), "keep_next on section-closing tail must not unbalance columns");
    assert_eq!(para_boxes(&with_keep)[filler + 1], para_boxes(&without)[filler + 1], "Q below the balanced section must stay at the same y");
}

/// The page body block `block`'s lines are on.
fn page_of(l: &DocLayout, block: u32) -> usize {
    l.pages
        .iter()
        .position(|pg| pg.items.iter().any(|i| matches!(i, Placed::Lines { story: StoryRef::Body, path, .. } if path.0 == [block])))
        .unwrap_or_else(|| panic!("no lines laid out for body block {block}"))
}

/// An empty paragraph with `before` space before, anchoring a floating shape as wide and as tall
/// as the text area, then a paragraph of text.
fn tall_anchor(before: f32) -> Document {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let mut d = Document::new();
    let (w, h) = (d.last_section.text_width(), d.last_section.text_height());
    let mut p = doc4me_doc::Paragraph::new();
    p.props.space_before = Some(before);
    let f = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, ..Default::default() };
    p.insert_object(0, rect_shape(w, h, f), &Default::default()).unwrap();
    d.body = vec![doc4me_doc::para_block(p), doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("After", Default::default()))];
    d
}

#[test]
fn space_before_does_not_push_a_page_top_float_anchor_onto_a_new_page() {
    let (spaced, plain) = (lay(&tall_anchor(36.0)), lay(&tall_anchor(0.0)));
    assert_eq!(page_of(&spaced, 0), 0, "the anchor paragraph left the first page blank");
    assert_eq!(spaced.pages.len(), plain.pages.len(), "the space before added a page");
}
