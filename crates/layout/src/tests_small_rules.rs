//! Small layout rules measured in Word, ported with their tests from WordCraft
//! (MIT OR Apache-2.0): shading and highlight fills, horizontal rules, section and cell marks,
//! list numbers beside breaks and pictures, AutoFit and rows taller than a page.

use super::*;
use doc4me_doc::para::InlineObject;
use doc4me_doc::props::ParaProps;
use doc4me_doc::{Pos, Table};

fn rect_shape(w: f32, h: f32, float: doc4me_doc::para::Float) -> InlineObject {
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

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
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

/// Baseline of the paragraph after a one-row table, less that of the first cell's last
/// paragraph, which has 12 pt after in `style`, contextual or not. `next_cell` adds a second cell
/// whose paragraph has that style; `after_table` styles the paragraph after the table; `text` is
/// the last paragraph's text.
fn cell_end_gap(style: &str, contextual: bool) -> f32 {
    cell_end_gap_in(Document::new(), style, contextual, None, None, "Beta probe")
}

fn cell_end_gap_in(mut d: Document, style: &str, contextual: bool, next_cell: Option<&str>, after_table: Option<&str>, text: &str) -> f32 {
    use doc4me_doc::props::LineSpacing;
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style {
        id: "Other".into(),
        name: "Other".into(),
        based_on: Some("Normal".into()),
        ..Default::default()
    });
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    let props = ParaProps { space_before: Some(0.0), space_after: Some(0.0), line_spacing: Some(LineSpacing::Exactly(24.0)), ..Default::default() };
    let para = |text: &str, props: ParaProps| {
        let mut p = doc4me_doc::Paragraph::with_text(text, chr.clone());
        p.props = props;
        doc4me_doc::para_block(p)
    };
    let styled = |s: Option<&str>| ParaProps { style: s.map(Into::into), ..props.clone() };
    let mut table = Table::new(1, if next_cell.is_some() { 2 } else { 1 }, 468.0);
    table.props.style = None;
    table.props.cell_margins = Some([0.0; 4]);
    let last = ParaProps { style: Some(style.into()), space_after: Some(12.0), contextual_spacing: Some(contextual), ..props.clone() };
    table.rows[0].cells[0].blocks = vec![para("Alpha probe", props.clone()), para(text, last)];
    if let Some(cell) = table.rows[0].cells.get_mut(1) {
        cell.blocks = vec![para("Delta probe", styled(next_cell))];
    }
    d.body = vec![std::sync::Arc::new(doc4me_doc::Block::Table(table)), para("Gamma probe", styled(after_table))];
    let l = lay(&d);
    let baseline = |at: &[u32]| {
        l.pages[0].items.iter().find_map(|i| match i {
            Placed::Lines { para, y, path, .. } if path.0 == at => Some(y + para.lines[0].baseline),
            _ => None,
        })
    };
    let (Some(cell), Some(after)) = (baseline(&[0, 0, 0, 1]), baseline(&[1])) else { panic!("probe lines missing") };
    after - cell
}

/// character shading and highlight are one fill per run of letters with the same colour,
/// not one per letter: letter-sized rectangles meeting at fractional pixel edges left hairline
/// seams between the letters. A run ends where the colour changes or text has no background.
#[test]
fn character_shading_is_one_fill_per_coloured_run() {
    use doc4me_doc::props::Highlight;
    let blue = doc4me_doc::Rgb(0xBB, 0xDD, 0xFF);
    let yellow = doc4me_doc::Rgb(255, 255, 0);
    let shaded = doc4me_doc::CharProps { shading: Some(blue), ..Default::default() };
    let marked = doc4me_doc::CharProps { highlight: Some(Highlight::Yellow), ..Default::default() };
    let mut p = doc4me_doc::Paragraph::with_text("Shaded", shaded.clone());
    for (text, cp) in [("Marked", &marked), (" plain ", &Default::default()), ("Again", &shaded)] {
        let n = p.len();
        p.insert_text(n, text, cp).unwrap();
    }
    let mut d = Document::from_text("x");
    d.body = vec![doc4me_doc::para_block(p)];
    let l = lay(&d);
    let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
    let fills: Vec<(doc4me_doc::Rgb, Rect)> = items
        .iter()
        .filter_map(|i| if let display::Draw::Fill { color, rect, text_bg: true, .. } = i { Some((*color, *rect)) } else { None })
        .collect();
    let colors: Vec<doc4me_doc::Rgb> = fills.iter().map(|f| f.0).collect();
    assert_eq!(colors, vec![blue, yellow, blue], "one fill per run: {fills:?}");
    let (first, second) = (fills[0].1, fills[1].1);
    assert!((first.x + first.w - second.x).abs() < 0.001, "the shading and the highlight meet: {fills:?}");
    assert!(fills.iter().all(|f| f.1.w > 0.0 && f.1.y == first.y && f.1.h == first.h), "{fills:?}");
}

/// right-to-left letters are laid out leftwards, and their shading joins into one fill too.
#[test]
fn right_to_left_character_shading_is_one_fill() {
    let blue = doc4me_doc::Rgb(0xBB, 0xDD, 0xFF);
    let shaded = doc4me_doc::CharProps { shading: Some(blue), ..Default::default() };
    let mut p = doc4me_doc::Paragraph::with_text("\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e9}\u{5dc}\u{5d5}\u{5dd}", shaded);
    p.props.bidi = Some(true);
    let mut d = Document::from_text("x");
    d.body = vec![doc4me_doc::para_block(p)];
    let l = lay(&d);
    let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
    let fills: Vec<Rect> =
        items.iter().filter_map(|i| if let display::Draw::Fill { rect, text_bg: true, .. } = i { Some(*rect) } else { None }).collect();
    assert_eq!(fills.len(), 1, "{fills:?}");
    let glyphs = l.pages[0]
        .items
        .iter()
        .find_map(|it| if let Placed::Lines { para, x, .. } = it { Some((para, *x)) } else { None })
        .map(|(pl, x)| {
            let ln = &pl.lines[0];
            let edges = (ln.c0..ln.c1).filter_map(|k| Some((ln.cl_left(k)?, ln.cl_right(k)?)));
            edges.fold((f32::MAX, f32::MIN), |(a, b), (l, r)| (a.min(x + l), b.max(x + r)))
        })
        .unwrap();
    assert!((fills[0].x - glyphs.0).abs() < 0.001 && (fills[0].x + fills[0].w - glyphs.1).abs() < 0.001, "{fills:?} covers {glyphs:?}");
}

/// review: in mixed-direction text a shaded run's letters are not laid out in reading order.
/// In `A\u{5d0}\u{5d1}B` the first Hebrew letter sits right of the second, so on screen `A` touches
/// the second one; the run is still one fill. A fill still stops at unshaded text in between.
#[test]
fn mixed_direction_character_shading_joins_in_visual_order() {
    let blue = doc4me_doc::Rgb(0xBB, 0xDD, 0xFF);
    let shaded = doc4me_doc::CharProps { shading: Some(blue), ..Default::default() };
    let plain = doc4me_doc::CharProps::default();
    let fills = |unshaded: &[usize], rtl: bool| {
        let mut p = doc4me_doc::Paragraph::with_text("", shaded.clone());
        for (i, ch) in ["A", "\u{5d0}", "\u{5d1}", "B"].into_iter().enumerate() {
            let n = p.len();
            p.insert_text(n, ch, if unshaded.contains(&i) { &plain } else { &shaded }).unwrap();
        }
        p.props.bidi = Some(rtl);
        let mut d = Document::from_text("x");
        d.body = vec![doc4me_doc::para_block(p)];
        let l = lay(&d);
        let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
        let fills: Vec<Rect> =
            items.iter().filter_map(|i| if let display::Draw::Fill { rect, text_bg: true, .. } = i { Some(*rect) } else { None }).collect();
        fills
    };
    for rtl in [false, true] {
        let joined = fills(&[], rtl);
        assert_eq!(joined.len(), 1, "rtl={rtl}: {joined:?}");
        // Unshaded `\u{5d1}` sits between `A` and `\u{5d0}` on screen: two fills that don't meet.
        let split = fills(&[2], rtl);
        assert_eq!(split.len(), 2, "rtl={rtl}: {split:?}");
        let (a, b) = if split[0].x < split[1].x { (split[0], split[1]) } else { (split[1], split[0]) };
        assert!(a.x + a.w + 1.0 < b.x, "the fill does not cover the unshaded letter: rtl={rtl}: {split:?}");
    }
}

#[test]
fn contextual_spacing_drops_the_space_after_a_cells_last_normal_paragraph() {
    // The end-of-cell mark is a Normal paragraph: contextual spacing drops the 12 pt after a
    // Normal last paragraph (docxide-pdf `cell-end-text-context`, `cell-end-empty-context`), not
    // after one in another style (`cell-end-other-style`) or without contextual spacing.
    let kept = cell_end_gap("Normal", false);
    assert!((cell_end_gap("Other", true) - kept).abs() < 0.01);
    let dropped = cell_end_gap("Normal", true);
    assert!((kept - dropped - 12.0).abs() < 0.01, "kept {kept}, dropped {dropped}");
    // An undefined style is formatted as Normal, and drops it too.
    assert!((cell_end_gap("Missing", true) - dropped).abs() < 0.01);
    // The mark decides, not a neighbour: another style in the next cell or after the table
    // leaves the drop as it is.
    for (next_cell, after_table) in [(Some("Other"), None), (None, Some("Other"))] {
        let gap = cell_end_gap_in(Document::new(), "Normal", true, next_cell, after_table, "Beta probe");
        assert!((gap - dropped).abs() < 0.01, "{next_cell:?} {after_table:?}: {gap}, dropped {dropped}");
    }
    // And the reverse: another style keeps its space beside Normal neighbours.
    let gap = cell_end_gap_in(Document::new(), "Other", true, Some("Normal"), Some("Normal"), "Beta probe");
    assert!((gap - kept).abs() < 0.01, "other beside Normal: {gap}, kept {kept}");
    // An empty last paragraph drops it too (`cell-end-empty-context`).
    let gap = cell_end_gap_in(Document::new(), "Normal", true, None, None, "");
    assert!((gap - dropped).abs() < 0.01, "empty: {gap}, dropped {dropped}");
    // Where `allowSpaceOfSameStyleInTable` keeps same-style space in cells (modes 11/12/14), the
    // 12 pt stays.
    let mut legacy = Document::new();
    legacy.settings.compat_mode = 14;
    legacy.settings.allow_space_of_same_style_in_table = true;
    let gap = cell_end_gap_in(legacy, "Normal", true, None, None, "Beta probe");
    assert!((gap - kept).abs() < 0.01, "legacy {gap}, kept {kept}");
}

/// A horizontal rule (VML `o:hr`) takes its whole line and is drawn across its share of it,
/// placed by its alignment (Word, measured: 50 % centred, left, right). In a table cell it
/// follows its column instead of widening the table.
#[test]
fn horizontal_rules_take_their_line() {
    use doc4me_doc::connector::HorizontalRule;
    use doc4me_doc::props::Align;
    let rule = |pct: f32, align: Align| {
        let mut o = rect_shape(0.0, 1.5, Default::default());
        if let InlineObject::Shape { extra, .. } = &mut o {
            extra.hr = Some(HorizontalRule { pct, align, standard: true });
        }
        o
    };
    let drawn = |d: &Document| -> Vec<doc4me_geom::Rect> {
        let l = lay(d);
        display::page_display(d, &l.pages[0], &display::DisplayOptions::default())
            .iter()
            .filter_map(|i| if let display::Draw::Shape { rect, kind: doc4me_doc::para::ShapeKind::Rectangle, .. } = i { Some(*rect) } else { None })
            .collect()
    };
    let mut d = Document::from_text("a\nb");
    d.insert_object(&Pos::body(1, 0), rule(50.0, Align::Center), &Default::default()).unwrap();
    d.insert_object(&Pos::body(0, 0), rule(100.0, Align::Left), &Default::default()).unwrap();
    let s = drawn(&d);
    let (full, half) = (s[0], s[1]);
    assert!(full.w > 400.0, "the whole line: {full:?}");
    assert!((half.w - full.w / 2.0).abs() < 0.01 && (half.x - (full.x + full.w / 4.0)).abs() < 0.01, "{half:?} in {full:?}");
    let mut cell = Table::new(1, 1, 200.0);
    let mut p = Paragraph::default();
    p.insert_object(0, rule(100.0, Align::Left), &Default::default()).unwrap();
    cell.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(p)];
    d.body = vec![Arc::new(Block::Table(cell))];
    let s = drawn(&d);
    assert!(s.first().is_some_and(|r| r.w > 150.0 && r.w < 200.0), "the cell's width, not the page's: {s:?}");
    // Word's numbers (A4, 1 inch margins, a 100 pt float): beside a float a rule keeps its width
    // and is placed in what the line has left, a first-line indent moving the end of that room
    // along, so a whole-line rule runs past the margin as in Word.
    let beside = |pct: f32, align: Align, side: Option<f32>, first: f32| {
        use doc4me_doc::para::{Anchor, Float, Wrap};
        let mut d = Document::from_text("a");
        if first != 0.0 {
            let mut p = d.body[0].as_para().unwrap().clone();
            p.props.indent_first = Some(first);
            d.body[0] = Arc::new(Block::Para(p));
        }
        d.insert_object(&Pos::body(0, 0), rule(pct, align), &Default::default()).unwrap();
        if let Some(x) = side {
            let f = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, dist: 9.0, ..Default::default() };
            d.insert_object(&Pos::body(0, 0), rect_shape(100.0, 100.0, f), &Default::default()).unwrap();
        }
        let l = lay(&d);
        display::page_display(&d, &l.pages[0], &display::DisplayOptions::default())
            .iter()
            .find_map(|i| match i {
                display::Draw::Shape { rect, kind: doc4me_doc::para::ShapeKind::Rectangle, .. } if rect.h < 10.0 => Some((rect.x, rect.x + rect.w)),
                _ => None,
            })
            .unwrap()
    };
    let (x0, x1) = beside(100.0, Align::Left, None, 0.0);
    let (tw, half) = (x1 - x0, (x1 - x0) / 2.0);
    let near =
        |got: (f32, f32), want: (f32, f32)| assert!((got.0 - want.0).abs() < 0.5 && (got.1 - want.1).abs() < 0.5, "{got:?}, Word's rule {want:?}");
    // A float on the left: the room is from past it to the margin.
    let lo = x0 + 109.0;
    near(beside(50.0, Align::Left, Some(0.0), 0.0), (lo, lo + half));
    near(beside(50.0, Align::Center, Some(0.0), 0.0), ((lo + x1 - half) / 2.0, (lo + x1 + half) / 2.0));
    near(beside(50.0, Align::Right, Some(0.0), 0.0), (x1 - half, x1));
    near(beside(100.0, Align::Left, Some(0.0), 0.0), (lo, lo + tw));
    // A float on the right: from the margin to before it.
    let hi = x1 - 109.0;
    near(beside(50.0, Align::Center, Some(tw - 100.0), 0.0), ((x0 + hi - half) / 2.0, (x0 + hi + half) / 2.0));
    near(beside(50.0, Align::Right, Some(tw - 100.0), 0.0), (hi - half, hi));
    near(beside(100.0, Align::Left, Some(tw - 100.0), 0.0), (x0, x1));
    // A first-line indent moves the room along.
    near(beside(100.0, Align::Left, None, 36.0), (x0 + 36.0, x1 + 36.0));
    near(beside(50.0, Align::Center, None, 36.0), (x0 + 36.0 + half / 2.0, x1 + 36.0 - half / 2.0));
    near(beside(50.0, Align::Right, None, 36.0), (x1 + 36.0 - half, x1 + 36.0));
    // Measuring a table column: a rule of its own width asks for it, a share of the line for none.
    let measured = |pct: f32| {
        let mut o = rect_shape(150.0, 1.5, Default::default());
        if let InlineObject::Shape { extra, .. } = &mut o {
            extra.hr = Some(HorizontalRule { pct, align: Align::Left, standard: false });
        }
        let mut t = Table::new(1, 1, 200.0);
        let mut p = Paragraph::default();
        p.insert_object(0, o, &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(p)];
        crate::autofit_widths(&crate::measure_table_columns(&d, &t), 451.0)[0]
    };
    assert!(measured(0.0) >= 150.0, "{}", measured(0.0));
    assert!(measured(100.0) < 150.0, "{}", measured(100.0));
}

/// A hidden mark closing a section before a continuous one, holding only an in-line picture:
/// the picture keeps its line, so the next section starts below it, not over it. A
/// floating picture there still leaves the mark quiet, and so does a hidden one or one in hidden
/// text.
#[test]
fn a_hidden_mark_with_an_inline_picture_keeps_its_room() {
    use doc4me_doc::para::{Float, ShapeKind};
    use doc4me_doc::section::{SectionProps, SectionStart};
    // Where Pb starts, and the bottom of the closing mark's picture (none: no picture).
    let tops = |float: Option<Float>, run: CharProps| {
        let mut d = Document::from_text("Pa\n\nPb");
        let closer = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
        closer.mark.hidden = Some(true);
        closer.section = Some(Box::new(SectionProps::default()));
        d.last_section.start = SectionStart::Continuous;
        if let Some(float) = float {
            let shape = InlineObject::Shape {
                kind: ShapeKind::Rectangle,
                w: 144.0,
                h: 72.0,
                fill: None,
                stroke: None,
                stroke_width: 1.0,
                float,
                story: None,
                effects: Default::default(),
                freeform: None,
                extra: Default::default(),
            };
            d.insert_object(&Pos::body(1, 0), shape, &run).unwrap();
        }
        let l = lay(&d);
        let bottom = l.object(&Pos::body(1, 0), 0).map(|o| o.rect.bottom());
        (l.caret(&Pos::body(2, 0)).unwrap(), bottom)
    };
    let wrapped = |wrap| Some(Float { wrap, ..Default::default() });
    let (empty, _) = tops(None, CharProps::default());
    let (pb, bottom) = tops(wrapped(Wrap::Inline), CharProps::default());
    let bottom = bottom.unwrap();
    assert_eq!(pb.page, 0, "the continuous section stays on the page: {pb:?}");
    assert!(pb.top >= empty.top + 72.0 - 0.01, "Pb starts below the 72 pt picture: {pb:?} vs {empty:?}");
    assert!(pb.top >= bottom - 0.01, "Pb starts below the picture's frame: {pb:?} vs {bottom}");
    let (floating, drawn) = tops(wrapped(Wrap::InFrontOfText), CharProps::default());
    assert!(drawn.is_some(), "the floating picture is drawn");
    assert!((floating.top - empty.top).abs() < 0.01, "a floating picture leaves the mark quiet: {floating:?} vs {empty:?}");
    let (hidden, _) = tops(Some(Float { hidden: true, ..Default::default() }), CharProps::default());
    assert!((hidden.top - empty.top).abs() < 0.01, "a hidden picture leaves the mark quiet: {hidden:?} vs {empty:?}");
    let (in_hidden_text, _) = tops(wrapped(Wrap::Inline), CharProps { hidden: Some(true), ..Default::default() });
    assert!((in_hidden_text.top - empty.top).abs() < 0.01, "a picture in hidden text leaves the mark quiet: {in_hidden_text:?} vs {empty:?}");
}

/// A tall list label makes its line tall enough for it, also on the line after an opening page
/// break, where the label goes.
#[test]
fn a_tall_label_after_an_opening_page_break_sets_its_lines_height() {
    let line_with_label = |opening_break: bool| {
        let text = if opening_break { "Before\n\u{000C}x" } else { "Before\nx" };
        let mut d = Document::from_text(text);
        let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        Arc::make_mut(&mut d.numbering).abstracts[0].levels[0].chr.size = Some(40.0);
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
        let l = lay(&d);
        let para = l
            .pages
            .iter()
            .flat_map(|pg| pg.items.iter())
            .filter_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None })
            .find(|para| para.label.is_some())
            .unwrap();
        para.lines[para.label_line()].height
    };
    let (plain, after_break) = (line_with_label(false), line_with_label(true));
    assert!((plain - after_break).abs() < 0.01, "label line {after_break} after a break, {plain} without");
    // The break's own line, which draws no label, isn't made taller by it.
    let mut d = Document::from_text("Before\n\u{000C}x");
    let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    Arc::make_mut(&mut d.numbering).abstracts[0].levels[0].chr.size = Some(40.0);
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
    let l = lay(&d);
    let para = l
        .pages
        .iter()
        .flat_map(|pg| pg.items.iter())
        .filter_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None })
        .find(|para| para.label.is_some())
        .unwrap();
    assert!(para.lines[0].height < plain - 10.0, "the break's line {} takes the label's height {plain}", para.lines[0].height);
}

#[test]
fn list_label_does_not_inflate_an_inline_picture_floor() {
    use doc4me_doc::props::{LineSpacing, NumRef};
    for spacing in [LineSpacing::Multiple(1.25), LineSpacing::AtLeast(12.0)] {
        let mut d = Document::from_text("");
        let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
        Arc::make_mut(&mut d.numbering).abstracts[0].levels[0].chr.size = Some(24.0);
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(spacing);
        p.props.numbering = Some(NumRef { num: id, level: 0 });
        p.insert_object(0, picture(144.0, 144.0, Default::default()), &Default::default()).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        let line = &para.lines[0];
        let st = &para.styles[para.clusters[0].style as usize];
        // Multiple spacing: the picture plus its share of the picture run's font height, the
        // label's font not counting (Word for Mac 16.93, 144 pt at 1.25 spacing: 3.60 pt below the
        // picture both without a label and with a 24 pt one); at least: the picture and the descent.
        let want = match spacing {
            LineSpacing::Multiple(m) => 144.0 + (m - 1.0) * (st.ascent + st.descent),
            _ => 144.0 + st.descent,
        };
        assert!((line.height - want).abs() < 0.01, "{spacing:?}: {} (want {want})", line.height);
        assert!((line.baseline - line.top - 144.0).abs() < 0.01);
    }
}

/// #11535: empty unnumbered paragraphs contribute margins, but their indents alone
/// cannot squeeze adjacent text columns. A labelled empty list item still needs room.
#[test]
fn autofit_empty_cell_indents_do_not_squeeze_text_columns() {
    use doc4me_doc::props::{NumRef, ParaProps};
    use doc4me_doc::styles::{Style, StyleKind};

    let dimensions = |indent: f32, listed: bool, label: &str| {
        let mut d = Document::from_text("After");
        let mut t = Table::new(1, 4, 468.0);
        let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        Arc::make_mut(&mut d.styles).upsert(Style {
            id: "CalendarList".into(),
            name: "Calendar List".into(),
            kind: StyleKind::Paragraph,
            para: ParaProps { numbering: Some(NumRef { num, level: 0 }), ..Default::default() },
            ..Default::default()
        });
        for (i, cell) in t.rows[0].cells.iter_mut().enumerate() {
            cell.props.width = None;
            let mut p = Paragraph::with_text(if i == 3 { label } else { "" }, Default::default());
            if i < 3 {
                p.props.indent_left = Some(indent);
                p.props.indent_right = Some(indent / 2.0);
                if listed {
                    p.props.style = Some("CalendarList".into());
                }
            }
            cell.blocks = vec![doc4me_doc::para_block(p)];
        }
        let measured = crate::measure_table_columns(&d, &t);
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        let layout = lay(&d);
        let widths: Vec<_> = layout.pages[0]
            .items
            .iter()
            .filter_map(|item| match item {
                Placed::Cell { rect, table, .. } if table == &Path::top(0) => Some(rect.w),
                _ => None,
            })
            .collect();
        let lines = para_at(&layout, &[0, 0, 3, 0])[0].2;
        (widths, lines, measured)
    };

    let label = "A calendar label that should fit on one line";
    let baseline = dimensions(0.0, false, label);
    let indented = dimensions(120.0, false, label);
    assert_eq!(baseline.1, 1, "the label fits on an ordinary table");
    assert_eq!(indented.0, baseline.0, "empty cells have the same laid-out widths with or without indents");
    assert_eq!(indented.1, baseline.1, "the label continues to fit");
    assert_eq!(indented.2, baseline.2, "AutoFit to Contents uses the same content widths");
    assert_eq!(dimensions(120.0, false, "").0, dimensions(0.0, false, "").0, "an entirely empty table keeps its grid");
    let listed = dimensions(120.0, true, label);
    assert!(listed.0[0] > indented.0[0] && listed.2[0].0 > indented.2[0].0, "empty numbered cells still need room for their label and indent");
}

/// A row of a minimum ("at least") height taller than its text that splits across pages keeps
/// its height over them: the continuation holds the rest of the row, not just the rest of the
/// text (no public Word reference crosses a page with such a row; this keeps the earlier
/// behaviour).
#[test]
fn a_split_at_least_row_keeps_its_height() {
    let mut d = Document::from_text("Filler");
    let mut t = Table::new(1, 1, 400.0);
    t.rows[0].props.height = Some(1200.0);
    t.rows[0].props.height_rule = doc4me_doc::props::HeightRule::AtLeast;
    let text = "Dotted leader lines to fill in by hand later on. ".repeat(80);
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&text, Default::default()))];
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let parts: Vec<f32> = l
        .pages
        .iter()
        .flat_map(|pg| &pg.items)
        .filter_map(|it| if let Placed::Cell { rect, table, .. } = it { (table.0.len() == 1).then_some(rect.h) } else { None })
        .collect();
    assert_eq!(parts.len(), 2, "{parts:?}");
    // 1200pt and the 0.5pt top and bottom border bands, and no more than the part of a line that
    // didn't fit on the first page.
    let sum: f32 = parts.iter().sum();
    assert!(sum > 1200.9 && sum < 1201.0 + 26.0, "{parts:?}");
}

#[test]
fn a_cells_end_mark_below_its_floating_table_adds_no_line() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::{NumRef, TableFloat};
    // A cell holding a floating table as wide as the cell, then the empty end-of-cell paragraph
    // it anchors: Word ends the cell with the table (docxide-pdf nested-final-mark-*). `before`
    // empty paragraphs come first; `bookmark` puts a bookmark in the mark; `space` is its space
    // before; `top` the table's distance from the text above it; `shows` gives the mark a
    // number, shading or a border.
    // Returns the gap from the inner table's text to the text below the outer table, a line's
    // height, where a click on the text below lands, and how far the mark's line starts above
    // that text.
    const SHADE: doc4me_doc::props::Rgb = doc4me_doc::props::Rgb(200, 220, 240);
    let gap = |y: f32, before: usize, bookmark: bool, space: f32, top: f32, shows: &str| {
        let mut d = Document::from_text("Below");
        let mut inner = Table::new(1, 1, 468.0);
        inner.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Inner", Default::default()))];
        inner.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, y, dist: [9.0, top, 9.0, 0.0], ..Default::default() });
        let mut mark = doc4me_doc::Paragraph::default();
        mark.props.space_before = Some(space);
        match shows {
            "number" => {
                let num = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
                mark.props.numbering = Some(NumRef { num, level: 0 });
            }
            "shading" => mark.props.shading = Some(SHADE),
            "border" => mark.props.borders = Some(doc4me_doc::props::Borders::box_(doc4me_doc::props::Border::single(1.0))),
            _ => {}
        }
        if bookmark {
            mark.insert_object(0, InlineObject::BookmarkStart { name: "here".into() }, &Default::default()).unwrap();
        }
        let mut outer = Table::new(1, 1, 468.0);
        let cell = &mut outer.rows[0].cells[0].blocks;
        *cell = (0..before).map(|_| doc4me_doc::para_block(Default::default())).collect();
        cell.push(std::sync::Arc::new(doc4me_doc::Block::Table(inner)));
        cell.push(doc4me_doc::para_block(mark));
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(outer)).unwrap();
        let l = lay(&d);
        let b = before as u32;
        let (&[(_, iy, _)], &[(bx, below_y, _)]) = (&para_at(&l, &[0, 0, 0, b, 0, 0, 0])[..], &para_at(&l, &[1])[..]) else {
            panic!("lines missing")
        };
        let line = l.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                Placed::Lines { para, path, .. } if path.0 == [1] => para.lines.first().map(|l| l.height),
                _ => None,
            })
            .unwrap();
        let hit = l.hit(0, bx + 1.0, below_y + line / 2.0, StoryRef::Body).map(|p| p.path.0);
        let mark = para_at(&l, &[0, 0, 0, b + 1]).first().map_or(f32::NAN, |m| below_y - m.1);
        // The mark's shading stays in the cell, above the text after the table.
        for it in &l.pages[0].items {
            if let Placed::Fill { rect, color } = it
                && *color == SHADE
            {
                assert!(rect.bottom() <= below_y + 0.01, "shading {rect:?} runs past the cell to {below_y}");
            }
        }
        (below_y - iy, line, hit, mark)
    };
    let (g, line, hit, mark) = gap(0.0, 0, false, 0.0, 0.0, "");
    assert!(g < line * 1.5, "the text below the outer table follows the inner table: gap {g}, line {line}");
    assert_eq!(hit, Some(vec![1]), "a click on the text below the table lands there, not on the cell's mark");
    // The mark's line stays in the cell, at its anchor, not over the text after the table.
    assert!(mark > line * 0.5, "the mark's line starts {mark} above the text below the table");
    // After text in the cell, a table placed at the mark's top hides it too, also with a
    // distance from the text above.
    let (g, line, _, _) = gap(0.0, 1, false, 0.0, 0.0, "");
    assert!(g < line * 1.5, "no line below a table after text: gap {g}, line {line}");
    let (g, line, _, _) = gap(0.0, 1, false, 0.0, 6.0, "");
    assert!(g < line * 1.5, "no line below a table kept 6pt from the text above: gap {g}, line {line}");
    // A bookmark in the mark leaves it empty.
    let (g, line, _, _) = gap(0.0, 0, true, 0.0, 0.0, "");
    assert!(g < line * 1.5, "a bookmarked mark adds no line either: gap {g}, line {line}");
    // A table first in its cell isn't raised above the cell's top: no line for the mark.
    let (g, line, _, _) = gap(-2.0, 0, false, 0.0, 0.0, "");
    assert!(g < line * 1.5, "no line below a table first in its cell: gap {g}, line {line}");
    // Raised above text before it in the cell, the table leaves the mark its line, as in Word.
    let (g, line, _, _) = gap(-2.0, 1, false, 0.0, 0.0, "");
    assert!(g > line * 1.5, "the mark keeps its line below a raised table: gap {g}, line {line}");
    // A mark whose own space before already takes it below the table wasn't pushed: it keeps its line.
    let (g, line, _, _) = gap(0.0, 0, false, 60.0, 0.0, "");
    assert!(g > 60.0 + line * 0.5, "the mark below the table by its space before keeps its line: gap {g}, line {line}");
    // A numbered mark shows its number: it keeps its line.
    let (g, line, _, _) = gap(0.0, 0, false, 0.0, 0.0, "number");
    assert!(g > line * 1.5, "a numbered mark keeps its line: gap {g}, line {line}");
    // So does a shaded or bordered one.
    let (g, line, _, _) = gap(0.0, 0, false, 0.0, 0.0, "shading");
    assert!(g > line * 1.5, "a shaded mark keeps its line: gap {g}, line {line}");
    let (g, line, _, _) = gap(0.0, 0, false, 0.0, 0.0, "border");
    assert!(g > line * 1.5, "a bordered mark keeps its line: gap {g}, line {line}");
}

/// Where the text of body block `block` starts.
fn text_top(d: &Document, block: usize) -> f32 {
    lay(d).caret(&Pos::body(block, 0)).map_or(f32::NAN, |c| c.top)
}

#[test]
fn an_empty_paragraph_after_a_leading_floating_table_takes_no_space_before() {
    use doc4me_doc::props::TableFloat;
    let doc = |table: bool, text: &str, before: f32| {
        let mut d = Document::from_text(&format!("{text}\nAfter"));
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.space_before = Some(before);
        if table {
            let mut t = Table::new(1, 1, 200.0);
            t.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, ..Default::default() });
            d.body.insert(0, Arc::new(Block::Table(t)));
        }
        d
    };
    let (plain, empty) = (text_top(&doc(false, "", 0.0), 1), text_top(&doc(true, "", 12.0), 2));
    assert!((plain - empty).abs() < 0.01, "{empty} after the empty paragraph, {plain} with no table");
    assert!(text_top(&doc(true, "Text", 12.0), 2) > empty + 5.0, "one with text keeps it");
    assert!(text_top(&doc(false, "", 12.0), 1) > plain + 5.0, "and one with no table before it");
}

#[test]
fn space_in_lines_follows_the_line_grid() {
    use doc4me_doc::section::{DocGrid, DocGridType};
    // One line of space before and after, on a 20 pt grid, puts text where 20 pt does, for a
    // paragraph going on from one with a hidden mark too.
    for hidden in [false, true] {
        let top = |lines: bool| {
            let mut d = Document::from_text("Alpha\nBeta\nGamma");
            d.last_section.doc_grid = Some(DocGrid { kind: DocGridType::Lines, line_pitch: 20.0, char_space: 0 });
            d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.hidden = hidden.then_some(true);
            let p = &mut d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props;
            if lines {
                (p.space_before_lines, p.space_after_lines) = (Some(1.0), Some(1.0));
            } else {
                (p.space_before, p.space_after) = (Some(20.0), Some(20.0));
            }
            text_top(&d, 2)
        };
        assert!((top(true) - top(false)).abs() < 0.01, "hidden={hidden}: {} in lines, {} in points", top(true), top(false));
    }
}

#[test]
fn every_line_of_a_row_taller_than_its_page_is_on_a_page() {
    // 2000 pt at least, with text for more than one page: no line runs off a page's foot.
    let mut d = Document::from_text("Filler");
    let mut t = Table::new(1, 1, 400.0);
    t.rows[0].props.height = Some(2000.0);
    t.rows[0].props.height_rule = doc4me_doc::props::HeightRule::AtLeast;
    let text = "Lines that go on over the page. ".repeat(160);
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(Paragraph::with_text(&text, Default::default()))];
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    let l = lay(&d);
    let (mut shown, mut total) = (0, 0);
    for page in &l.pages {
        for item in &page.items {
            let Placed::Lines { path, para, l0, l1, y, .. } = item else { continue };
            if path.0.len() < 2 {
                continue;
            }
            (shown, total) = (shown + l1 - l0, para.lines.len());
            let height: f32 = para.lines[*l0..*l1].iter().map(|line| line.height).sum();
            assert!(y + height <= 720.5, "lines {l0}..{l1} end at {}", y + height);
        }
    }
    assert_eq!(shown, total, "every line once");
}

/// A table narrow enough for the space beside a square drawing stands there, and the text after it
/// too, also when it goes on past the page's end; a wide one starts below the drawing.
#[test]
fn a_narrow_table_stands_beside_a_drawing() {
    use doc4me_doc::para::{Anchor, Float, Wrap, WrapText};
    let at = |table_w: f32, rows: usize, drawing_h: f32, side: WrapText| {
        let mut d = Document::from_text("Top\nafter");
        let float = Float { wrap: Wrap::Square, wrap_text: side, h_rel: Anchor::Margin, v_rel: Anchor::Margin, x: 0.0, y: 0.0, ..Default::default() };
        let start = d.start_of(StoryRef::Body);
        d.insert_object(&start, rect_shape(200.0, drawing_h, float), &Default::default()).unwrap();
        let mut t = Table::new(rows, 1, table_w);
        t.props.width = Some(table_w);
        t.props.fixed = true;
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let l = lay(&d);
        let body = l.pages[0].body;
        let cell = l.pages.iter().enumerate().find_map(|(n, p)| {
            p.items.iter().find_map(|i| if let Placed::Cell { rect, .. } = i { Some((n, rect.x - body.x, rect.y - body.y)) } else { None })
        });
        (cell.unwrap(), para_at(&l, &[2]).first().map(|p| (p.0 - body.x, p.1 - body.y)))
    };
    let ((page, x, y), after) = at(150.0, 1, 300.0, WrapText::BothSides);
    assert!(page == 0 && x >= 200.0 && y < 300.0, "beside: {page} {x} {y}");
    let after = after.unwrap();
    assert!(after.0 >= 200.0 && after.1 > y && after.1 < 300.0, "the text goes on beside it: {after:?}");
    let ((page, x, y), _) = at(400.0, 1, 300.0, WrapText::BothSides);
    assert!(page == 0 && x < 1.0 && y >= 300.0, "too wide: {page} {x} {y}");
    let ((_, x, y), _) = at(150.0, 1, 300.0, WrapText::Left);
    assert!(x < 1.0 && y >= 300.0, "nothing goes on its right: {x} {y}");
    let ((_, x, y), _) = at(150.0, 80, 300.0, WrapText::BothSides);
    assert!(x >= 200.0 && y < 300.0, "longer than the page: {x} {y}");
    // Its outer borders fit beside the drawing too, not only the columns.
    let room = lay(&Document::from_text("x")).pages[0].body.w;
    let mut beside = 0;
    for i in 0..60 {
        let w = room - 200.0 - 0.1 * i as f32;
        let ((_, x, y), _) = at(w, 1, 300.0, WrapText::BothSides);
        if y < 300.0 {
            beside += 1;
            assert!(x >= 200.2 && x + w <= room - 0.2, "{w}: {x} in {room}");
        }
    }
    assert!((1..60).contains(&beside), "{beside}");
}

/// An empty mark ending a section that runs into the footnote separator's place leaves the note
/// where it stands without the mark, above the bottom margin.
#[test]
fn a_footnote_stays_put_below_an_empty_section_mark_without_room() {
    use doc4me_doc::props::LineSpacing;
    let doc = |before: f32, mark: bool| {
        let mut d = Document::from_text(if mark { "Intro\nFill\nAAA\n\nCCC" } else { "Intro\nFill\nAAA\nCCC" });
        let s = &mut d.last_section;
        (s.page_w, s.page_h) = (595.3, 841.9);
        (s.margin_top, s.margin_bottom, s.margin_left, s.margin_right) = (56.7, 56.7, 56.7, 56.7);
        let styles = Arc::make_mut(&mut d.styles);
        styles.default_chr.size = Some(11.0);
        styles.default_para.space_after = Some(8.0);
        styles.default_para.line_spacing = Some(LineSpacing::Exactly(14.0));
        let fill = &mut d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props;
        (fill.space_before, fill.space_after) = (Some(before), Some(0.0));
        if mark {
            let section = Box::new(d.last_section.clone());
            d.para_mut(StoryRef::Body, &Path::top(3)).unwrap().section = Some(section);
        } else {
            d.para_mut(StoryRef::Body, &Path::top(3)).unwrap().props.page_break_before = Some(true);
        }
        let id = crate::tests::footnote(&mut d, &Pos::body(0, 5), "Note");
        (d, id)
    };
    let note = |before: f32, mark: bool| {
        let (d, id) = doc(before, mark);
        let l = lay(&d);
        let page = &l.pages[0];
        let y = page.items.iter().find_map(|i| match i {
            Placed::Lines { story: StoryRef::Part(s), y, .. } if *s == id => Some(*y),
            _ => None,
        });
        let mark_y = page.items.iter().find_map(|i| match i {
            Placed::Lines { story: StoryRef::Body, path, y, .. } if mark && path.0 == [3] => Some(*y),
            _ => None,
        });
        (y.unwrap(), mark_y, l.pages.len())
    };
    let mut without_room = 0;
    for before in 600..660 {
        let (with, mark_y, pages) = note(before as f32, true);
        let (plain, ..) = note(before as f32, false);
        assert!((with - plain).abs() < 0.01, "space before {before}: the note is at {with}, without the mark at {plain}");
        if mark_y.is_some_and(|y| y + 14.0 > with) {
            without_room += 1;
            assert_eq!(pages, 2, "the mark makes no page of its own");
        }
    }
    assert!(without_room > 0, "no step leaves the mark without room");
}

/// The box of a paragraph going on from the line of one whose mark is hidden starts below that
/// line, its side lines too.
#[test]
fn a_joined_paragraphs_side_borders_start_below_the_shared_line() {
    use doc4me_doc::props::{Border, Borders};
    let mut d = Document::from_text(&format!("Alpha\nOmega {}\nAfter", "zeta ".repeat(30)));
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.hidden = Some(true);
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.borders = Some(Borders::all(Border { space: 1.0, ..Border::single(1.5) }));
    let l = lay(&d);
    let items = &l.pages[0].items;
    let below = items
        .iter()
        .find_map(|i| match i {
            Placed::Lines { path, para, y, .. } if path.0 == [1] => Some(y + para.lines[1].top - para.lines[0].top),
            _ => None,
        })
        .unwrap();
    let tops: Vec<f32> = items.iter().filter_map(|i| if let Placed::Rule { y0, y1, .. } = i { Some(y0.min(*y1)) } else { None }).collect();
    assert_eq!(tops.len(), 3, "two sides and the bottom: {tops:?}");
    assert!(tops.iter().all(|y| *y >= below - 0.01), "{tops:?} above {below}");
}

#[test]
fn selection_bar_finds_the_line_beside_the_pointer() {
    // the left margin beside a line is Word's selection bar.
    let text = format!("{}\nShort.", "The quick brown fox jumps over the lazy dog. ".repeat(8));
    let mut d = Document::from_text(&text);
    d.insert_block(StoryRef::Body, &Path::top(2), doc4me_doc::Block::Table(Table::new(1, 1, 468.0))).unwrap();
    let l = lay(&d);
    let p = &l.pages[0];
    let c = l.caret(&Pos::body(0, 0)).unwrap();
    let first = l.selection_bar_at(0, 30.0, c.top + c.height / 2.0).unwrap();
    assert_eq!(first, Pos::body(0, 0));
    // The second line of the wrapped paragraph: its start, and its span is the whole line.
    let line2 = l.selection_bar_at(0, 30.0, c.top + c.height * 1.5).unwrap();
    assert_eq!(line2.path, Path::top(0));
    assert!(line2.off > 0);
    let (a, b, last) = l.line_span(&line2, 0).unwrap();
    assert_eq!(a, line2);
    assert!(b.off > a.off && !last);
    let (_, b, last) = l.line_span(&Pos::body(1, 0), 0).unwrap();
    assert_eq!(b.off, "Short.".len());
    assert!(last);
    // In the text column, the header area, off the page or beside a table: not the bar.
    assert_eq!(l.selection_bar_at(0, p.body.x + 5.0, c.top + 2.0), None);
    assert_eq!(l.selection_bar_at(0, 30.0, p.body.y - 10.0), None);
    assert_eq!(l.selection_bar_at(0, -5.0, c.top + 2.0), None);
    assert_eq!(l.selection_bar_at(0, f32::NAN, c.top), None);
    assert_eq!(l.selection_bar_at(9, 30.0, c.top), None);
    let cell = l.caret(&Pos { story: StoryRef::Body, path: Path(vec![2, 0, 0, 0]), off: 0 }).unwrap();
    assert_eq!(l.selection_bar_at(0, 30.0, cell.top + cell.height / 2.0), None);
    // Dragging takes the nearest top-level line at any height.
    assert_eq!(l.body_line_at(0, -100.0), Some(Pos::body(0, 0)));
}

#[test]
fn selection_bar_of_a_right_to_left_paragraph_is_in_the_right_margin() {
    // Paragraph 0 reads left to right, paragraph 1 right to left, paragraph 2 left to right.
    let mut d = Document::from_text("Left one\n\u{5e9}\u{5dc}\u{5d5}\u{5dd} \u{5e9}\u{5dc}\u{5d5}\u{5dd}\nLeft two");
    let at = Pos::body(1, 0);
    d.format_paragraphs(&at, &at, &|p: &mut ParaProps| p.bidi = Some(true)).unwrap();
    let l = lay(&d);
    let p = &l.pages[0];
    let mid = |i: usize| {
        let c = l.caret(&Pos::body(i, 0)).unwrap();
        c.top + c.height / 2.0
    };
    let (left_x, right_x) = (p.body.x / 2.0, (p.body.right() + p.w) / 2.0);
    // The right-to-left paragraph: the bar is on the right, not the left.
    assert_eq!(l.selection_bar_at(0, right_x, mid(1)).map(|q| q.path), Some(Path::top(1)));
    assert_eq!(l.selection_bar_at(0, left_x, mid(1)), None);
    // Left-to-right neighbours keep the left margin only (each line uses its own side).
    assert_eq!(l.selection_bar_at(0, left_x, mid(0)), Some(Pos::body(0, 0)));
    assert_eq!(l.selection_bar_at(0, right_x, mid(0)), None);
    assert_eq!(l.selection_bar_at(0, left_x, mid(2)), Some(Pos::body(2, 0)));
    assert_eq!(l.selection_bar_at(0, right_x, mid(2)), None);
    // Not in the text column, off the page, or hostile numbers.
    assert_eq!(l.selection_bar_at(0, p.body.right() - 5.0, mid(1)), None);
    assert_eq!(l.selection_bar_at(0, p.w + 5.0, mid(1)), None);
    assert_eq!(l.selection_bar_at(0, f32::INFINITY, mid(1)), None);
    // The line span is the whole line, as for the left bar.
    let q = l.selection_bar_at(0, right_x, mid(1)).unwrap();
    assert!(l.line_span(&q, 0).is_some());
}
