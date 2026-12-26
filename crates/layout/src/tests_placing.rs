//! Placement rules checked against the behaviour of WordCraft (MIT OR Apache-2.0), whose tests these
//! are adapted from: floating objects above their anchors, tabs beside them, cell marks, skipped
//! grid columns, lists in headers and the limits on repeated rows.
//! What they say was measured in Word is WordCraft's measurement.

use super::tests::{box_rect, lay, page_float, para_at, picture, rect_shape, shapes, text_box};
use super::*;
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::{Border, Borders, HeightRule, ParaProps};
use doc4me_doc::{Pos, Table, para_block};

/// The area of cell `c` of row `r` of the table on page `page`.
fn cell_rect(l: &DocLayout, page: usize, r: usize, c: usize) -> Option<doc4me_geom::Rect> {
    l.pages.get(page)?.items.iter().find_map(|i| match i {
        Placed::Cell { rect, row, cell, .. } if *row == r && *cell == c => Some(*rect),
        _ => None,
    })
}

/// A picture anchored in a later paragraph but placed higher up the page (fixed on the page, or
/// moved up from its paragraph) keeps the text of the paragraphs above its anchor clear too, as in
/// Word, not just its own paragraph's.
#[test]
fn a_float_placed_above_its_anchor_wraps_the_paragraphs_before_it() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let text = "Earlier text flows beside the picture placed above its anchor. ".repeat(3);
    for (v_rel, y) in [(Anchor::Page, 72.0), (Anchor::Paragraph, -290.0)] {
        let mut d = Document::from_text(&format!("{text}\n{text}\n{text}\n\nThe anchor paragraph."));
        let f = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel, x: 0.0, y, dist: 9.0, ..Default::default() };
        d.insert_object(&Pos::body(4, 0), rect_shape(150.0, 260.0, f), &Default::default()).unwrap();
        let l = lay(&d);
        let r = shapes(&l.pages[0].items)[0];
        assert!(r.y < 150.0, "{v_rel:?}: the picture is above its anchor: {r:?}");
        let mut checked = 0;
        for it in &l.pages[0].items {
            let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, x, y: top, .. } = it else { continue };
            for ln in &para.lines[*l0..*l1] {
                let (lt, lb) = (top + ln.top, top + ln.top + ln.height);
                if lb > r.y + 0.5 && lt < r.bottom() - 0.5 && ln.c1 > ln.c0 {
                    checked += 1;
                    assert!(x + ln.left >= r.right() - 0.5, "{v_rel:?}: paragraph {path:?}, line at {lt}, runs under the picture {r:?}");
                }
            }
        }
        assert!(checked >= 6, "{v_rel:?}: {checked} lines beside the picture");
    }
}

/// A floating object positioned relative to its paragraph is measured from the paragraph's start
/// above its space before, measured in Word for Windows. The SARP form's field boxes sat a
/// space-before too low, over their labels.
#[test]
fn paragraph_relative_floats_start_above_the_space_before() {
    let shape_top = |before: f32, prev_after: f32, y: f32| {
        let float = doc4me_doc::para::Float {
            wrap: doc4me_doc::para::Wrap::InFrontOfText,
            h_rel: doc4me_doc::para::Anchor::Column,
            v_rel: doc4me_doc::para::Anchor::Paragraph,
            y,
            ..Default::default()
        };
        let shape = InlineObject::Shape {
            kind: doc4me_doc::para::ShapeKind::Rectangle,
            w: 20.0,
            h: 20.0,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float,
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        let plain = ParaProps { space_before: Some(0.0), space_after: Some(prev_after), ..Default::default() };
        let mut first = doc4me_doc::Paragraph::with_text("First", Default::default());
        first.props = plain;
        let mut p = doc4me_doc::Paragraph::with_text("Text ", Default::default());
        p.text.push(doc4me_doc::para::OBJ);
        p.objects = vec![shape];
        p.runs = vec![doc4me_doc::Run { len: p.text.len(), props: Default::default() }];
        p.props = ParaProps { space_before: Some(before), space_after: Some(0.0), ..Default::default() };
        let mut d = Document::from_text("");
        d.body = vec![doc4me_doc::para_block(first), doc4me_doc::para_block(p)];
        let l = lay(&d);
        let first_bottom = l.pages[0]
            .items
            .iter()
            .find_map(|i| match i {
                Placed::Lines { path, para, l0, y, .. } if *path == Path::top(0) => para.lines.get(*l0).map(|ln| y + ln.height),
                _ => None,
            })
            .unwrap();
        let top = l.pages[0].items.iter().find_map(|i| if let Placed::Shape { rect, .. } = i { Some(rect.y) } else { None }).unwrap();
        (top, first_bottom)
    };
    for before in [0.0, 10.0, 20.0] {
        for y in [0.0, -7.2] {
            let (top, first_bottom) = shape_top(before, 0.0, y);
            assert!((top - (first_bottom + y)).abs() < 1.0, "{before} pt before, offset {y}: {top} vs {}", first_bottom + y);
        }
    }
    let (top, first_bottom) = shape_top(0.0, 10.0, 0.0);
    assert!((top - (first_bottom + 10.0)).abs() < 1.0, "below the previous paragraph's space after: {top} vs {first_bottom}");
}

/// A Top-and-Bottom rectangle anchored to one paragraph that ends inside the *next* paragraph's
/// space before (or reaches into its first line) pushes that paragraph down to the rectangle's
/// bottom **plus** the space before. A rectangle in the previous paragraph's space after must move
/// nothing.
#[test]
fn paragraph_drops_below_an_object_in_its_space_before() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    use doc4me_doc::props::LineSpacing;

    const BEFORE: f32 = 12.0;
    const RULE_H: f32 = 1.0;

    // Paragraph 0 holds the rule; paragraph 1 has the space before. Exact 14 pt lines keep the
    // geometry steady. The gap between them is paragraph 1's space before, or (case 3) paragraph
    // 0's space after.
    let document = |rule_y: Option<f32>, before: f32, after: f32| {
        let mut d = Document::from_text("Anchor line.\nProbe line with several words in it.");
        for block in &mut d.body {
            if let doc4me_doc::Block::Para(p) = Arc::make_mut(block) {
                p.props.space_before = Some(0.0);
                p.props.space_after = Some(after);
                p.props.line_spacing = Some(LineSpacing::Exactly(14.0));
                // (A font no taller than the line, so the anchor's line stays clear of the rule.)
                p.runs.iter_mut().for_each(|r| r.props.font = Some("Arial".into()));
            }
        }
        if let Some(y) = rule_y {
            let f = Float { wrap: Wrap::TopAndBottom, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, y, ..Default::default() };
            d.insert_object(&Pos::body(0, 0), rect_shape(144.0, RULE_H, f), &Default::default()).unwrap();
        }
        if let Some(doc4me_doc::Block::Para(p)) = d.body.get_mut(1).map(Arc::make_mut) {
            p.props.space_before = Some(before);
        }
        d
    };
    let lines = |d: &Document| {
        let l = lay(d);
        let top = |block: u32| {
            l.pages[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Placed::Lines { story: StoryRef::Body, path, y, .. } if path.0 == [block] => Some(*y),
                    _ => None,
                })
                .unwrap()
        };
        let rules = shapes(&l.pages[0].items);
        (top(0), top(1), rules)
    };
    let (anchor, probe, _) = lines(&document(None, BEFORE, 0.0));
    assert!(probe > anchor + 14.0, "the probe starts below the anchor line and its space before");

    // Case 1: the rule ends 6 pt into the probe's 12 pt space before (wholly inside it).
    // Case 2: the rule ends 6 pt into the probe's first line.
    let mut failures = Vec::new();
    for (rule_bottom, label) in [(probe - 6.0, "inside space before"), (probe + 6.0, "over first line")] {
        let y = rule_bottom - RULE_H - anchor;
        let (_, top, shapes) = lines(&document(Some(y), BEFORE, 0.0));
        assert_eq!(shapes.len(), 1, "{label}: one rule drawn: {shapes:?}");
        let bottom = shapes[0].bottom();
        assert!((bottom - rule_bottom).abs() < 1.0, "{label}: rule bottom {bottom} vs {rule_bottom}");
        if top < bottom + BEFORE - 0.01 {
            failures.push(format!("{label}: probe first line {top} must start at rule bottom {bottom} + {BEFORE} space before"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));

    // Case 3: the same rule in the previous paragraph's 12 pt space after (the probe has no
    // space before of its own) takes no room, as in Word.
    let (anchor, plain, _) = lines(&document(None, 0.0, BEFORE));
    let y = plain - 6.0 - RULE_H - anchor;
    let (_, top, shapes) = lines(&document(Some(y), 0.0, BEFORE));
    assert_eq!(shapes.len(), 1, "in space after: one rule drawn: {shapes:?}");
    assert!((top - plain).abs() < 0.01, "in space after: probe first line {top} must not move from {plain}");
}

/// A cell's hidden end-of-cell mark (`w:hideMark`), measured in Word for Windows: its empty last
/// paragraph takes no room, spacing and all, so a row of such empty cells is only its borders; one
/// ordinary empty cell keeps the row a line tall, and a paragraph with text is never hidden. NIH's
/// Table A showed a blank row Word doesn't.
#[test]
fn a_hidden_cell_mark_takes_no_room() {
    let row3_top = |hide: [bool; 2], second: Option<&str>| {
        let mut d = Document::from_text("Above");
        let mut t = Table::new(3, 2, 300.0);
        for (r, text) in [(0, "R1"), (2, "R3")] {
            for cell in &mut t.rows[r].cells {
                cell.blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(text, Default::default()))];
            }
        }
        for (cell, hide) in t.rows[1].cells.iter_mut().zip(hide) {
            cell.props.hide_mark = hide;
            let mut blocks = Vec::new();
            if let Some(text) = second {
                blocks.push(doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(text, Default::default())));
            }
            let mut mark = doc4me_doc::Paragraph::with_text("", Default::default());
            mark.props.space_before = Some(10.0);
            blocks.push(doc4me_doc::para_block(mark));
            cell.blocks = blocks;
        }
        d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let at = |r: u32| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, r, 0, 0]), off: 0 }).unwrap().top;
        // Rows 1 and 2 together.
        at(2) - at(0)
    };
    // Row 1 is one line of text; row 2's height is what's left.
    let line = {
        let both = row3_top([false, false], Some("Tx"));
        let mut d = Document::from_text("Above");
        let mut t = Table::new(2, 1, 300.0);
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("R1", Default::default()))];
        t.rows[1].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("R3", Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let at = |r: u32| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, r, 0, 0]), off: 0 }).unwrap().top;
        assert!(both > at(1) - at(0));
        at(1) - at(0)
    };
    let row2 = |hide: [bool; 2], second: Option<&str>| row3_top(hide, second) - line;
    let hidden = row2([true, true], None);
    assert!(hidden < 1.5, "a row of hidden marks is only its borders: {hidden} vs a line of {line}");
    let mixed = row2([true, false], None);
    let plain = row2([false, false], None);
    assert!(plain > 5.0 && (mixed - plain).abs() < 0.01, "an ordinary empty cell keeps the row: {mixed} vs {plain}");
    let text = row2([true, true], Some("Tx"));
    assert!((text - line).abs() < 0.5, "text stays, the empty mark after it goes: {text} vs {line}");
}

/// AutoFit makes the skipped columns as wide as the row says (`w:wBefore`).
#[test]
fn autofit_gives_skipped_columns_their_width() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(2, 2, 468.0);
    t.props.style = None;
    for row in &mut t.rows {
        for c in &mut row.cells {
            *c = doc4me_doc::Cell::with_text("A");
        }
    }
    t.rows[1].cells.remove(0);
    t.rows[1].props.grid_before = 1;
    t.rows[1].props.w_before = Some(150.0);
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let gap = cell_rect(&l, 0, 1, 0).unwrap().x - cell_rect(&l, 0, 0, 0).unwrap().x;
    assert!((gap - 150.0).abs() < 0.01, "skipped column {gap} wide");
}

/// A row's own first and last cell carry the table's outer side borders when it skips the grid
/// columns beyond them.
#[test]
fn skipped_columns_put_the_side_borders_on_the_rows_cells() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(3, 3, 468.0);
    t.props.style = None;
    let thick = Some(Border::single(3.0));
    t.props.borders = Some(Borders { left: thick, right: thick, ..Borders::default() });
    t.rows[1].cells.remove(0);
    t.rows[1].props.grid_before = 1;
    t.rows[2].cells.pop();
    t.rows[2].props.grid_after = 1;
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let rect = |r, c| cell_rect(&l, 0, r, c).unwrap();
    let vertical_at = |x: f32, y: f32| {
        l.pages[0].items.iter().any(|i| matches!(i, Placed::Rule { x0, y0, x1, y1, .. } if x0 == x1 && (x0 - x).abs() < 0.01 && *y0 <= y && *y1 >= y))
    };
    let (r1, r2) = (rect(1, 0), rect(2, 1));
    assert!(vertical_at(r1.x, r1.y + r1.h / 2.0), "no left border at row 1's first cell {r1:?}");
    assert!(vertical_at(r2.x + r2.w, r2.y + r2.h / 2.0), "no right border at row 2's last cell {r2:?}");
}

#[test]
fn a_rotated_floating_picture_grows_the_row_by_its_rotated_extent() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let mut t = Table::new(1, 1, 468.0);
    let mut cp = doc4me_doc::Paragraph::with_text("Caption", Default::default());
    // Unrotated this shape's own `rect.bottom()` is only 40pt down. Rotated 90° about its centre
    // (`Spin::bounds`: width and height swap), its drawn bottom moves to (w+h)/2 = 220pt down —
    // using the unrotated rect here would undergrow the row to a fraction of that.
    let picture = Float { wrap: Wrap::Square, h_rel: Anchor::Margin, v_rel: Anchor::Margin, x: 0.0, y: 0.0, rot: 90.0, ..Default::default() };
    cp.insert_object(0, rect_shape(400.0, 40.0, picture), &Default::default()).unwrap();
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(cp)];
    let mut d = Document::from_text("Below the table");
    d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let [(_, row_y, _)] = para_at(&l, &[0, 0, 0, 0])[..] else { panic!("cell text line missing") };
    let [(_, below_y, _)] = para_at(&l, &[1])[..] else { panic!("line after the table missing") };
    assert!(
        below_y - row_y > 150.0,
        "text after the table at {below_y}, the row's text at {row_y}: the row didn't grow for the picture's rotated extent (unrotated bottom is only 40pt, rotated should reach ~220pt)"
    );
}

/// Exact line pitch keeps the text baseline even when an equation has a deep denominator.
#[test]
fn exact_math_keeps_run_baseline() {
    use doc4me_doc::props::LineSpacing;
    for display in [false, true] {
        for spacing in [LineSpacing::Exactly(12.0), LineSpacing::AtLeast(12.0), LineSpacing::Multiple(1.0)] {
            let mut baseline = Vec::new();
            let mut following = Vec::new();
            for equation in [None, Some("a/(b/c)")] {
                let chr = doc4me_doc::CharProps { font: Some(doc4me_doc::styles::BODY_FONT.into()), size: Some(12.0), ..Default::default() };
                let mut p = doc4me_doc::Paragraph::new();
                p.props.line_spacing = Some(spacing);
                match equation {
                    None => {
                        p.insert_text(0, "x", &chr).unwrap();
                    }
                    Some(text) => p
                        .insert_object(
                            0,
                            InlineObject::Equation {
                                linear: text.into(),
                                display,
                                math: doc4me_doc::math::Math { nodes: doc4me_doc::math::parse_linear(text), ..Default::default() },
                            },
                            &chr,
                        )
                        .unwrap(),
                }
                let mut d = Document::from_text("After");
                d.body.insert(0, doc4me_doc::para_block(p));
                let l = lay(&d);
                let (y, para) = l.pages[0]
                    .items
                    .iter()
                    .find_map(|it| match it {
                        Placed::Lines { path, y, para, .. } if *path == Path::top(0) => Some((*y, para)),
                        _ => None,
                    })
                    .unwrap();
                baseline.push(y + para.lines[0].baseline);
                following.push(para_at(&l, &[1])[0].1);
            }
            match spacing {
                LineSpacing::Exactly(_) => {
                    assert!((baseline[0] - baseline[1]).abs() < 0.01, "display={display}: {baseline:?}");
                    assert!((following[0] - following[1]).abs() < 0.01, "fixed pitch: {following:?}");
                }
                _ => assert!(following[1] > following[0], "minimum pitch grows for math: {following:?}"),
            }
        }
    }
}

/// In Outline view a paragraph's borders take their room as well: the next paragraph starts below
/// them.
#[test]
fn outline_view_makes_room_for_paragraph_borders() {
    let lines = |border: bool| {
        let mut d = Document::from_text("One\nTwo");
        if border {
            let b = Some(Border { space: 4.0, ..Border::single(2.0) });
            d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.borders = Some(Borders { top: b, bottom: b, ..Borders::default() });
        }
        let opts = LayoutOptions { view: ViewMode::Outline, ..Default::default() };
        let l = layout(&d, &mut LayoutCache::new(), &opts);
        let ys: Vec<f32> = l.pages[0].items.iter().filter_map(|i| if let Placed::Lines { y, .. } = i { Some(*y) } else { None }).collect();
        (ys[0], ys[1])
    };
    let (plain, bordered) = (lines(false), lines(true));
    // Its line moves down by the top border's room, the next one by both borders' rooms.
    assert!((bordered.0 - plain.0 - 6.0).abs() < 0.05, "{bordered:?} vs {plain:?}");
    assert!((bordered.1 - plain.1 - 12.0).abs() < 0.05, "{bordered:?} vs {plain:?}");
}

/// Where a list paragraph's text starts when its style has indents of its own (measured in Word,
/// `plan/word` R16): the list level's indents go on top of the most derived style that gives the
/// list, so that style's own indent (and those of styles based on it) win, its base styles' don't
/// and the paragraph's own list wins over every style; a paragraph that switches the list off
/// (`num: 0`) drops the styles' indents. NIH's Heading 3 (its own 0.9" on Heading 2's list) sat at
/// the list's 0.6", and its "sample text" paragraphs with the list off at 0.9" instead of the
/// margin.
#[test]
fn list_indents_and_style_indents_combine_like_word() {
    use doc4me_doc::props::NumRef;
    use doc4me_doc::styles::{Style, StyleKind};
    let text_x = |style: &str, own: ParaProps| {
        let mut d = Document::new();
        let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        let style_of = |id: &str, based: Option<&str>, para: ParaProps| Style {
            id: id.into(),
            name: id.into(),
            kind: StyleKind::Paragraph,
            based_on: based.map(Into::into),
            para,
            ..Default::default()
        };
        let list = ParaProps { numbering: Some(NumRef { num, level: 0 }), ..Default::default() };
        let ind = ParaProps { indent_left: Some(64.8), ..Default::default() };
        // List and indent in one style; list in the base, indent in the derived one; the reverse.
        Arc::make_mut(&mut d.styles).upsert(style_of("Both", None, ParaProps { indent_left: Some(64.8), ..list.clone() }));
        Arc::make_mut(&mut d.styles).upsert(style_of("ListBase", None, list.clone()));
        Arc::make_mut(&mut d.styles).upsert(style_of("IndentOnList", Some("ListBase"), ind.clone()));
        Arc::make_mut(&mut d.styles).upsert(style_of("IndentBase", None, ind));
        Arc::make_mut(&mut d.styles).upsert(style_of("ListOnIndent", Some("IndentBase"), list.clone()));
        let own =
            ParaProps { style: Some(style.into()), numbering: own.numbering.map(|n| NumRef { num: if n.num == 0 { 0 } else { num }, ..n }), ..own };
        let mut p = doc4me_doc::Paragraph::with_text("Text", Default::default());
        p.props = own;
        d.body = vec![doc4me_doc::para_block(p)];
        lay(&d).caret(&Pos::body(0, 0)).unwrap().x
    };
    let listed = || ParaProps { numbering: Some(NumRef { num: 1, level: 0 }), ..Default::default() };
    let off = || ParaProps { numbering: Some(NumRef { num: 0, level: 0 }), ..Default::default() };
    let cases = [
        ("the style's own indent beats its list's", text_x("Both", ParaProps::default()), 72.0 + 64.8),
        ("a style based on the list's style wins too", text_x("IndentOnList", ParaProps::default()), 72.0 + 64.8),
        ("the list's style beats its base style", text_x("ListOnIndent", ParaProps::default()), 108.0),
        ("the paragraph's own list beats every style", text_x("Both", listed()), 108.0),
        ("list off: the style's indent goes too", text_x("Both", off()), 72.0),
        ("list off drops an indent from any style", text_x("IndentBase", off()), 72.0),
        ("list off keeps the paragraph's own indent", text_x("Both", ParaProps { indent_left: Some(10.0), ..off() }), 82.0),
    ];
    for (what, got, want) in cases {
        assert!((got - want).abs() < 0.5, "{what}: {got} vs {want}");
    }
}

/// a group's members fill it however far its share of the page sizes it, past the 4000 pt an
/// object's own size stops at.
#[test]
fn a_groups_members_fill_it_past_4000_pt() {
    use doc4me_doc::para::{GroupChild, RelSize, SizeFrom};
    let mut d = Document::from_text("One");
    let float = doc4me_doc::para::Float { rel_h: Some(RelSize { from: SizeFrom::Page, pct: 600_000 }), ..page_float(0.0, 0.0) };
    let member = GroupChild { x: 0.0, y: 0.0, obj: rect_shape(100.0, 100.0, Default::default()) };
    let g = InlineObject::Group { w: 100.0, h: 100.0, float, ch_w: 100.0, ch_h: 100.0, children: vec![member], canvas: None };
    d.insert_object(&Pos::body(0, 3), g, &Default::default()).unwrap();
    let want = d.last_section.page_h * 6.0;
    let r = shapes(&lay(&d).pages[0].items)[0];
    assert!((r.h - want).abs() < 0.5, "{r:?}, not {want} high");
}

/// A left tab whose stop lies behind a square-wrapped float, on a row that goes on past it: before
/// Word 2013 mode the tabs keep counting their stops behind the float and the text after them goes
/// on beside it, on the same row (a header with a centred logo between two names); in Word 2013
/// mode the tab starts the span past the float and goes to the first stop there. Without room past
/// the float, the tab starts the next line in both.
#[test]
fn a_left_tab_behind_a_float_keeps_its_text_on_the_row() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    // (top, beside, x of the line's first text) per line, with a 150pt square at `x`; `gap`
    // spaces after the tabs.
    let spaced = |lead: &str, tabs: usize, gap: usize, x: f32, compat: u32| {
        let mut d = Document::from_text(&format!("{lead}{}{}Right", "\t".repeat(tabs), " ".repeat(gap)));
        d.settings.compat_mode = compat;
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, ..Default::default() };
        d.insert_object(&Pos::body(0, 0), picture(150.0, 60.0, float), &Default::default()).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { story: StoryRef::Body, .. })) else {
            panic!()
        };
        let text = |ln: &para::Line| (ln.c0..ln.c1).position(|k| para.clusters[k].kind == para::ClKind::Text);
        para.lines.iter().map(|ln| (ln.top, ln.beside, text(ln).and_then(|k| ln.xs.get(k).copied()).unwrap_or(-1.0))).collect::<Vec<_>>()
    };
    let lines = |lead: &str, tabs: usize, x: f32, compat: u32| spaced(lead, tabs, 0, x, compat);
    // Default stops every 36pt: the fifth tab (180) is behind the float (150..300).
    let beside = |ls: &[(f32, bool, f32)], x: f32| ls.len() == 2 && ls[1].1 && ls[1].0 == ls[0].0 && (ls[1].2 - x).abs() < 0.5;
    // Word 2010 mode: the tenth tab is at 360; with six the text starts where the span does.
    let row = lines("Left", 10, 150.0, 14);
    assert!(beside(&row, 360.0), "{row:?}");
    let row = lines("Left", 6, 150.0, 14);
    assert!(beside(&row, 300.0), "{row:?}");
    // Word 2013 mode: the fifth tab goes to the span's first stop (324), the sixth to 360.
    let row = lines("Left", 6, 150.0, 15);
    assert!(beside(&row, 360.0), "{row:?}");
    // A float at the right edge leaves no span after it: the ninth tab (324) starts the next line
    // and goes to the first stop there.
    for compat in [14, 15] {
        let wrapped = lines("Left", 9, 318.0, compat);
        assert!(wrapped.len() == 2 && !wrapped[1].1 && (wrapped[1].2 - 36.0).abs() < 0.5, "{wrapped:?}");
    }
    // A tab with only the float's anchor before it starts the span past a float at 30..180 and
    // goes to the first stop there, in both modes.
    for compat in [14, 15] {
        let row = lines("", 1, 30.0, compat);
        assert!(beside(&row, 216.0), "{row:?}");
    }
    // Not compared with Word: spaces after the tabs carry the place past the end of the row's
    // last span (300..468), so the text starts at that span's left rather than past the margin.
    let row = spaced("Left", 6, 200, 150.0, 14);
    assert!(beside(&row, 300.0), "{row:?}");
}

/// A left tab whose stop lies past the row's end, beside a float, still starts the next line
/// instead of carrying its text past the margin, and never leaves a line of its own.
#[test]
fn a_left_tab_past_the_row_beside_a_float_wraps_with_its_text() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    use doc4me_doc::props::{TabAlign, TabLeader, TabStop};
    let mut d = Document::from_text("Name\tPage");
    d.settings.compat_mode = 14;
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| {
        p.tabs = Some(vec![TabStop { pos: 500.0, align: TabAlign::Left, leader: TabLeader::None }])
    })
    .unwrap();
    let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 150.0, ..Default::default() };
    d.insert_object(&Pos::body(0, 0), picture(150.0, 60.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { story: StoryRef::Body, .. })) else {
        panic!()
    };
    let text =
        |ln: &para::Line| (ln.c0..ln.c1).filter(|&k| para.clusters[k].kind == para::ClKind::Text).map(|k| ln.xs[k - ln.c0]).collect::<Vec<_>>();
    let lines: Vec<_> = para.lines.iter().map(text).collect();
    assert!(lines.len() == 2 && lines.iter().all(|t| !t.is_empty() && t.iter().all(|x| *x < 468.0)), "{lines:?}");
}

/// Beside a floating object the wrapped tab doesn't start its text in the span on the object's far
/// side: like Word, it goes to the first line clear of the object, and its text starts at the
/// indent there.
#[test]
fn left_tab_past_the_right_indent_beside_a_float_moves_clear_of_it() {
    use doc4me_doc::props::{TabAlign, TabLeader, TabStop};
    let mut d = Document::from_text("Name\tPage");
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| {
        p.tabs = Some(vec![TabStop { pos: 500.0, align: TabAlign::Left, leader: TabLeader::None }])
    })
    .unwrap();
    // A box in the middle of the column, anchored after the text so the offsets stay those of
    // "Name\tPage": the rows beside it have a span on each side.
    let float = doc4me_doc::para::Float {
        wrap: doc4me_doc::para::Wrap::Square,
        h_rel: doc4me_doc::para::Anchor::Column,
        v_rel: doc4me_doc::para::Anchor::Paragraph,
        x: 184.0,
        y: 0.0,
        dist: 9.0,
        ..Default::default()
    };
    let id = text_box(&mut d, 9, "", 100.0, 43.0, float);
    let l = lay(&d);
    let r = box_rect(&l, id);
    let name = l.caret(&Pos::body(0, 0)).unwrap();
    assert!((name.x - 72.0).abs() < 0.5 && name.top < r.bottom(), "the text before the tab starts beside the box: {name:?}, box {r:?}");
    let page = l.caret(&Pos::body(0, 5)).unwrap();
    assert!((page.x - 72.0).abs() < 0.5, "the text after the tab starts at the indent, not beside the box: {page:?}, box {r:?}");
    assert!(page.top >= r.bottom() - 0.5, "the text after the tab starts below the box: {page:?}, box {r:?}");
}

/// Before Word 2013 mode, text carried past a float by its tabs skips a span between two floats
/// that ends before the carried place, and goes on in the span after them.
#[test]
fn text_after_tabs_behind_floats_skips_a_span_that_ends_before_it() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let mut d = Document::from_text(&format!("Left{}Right", "\t".repeat(10)));
    d.settings.compat_mode = 14;
    // Floats at 150..250 and 290..330 leave spans 0..150, 250..290 and 330..468.
    for (x, w) in [(290.0, 40.0), (150.0, 100.0)] {
        let float = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, ..Default::default() };
        d.insert_object(&Pos::body(0, 0), picture(w, 60.0, float), &Default::default()).unwrap();
    }
    let l = lay(&d);
    let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { story: StoryRef::Body, .. })) else {
        panic!()
    };
    // The tenth tab is at 360, past the end of the middle span: "Right" goes on in the last one,
    // at the stop rather than at the span's left (330).
    let right: Vec<_> = para
        .lines
        .iter()
        .filter_map(|ln| (ln.c0..ln.c1).position(|k| para.clusters[k].kind == para::ClKind::Text).filter(|_| ln.c0 > 0).map(|k| (ln.top, ln.xs[k])))
        .collect();
    let top = para.lines.first().map_or(-1.0, |ln| ln.top);
    assert!(right.iter().any(|&(t, x)| t == top && (x - 360.0).abs() < 0.5), "{right:?}");
}

#[test]
fn a_header_row_holding_a_canvas_repeats_within_the_budget() {
    use doc4me_doc::para::{Anchor, CanvasStyle, Float, GroupChild, ShapeKind, Wrap};
    // A canvas of 800 members in an exact-height header row, over two thousand pages: each page
    // would clone all 800 members.
    let member = InlineObject::Shape {
        kind: ShapeKind::Rectangle,
        w: 4.0,
        h: 4.0,
        fill: None,
        stroke: None,
        stroke_width: 0.0,
        float: Float::default(),
        story: None,
        effects: Default::default(),
        freeform: None,
        extra: Default::default(),
    };
    let canvas = InlineObject::Group {
        w: 40.0,
        h: 40.0,
        float: Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 5.0, y: 5.0, ..Default::default() },
        ch_w: 40.0,
        ch_h: 40.0,
        children: (0..800).map(|_| GroupChild { x: 1.0, y: 1.0, obj: member.clone() }).collect(),
        canvas: Some(CanvasStyle { fill: None, stroke: None, stroke_width: 0.0 }),
    };
    let mut t = Table::new(2001, 1, 468.0);
    t.rows[0].props.header = true;
    t.rows[0].props.height = Some(60.0);
    t.rows[0].props.height_rule = HeightRule::Exact;
    let mut p = Paragraph::with_text("", Default::default());
    p.insert_object(0, canvas, &Default::default()).unwrap();
    t.rows[0].cells[0].blocks = vec![para_block(p)];
    for row in t.rows.iter_mut().skip(1) {
        row.props.height = Some(600.0);
        row.props.height_rule = HeightRule::Exact;
    }
    fn count(it: &Placed) -> usize {
        match it {
            Placed::Clip { items, .. } => items.iter().map(count).fold(1, usize::saturating_add),
            _ => 1,
        }
    }
    let mut d = Document::from_text("");
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    let l = lay(&d);
    assert!(l.pages.len() >= 1000, "{} pages", l.pages.len());
    let items: usize = l.pages.iter().flat_map(|p| &p.items).map(count).sum();
    assert!(items <= MAX_HEADER_ITEMS + 2000 + 50 * l.pages.len(), "{items} items placed");
    assert!(items > 100_000, "the header still repeats on early pages: {items}");
}

#[test]
fn repeated_header_items_are_capped_across_all_the_tables_of_a_layout() {
    // Each table's repeats used to have a budget of their own: a hundred tables, a hundred times
    // the cap.
    let table = || {
        let mut t = Table::new(201, 1, 468.0);
        t.rows[0].props.header = true;
        t.rows[0].props.height = Some(20.0);
        t.rows[0].props.height_rule = HeightRule::Exact;
        t.rows[0].cells[0].blocks = (0..3000).map(|_| para_block(Paragraph::with_text("x", Default::default()))).collect();
        for row in t.rows.iter_mut().skip(1) {
            row.props.height = Some(600.0);
            row.props.height_rule = HeightRule::Exact;
        }
        t
    };
    let mut d = Document::from_text("");
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(table())).unwrap();
    d.insert_block(StoryRef::Body, &Path::top(2), Block::Table(table())).unwrap();
    d.insert_block(StoryRef::Body, &Path::top(3), Block::Table(table())).unwrap();
    let l = lay(&d);
    let items: usize = l.pages.iter().map(|p| p.items.len()).sum();
    assert!(items <= MAX_HEADER_ITEMS + 3 * 3000 + 50 * l.pages.len(), "{items} items placed");
}

#[test]
fn evict_unused_caps_stale_entries_across_repeated_edits() {
    let mut d = Document::from_text(&"line\n".repeat(599));
    let mut c = LayoutCache::new();
    layout(&d, &mut c, &LayoutOptions::default());
    let base = c.len();
    for pass in 0..80 {
        for para_idx in 0..25 {
            d.insert_text(&Pos::body(para_idx, 0), if pass % 2 == 0 { "a" } else { "b" }, &Default::default()).unwrap();
        }
        layout(&d, &mut c, &LayoutOptions::default());
        assert!(c.len() <= base + 1025, "stale cache entries must be bounded (got {}, base {base})", c.len());
    }
}

#[test]
fn keep_next_counts_list_indent() {
    use doc4me_doc::props::{LineSpacing, NumRef};
    let mut doc = Document::new();
    doc.last_section.page_w = 240.0;
    doc.last_section.page_h = 200.0;
    doc.last_section.margin_top = 20.0;
    doc.last_section.margin_bottom = 20.0;
    doc.last_section.margin_left = 20.0;
    doc.last_section.margin_right = 20.0;
    let id = Arc::make_mut(&mut doc.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let level = &mut Arc::make_mut(&mut doc.numbering).abstracts[0].levels[0];
    level.indent = 100.0;
    level.hanging = 0.0;
    let props = ParaProps {
        space_before: Some(0.0),
        space_after: Some(0.0),
        line_spacing: Some(LineSpacing::Exactly(12.0)),
        widow_control: Some(true),
        ..Default::default()
    };
    let para = |text: &str, props: ParaProps| {
        let mut p = Paragraph::with_text(text, doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() });
        p.props = props;
        doc4me_doc::para_block(p)
    };
    doc.body = vec![
        para("Filler", ParaProps { line_spacing: Some(LineSpacing::Exactly(136.0)), ..props.clone() }),
        para("Heading", ParaProps { keep_next: Some(true), keep_lines: Some(true), ..props.clone() }),
        para("Alpha beta gamma delta", ParaProps { numbering: Some(NumRef { num: id, level: 0 }), ..props }),
    ];
    let layout = lay(&doc);
    assert_eq!(layout.caret(&Pos::body(2, 0)).unwrap().page, 1, "the indented list cannot start below the heading");
    assert_eq!(layout.caret(&Pos::body(1, 0)).unwrap().page, 1, "the kept heading must follow it");
    let labels: Vec<_> = layout
        .pages
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|item| match item {
            Placed::Lines { para, .. } => para.label.as_ref().map(|label| label.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(labels, ["1."], "lookahead must not consume a list counter");
}

/// How a page draws: the letters drawn from their outlines, with their effects.
fn art(d: &Document) -> Vec<doc4me_doc::wordart::TextEffects> {
    let l = lay(d);
    display::page_display(d, &l.pages[0], &Default::default())
        .into_iter()
        .filter_map(|draw| if let display::Draw::Art { fx, .. } = draw { Some(*fx) } else { None })
        .collect()
}

/// The classic font effects are drawn: hollow letters for Outline, a grey copy down-right for
/// Shadow and Emboss and up-left for Engrave. Plain text is drawn as glyphs, and tracked text
/// keeps these effects.
#[test]
fn the_classic_font_effects_are_drawn() {
    use doc4me_doc::CharProps;
    use doc4me_doc::wordart::TextFill;
    let with = |f: &dyn Fn(&mut CharProps)| {
        let mut d = Document::from_text("Effects");
        d.format_range(&Pos::body(0, 0), &Pos::body(0, 7), f).unwrap();
        art(&d)
    };
    assert!(with(&|_| {}).is_empty(), "plain text has no outlines to draw");
    let outline = with(&|c| c.outline = Some(true));
    assert!(matches!(outline[..], [ref fx] if fx.fill == Some(TextFill::None) && fx.outline.is_some() && fx.shadow.is_none()), "{outline:?}");
    for (what, angle, fx) in [
        ("shadow", 45.0, with(&|c| c.shadow = Some(true))),
        ("emboss", 45.0, with(&|c| c.emboss = Some(true))),
        ("engrave", 225.0, with(&|c| c.engrave = Some(true))),
    ] {
        assert!(matches!(fx[..], [ref fx] if fx.shadow.as_ref().is_some_and(|s| s.angle == angle) && fx.outline.is_none()), "{what}: {fx:?}");
    }
    // Bold made from a regular face widens the outline rather than being lost.
    let mut fx = doc4me_doc::wordart::TextEffects::default();
    crate::wordart::embolden(&mut fx, doc4me_doc::props::Rgb(0, 0, 0), f32::NAN);
    assert!(fx.outline.as_ref().is_some_and(|o| o.width == 0.0), "a hostile size widens nothing: {fx:?}");
    crate::wordart::embolden(&mut fx, doc4me_doc::props::Rgb(0, 0, 0), 20.0);
    assert!(fx.outline.is_some_and(|o| (o.width - 0.6).abs() < 1e-4));
}

/// A formatting change tracked in the text marks its lines; one in the definition of a style the
/// text uses doesn't.
#[test]
fn a_change_of_a_styles_definition_draws_no_change_bar() {
    use doc4me_doc::CharProps;
    use doc4me_doc::props::PropChange;
    let bars = |in_style: bool| {
        let mut d = Document::from_text("Changed");
        let change = || Some(Box::new(PropChange { rev: 0, old: CharProps::default() }));
        if in_style {
            let mut style = d.styles.get("Normal").cloned().unwrap();
            style.chr.fmt_change = change();
            Arc::make_mut(&mut d.styles).upsert(style);
        } else {
            d.format_range(&Pos::body(0, 0), &Pos::body(0, 7), &|c| c.fmt_change = change()).unwrap();
        }
        let l = lay(&d);
        let left = l.pages[0].body.x;
        let mut opts = display::DisplayOptions { markup: true, ..Default::default() };
        opts.revisions.formatting = true;
        display::page_display(&d, &l.pages[0], &opts)
            .iter()
            .filter(|draw| matches!(draw, display::Draw::Line { x0, x1, .. } if x0 == x1 && *x0 < left))
            .count()
    };
    assert_eq!((bars(false), bars(true)), (1, 0));
}

/// A numbered header or footer counts once on each page, though it is laid out first to measure
/// it.
#[test]
fn numbered_headers_and_footers_count_once_a_page() {
    let mut d = Document::from_text(&"Body\n".repeat(120));
    let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let numbered = |text: &str, num| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        vec![para_block(p)]
    };
    let foot = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let header = d.add_part(doc4me_doc::PartKind::Header, numbered("Head", num));
    let footer = d.add_part(doc4me_doc::PartKind::Footer, numbered("Foot", foot));
    d.last_section.headers.default = Some(header);
    d.last_section.footers.default = Some(footer);
    let l = lay(&d);
    assert!(l.pages.len() >= 2);
    let label = |items: &[Placed]| {
        items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { para.label.as_ref().map(|l| l.text.clone()) } else { None })
    };
    for (i, p) in l.pages.iter().enumerate() {
        let want = Some(format!("{}.", i + 1));
        assert_eq!((label(&p.header), label(&p.footer)), (want.clone(), want), "page {i}");
    }
}
