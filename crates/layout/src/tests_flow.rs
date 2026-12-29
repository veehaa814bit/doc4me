//! Tables, columns, lists and floating objects over page and column breaks.

use super::*;
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::{Align, Borders, ParaProps};
use doc4me_doc::{Pos, Table, para_block};

/// A caption kept with the next paragraph (`keepNext`) before a table goes over with the table
/// when the table's repeated header row and the start of its first row don't fit under it, as in
/// Word, instead of staying alone at the foot of the page: keep with next asked a table for a
/// flat 24 pt. The first row need not fit whole: Word keeps the caption where the row splits
/// under it with two lines (widow/orphan control in the cell). Swept over the filler lines above,
/// so the caption lands at every offset from the foot of the page.
#[test]
fn a_caption_kept_with_a_table_goes_over_with_the_start_of_its_first_row() {
    let mut split_under_it = false;
    for fill in 20..40 {
        let mut d = Document::from_text(&format!("{}Caption", "filler\n".repeat(fill)));
        // No space after: what a kept paragraph's space after adds is not this test's.
        d.format_paragraphs(&Pos::body(fill, 0), &Pos::body(fill, 0), &|p| {
            p.keep_next = Some(true);
            p.space_after = Some(0.0);
        })
        .unwrap();
        let mut t = Table::new(2, 1, 468.0);
        t.rows[0].props.header = true;
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Header", Default::default()))];
        t.rows[1].cells[0].blocks =
            vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&"first row words go on and on ".repeat(60), Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(fill + 1), Block::Table(t)).unwrap();
        let l = lay(&d);
        let page = l
            .pages
            .iter()
            .position(|p| p.items.iter().any(|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(fill))))
            .unwrap();
        // Lines of the first row's text on a page.
        let first_row_lines = |pi: usize| -> usize {
            l.pages.get(pi).map_or(0, |p| {
                p.items
                    .iter()
                    .filter_map(|it| match it {
                        Placed::Lines { path, l0, l1, .. } if path.0.len() > 1 && path.0.get(1) == Some(&1) => Some(l1 - l0),
                        _ => None,
                    })
                    .sum()
            })
        };
        let here = first_row_lines(page);
        assert!(here >= 2, "{fill} filler lines: the caption's page {} holds {here} lines of the first row", page + 1);
        split_under_it |= first_row_lines(page + 1) > 0;
    }
    assert!(split_under_it, "the caption never stays above a first row that splits");
}

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// a list item deleted whole (its text and its mark) under Track Changes shows its number
/// as deleted text, in the deletion's colour and struck through, with markup shown; without
/// markup the number is drawn no more than the text.
#[test]
fn a_deleted_list_items_number_is_drawn_as_deleted_text() {
    let mut d = Document::from_text("Intro\nChapter two\nBody");
    d.revisions.push(doc4me_doc::Revision {
        kind: doc4me_doc::RevisionKind::Delete,
        author: "Ana".into(),
        date: String::new(),
        move_name: None,
        date_utc: String::new(),
    });
    let id = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    d.format_paragraphs(&Pos::body(1, 0), &Pos::body(1, 3), &|p| p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 })).unwrap();
    d.format_range(&Pos::body(1, 0), &Pos::body(1, 11), &|c| c.del = Some(0)).unwrap();
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark.del = Some(0);
    let l = lay(&d);
    let draws = |markup: bool| display::page_display(&d, &l.pages[0], &display::DisplayOptions { markup, ..Default::default() });
    let glyph_color = |items: &[display::Draw], want: &str| {
        items.iter().find_map(|i| match i {
            display::Draw::Glyphs { text, color, glyphs, .. } if text.contains(want) => Some((*color, glyphs.first().map_or(0.0, |g| g.1))),
            _ => None,
        })
    };
    let marked = draws(true);
    let (number, nx) = glyph_color(&marked, "1.").expect("the number is drawn with markup");
    let (text, _) = glyph_color(&marked, "Chapter").expect("the deleted text is drawn with markup");
    assert_eq!(number, text, "the number takes the deletion's colour");
    let struck = marked
        .iter()
        .any(|i| matches!(i, display::Draw::Line { x0, x1, y0, y1, .. } if (y0 - y1).abs() < 0.01 && *x0 <= nx + 0.01 && *x1 > nx + 1.0));
    assert!(struck, "the number is struck through");
    // The number takes the other deletion marks as its text does.
    let with_mark = |mark: display::DeleteMark| {
        let mut o = display::DisplayOptions { markup: true, ..Default::default() };
        o.revisions.delete_mark = mark;
        display::page_display(&d, &l.pages[0], &o)
    };
    let caret = with_mark(display::DeleteMark::Caret);
    assert!(glyph_color(&caret, "1.").is_none(), "a caret replaces the number");
    assert!(caret.iter().any(|i| matches!(i, display::Draw::Line { x1, .. } if (*x1 - nx).abs() < 0.01)), "the caret is where the number was");
    let bold = with_mark(display::DeleteMark::Bold);
    assert!(bold.iter().any(|i| matches!(i, display::Draw::Glyphs { text, synth_bold: true, .. } if text.contains("1."))));
    let hashed = with_mark(display::DeleteMark::Hash);
    let ids = |items: &[display::Draw], want: &str| {
        items.iter().find_map(|i| match i {
            display::Draw::Glyphs { text, glyphs, .. } if text.contains(want) => Some(glyphs.iter().map(|g| g.0).collect::<Vec<_>>()),
            _ => None,
        })
    };
    let (numbers, hashes) = (ids(&marked, "1.").unwrap(), ids(&hashed, "1.").unwrap());
    assert!(hashes.len() == numbers.len() && hashes.windows(2).all(|w| w[0] == w[1]) && hashes != numbers, "each character shows as #");
    let plain_label = |items: &[display::Draw]| {
        items.iter().any(|i| matches!(i, display::Draw::Line { x0, x1, y0, y1, .. } if (y0 - y1).abs() < 0.01 && *x0 <= nx + 0.01 && *x1 > nx + 1.0))
    };
    assert!(!plain_label(&with_mark(display::DeleteMark::ColorOnly)), "colour only: no line through or under the number");
    // Moved-away text marked (none) is plain, its number too.
    let mut moved = d.clone();
    if let Some(r) = moved.revisions.get_mut(0) {
        r.move_name = Some("move1".into());
    }
    let mut o = display::DisplayOptions { markup: true, ..Default::default() };
    o.revisions.move_from_mark = display::DeleteMark::None;
    let shown = display::page_display(&moved, &l.pages[0], &o);
    let (moved_number, _) = glyph_color(&shown, "1.").expect("the moved number is drawn");
    let (moved_text, _) = glyph_color(&shown, "Chapter").expect("the moved text is drawn");
    assert_eq!(moved_number, moved_text, "plain, like its text");
    assert!(!plain_label(&shown));
    // With markup but deletions hidden in Track Changes Options, the number isn't drawn either.
    assert!(glyph_color(&with_mark(display::DeleteMark::Hidden), "1.").is_none(), "deletions marked hidden");
    let mut o = display::DisplayOptions { markup: true, ..Default::default() };
    o.revisions.insertions_deletions = false;
    assert!(glyph_color(&display::page_display(&d, &l.pages[0], &o), "1.").is_none(), "insertions and deletions not shown");
    // Without markup neither the text nor its number is drawn.
    let plain = draws(false);
    assert!(glyph_color(&plain, "Chapter").is_none() && glyph_color(&plain, "1.").is_none());
    // A number whose paragraph mark isn't deleted is drawn as before.
    let mut kept = Document::from_text("Intro\nChapter two\nBody");
    let id = std::sync::Arc::make_mut(&mut kept.numbering).add_list(doc4me_doc::ListKind::Numbered);
    kept.format_paragraphs(&Pos::body(1, 0), &Pos::body(1, 3), &|p| p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 })).unwrap();
    let kl = lay(&kept);
    let plain = display::page_display(&kept, &kl.pages[0], &display::DisplayOptions { markup: false, ..Default::default() });
    assert!(glyph_color(&plain, "1.").is_some());
    // #4828 review: only the paragraph mark deleted (Delete at the end of the item): the text
    // stays, and so does its number, plain, with markup and without (and in print, where markup
    // is off).
    let mut joined = kept.clone();
    joined.revisions = d.revisions.clone();
    joined.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark.del = Some(0);
    let jl = lay(&joined);
    for markup in [false, true] {
        let shown = display::page_display(&joined, &jl.pages[0], &display::DisplayOptions { markup, ..Default::default() });
        let (number, jx) = glyph_color(&shown, "1.").unwrap_or_else(|| panic!("markup {markup}: the number stays"));
        let (text, _) = glyph_color(&shown, "Chapter").unwrap_or_else(|| panic!("markup {markup}: the text stays"));
        assert_eq!(number, text, "markup {markup}: in the text's colour");
        let struck = shown
            .iter()
            .any(|i| matches!(i, display::Draw::Line { x0, x1, y0, y1, .. } if (y0 - y1).abs() < 0.01 && *x0 <= jx + 0.01 && *x1 > jx + 1.0));
        assert!(!struck, "markup {markup}: not struck through");
    }
}

/// a merge running over a page break ends at the page's bottom; the rest is the
/// continuation rows' own.
#[test]
fn a_vertical_merge_across_a_page_break_stays_inside_the_page() {
    use doc4me_doc::props::{HeightRule, VMerge};
    let mut d = Document::new();
    let mut t = Table::new(40, 2, 468.0);
    for (i, row) in t.rows.iter_mut().enumerate() {
        row.props.height = Some(40.0);
        row.props.height_rule = HeightRule::Exact;
        row.cells[0].props.vmerge = match i {
            14 => VMerge::Restart,
            15..=18 => VMerge::Continue,
            _ => VMerge::None,
        };
    }
    t.rows[14].cells[0].props.shading = Some(doc4me_doc::props::Rgb(200, 0, 0));
    let line = Some(doc4me_doc::props::Border::single(1.0));
    t.props.borders = Some(doc4me_doc::props::Borders { top: line, left: line, bottom: line, right: line, between: line, inside_v: line });
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let l = lay(&d);
    let body = l.pages[0].body;
    // The merge closes at the end of its first page, and goes on with its fill on the next.
    let mut cell0 = None;
    let mut closes = false;
    for item in &l.pages[0].items {
        match item {
            Placed::Cell { rect, row: 14, cell: 0, .. } => cell0 = Some(*rect),
            Placed::Rule { x0, x1, y0, y1, .. } if y0 == y1 => {
                closes |= cell0.is_some_and(|r| *x0 <= r.x + 1.0 && *x1 >= r.x + r.w - 1.0 && *y0 >= r.bottom() - 0.01)
            }
            _ => {}
        }
    }
    assert!(closes, "a border closes the merged cell on its first page");
    let next = l.pages[1].items.iter().find_map(|i| match i {
        Placed::Fill { rect, .. } if rect.x < cell0.unwrap().x + 1.0 => Some(*rect),
        _ => None,
    });
    assert!(next.is_some_and(|r| r.y <= l.pages[1].body.y + 0.01 && r.h > 40.0), "the fill goes on at the top of the next page: {next:?}");
    let mut spanning = false;
    for item in &l.pages[0].items {
        if let Placed::Cell { rect, row: 14, cell: 0, .. } = item {
            spanning = rect.h > 40.0 * 1.5;
        }
        if let Placed::Cell { rect, .. } | Placed::Fill { rect, .. } = item {
            assert!(rect.bottom() <= body.bottom() + 0.01, "{rect:?} past the page's content area {body:?}");
        }
    }
    assert!(spanning, "the merge still spans the rows left on the page");
}

/// The same when the merge's last row is the one split: on each page its area ends with the
/// part of that row there, whether the merge starts on that page or runs on from an earlier one.
#[test]
fn a_vertical_merge_whose_last_row_splits_ends_with_each_part() {
    use doc4me_doc::props::{Rgb, VMerge};
    let mut d = Document::new();
    let mut t = Table::new(20, 2, 468.0);
    for (i, row) in t.rows.iter_mut().enumerate() {
        row.cells[0].props.vmerge = match i {
            10 => VMerge::Restart,
            11..=13 => VMerge::Continue,
            _ => VMerge::None,
        };
    }
    t.rows[10].cells[0].props.shading = Some(Rgb(200, 0, 0));
    t.rows[13].cells[1].blocks = (0..80).map(|_| doc4me_doc::para_block(Paragraph::with_text("line", Default::default()))).collect();
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let l = lay(&d);
    let mut shaded_pages = 0;
    for page in &l.pages {
        // Where the rows on this page end, by the unmerged column.
        let rows_end =
            page.items.iter().filter_map(|i| if let Placed::Cell { rect, cell: 1, .. } = i { Some(rect.bottom()) } else { None }).fold(0.0, f32::max);
        let fills: Vec<Rect> = page.items.iter().filter_map(|i| if let Placed::Fill { rect, .. } = i { Some(*rect) } else { None }).collect();
        shaded_pages += usize::from(!fills.is_empty());
        for rect in fills {
            assert!(rect.bottom() <= rows_end + 0.01, "{rect:?} runs past the rows on its page, which end at {rows_end}");
        }
    }
    assert!(shaded_pages >= 3, "the last row splits over more than one page break: {shaded_pages}");
}

#[test]
fn header_margin_tracks_body_top() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    use doc4me_doc::props::LineSpacing;
    for margin in [60.0, 120.0] {
        for anchor in [Anchor::Margin, Anchor::Page, Anchor::Paragraph] {
            let mut d = Document::from_text("Body");
            d.last_section.margin_top = margin;
            d.last_section.header = 36.0;
            let mut hp = Paragraph::with_text("One\nTwo\nThree\nFour\nFive", Default::default());
            hp.props.line_spacing = Some(LineSpacing::Exactly(10.0));
            hp.props.space_before = Some(0.0);
            hp.props.space_after = Some(0.0);
            let float = Float { wrap: Wrap::BehindText, h_rel: Anchor::Page, v_rel: anchor, x: 300.0, y: -20.0, ..Default::default() };
            hp.insert_object(0, rect_shape(40.0, 10.0, float), &Default::default()).unwrap();
            let id = d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp)]);
            d.last_section.headers.default = Some(id);
            let l = lay(&d);
            let page = &l.pages[0];
            let expected = match anchor {
                Anchor::Margin => page.body.y - 20.0,
                Anchor::Page => -20.0,
                _ => 16.0,
            };
            assert!(
                (shapes(&page.header)[0].y - expected).abs() < 0.01,
                "margin {margin}, anchor {anchor:?}: {:?}, body {:?}",
                shapes(&page.header),
                page.body
            );
        }
    }
}

pub(super) fn rect_shape(w: f32, h: f32, float: doc4me_doc::para::Float) -> InlineObject {
    InlineObject::Shape {
        kind: doc4me_doc::para::ShapeKind::Rectangle,
        w,
        h,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float,
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

pub(super) fn shapes(items: &[Placed]) -> Vec<Rect> {
    items.iter().filter_map(|i| if let Placed::Shape { rect, .. } = i { Some(*rect) } else { None }).collect()
}

#[test]
fn header_margin_table_area() {
    use doc4me_doc::para::{Anchor, FloatAlign};
    use doc4me_doc::props::{HeightRule, LineSpacing, TableFloat};
    for margin in [60.0, 120.0] {
        for align in [None, Some(FloatAlign::Center), Some(FloatAlign::End)] {
            let mut d = Document::from_text("Body");
            d.last_section.margin_top = margin;
            d.last_section.header = 36.0;
            let mut hp = Paragraph::with_text("One\nTwo\nThree\nFour\nFive", Default::default());
            hp.props.line_spacing = Some(LineSpacing::Exactly(10.0));
            hp.props.space_before = Some(0.0);
            hp.props.space_after = Some(0.0);
            let mut t = Table::new(1, 1, 40.0);
            t.rows[0].props.height = Some(10.0);
            t.rows[0].props.height_rule = HeightRule::Exact;
            t.props.float = Some(TableFloat { h_rel: Anchor::Page, v_rel: Anchor::Margin, v_align: align, x: 300.0, y: -20.0, ..Default::default() });
            let id = d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp), Arc::new(Block::Table(t))]);
            d.last_section.headers.default = Some(id);
            let l = lay(&d);
            let page = &l.pages[0];
            if margin == 60.0 {
                assert!(page.body.y > margin, "the header must displace the body");
            }
            let cells: Vec<_> = page
                .header
                .iter()
                .filter_map(|it| match it {
                    Placed::Cell { rect, .. } => Some(rect),
                    _ => None,
                })
                .collect();
            assert_eq!(cells.len(), 1);
            let extent = (d.last_section.page_h - page.body.y - d.last_section.margin_bottom).max(18.0);
            let expected = match align {
                Some(FloatAlign::Center) => page.body.y + (extent - 10.0) / 2.0,
                Some(FloatAlign::End) => page.body.y + extent - 10.0,
                _ => page.body.y - 20.0,
            };
            assert!((cells[0].y - expected).abs() < 0.01, "margin {margin}, align {align:?}: {:?}, expected {expected}", cells[0]);
        }
    }
}

/// Looking ahead at a table for keep with next lays it out once more: the list items in its cells
/// are still counted once, where the table is placed.
#[test]
fn list_items_in_a_table_after_a_kept_caption_are_counted_once() {
    let mut d = Document::from_text("Caption");
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| p.keep_next = Some(true)).unwrap();
    let items = numbered(&mut d, &["first item", "second item"], ParaProps::default());
    let mut t = Table::new(1, 1, 468.0);
    t.rows[0].cells[0].blocks = items.into_iter().map(doc4me_doc::para_block).collect();
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    assert_eq!(labels(&lay(&d)), ["1.", "2."]);
}

/// List labels drawn, in page order (each paragraph's first line).
fn labels(l: &DocLayout) -> Vec<String> {
    l.pages
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|i| if let Placed::Lines { para, l0: 0, .. } = i { para.label.as_ref().map(|lb| lb.text.clone()) } else { None })
        .collect()
}

fn numbered(d: &mut Document, texts: &[&str], props: ParaProps) -> Vec<doc4me_doc::Paragraph> {
    let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    texts
        .iter()
        .map(|t| {
            let mut p = doc4me_doc::Paragraph::with_text(t, Default::default());
            p.props = ParaProps { numbering: Some(doc4me_doc::props::NumRef { num, level: 0 }), ..props.clone() };
            p
        })
        .collect()
}

/// when the opening paragraph is only one line, the next paragraphs can still
/// start beside its initial. Once below the letter they have the whole column again.
#[test]
fn short_drop_cap_wraps_following_paragraphs() {
    for (rtl, text) in [(false, "Hello\nNext\nMore\nLast"), (true, "שלום\nאחת\nשתיים\nשלוש")] {
        let mut d = pagination_fixture_document(text);
        for i in 0..4 {
            let p = para_props(&mut d, i);
            p.space_after = Some(0.0);
            p.bidi = Some(rtl);
        }
        let first = para_props(&mut d, 0);
        first.drop_cap = Some(3);
        first.drop_cap_distance = Some(6.0);
        let layout = lay(&d);
        let lines: Vec<_> = layout.pages[0]
            .items
            .iter()
            .filter_map(|item| match item {
                Placed::Lines { story: StoryRef::Body, para, y, .. } => Some((para, *y)),
                _ => None,
            })
            .collect();
        assert_eq!(lines.len(), 4);
        let (cap, top) = lines[0];
        let width = cap.drop_cap_w + 6.0;
        assert!(width > 6.0);
        for (i, (para, y)) in lines.iter().enumerate().skip(1) {
            assert!((y - top - i as f32 * 14.0).abs() < 0.01, "no extra blank lines");
            let line = &para.lines[0];
            let inset = if rtl { layout.pages[0].body.w - line.right } else { line.left };
            let want = if i < 3 { width } else { 0.0 };
            assert!((inset - want).abs() < 0.01, "rtl={rtl} line {i} inset {inset}, expected {want}");
        }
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

const WRAP_TEST_FONT: &str = "Source Sans 3";

fn para_props(d: &mut Document, i: usize) -> &mut ParaProps {
    match d.body.get_mut(i).map(std::sync::Arc::make_mut) {
        Some(Block::Para(p)) => &mut p.props,
        _ => panic!("no paragraph {i}"),
    }
}

/// Endnotes placed at the end of a section stand between its closing paragraph and the next
/// continuous section's first: a same-style paragraph with contextual spacing there doesn't rise
/// by the space after above into the endnotes.
#[test]
fn section_end_endnotes_keep_the_next_section_below_them() {
    use doc4me_doc::section::{NotePos, NoteProps, SectionProps};
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: "SpacingA".into(), name: "SpacingA".into(), ..Default::default() });
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    let props = ParaProps {
        style: Some("SpacingA".into()),
        space_before: Some(0.0),
        space_after: Some(10.0),
        contextual_spacing: Some(true),
        line_spacing: Some(doc4me_doc::props::LineSpacing::Exactly(24.0)),
        ..Default::default()
    };
    let mut a = doc4me_doc::Paragraph::with_text("Above", chr.clone());
    a.props = props.clone();
    a.section = Some(Box::new(SectionProps::default()));
    let mut b = doc4me_doc::Paragraph::with_text("Below", chr);
    b.props = props;
    d.body = vec![doc4me_doc::para_block(a), doc4me_doc::para_block(b)];
    d.last_section.start = doc4me_doc::section::SectionStart::Continuous;
    d.settings.endnote_pr = NoteProps { pos: Some(NotePos::SectEnd), ..Default::default() };
    let eid =
        d.add_part(doc4me_doc::PartKind::Endnote, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("An endnote.", Default::default()))]);
    d.insert_object(
        &Pos::body(0, 5),
        InlineObject::NoteRef { kind: doc4me_doc::para::NoteKind::Endnote, id: eid, custom: String::new() },
        &Default::default(),
    )
    .unwrap();
    let l = lay(&d);
    let note_bottom = l.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Placed::Lines { story: StoryRef::Part(id), para, l0, l1, y, .. } if *id == eid => item_bottom(*y, para, *l0, *l1),
            _ => None,
        })
        .fold(f32::MIN, f32::max);
    let boxes = para_boxes(&l);
    assert!(note_bottom > boxes[0].3, "the endnote under the first section: {note_bottom} {boxes:?}");
    assert!(boxes[1].2 + 0.01 >= note_bottom, "the next section below the endnote, at {note_bottom}: {boxes:?}");
}

/// Each top-level paragraph's first piece: (page, x, top, bottom).
fn para_boxes(l: &DocLayout) -> Vec<(usize, f32, f32, f32)> {
    let mut v: Vec<(usize, usize, f32, f32, f32)> = Vec::new();
    for (pi, p) in l.pages.iter().enumerate() {
        for it in &p.items {
            if let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, y, .. } = it
                && let [b] = path.0[..]
                && !v.iter().any(|e| e.0 == b as usize)
            {
                v.push((b as usize, pi, *x, *y, item_bottom(*y, para, *l0, *l1).unwrap()));
            }
        }
    }
    v.sort_by_key(|e| e.0);
    v.into_iter().map(|(_, pi, x, t, b)| (pi, x, t, b)).collect()
}

/// Thick borders meet in closed corners: a horizontal edge starts at the outer side of the
/// vertical edge it meets, not at its centre line.
#[test]
fn table_border_corners_close() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(2, 2, 468.0);
    let thick = Some(Border::single(3.0));
    for r in &mut t.rows {
        for c in &mut r.cells {
            c.props.borders = Some(Borders { top: thick, left: thick, bottom: thick, right: thick, ..Borders::default() });
        }
    }
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    let l = lay(&d);
    let (mut h_left, mut v_left) = (f32::MAX, f32::MAX);
    for it in &l.pages[0].items {
        if let Placed::Rule { x0, y0, x1, y1, .. } = it {
            if y0 == y1 {
                h_left = h_left.min(x0.min(*x1));
            } else if x0 == x1 {
                v_left = v_left.min(*x0);
            }
        }
    }
    assert!((h_left - (v_left - 1.5)).abs() < 0.01, "horizontal starts at {h_left}, vertical centre line at {v_left}");
}

#[test]
fn reading_layout_fits_a_wide_table_to_the_column() {
    // a 468 pt table is wider than a reading column but must not run past its edge, however it is indented or mirrored.
    let cases = [(0.0, false, None), (36.0, false, None), (36.0, true, None)];
    let aligned = [None, Some(Align::Left), Some(Align::Center), Some(Align::Right)].map(|a| (36.0, false, a));
    let aligned_rtl = [Some(Align::Left), Some(Align::Right)].map(|a| (36.0, true, a));
    for (indent, rtl, align) in cases.into_iter().chain(aligned).chain(aligned_rtl) {
        let mut d = Document::from_text("Before.");
        let mut t = Table::new(2, 4, 468.0);
        t.props.indent = Some(indent);
        t.props.bidi_visual = rtl;
        t.props.align = align;
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let opts = LayoutOptions { view: ViewMode::Read, web_width: 360.0, read_height: 600.0, ..Default::default() };
        let l = layout(&d, &mut LayoutCache::new(), &opts);
        let p = &l.pages[0];
        let cells: Vec<_> = p.items.iter().filter_map(|i| if let Placed::Cell { rect, .. } = i { Some(*rect) } else { None }).collect();
        let (left, right) = cells.iter().fold((f32::MAX, 0.0f32), |(l, r), c| (l.min(c.x), r.max(c.x + c.w)));
        assert!(right > left, "cells placed");
        assert!(right <= p.body.x + p.body.w + 0.5, "indent {indent} rtl {rtl} {align:?}: right {right} vs column {}", p.body.x + p.body.w);
        assert!(left >= p.body.x - 0.5, "indent {indent} rtl {rtl} {align:?}: left {left} vs column {}", p.body.x);
    }
}

/// in two columns each column has its numbers at its own left edge, as in Word; the
/// second column's used to be drawn in the page margin over the first column's.
#[test]
fn line_numbers_stand_beside_each_column() {
    let text = (1..=120).map(|i| format!("line {i}")).collect::<Vec<_>>().join("\n");
    let mut d = Document::from_text(&text);
    d.last_section.line_numbers = Some(Default::default());
    d.last_section.columns = doc4me_doc::section::Columns { count: 2, space: 36.0, separator: false, widths: Vec::new() };
    let s = d.last_section.clone();
    let col2 = s.margin_left + s.gutter + (s.text_width() - 36.0) / 2.0 + 36.0;
    let l = lay(&d);
    let p = &l.pages[0];
    // Right edge and top of every number.
    let numbers: Vec<(f32, f32)> = p
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story, para, x, y, .. } if *story == DECOR_STORY => {
                Some((x + para.lines.first().and_then(|l| l.xs.last().copied()).unwrap_or(0.0), *y))
            }
            _ => None,
        })
        .collect();
    let body_xs: Vec<f32> = p
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Body, x, .. } => Some(*x),
            _ => None,
        })
        .collect();
    assert!(body_xs.iter().any(|x| (x - col2).abs() < 0.5), "the text runs into the second column: {body_xs:?}");
    let in_col2 = body_xs.iter().filter(|x| (*x - col2).abs() < 0.5).count();
    let right: Vec<_> = numbers.iter().filter(|(r, _)| *r > s.margin_left + 1.0).collect();
    assert_eq!(right.len(), in_col2, "one number per second-column line");
    // Numbers end 18 pt (auto distance) left of their column.
    assert!(right.iter().all(|(r, _)| (r - (col2 - 18.0)).abs() < 0.5), "{right:?}");
    let left = numbers.len() - right.len();
    assert!(numbers.iter().filter(|(r, _)| *r <= s.margin_left + 1.0).all(|(r, _)| (r - (s.margin_left - 18.0)).abs() < 0.5));
    assert!(left > 0);
}

/// A table with its own width keeps it when it is over 1.5 times the text width; one
/// without is still squeezed to the margins.
#[test]
fn table_with_its_own_width_is_not_squeezed_to_the_margins() {
    let text = |s: &str| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(s, Default::default()));
    let second_column_x = |own: Option<f32>| {
        let mut t = Table::new(1, 3, 936.0);
        t.props.width = own;
        t.rows[0].cells[1].blocks = vec![text("Address")];
        let mut d = Document::from_text("After");
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        let l = lay(&d);
        let [(x, _, _)] = para_at(&l, &[0, 0, 1, 0])[..] else { panic!("second cell missing") };
        x
    };
    // 936pt (twice the 468pt of text) of its own: the columns stay 312pt wide, past the margin.
    let x = second_column_x(Some(936.0));
    assert!(x > 72.0 + 300.0, "the second column starts at {x}, squeezed");
    // The same columns with an automatic table width are squeezed to 156pt each.
    let x = second_column_x(None);
    assert!(x < 72.0 + 200.0, "the second column starts at {x}, not squeezed");
}

/// The paragraph at `path` on page 0: its first line's x, its y and its line count.
fn para_at(l: &DocLayout, path: &[u32]) -> Vec<(f32, f32, usize)> {
    l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { x, y, para, path: p, .. } if p.0 == path => Some((*x + para.lines.first().map_or(0.0, |l| l.left), *y, para.lines.len())),
            _ => None,
        })
        .collect()
}

#[test]
fn cell_widths_override_grid() {
    for fixed in [false, true] {
        let mut t = Table::new(2, 3, 450.0);
        t.props.fixed = fixed;
        t.grid = vec![40.0, 175.0, 235.0];
        for row in &mut t.rows {
            for (cell, width) in row.cells.iter_mut().zip([50.0, 60.0, 340.0]) {
                cell.props.width = Some(width);
                cell.blocks = vec![doc4me_doc::para_block(Paragraph::with_text("A", Default::default()))];
            }
        }
        let mut d = Document::from_text("After");
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        let l = lay(&d);
        let [(x0, _, _)] = para_at(&l, &[0, 0, 0, 0])[..] else { panic!("cell missing") };
        let [(x1, _, _)] = para_at(&l, &[0, 0, 1, 0])[..] else { panic!("cell missing") };
        let [(x2, _, _)] = para_at(&l, &[0, 0, 2, 0])[..] else { panic!("cell missing") };
        assert!((x1 - x0 - 50.0).abs() < 0.01);
        assert!((x2 - x0 - 110.0).abs() < 0.01);
    }
}

// Word sizes an autofit table whose width matches its rows from the rows, not a stale grid.
#[test]
fn ordinary_table_takes_row_widths() {
    let mut t = Table::new(3, 2, 132.0);
    t.grid = vec![70.0, 62.0];
    t.props.width = Some(120.0);
    for row in &mut t.rows {
        for (cell, width) in row.cells.iter_mut().zip([40.0, 80.0]) {
            cell.props.width = Some(width);
            cell.blocks = vec![doc4me_doc::para_block(Paragraph::with_text("A", Default::default()))];
        }
    }
    t.rows[0].cells.truncate(1);
    t.rows[0].cells[0].props.span = 2;
    t.rows[0].cells[0].props.width = Some(120.0);
    let mut d = Document::from_text("After");
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let l = lay(&d);
    let [(x0, _, _)] = para_at(&l, &[0, 1, 0, 0])[..] else { panic!("cell missing") };
    let [(x1, _, _)] = para_at(&l, &[0, 1, 1, 0])[..] else { panic!("cell missing") };
    assert!((x1 - x0 - 40.0).abs() < 0.01, "{}", x1 - x0);
}

/// Word draws a list number at the width of its unkerned digits even with "Kerning for fonts" on.
#[test]
fn a_list_number_is_never_kerned() {
    let label = |kern: f32, raise: Option<f32>| {
        let mut d = Document::from_text("text");
        let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        for a in &mut Arc::make_mut(&mut d.numbering).abstracts {
            let level = a.levels.first_mut().unwrap();
            level.text = "AVAVAV To Wo %1.".into();
            level.chr.position = raise;
        }
        d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 4), &|p| p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 })).unwrap();
        Arc::make_mut(&mut d.styles).default_chr.kern = Some(kern);
        let l = lay(&d);
        let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.clone()) } else { None }).unwrap();
        (para.label.as_ref().unwrap().width, para.lines[0].height)
    };
    let (plain, height) = label(0.0, None);
    assert!((label(1.0, None).0 - plain).abs() < 0.01, "kerned {} vs unkerned {plain}", label(1.0, None).0);
    // A number raised 6 pt makes its line that much taller, a lowered one doesn't.
    assert!((label(0.0, Some(6.0)).1 - height - 6.0).abs() < 0.01, "{} vs {height}", label(0.0, Some(6.0)).1);
    assert!((label(0.0, Some(-6.0)).1 - height).abs() < 0.01);
}

#[test]
fn a_none_format_label_shows_its_text_and_tabs_to_the_indent() {
    // Word draws a "none" level's literal text ("RESPONSE:"), and an empty one still tabs
    // the text to a hanging indent, as a numbered item's. An empty label already at the left indent
    // takes no tab (Word's Chapter 1 list: Heading 2 starts at the margin, not at 0.5").
    use doc4me_doc::section::NumFormat;
    for (text, indent, hanging, want) in [("RESPONSE:", 72.0, 72.0, 144.0), ("", 72.0, 72.0, 144.0), ("", 0.0, 0.0, 72.0), ("", 50.0, 0.0, 122.0)] {
        let mut d = Document::from_text("X");
        let id = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        for a in &mut std::sync::Arc::make_mut(&mut d.numbering).abstracts {
            if let Some(l) = a.levels.first_mut() {
                l.format = NumFormat::None;
                l.text = text.into();
                (l.indent, l.hanging) = (indent, hanging);
            }
        }
        d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 1), &|p| p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 })).unwrap();
        let l = lay(&d);
        assert_eq!(labels(&l), [text]);
        let x = l.caret(&Pos::body(0, 0)).unwrap().x;
        assert!((x - want).abs() < 0.5, "{text:?} at {indent}/{hanging}: {x}, not {want}");
    }
}

#[test]
fn private_use_bullet_no_font_draws_shows_the_levels_default_bullet() {
    // a level-2 bullet stored as a private-use code in a font that isn't installed was
    // drawn from an installed icon font (U+F081 is the Twitter logo in Font Awesome).
    let mut d = Document::from_text("one");
    let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    for a in &mut Arc::make_mut(&mut d.numbering).abstracts {
        if let Some(l) = a.levels.get_mut(1) {
            l.text = "\u{F081}".into();
            l.chr.font = Some("Doc4Me Missing Font 1683".into());
        }
    }
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 1 })).unwrap();
    let l = lay(&d);
    let label = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { para.label.clone() } else { None }).unwrap();
    assert_eq!(label.text, "\u{25CB}");
    assert_eq!(label.glyphs.len(), 1);
}

/// A list item may be a fragment: the drawn squiggles skip its first word's missing capital, a
/// plain paragraph's keep it. The list comes from the paragraph's own numbering or its
/// style's; a paragraph that switches the style's list off (`num: 0`) is plain again.
#[test]
fn list_item_first_word_gets_no_capital_squiggle() {
    use doc4me_doc::props::NumRef;
    let opts = LayoutOptions { proofing: true, ..LayoutOptions::default() };
    let grammar_squiggles = |d: &Document| -> usize {
        let l = layout(d, &mut LayoutCache::new(), &opts);
        l.pages[0].items.iter().map(|i| if let Placed::Lines { para, .. } = i { para.issues.iter().filter(|x| x.2).count() } else { 0 }).sum()
    };
    let mut d = Document::from_text("item one");
    let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    assert_eq!(grammar_squiggles(&d), 1, "plain paragraph");
    // Direct numbering.
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| p.numbering = Some(NumRef { num: id, level: 0 })).unwrap();
    assert_eq!(grammar_squiggles(&d), 0, "own numbering");
    // Numbering from the paragraph style.
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| {
        p.numbering = None;
        p.style = Some("Bullets".into());
    })
    .unwrap();
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "Bullets".into(),
        name: "Bullets".into(),
        kind: doc4me_doc::StyleKind::Paragraph,
        para: ParaProps { numbering: Some(NumRef { num: id, level: 0 }), ..Default::default() },
        ..Default::default()
    });
    assert_eq!(grammar_squiggles(&d), 0, "style numbering");
    // `num: 0` over the style's list.
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| p.numbering = Some(NumRef { num: 0, level: 0 })).unwrap();
    assert_eq!(grammar_squiggles(&d), 1, "list switched off");
}

#[test]
fn formats_past_65536_in_a_paragraph_keep_their_own_style() {
    // More distinct formats than a 16-bit index counts (the paragraph mark takes a style too): every
    // run past that limit still draws with its own link, deletion and size, not an earlier run's.
    let n = usize::from(u16::MAX) + 3;
    let props = |i: usize| doc4me_doc::CharProps {
        link: Some(format!("#r{i}")),
        del: (i % 2 == 1).then_some(0),
        size: Some(if i.is_multiple_of(3) { 9.0 } else { 11.0 }),
        ..Default::default()
    };
    let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
    p.text = "ab ".repeat(n);
    p.runs = (0..n).map(|i| doc4me_doc::Run { len: 3, props: props(i) }).collect();
    let mut d = Document::from_text("");
    d.body = vec![doc4me_doc::para_block(p)];
    let l = lay(&d);
    let Some(Placed::Lines { para, .. }) = l.pages.iter().flat_map(|pg| pg.items.iter()).find(|i| matches!(i, Placed::Lines { .. })) else {
        panic!("no lines")
    };
    assert!(para.styles.len() > n, "{} styles for {n} formats", para.styles.len());
    let mut last = 0;
    for c in &para.clusters {
        let i = c.start / 3;
        let rc = &para.styles[c.style as usize].rc;
        let want = props(i);
        assert_eq!((&rc.link, rc.del, rc.size), (&want.link, want.del, want.size.unwrap()), "run {i}");
        last = last.max(i);
    }
    assert_eq!(last, n - 1);
}

#[test]
fn caret_height_ignores_line_spacing() {
    // extra line spacing is leading below the text; the caret stays the height of the font.
    use doc4me_doc::props::LineSpacing;
    let caret_height = |spacing: Option<LineSpacing>| {
        let mut d = Document::new();
        let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
        let mut p = doc4me_doc::Paragraph::with_text("Alpha probe", chr);
        p.props = ParaProps { line_spacing: spacing, ..Default::default() };
        d.body = vec![doc4me_doc::para_block(p)];
        lay(&d).caret(&Pos::body(0, 3)).unwrap().height
    };
    let single = caret_height(Some(LineSpacing::Multiple(1.0)));
    for spacing in [LineSpacing::Multiple(2.0), LineSpacing::AtLeast(40.0), LineSpacing::Exactly(40.0)] {
        let wide = caret_height(Some(spacing));
        assert!((single - wide).abs() < 0.01, "{spacing:?}: single {single}, wide {wide}");
    }
}

/// Before Word 2013 layout a cell's text drops widow/orphan control whatever the table's style:
/// a table with no style at all (no `w:tblStyle`) is still a table.
#[test]
fn before_word_2013_layout_cells_of_a_table_without_a_style_drop_widow_control() {
    for (mode, styled) in [(doc4me_doc::LEGACY_COMPAT_MODE, true), (doc4me_doc::LEGACY_COMPAT_MODE, false), (doc4me_doc::COMPAT_MODE_CURRENT, false)]
    {
        let mut d = Document::from_text("before");
        d.settings.compat_mode = mode;
        let mut t = Table::new(1, 1, 468.0);
        if !styled {
            t.props.style = None;
        }
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("cell", Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let widow = cell_para(&lay(&d), 0, 0).rp.widow_control;
        assert_eq!(widow, mode == doc4me_doc::COMPAT_MODE_CURRENT, "compatibility mode {mode}, table style {styled}");
    }
}

/// The laid-out paragraph in cell (row, col) of the table at body index 1.
fn cell_para(l: &DocLayout, row: u32, col: u32) -> Arc<ParaLayout> {
    l.pages[0]
        .items
        .iter()
        .find_map(|i| if let Placed::Lines { path, para, .. } = i { (path.0 == vec![1, row, col, 0]).then(|| para.clone()) } else { None })
        .unwrap()
}

fn picture(w: f32, h: f32, float: doc4me_doc::para::Float) -> InlineObject {
    InlineObject::Shape {
        kind: doc4me_doc::para::ShapeKind::Rectangle,
        w,
        h,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float,
        story: None,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    }
}

mod bidi {
    use super::*;

    /// The reporter's symptom: after a change of formatting inside a word, the letters on either side
    /// took the forms of the end and the start of a word, which reads as a space in it.
    #[test]
    fn letters_join_across_a_change_of_formatting() {
        if arabic_face().is_none() {
            eprintln!("skipped: no font with Persian letters installed");
            return;
        }
        let word = "بببب";
        let whole = letters(&lay(&doc_of(&[(word, true)])));
        assert_eq!(whole.len(), 4, "one cluster per letter: {whole:?}");
        assert!(whole.first() != whole.get(1) && whole.get(1) != whole.last(), "initial, medial and final forms: {whole:?}");
        // A letter of its own at each place, then the two middle letters, then every other letter.
        let pieces: [&[(usize, usize)]; 6] =
            [&[(0, BEH)], &[(BEH, 2 * BEH)], &[(2 * BEH, 3 * BEH)], &[(3 * BEH, 4 * BEH)], &[(BEH, 3 * BEH)], &[(0, BEH), (2 * BEH, 3 * BEH)]];
        for runs in pieces {
            let d = formatted(word, runs, &red);
            assert!(d.para_at(&Pos::body(0, 0)).unwrap().runs.len() > 1, "{runs:?} split the run");
            assert_eq!(letters(&lay(&d)), whole, "split at {runs:?}");
        }
    }

    fn red(c: &mut doc4me_doc::props::CharProps) {
        c.color = Some(doc4me_doc::props::TextColor::Rgb(doc4me_doc::props::Rgb(0xC0, 0, 0)));
    }

    /// A document of `paras`, each right to left when its flag is set.
    fn doc_of(paras: &[(&str, bool)]) -> Document {
        let text: Vec<&str> = paras.iter().map(|p| p.0).collect();
        let mut d = Document::from_text(&text.join("\n"));
        for (i, (_, rtl)) in paras.iter().enumerate() {
            if *rtl {
                let at = Pos::body(i, 0);
                d.format_paragraphs(&at, &at, &|p: &mut ParaProps| p.bidi = Some(true)).unwrap();
            }
        }
        d
    }

    /// A face that has Arabic letters (installed system fonts), or `None` to skip.
    fn arabic_face() -> Option<doc4me_fonts::FaceRef> {
        doc4me_fonts::FontDb::global().fallback_for('ب', 0).map(|f| doc4me_fonts::FaceRef::of(&f)).filter(|f| f.covers('پ'))
    }

    /// The glyph ids of each letter of paragraph 0 as laid out (marks of runs left out have none).
    fn letters(l: &DocLayout) -> Vec<Vec<u32>> {
        let (pl, _) = first_line(l, 0);
        pl.clusters.iter().filter(|c| c.g1 > c.g0).map(|c| pl.glyphs[c.g0 as usize..c.g1 as usize].iter().map(|g| g.gid).collect()).collect()
    }

    /// The first line of body paragraph `i` with its x offset on the page.
    fn first_line(l: &DocLayout, i: u32) -> (&ParaLayout, f32) {
        for p in &l.pages {
            for it in &p.items {
                if let Placed::Lines { story: StoryRef::Body, path, para, x, .. } = it
                    && path.0 == vec![i]
                {
                    return (para, *x);
                }
            }
        }
        panic!("paragraph {i} not laid out");
    }

    const BEH: usize = 'ب'.len_utf8();

    fn lay(doc: &Document) -> DocLayout {
        let mut c = LayoutCache::new();
        layout(doc, &mut c, &LayoutOptions::default())
    }

    /// `text` as one right-to-left paragraph with `format` applied to each `(start, end)` byte range.
    fn formatted(text: &str, splits: &[(usize, usize)], format: &dyn Fn(&mut doc4me_doc::props::CharProps)) -> Document {
        let mut d = doc_of(&[(text, true)]);
        for &(start, end) in splits {
            d.format_range(&Pos::body(0, start), &Pos::body(0, end), format).unwrap();
        }
        d
    }

    /// A letter joins what is on the page: with a tracked deletion shown, the deleted letter; with it
    /// left out, the letter past it. The same goes for hidden text.
    #[test]
    fn letters_join_past_text_left_out_of_the_layout() {
        if arabic_face().is_none() {
            eprintln!("skipped: no font with Persian letters installed");
            return;
        }
        let (three, two) = (letters(&lay(&doc_of(&[("ببب", true)]))), letters(&lay(&doc_of(&[("بب", true)]))));
        assert_eq!((three.len(), two.len()), (3, 2));
        let middle = [(BEH, 2 * BEH)];

        let deleted = formatted("ببب", &middle, &|c| c.del = Some(0));
        assert_eq!(letters(&lay(&deleted)), three, "deletion shown: it joins both neighbours");
        let mut c = LayoutCache::new();
        let final_text = layout(&deleted, &mut c, &LayoutOptions { hide_deleted: true, ..LayoutOptions::default() });
        assert_eq!(letters(&final_text), two, "deletion left out: its neighbours join each other");

        let hidden = formatted("ببب", &middle, &|c| c.hidden = Some(true));
        assert_eq!(letters(&lay(&hidden)), two, "hidden text left out: its neighbours join each other");
        let mut c = LayoutCache::new();
        let shown = layout(&hidden, &mut c, &LayoutOptions { show_hidden: true, ..LayoutOptions::default() });
        assert_eq!(letters(&shown), three, "hidden text shown: it joins both neighbours");
    }
}

mod balanced_tail {
    use super::*;
    use doc4me_doc::PartKind;
    use doc4me_doc::para::{Anchor, Float, NoteKind, ShapeKind, Wrap};
    use doc4me_doc::props::LineSpacing;

    // A: the last two lines of a paragraph whose first three lines closed the page before.
    #[test]
    fn the_last_two_lines_of_a_continued_paragraph_stay_in_the_first_column() {
        for cols in [3, 2] {
            let (v, _, pages) = columns(&Case::new(cols, -3, 5));
            assert_eq!(pages, 2, "{cols} columns");
            assert_eq!(v[3..], [0, 0], "{cols} columns: lines 4 and 5 together");
        }
    }

    // #6830: in mode 14 a three-line continuation divides two and one. A following line
    // goes under the third line, leaving the third column empty even when it is available.
    #[test]
    fn mode_14_splits_a_three_line_tail_after_its_second_line() {
        for cols in [3, 2] {
            for q in [false, true] {
                let (lines, next, pages) = columns(&Case { compat: 14, q, ..Case::new(cols, -3, 6) });
                assert_eq!(pages, 2);
                assert_eq!(lines[3..], [0, 0, 1], "{cols} columns, following line {q}");
                assert_eq!(next, q.then_some(1));
            }
        }
    }

    // #6830: a two-line paragraph may split at the start of the first column, but stays
    // together when another paragraph has already taken the first column.
    #[test]
    fn mode_14_keeps_a_two_line_paragraph_starting_in_the_second_column() {
        for cols in [3, 2] {
            let pair = |before| columns(&Case { compat: 14, ..Case::new(cols, before, 2) }).0;
            assert_eq!(pair(0), [0, 1], "{cols} columns, starts the page");
            assert_eq!(pair(1), [1, 1], "{cols} columns, follows one line");
        }
    }

    /// The columns of the lines of the `k`-line paragraph (counted from the left, 0 to `cols - 1`),
    /// of "Q1" if there is one, and the number of pages.
    fn columns(c: &Case) -> (Vec<usize>, Option<usize>, usize) {
        let (d, first, q, starts) = build(c);
        let l = lay(&d);
        let carets: Vec<_> = starts.iter().map(|&o| l.caret(&Pos::body(first, o)).unwrap()).collect();
        let q_caret = q.map(|qi| l.caret(&Pos::body(qi, 0)).unwrap());
        // The columns' left edges, from the section's declared geometry so that an empty column keeps
        // its place. A line beside a float starts right of its column's edge, so a position is in the
        // last edge at or left of it.
        let sp = SectionProps::default();
        let n = c.cols.max(1);
        let width = (sp.page_w - sp.margin_left - sp.margin_right - sp.gutter - sp.columns.space * (n - 1) as f32) / n as f32;
        let xs: Vec<f32> = (0..n).map(|i| sp.margin_left + i as f32 * (width + sp.columns.space)).collect();
        let col = |x: f32| xs.iter().rposition(|e| *e <= x + 1.0).unwrap_or(usize::MAX);
        (carets.iter().map(|c| col(c.x)).collect(), q_caret.map(|c| col(c.x)), l.pages.len())
    }

    /// What follows the filler paragraphs: a paragraph of `k` lines ("P1"…), then optionally one more
    /// line ("Q1"), all in `cols` columns, then "After" in one column.
    #[derive(Clone, Copy)]
    struct Case {
        cols: u32,
        /// How many one-line paragraphs come first, relative to the lines on a page: `-3` leaves room
        /// for three lines of the paragraph, `0` starts the paragraph on the next page, `1` puts one
        /// more line before it there. With `intro` it is the plain number of them.
        from_page_end: i32,
        k: usize,
        q: bool,
        compat: u32,
        /// A footnote referenced at the end of the paragraph.
        note: bool,
        /// A floating 28 pt tall picture-sized shape anchored in "Q1" (needs `q`).
        float: Option<Wrap>,
        /// This many lines of text and a one-column section break before the columns: the section
        /// starts mid-page and ends on the same page.
        intro: usize,
        /// Columns closed by a continuous break (balanced) or running to the end of the document.
        balanced: bool,
        keep: Keep,
        /// A page of this many lines of text (for a page too short for the rules).
        page_lines: Option<i32>,
    }

    /// The document of a case, the index of the `k`-line paragraph and of "Q1", and the offsets of the
    /// paragraph's lines.
    fn build(c: &Case) -> (Document, usize, Option<usize>, Vec<usize>) {
        let mut d = Document::new();
        d.settings.compat_mode = c.compat;
        let mut s = SectionProps { start: SectionStart::Continuous, ..Default::default() };
        s.columns.count = c.cols;
        if let Some(n) = c.page_lines {
            s.page_h = s.margin_top + s.margin_bottom + n as f32 * LINE + 0.5;
            d.last_section.page_h = s.page_h;
        }
        let per_col = ((s.page_h - s.margin_top - s.margin_bottom) / LINE).floor() as i32;
        let fillers = if c.intro > 0 { c.from_page_end.max(0) } else { (per_col * c.cols as i32 + c.from_page_end).max(0) } as usize;
        let mut body: Vec<Arc<Block>> = (0..c.intro).map(|i| para(&format!("i{i}"))).collect();
        if c.intro > 0 {
            let mut one = SectionProps { start: SectionStart::Continuous, ..Default::default() };
            one.columns.count = 1;
            let mut mark = para("");
            if let Block::Para(p) = Arc::make_mut(&mut mark) {
                p.section = Some(Box::new(one));
            }
            body.push(mark);
        }
        body.extend((0..fillers).map(|i| para(&format!("r{i}"))));
        let first = body.len();
        let text = lines_text(c.k);
        body.push(para_with(&text, c.keep == Keep::Lines, c.keep == Keep::Next));
        let q = c.q.then_some(body.len());
        if c.q {
            body.push(para("Q1"));
        }
        let mark = body.len();
        if c.balanced {
            body.push(para(""));
            body.push(para("After"));
        }
        d.body = body;
        if c.balanced {
            if let Some(Block::Para(p)) = d.body.get_mut(mark).map(Arc::make_mut) {
                p.section = Some(Box::new(s));
            }
            d.last_section.start = SectionStart::Continuous;
        } else {
            d.last_section.columns.count = c.cols;
        }
        if let (Some(w), Some(qi)) = (c.float, q) {
            let float = Float { wrap: w, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 0.0, y: 0.0, ..Default::default() };
            let shape = InlineObject::Shape {
                kind: ShapeKind::Rectangle,
                w: if w == Wrap::TopAndBottom { 100.0 } else { 60.0 },
                h: 28.0,
                fill: None,
                stroke: None,
                stroke_width: 1.0,
                float,
                story: None,
                freeform: None,
                effects: Default::default(),
                extra: Default::default(),
            };
            d.insert_object(&Pos::body(qi, 0), shape, &Default::default()).unwrap();
        }
        let breaks = text.char_indices().filter(|(_, ch)| *ch == doc4me_doc::para::LINE_BREAK);
        let starts: Vec<usize> = std::iter::once(0).chain(breaks.map(|(i, ch)| i + ch.len_utf8())).collect();
        if c.note {
            let id = d.add_part(PartKind::Footnote, vec![para("Note")]);
            let end = text.len();
            d.insert_object(
                &Pos::body(first, end),
                InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() },
                &Default::default(),
            )
            .unwrap();
        }
        (d, first, q, starts)
    }

    fn para(text: &str) -> Arc<Block> {
        para_with(text, false, false)
    }

    fn para_with(text: &str, keep_lines: bool, keep_next: bool) -> Arc<Block> {
        let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
        let mut p = Paragraph::with_text(text, chr);
        p.props = ParaProps {
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(LineSpacing::Exactly(LINE)),
            keep_lines: keep_lines.then_some(true),
            keep_next: keep_next.then_some(true),
            ..Default::default()
        };
        para_block(p)
    }

    const LINE: f32 = 14.0;

    impl Case {
        fn new(cols: u32, from_page_end: i32, k: usize) -> Case {
            Case {
                cols,
                from_page_end,
                k,
                q: false,
                compat: 15,
                note: false,
                float: None,
                intro: 0,
                balanced: true,
                keep: Keep::No,
                page_lines: None,
            }
        }
    }

    /// A paragraph of `k` lines, each ended by a line break: "P1", "P2"…
    fn lines_text(k: usize) -> String {
        (1..=k).map(|i| format!("P{i}")).collect::<Vec<_>>().join(&doc4me_doc::para::LINE_BREAK.to_string())
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Keep {
        No,
        Lines,
        Next,
    }

    fn lay(doc: &Document) -> DocLayout {
        let mut c = LayoutCache::new();
        layout(doc, &mut c, &LayoutOptions::default())
    }
}

mod picture_glue {
    use super::*;

    #[test]
    fn a_picture_moves_down_with_the_word_it_touches() {
        // A 150 pt picture, a space, a 40 pt picture glued to "Glued", in a 200 pt column: the second
        // picture fits on line 1 but its word doesn't, so both go to line 2.
        let got = lines(" Glued", &[(0, 150.0, 20.0), (1, 40.0, 20.0)], Some(200.0));
        assert_eq!(got, ["O_", "OTTTTT"], "{got:?}");
    }

    /// The paragraph's lines, one char per cluster: `O` inline object, `T` text, `_` space, `m`
    /// marker. `objects` are (offset, width, height), inserted from the end so offsets stay those of
    /// `text`.
    pub(super) fn lines(text: &str, objects: &[(usize, f32, f32)], column: Option<f32>) -> Vec<String> {
        let objects: Vec<_> = objects.iter().map(|&(at, w, h)| (at, picture(w, h, Default::default()))).collect();
        lines_of(text, &objects, column)
    }

    /// [`lines`] with any inline objects (pictures, bookmarks…).
    fn lines_of(text: &str, objects: &[(usize, InlineObject)], column: Option<f32>) -> Vec<String> {
        let para = laid_out(text, objects, column);
        para.lines
            .iter()
            .map(|line| {
                let Some(clusters) = para.clusters.get(line.c0..line.c1) else {
                    panic!("line clusters {}..{} out of range ({} clusters)", line.c0, line.c1, para.clusters.len())
                };
                clusters
                    .iter()
                    .filter_map(|c| match c.kind {
                        para::ClKind::Object(_) => Some('O'),
                        para::ClKind::Text => Some('T'),
                        para::ClKind::Space => Some('_'),
                        para::ClKind::Marker => Some('m'),
                        _ => None,
                    })
                    .collect()
            })
            .collect()
    }

    /// The laid-out first paragraph of `text` with `objects` inserted (from the end).
    fn laid_out(text: &str, objects: &[(usize, InlineObject)], column: Option<f32>) -> std::sync::Arc<para::ParaLayout> {
        let mut d = Document::from_text(text);
        if let Some(w) = column {
            d.last_section.page_w = d.last_section.margin_left + d.last_section.margin_right + w;
        }
        for (at, o) in objects.iter().rev() {
            d.insert_object(&Pos::body(0, *at), o.clone(), &Default::default()).unwrap();
        }
        let l = lay(&d);
        let Some(para) = l.pages[0].items.iter().find_map(|i| if let Placed::Lines { para, .. } = i { Some(para.clone()) } else { None }) else {
            panic!("no lines")
        };
        para
    }

    #[cfg(any())]
    /// The clusters of `pattern` left without a break after them, as `-`, the others as `|`.
    fn glued(pattern: &str) -> String {
        let mut cs = clusters(pattern);
        para::glue_objects(&mut cs);
        cs.iter().map(|c| if c.break_after { '|' } else { '-' }).collect()
    }

    #[cfg(any())]
    /// Clusters from a pattern: `O` a 20x20 object, `w` a 20x0 one, `h` a 0x20 one, `z` a 0x0 one,
    /// `m` a marker, `T` text, `_` a space; every one a break opportunity to start with.
    fn clusters(pattern: &str) -> Vec<para::Cluster> {
        pattern
            .chars()
            .enumerate()
            .map(|(i, ch)| {
                let (kind, adv, obj_h) = match ch {
                    'O' => (para::ClKind::Object(i), 20.0, 20.0),
                    'w' => (para::ClKind::Object(i), 20.0, 0.0),
                    'h' => (para::ClKind::Object(i), 0.0, 20.0),
                    'z' => (para::ClKind::Object(i), 0.0, 0.0),
                    'm' => (para::ClKind::Marker, 0.0, 0.0),
                    '_' => (para::ClKind::Space, 3.0, 0.0),
                    _ => (para::ClKind::Text, 6.0, 0.0),
                };
                para::Cluster {
                    start: i,
                    end: i + 1,
                    adv,
                    kind,
                    style: 0,
                    g0: 0,
                    g1: 0,
                    break_after: true,
                    obj_h,
                    obj_d: 0.0,
                    run_h: 0.0,
                    dot: false,
                    kern: 0.0,
                    font_notice: 0,
                }
            })
            .collect()
    }
}

mod nested_table {
    use super::*;

    #[test]
    fn a_nested_table_keeps_its_edge_at_its_cells_text() {
        for levels in 1..=3 {
            let inset = inset(&document(levels));
            assert!((inset - MARGIN * levels as f32).abs() < 0.01, "{levels} levels: inner text {inset}pt in");
        }
    }

    const MARGIN: f32 = 10.8;

    fn document(levels: usize) -> Document {
        let mut d = Document::new();
        d.settings.compat_mode = 12;
        let mut blocks = vec![doc4me_doc::para_block(Paragraph::with_text("Inner", Default::default()))];
        for _ in 0..levels {
            let nested = table(300.0, MARGIN, blocks);
            blocks = vec![Arc::new(Block::Table(nested)), doc4me_doc::para_block(Paragraph::with_text("", Default::default()))];
        }
        d.body = vec![Arc::new(Block::Table(table(400.0, 0.0, blocks))), doc4me_doc::para_block(Paragraph::with_text("Body", Default::default()))];
        d
    }

    fn table(width: f32, margin: f32, blocks: Vec<Arc<Block>>) -> Table {
        let mut t = Table::new(1, 1, width);
        t.props.style = None;
        t.props.width = Some(width);
        t.props.fixed = true;
        t.props.cell_margins = Some([0.0, margin, 0.0, margin]);
        t.rows[0].cells[0].blocks = blocks;
        t
    }

    fn inset(d: &Document) -> f32 {
        inset_in(d, StoryRef::Body)
    }

    /// How far right of the text after the table the innermost cell's text starts, in `story`.
    fn inset_in(d: &Document, story: StoryRef) -> f32 {
        let l = layout(d, &mut LayoutCache::new(), &LayoutOptions::default());
        let lines: Vec<(usize, f32)> = l
            .pages
            .iter()
            .flat_map(|p| p.items.iter().chain(&p.header))
            .filter_map(|it| match it {
                Placed::Lines { story: s, path, x, .. } if *s == story => Some((path.0.len(), *x)),
                _ => None,
            })
            .collect();
        let body = lines.iter().find(|(depth, _)| *depth == 1).unwrap().1;
        let inner = lines.iter().max_by_key(|(depth, _)| *depth).unwrap().1;
        inner - body
    }
}

#[test]
fn an_inherited_footers_table_is_as_wide_as_in_its_own_section() {
    use doc4me_doc::section::SectionProps;
    let width = |landscape_names_it: bool| {
        let mut d = Document::from_text("Portrait\nLandscape");
        let mut t = doc4me_doc::Table::new(1, 2, 100.0);
        t.props.width_pct = Some(100.0);
        let footer = d.add_part(doc4me_doc::PartKind::Footer, vec![std::sync::Arc::new(doc4me_doc::Block::Table(t))]);
        let mut portrait = SectionProps::default();
        portrait.footers.default = Some(footer);
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(portrait.clone()));
        let mut landscape = portrait.clone();
        (landscape.page_w, landscape.page_h) = (portrait.page_h, portrait.page_w);
        if !landscape_names_it {
            landscape.footers.default = None;
        }
        d.last_section = landscape;
        // On the landscape page itself, not turned onto the portrait sheet.
        d.set_custom_prop(crate::TURN_HF_PROP, "off");
        let l = lay(&d);
        let cells = l.pages[1].footer.iter().filter_map(|i| if let Placed::Cell { rect, .. } = i { Some(*rect) } else { None });
        let (x0, x1) = cells.fold((f32::MAX, f32::MIN), |(a, b), r| (a.min(r.x), b.max(r.right())));
        (x1 - x0, portrait.text_width(), d.last_section.text_width())
    };
    let (inherited, portrait, _) = width(false);
    assert!((inherited - portrait).abs() < 1.0, "inherited: {inherited}, the portrait text {portrait}");
    let (own, _, landscape) = width(true);
    assert!((own - landscape).abs() < 1.0, "its own: {own}, the landscape text {landscape}");
}

#[test]
fn spaces_before_a_line_break_hang_no_further_than_the_margin() {
    let mut d = Document::from_text("x");
    let text = format!("a{}{}b", " ".repeat(200), doc4me_doc::para::LINE_BREAK);
    d.body = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&text, Default::default()))];
    let right = d.last_section.page_w - d.last_section.margin_right;
    let l = lay(&d);
    let caret = l.caret(&Pos::body(0, 201)).unwrap();
    assert!(caret.x <= right + 0.5, "the caret after the spaces at {}, the margin at {right}", caret.x);
    for (_, r) in l.selection_rects(&d, &Pos::body(0, 0), &Pos::body(0, text.len()), 0) {
        assert!(r.right() <= right + 0.5, "{r:?} past the margin at {right}");
    }
}
