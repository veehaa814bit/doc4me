//! Rules for section marks, keep with next, notes, pictures and turned text checked against the
//! behaviour of WordCraft (MIT OR Apache-2.0), whose tests these are adapted from. What they say
//! was measured in Word is WordCraft's measurement.

use super::tests::{footnote, lay, line_spans, note_pieces, page_float, para_at, para_boxes, picture, rect_shape, shapes};
use super::*;
use doc4me_doc::props::{Align, Border, Borders, ParaProps};
use doc4me_doc::{Pos, Table};

/// Puts the document's paragraphs in a table cell: their paths become `[0, 0, 0, i]`.
fn in_cell(d: &mut Document) {
    let mut table = Table::new(1, 1, 400.0);
    table.rows[0].cells[0].blocks = std::mem::take(&mut d.body);
    d.body = vec![Arc::new(doc4me_doc::Block::Table(table))];
}

/// A paragraph's lines (tops) beside column-wide rectangles `(y, h, w)` of `wrap`, in compatibility
/// mode 15 with `spacing` for the paragraph.
fn tops_around(wrap: doc4me_doc::para::Wrap, spacing: doc4me_doc::props::LineSpacing, rects: &[(f32, f32, f32)]) -> Vec<f32> {
    use doc4me_doc::para::{Float, ShapeKind};
    let mut d = Document::from_text(&"Words flow around the shape here. ".repeat(400));
    for &(y, h, w) in rects.iter().rev() {
        let float =
            Float { wrap, y, h_rel: doc4me_doc::para::Anchor::Column, v_rel: doc4me_doc::para::Anchor::Paragraph, dist: 9.0, ..Default::default() };
        let shape = InlineObject::Shape {
            kind: ShapeKind::Rectangle,
            w,
            h,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float,
            story: None,
            effects: Default::default(),
            freeform: None,
            extra: Default::default(),
        };
        d.insert_object(&Pos::body(0, 0), shape, &Default::default()).unwrap();
    }
    Arc::make_mut(&mut d.styles).default_chr.font = Some("Source Sans 3".into());
    Arc::make_mut(&mut d.styles).default_para.line_spacing = Some(spacing);
    d.settings.compat_mode = 15;
    line_spans(&lay(&d)).iter().map(|l| l.0).collect()
}

/// Paragraphs of style `SpacingA` (exactly 24 pt lines), each `(space before, space after,
/// contextual spacing, section it closes, lines)`, then laid out: each one's first piece's (page,
/// x, top, bottom).
fn spaced_section_boxes(paras: &[(f32, f32, bool, Option<doc4me_doc::section::SectionProps>, usize)]) -> (DocLayout, Vec<(usize, f32, f32, f32)>) {
    use doc4me_doc::props::LineSpacing;
    let mut d = Document::new();
    Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: "SpacingA".into(), name: "SpacingA".into(), ..Default::default() });
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    d.body = paras
        .iter()
        .enumerate()
        .map(|(i, (before, after, contextual, section, lines))| {
            let text = vec![format!("Probe {i}"); *lines].join("\n");
            let mut p = doc4me_doc::Paragraph::with_text(&text, chr.clone());
            p.props = ParaProps {
                style: Some("SpacingA".into()),
                space_before: Some(*before),
                space_after: Some(*after),
                contextual_spacing: Some(*contextual),
                line_spacing: Some(LineSpacing::Exactly(24.0)),
                // (Columns split where they are full, not where widow control puts the split.)
                widow_control: Some(false),
                ..Default::default()
            };
            p.section = section.clone().map(Box::new);
            doc4me_doc::para_block(p)
        })
        .collect();
    d.last_section.start = doc4me_doc::section::SectionStart::Continuous;
    let l = lay(&d);
    let boxes = para_boxes(&l);
    (l, boxes)
}

/// The vertical rules on page `p`: (x, top, bottom).
fn vertical_rules(l: &DocLayout, p: usize) -> Vec<(f32, f32, f32)> {
    l.pages[p]
        .items
        .iter()
        .filter_map(|i| if let Placed::Rule { x0, x1, y0, y1, .. } = i { (x0 == x1).then_some((*x0, *y0, *y1)) } else { None })
        .collect()
}

/// [`a_word_after_a_run_of_spaces_overruns_with_the_whole_run`] for `word` six times, a run of
/// `run` spaces, then more of `word`.
fn overruns_with_the_whole_run(word: &str, run: usize) {
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    let para = |text: &str, align: Align, right: f32| {
        let mut d = Document::new();
        d.settings.compat_mode = 15;
        let mut p = doc4me_doc::Paragraph::with_text(text, chr.clone());
        p.props = ParaProps { align: Some(align), indent_right: Some(right), ..Default::default() };
        d.body = vec![doc4me_doc::para_block(p)];
        d
    };
    let first = |d: &Document| {
        let l = lay(d);
        let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None }).unwrap();
        let line = &para.lines[0];
        let text = &d.para(StoryRef::Body, &Path::top(0)).unwrap().text[line.start..line.stop];
        text.split(|c: char| c.is_whitespace() || c == doc4me_doc::para::OBJ).filter(|w| !w.is_empty()).count()
    };
    let n = 6;
    let probe = para(&format!("{word} {word}"), Align::Left, 0.0);
    let l = lay(&probe);
    let pl = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None }).unwrap();
    let w = pl.x_of(0, word.len()).unwrap() - pl.x_of(0, 0).unwrap();
    let sw = pl.x_of(0, word.len() + 1).unwrap() - pl.x_of(0, word.len()).unwrap();
    let spaces = (n - 1 + run) as f32 * sw;
    let room = (0.25 * spaces).min(0.355 * (w + run as f32 * sw));
    if run >= 6 {
        assert!(room > 0.355 * (w + sw) + 0.5, "{word} after {run}: the run must allow more than one space would: {room:.2}");
    }
    let text = format!("{}{}{}", vec![word; n].join(" "), " ".repeat(run), vec![word; 20].join(" "));
    let full = probe.last_section.text_width();
    let width = |overrun: f32| (n + 1) as f32 * w + spaces - overrun;
    // Before the run's last space: counting from the bookmark would leave one space.
    let mid_run = vec![word; n].join(" ").len() + run - 1;
    for marked in [false, true] {
        for (overrun, words) in [(room - 0.1, n + 1), (room + 0.1, n)] {
            let mut d = para(&text, Align::Justify, full - width(overrun));
            if marked {
                d.insert_object(&Pos::body(0, mid_run), InlineObject::BookmarkStart { name: "mid".into() }, &Default::default()).unwrap();
            }
            assert_eq!(first(&d), words, "{word} after {run}, bookmark in the run {marked}: overrun {overrun:.2} of {room:.2} allowed");
        }
    }
    for align in [Align::Left, Align::Distribute] {
        assert_eq!(first(&para(&text, align, full - width(0.1))), n, "{word} after {run}: {align:?} text never shrinks");
    }
}

#[test]
fn a_centred_float_in_a_cell_is_not_pushed_above_its_anchor_line() {
    use doc4me_doc::para::{Anchor, Float, FloatAlign, Wrap};
    for align in [FloatAlign::Center, FloatAlign::End] {
        let mut d = Document::from_text("Before.");
        let mut t = Table::new(1, 1, 468.0);
        let mut cp = doc4me_doc::Paragraph::with_text("cell", Default::default());
        let f = Float { wrap: Wrap::Square, h_rel: Anchor::Column, v_rel: Anchor::Margin, v_align: Some(align), ..Default::default() };
        cp.insert_object(0, rect_shape(100.0, 200.0, f), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(cp)];
        d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let c = shapes(&l.pages[0].items);
        assert_eq!(c.len(), 1, "cell float drawn");
        // The first line sits at the top margin (72 pt); the table is below the "Before." line.
        assert!(c[0].y >= 72.0 + 10.0, "{align:?}: float not above the anchor line: {:?}", c[0]);
    }
}

/// An empty mark closing a continuous section, with 10 pt after the paragraph above it and 12 pt
/// before the one below (all one contextual style unless told otherwise): the space after drops
/// once, at the mark, and never comes off the space before as well; a hidden mark is no paragraph
/// at all, whatever its style.
#[test]
fn a_closing_mark_settles_the_space_above_it_once() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    let gap = |mark_style: &str, hidden: bool, below_contextual: bool| {
        let mut d = Document::new();
        for id in ["SpacingA", "SpacingB"] {
            Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: id.into(), name: id.into(), ..Default::default() });
        }
        let para = |text: &str, style: &str, contextual: bool| {
            let mut p = doc4me_doc::Paragraph::with_text(text, Default::default());
            p.props = ParaProps {
                style: Some(style.into()),
                space_before: Some(12.0),
                space_after: Some(10.0),
                contextual_spacing: Some(contextual),
                line_spacing: Some(doc4me_doc::props::LineSpacing::Exactly(24.0)),
                ..Default::default()
            };
            p
        };
        let mut mark = para("", mark_style, true);
        mark.mark.hidden = Some(hidden);
        mark.section = Some(Box::new(SectionProps::default()));
        d.body =
            [para("Above", "SpacingA", true), mark, para("Below", "SpacingA", below_contextual)].into_iter().map(doc4me_doc::para_block).collect();
        d.last_section.start = SectionStart::Continuous;
        let l = lay(&d);
        let top = |i: usize| l.caret(&Pos::body(i, 0)).unwrap().top;
        top(2) - top(0) - 24.0
    };
    for (style, hidden, below_contextual, expected) in
        [("SpacingA", false, true, 0.0), ("SpacingA", false, false, 12.0), ("SpacingA", true, true, 0.0), ("SpacingB", true, true, 0.0)]
    {
        let g = gap(style, hidden, below_contextual);
        assert!((g - expected).abs() < 0.01, "{style}, hidden={hidden}, below contextual={below_contextual}: gap {g}, expected {expected}");
    }
}

/// A floating object's anchor takes no room on a line: an inline picture a little wider than the
/// line, after an anchor, stays on the first line as the line's first item, instead of leaving
/// the anchor an empty line of its own above it (Word).
#[test]
fn a_float_anchor_does_not_push_a_wide_picture_to_a_second_line() {
    let lines_of = |with_anchor: bool| {
        let mut d = Document::from_text("");
        let mut at = Pos::body(0, 0);
        if with_anchor {
            at = d.insert_object(&at, rect_shape(50.0, 30.0, page_float(300.0, 300.0)), &Default::default()).unwrap();
        }
        // 480 pt wide on a 468 pt line.
        d.insert_object(&at, picture(480.0, 100.0, doc4me_doc::para::Float::default()), &Default::default()).unwrap();
        let l = lay(&d);
        para_at(&l, &[0])[0].2
    };
    assert_eq!(lines_of(false), 1);
    assert_eq!(lines_of(true), 1, "the anchor gets no line of its own");
}

/// A hidden empty paragraph first in a continuous section is no paragraph at all: the space after
/// above it stays under another style, and the section's columns start together below it.
#[test]
fn a_hidden_empty_paragraph_at_a_continuous_section_top_leaves_its_columns_level() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    let mut d = Document::new();
    for id in ["SpacingA", "SpacingB"] {
        Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: id.into(), name: id.into(), ..Default::default() });
    }
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    let props = ParaProps {
        style: Some("SpacingA".into()),
        space_before: Some(0.0),
        space_after: Some(10.0),
        contextual_spacing: Some(true),
        line_spacing: Some(LineSpacing::Exactly(24.0)),
        widow_control: Some(false),
        ..Default::default()
    };
    let mut two = SectionProps { start: SectionStart::Continuous, ..Default::default() };
    two.columns.count = 2;
    let mut a = doc4me_doc::Paragraph::with_text("Above", chr.clone());
    a.props = props.clone();
    a.section = Some(Box::new(SectionProps::default()));
    let mut hidden = doc4me_doc::Paragraph::with_text("", chr.clone());
    hidden.props = props.clone();
    hidden.mark.hidden = Some(true);
    let mut b = doc4me_doc::Paragraph::with_text("One\nTwo\nThree\nFour", chr.clone());
    b.props = ParaProps { style: Some("SpacingB".into()), space_after: Some(0.0), ..props.clone() };
    b.section = Some(Box::new(two));
    let mut c = doc4me_doc::Paragraph::with_text("After", chr);
    c.props = props;
    d.body = [a, hidden, b, c].into_iter().map(doc4me_doc::para_block).collect();
    d.last_section.start = SectionStart::Continuous;
    let l = lay(&d);
    let boxes = para_boxes(&l);
    let pieces: Vec<(f32, f32)> = l.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Placed::Lines { story: StoryRef::Body, path, x, y, .. } if path.0[..] == [2] => Some((*x, *y)),
            _ => None,
        })
        .collect();
    let [(x0, y0), (x1, y1)] = pieces[..] else { panic!("the paragraph in two columns: {pieces:?}") };
    assert!(x1 > x0 + 100.0 && (y1 - y0).abs() < 0.01, "both columns from one top: {pieces:?}");
    assert!((y0 - boxes[0].3 - 10.0).abs() < 0.01, "the space after above kept under another style: {pieces:?} {boxes:?}");
}

/// A numbered paragraph opening with a page break has its label on the line after the break:
/// a picture there keeps the descent below it under at-least spacing, as beside text.
#[test]
fn a_labelled_picture_line_after_an_opening_page_break_keeps_its_descent() {
    use doc4me_doc::props::LineSpacing;
    let mut d = Document::from_text("Before\n\u{000C}");
    let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    p.props.line_spacing = Some(LineSpacing::AtLeast(12.0));
    p.props.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
    let at = p.len();
    p.insert_object(at, picture(60.0, 30.0, Default::default()), &Default::default()).unwrap();
    let l = lay(&d);
    let para = l
        .pages
        .iter()
        .flat_map(|pg| pg.items.iter())
        .filter_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None })
        .find(|para| para.lines.len() == 2)
        .unwrap();
    let desc = para.styles[0].descent;
    assert!((para.lines[1].height - (30.0 + desc)).abs() < 0.01, "picture line under the label: {} (want {})", para.lines[1].height, 30.0 + desc);
}

/// At-least spacing off the document grid: a line of only pictures without a list label is as
/// tall as the largest of their extent, the font's height and the spacing, the paragraph mark's
/// descent not added below them; beside text (or a label) the text's descent is. Word for
/// Mac 16.114.4, Georgia 11 pt at least 12 pt: an 80 pt picture alone in its paragraph moves the
/// next line down 80 pt, not 80 pt plus the font's 2.4 pt descent (`cargo xtask word-compare`,
/// probe `picture-atleast-12`).
#[test]
fn a_line_of_only_pictures_takes_no_descent_at_least_spaced() {
    use doc4me_doc::props::LineSpacing;
    let line_of = |lead: &str, least: f32| {
        let mut d = Document::from_text(lead);
        if let Some(doc4me_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
            p.props.line_spacing = Some(LineSpacing::AtLeast(least));
            let at = p.len();
            p.insert_object(at, picture(60.0, 30.0, Default::default()), &Default::default()).unwrap();
        }
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        (para.lines[0].height, para.lines[0].baseline - para.lines[0].top, para.styles[0].descent)
    };
    for lead in ["", "    "] {
        let (h, base, _) = line_of(lead, 12.0);
        assert!((h - 30.0).abs() < 0.01 && (base - 30.0).abs() < 0.01, "{lead:?}: line {h}, baseline {base}");
        // Spacing taller than the picture: the line takes it, the picture on its bottom.
        let (h, base, _) = line_of(lead, 50.0);
        assert!((h - 50.0).abs() < 0.01 && (base - 50.0).abs() < 0.01, "{lead:?} at least 50: line {h}, baseline {base}");
    }
    let (h, base, desc) = line_of("Text ", 12.0);
    assert!((h - (30.0 + desc)).abs() < 0.01 && (base - 30.0).abs() < 0.01, "with text: line {h}, baseline {base}");
    // Lowered 25 pt, the picture reaches 5 above the baseline and 25 below: 30 pt in all, the
    // font's height (ascent plus its own descent) only a floor.
    let mut d = Document::from_text("");
    if let Some(doc4me_doc::Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
        p.props.line_spacing = Some(LineSpacing::AtLeast(12.0));
        let props = doc4me_doc::CharProps { position: Some(-25.0), ..Default::default() };
        p.insert_object(0, picture(60.0, 30.0, Default::default()), &props).unwrap();
    }
    let l = lay(&d);
    let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
    assert!((para.lines[0].height - 30.0).abs() < 0.01, "lowered 25 pt: line {}", para.lines[0].height);
}

#[test]
fn a_list_item_that_shows_nothing_reports_no_missing_font() {
    // Its number is shaped in its mark's font before the paragraph turns out to show nothing
    //: that font isn't shown in another, so it isn't missing from what's drawn.
    let mut d = Document::from_text("Alpha\n\nBeta");
    let id = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    d.format_paragraphs(&Pos::body(0, 0), &Pos::body(2, 4), &|p| {
        p.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
    })
    .unwrap();
    let mark = &mut d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark;
    mark.font = Some("Wordcraft Gone Number Face".into());
    let missing = |d: &Document| layout(d, &mut LayoutCache::new(), &LayoutOptions::default()).substituted_fonts();
    let shown = missing(&d);
    assert!(shown.iter().any(|(f, _)| f == "Wordcraft Gone Number Face"), "a shown number counts: {shown:?}");
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark.hidden = Some(true);
    let gone = missing(&d);
    assert!(!gone.iter().any(|(f, _)| f == "Wordcraft Gone Number Face"), "{gone:?}");
}

/// A picture in front of the text counts in a cell's vertical alignment as one behind it
/// does, in a cell merged down two rows too. Measured in Word: a 37.15 pt picture 2.95 pt
/// above its paragraph, alone in a centred cell 41.05 pt tall, sits inside the cell, its top about
/// 1 pt below the cell's (the picture's extent below the line is centred, so its top is
/// (41.05 − 34.2) / 2 − 2.95 = 0.475 pt down); Doc4Me centred the line alone and the picture
/// ran 9.6 pt over the next row.
#[test]
fn a_picture_in_front_of_the_text_counts_in_a_merged_cell_s_vertical_alignment() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    use doc4me_doc::props::{HeightRule, VAlign, VMerge};
    let top = |wrap: Wrap| {
        let mut d = Document::new();
        let mut t = Table::new(2, 1, 109.35);
        for (row, h) in t.rows.iter_mut().zip([34.15, 6.9]) {
            row.props.height = Some(h);
            row.props.height_rule = HeightRule::Exact;
        }
        for (ri, row) in t.rows.iter_mut().enumerate() {
            let cell = &mut row.cells[0];
            cell.props.valign = Some(VAlign::Center);
            cell.props.margins = Some([0.0; 4]);
            cell.props.vmerge = if ri == 0 { VMerge::Restart } else { VMerge::Continue };
            let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            if ri == 0 {
                let float = Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 30.2, y: -2.95, ..Default::default() };
                p.insert_object(0, picture(34.05, 37.15, float), &Default::default()).unwrap();
            }
            cell.blocks = vec![doc4me_doc::para_block(p)];
        }
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let frames: Vec<_> =
            l.pages[0].items.iter().filter_map(|item| if let Placed::Object { rect, .. } = item { Some(*rect) } else { None }).collect();
        let [frame] = frames[..] else { panic!("{frames:?}") };
        frame.y
    };
    // The table starts at the 72 pt top margin; the merged cell runs to 72 + 41.05.
    for wrap in [Wrap::InFrontOfText, Wrap::BehindText] {
        let y = top(wrap);
        assert!((y - 72.475).abs() < 0.5, "{wrap:?}: the picture's top at {y}, not 72.475 (give or take the table's border)");
        assert!(y + 37.15 <= 72.0 + 41.05 + 0.01, "{wrap:?}: inside the merged cell");
    }
}

/// Empty marks closing continuous sections one after another each keep their line while it
/// fits; only one right after text is quiet. Past the page's bottom they stay there, so the text
/// after the run starts the next page. Measured in Word: "Start", N such marks, "End":
/// 10 put "End" about 9 cm down page 1; 50, 100 and 200 all put it on page 2's first line.
#[test]
fn a_run_of_empty_continuous_section_marks_keeps_a_line_each() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    let tops_sized = |marks: usize, size: Option<f32>| {
        let mut d = Document::from_text(&format!("Start\n{}End", "\n".repeat(marks)));
        for i in 1..=marks {
            let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
            p.section = Some(Box::new(SectionProps { start: SectionStart::Continuous, ..Default::default() }));
            p.mark.size = size;
        }
        d.last_section.start = SectionStart::Continuous;
        let l = lay(&d);
        let (start, end) = (l.caret(&Pos::body(0, 0)).unwrap(), l.caret(&Pos::body(marks + 1, 0)).unwrap());
        (end.page, end.top - start.top)
    };
    let tops = |marks: usize| tops_sized(marks, None);
    let (_, one) = tops(1);
    let (_, three) = tops(3);
    let line = three - one;
    assert!(line > 0.0, "marks after the first take room: one {one}, three {three}");
    let (_, five) = tops(5);
    assert!((five - three - line).abs() < 0.15, "a line per extra mark: three {three}, five {five}");
    let (fifty, two_hundred) = (tops(50), tops(200));
    assert_eq!(fifty.0, 1, "50 marks fill page 1, End starts page 2: {fifty:?}, line {line}");
    assert!((fifty.1 - two_hundred.1).abs() < 0.01 && two_hundred.0 == 1, "more marks stay on page 1: {fifty:?} {two_hundred:?}");
    // Large marks too: the run ends at the bottom, so a smaller line after it still starts page 2.
    let big = tops_sized(100, Some(24.0));
    assert!(big.0 == 1 && (big.1 - fifty.1).abs() < 0.01, "24 pt marks: {big:?}, small: {fifty:?}");
}

/// The probe is skipped inside a text box: the box's own layout decides its size, so turned text
/// there keeps its unwrapped length even when the lines at the minimum height would fit across
/// the cell (which is exactly when a body table would take the minimum as the length).
#[test]
fn a_text_box_skips_the_min_height_probe_for_turned_text() {
    use doc4me_doc::props::HeightRule;
    let mut d = Document::from_text("Before\nafter");
    let mut t = Table::new(1, 2, 468.0);
    t.props.style = None;
    t.rows[0].props.height = Some(80.0);
    t.rows[0].props.height_rule = HeightRule::AtLeast;
    t.rows[0].cells[1].props.text_direction = TextDirection::Down;
    t.rows[0].cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text(&"word ".repeat(12), Default::default()))];
    let id = d.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::Block::Table(t).into()]);
    let shape = InlineObject::Shape {
        kind: doc4me_doc::para::ShapeKind::TextBox,
        w: 468.0,
        h: 400.0,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Default::default(),
        story: Some(id),
        effects: Default::default(),
        freeform: None,
        extra: Default::default(),
    };
    let off = d.para(StoryRef::Body, &Path::top(0)).map_or(0, |p| p.len());
    d.insert_object(&Pos::body(0, off), shape, &Default::default()).unwrap();
    let l = lay(&d);
    let it = l.pages[0]
        .items
        .iter()
        .find(|it| matches!(it, Placed::Lines { story: StoryRef::Part(s), path, .. } if *s == id && path.0 == [0, 0, 1, 0]))
        .unwrap();
    let lines = if let Placed::Lines { l0, l1, .. } = it { l1 - l0 } else { 0 };
    assert_eq!(lines, 1, "the text box skips the probe: the text keeps its unwrapped length");
    let b = it.turned_bounds().unwrap();
    assert!(b.h > 80.0, "and so it runs on past the minimum height: {b:?}");
}

/// Measured in Word for Windows (compatibility mode 15, a word after a run of 1, 3, 6 or 12
/// spaces, Latin and Thai): the word may overrun the line by a quarter of the line's spaces,
/// capped at 0.355 of its width with the whole run before it, not one space (a run typed to push
/// the text along, as letters often are). Each run length is checked 0.1 pt inside and outside
/// that room, and Thai text after a run of 12. A bookmark inside the run doesn't cut it short.
/// Left-aligned and distributed lines never shrink: the DOCX reader maps `thaiDistribute`, which
/// Word never shrinks, to distributed until tells the two apart.
#[test]
fn a_word_after_a_run_of_spaces_overruns_with_the_whole_run() {
    for (word, run) in [("nn", 1), ("nn", 3), ("nn", 6), ("nn", 12), ("\u{0E01}\u{0E01}", 12)] {
        overruns_with_the_whole_run(word, run);
    }
}

/// On a justified line of many spaces a word may overrun it by less of its width than on one of
/// few: Word for Mac 16.114.4, Georgia 11 pt, "the" after 50 one-letter words fits up to 0.3388
/// of its width with the space before it, after 13 four-letter words up to 0.349.
#[test]
fn a_word_overruns_a_justified_line_of_many_spaces_by_less() {
    let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
    let para = |text: &str, align: Align, right: f32| {
        let mut d = Document::new();
        d.settings.compat_mode = 15;
        let mut p = doc4me_doc::Paragraph::with_text(text, chr.clone());
        p.props = ParaProps { align: Some(align), indent_right: Some(right), ..Default::default() };
        d.body = vec![doc4me_doc::para_block(p)];
        d
    };
    let first = |d: &Document| {
        let l = lay(d);
        let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None }).unwrap();
        let line = &para.lines[0];
        d.para(StoryRef::Body, &Path::top(0)).unwrap().text[line.start..line.stop].split_whitespace().count()
    };
    // Widths of "a", "the" and a space, from a left-aligned line.
    let probe = para("a the", Align::Left, 0.0);
    let l = lay(&probe);
    let pl = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para) } else { None }).unwrap();
    let a = pl.x_of(0, 1).unwrap() - pl.x_of(0, 0).unwrap();
    let sw = pl.x_of(0, 2).unwrap() - pl.x_of(0, 1).unwrap();
    let the = pl.x_of(0, 5).unwrap() - pl.x_of(0, 2).unwrap();
    let n = 48;
    // n words "a", then "the": n spaces in all, the one before "the" included.
    let natural = n as f32 * a + n as f32 * sw + the;
    let full = probe.last_section.text_width();
    let text = format!("{} the {}", vec!["a"; n].join(" "), vec!["tail"; 30].join(" "));
    let share = 0.3337 + 0.215 / n as f32;
    assert!(share < 0.34 && n as f32 * sw * 0.25 > 0.36 * (the + sw), "the word, not the spaces, sets the limit");
    // 0.345 of the word overruns by more than Word allows here (0.338), less than the old 0.355.
    for (overrun, words) in [((share - 0.004) * (the + sw), n + 1), (0.345 * (the + sw), n)] {
        let d = para(&text, Align::Justify, full - (natural - overrun));
        assert_eq!(first(&d), words, "overrun {overrun:.2} of the word's {:.2}", the + sw);
    }
}

/// An empty list item closing a continuous section under plain text is the list item above the
/// next one: the automatic space before it drops, as between any two items.
#[test]
fn an_empty_list_mark_under_plain_text_is_the_item_above_the_next_one() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    let mut d = Document::new();
    let list = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
    let plain = ParaProps { space_before: Some(0.0), space_after: Some(0.0), ..Default::default() };
    let item = ParaProps {
        numbering: Some(doc4me_doc::props::NumRef { num: list, level: 0 }),
        space_before_auto: Some(true),
        space_after_auto: Some(true),
        ..Default::default()
    };
    let para = |text: &str, props: &ParaProps| {
        let mut p = doc4me_doc::Paragraph::with_text(text, Default::default());
        p.props = props.clone();
        p
    };
    let mut mark = para("", &item);
    mark.section = Some(Box::new(SectionProps::default()));
    d.body = [para("One", &plain), para("Two", &plain), mark, para("Item", &item)].into_iter().map(doc4me_doc::para_block).collect();
    d.last_section.start = SectionStart::Continuous;
    let l = lay(&d);
    let top = |i: usize| l.caret(&Pos::body(i, 0)).unwrap().top;
    let line = top(1) - top(0);
    assert!((top(3) - top(1) - line).abs() < 0.01, "the item right below the text: {} vs one line {line}", top(3) - top(1));
}

/// Word and Adobe: a behind-text frame participates in a cell's vertical alignment,
/// even when its anchor paragraph has no inline picture (synthetic two-cell probe).
#[test]
fn cell_frame_centres_empty() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    use doc4me_doc::props::{HeightRule, VAlign};
    let mut d = Document::new();
    let mut t = Table::new(1, 2, 468.0);
    t.rows[0].props.height = Some(182.5);
    t.rows[0].props.height_rule = HeightRule::Exact;
    for (ci, cell) in t.rows[0].cells.iter_mut().enumerate() {
        cell.props.valign = Some(VAlign::Center);
        cell.props.margins = Some([0.0; 4]);
        let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let float = Float { wrap: Wrap::BehindText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, y: -12.75, ..Default::default() };
        p.insert_object(0, picture(231.0, 180.75, float), &Default::default()).unwrap();
        if ci == 0 {
            p.insert_object(p.text.len(), picture(207.0, 155.25, Default::default()), &Default::default()).unwrap();
        }
        cell.blocks = vec![doc4me_doc::para_block(p)];
    }
    d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let frames: Vec<_> = l.pages[0]
        .items
        .iter()
        .filter_map(|item| if let Placed::Object { rect, wrap: Wrap::BehindText, .. } = item { Some(rect) } else { None })
        .collect();
    assert_eq!(frames.len(), 2);
    assert!((frames[0].y - frames[1].y).abs() < 0.01, "frames must align: {frames:?}");
    assert!((frames[0].y - 66.5).abs() < 0.5, "Word frame top: {frames:?}");
}

/// The paragraph closing a section before a continuous one drops its own space after above a
/// same-style paragraph when it asks for contextual spacing (docxide-pdf
/// `continuous-context-after-same1-ctx1`), and the new section's columns and the line between
/// them start that much higher; under a section whose last column is shorter than another, the
/// next section's text stays below the tallest one, whatever the spacing.
#[test]
fn contextual_space_after_comes_off_at_a_continuous_section_top() {
    use doc4me_doc::section::SectionProps;
    let mut two = SectionProps { start: doc4me_doc::section::SectionStart::Continuous, ..Default::default() };
    two.columns.count = 2;
    two.columns.separator = true;
    // Its own space after drops: the next line right below.
    let (_, boxes) = spaced_section_boxes(&[(0.0, 12.0, true, Some(SectionProps::default()), 1), (0.0, 0.0, false, None, 1)]);
    assert!((boxes[1].2 - boxes[0].3).abs() < 0.01, "no gap: {boxes:?}");

    // The next section in two columns with a line between: the line starts with its text.
    let (l, boxes) = spaced_section_boxes(&[
        (0.0, 12.0, true, Some(SectionProps::default()), 1),
        (0.0, 0.0, false, None, 1),
        (0.0, 0.0, false, None, 1),
        (0.0, 0.0, false, Some(two.clone()), 1),
        (0.0, 0.0, false, None, 1),
    ]);
    assert!((boxes[1].2 - boxes[0].3).abs() < 0.01, "no gap above the columns: {boxes:?}");
    let rules = vertical_rules(&l, 0);
    let [(_, top, _)] = rules[..] else { panic!("one line between the columns: {rules:?}") };
    assert!((top - boxes[1].2).abs() < 0.01, "the line from the columns' text, {top}: {boxes:?}");

    // A four-line paragraph balanced in two columns under a closing paragraph whose contextual
    // space after came off: two lines in each, the columns as high as the top they start at says.
    let (l, boxes) = spaced_section_boxes(&[
        (0.0, 24.0, true, Some(SectionProps::default()), 1),
        (0.0, 0.0, false, Some(two.clone()), 4),
        (0.0, 0.0, false, None, 1),
    ]);
    let pieces: Vec<(f32, f32, usize)> = l.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Placed::Lines { path, x, y, l0, l1, .. } if path.0[..] == [1] => Some((*x, *y, l1 - l0)),
            _ => None,
        })
        .collect();
    let [(x0, y0, 2), (x1, y1, 2)] = pieces[..] else { panic!("two lines in each column: {pieces:?}") };
    assert!(x1 > x0 + 100.0 && (y0 - boxes[0].3).abs() < 0.01 && (y1 - y0).abs() < 0.01, "both from the new top: {pieces:?} {boxes:?}");

    // Three lines balanced in two columns, the last (shorter) one closing with contextual space
    // after, as long as or shorter than the gap to the tallest column's bottom: the next same-style
    // paragraph doesn't go up into the first column's last line.
    for after in [10.0, 24.0] {
        let (_, boxes) = spaced_section_boxes(&[
            (0.0, 0.0, false, None, 1),
            (0.0, 0.0, false, None, 1),
            (0.0, after, true, Some(two.clone()), 1),
            (0.0, 0.0, true, None, 1),
        ]);
        let tallest = boxes[..3].iter().map(|b| b.3).fold(0.0f32, f32::max);
        assert!(boxes[2].3 + 0.01 < tallest, "after {after}: the last column is the shorter one: {boxes:?}");
        assert!(boxes[3].2 + 0.01 >= tallest, "after {after}: below the tallest column: {boxes:?}");
    }
}

/// Contextual spacing reaches across a continuous section break: the first paragraph of a section
/// starting mid-page drops its space before under a paragraph of its style, as in Word (docxide-pdf
/// `continuous-context-frame0-same1-ctx1`; it kept its 12 pt), and keeps it under another style or
/// without contextual spacing. An empty mark closing the section takes no room but is still the
/// paragraph above (as the framed empty marks of `continuous-context-frame1-same{0,1}-ctx1` are).
#[test]
fn contextual_spacing_applies_across_a_continuous_section_break() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    let gap = |contextual: bool, different_style: bool, empty_mark: bool| {
        let mut d = Document::new();
        for id in ["SpacingA", "SpacingB"] {
            Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: id.into(), name: id.into(), ..Default::default() });
        }
        let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
        let props = ParaProps {
            style: Some("SpacingA".into()),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(LineSpacing::Exactly(24.0)),
            ..Default::default()
        };
        let mut a = doc4me_doc::Paragraph::with_text("Alpha probe", chr.clone());
        a.props = props.clone();
        let mut b = doc4me_doc::Paragraph::with_text("Beta probe", chr.clone());
        b.props = ParaProps { space_before: Some(12.0), contextual_spacing: Some(contextual), ..props.clone() };
        // The paragraph closing the section has `b`'s style unless `different_style`.
        let closing_style = Some(if different_style { "SpacingB" } else { "SpacingA" }.to_string());
        d.body = if empty_mark {
            let mut mark = doc4me_doc::Paragraph::with_text("", chr);
            mark.props = ParaProps { style: closing_style, ..props };
            mark.section = Some(Box::new(SectionProps::default()));
            vec![doc4me_doc::para_block(a), doc4me_doc::para_block(mark), doc4me_doc::para_block(b)]
        } else {
            a.props.style = closing_style;
            a.section = Some(Box::new(SectionProps::default()));
            vec![doc4me_doc::para_block(a), doc4me_doc::para_block(b)]
        };
        d.last_section.start = SectionStart::Continuous;
        let l = lay(&d);
        let baselines: Vec<_> = l.pages[0]
            .items
            .iter()
            .filter_map(|i| if let Placed::Lines { para, y, .. } = i { para.lines.first().map(|line| y + line.baseline) } else { None })
            .collect();
        // The empty mark's own (blank) line, if any, sits between the two.
        let (Some(first), Some(last)) = (baselines.first(), baselines.last()) else { panic!("no lines") };
        last - first - 24.0
    };
    for empty_mark in [false, true] {
        for (contextual, different, expected) in [(true, false, 0.0), (true, true, 12.0), (false, false, 12.0)] {
            let g = gap(contextual, different, empty_mark);
            assert!(
                (g - expected).abs() < 0.01,
                "empty mark={empty_mark}, contextual={contextual}, different style={different}: gap={g}, expected {expected}"
            );
        }
    }
}

#[test]
fn empty_page_section_keeps_line() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    let mut doc = Document::from_text("\nAfter empty section\n\nReference prefix\n\nAfter middle mark");
    for index in 0..6 {
        let para = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
        para.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(12.0));
        para.props.space_before = Some(0.0);
        para.props.space_after = Some(0.0);
    }
    for (index, start) in [(0, SectionStart::NextPage), (2, SectionStart::Continuous), (4, SectionStart::NextPage)] {
        doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().section = Some(Box::new(SectionProps { start, ..Default::default() }));
    }
    doc.last_section.start = SectionStart::Continuous;
    let laid = lay(&doc);
    let after_empty = laid.caret(&Pos::body(1, 0)).unwrap();
    let prefix = laid.caret(&Pos::body(3, 0)).unwrap();
    let after_middle = laid.caret(&Pos::body(5, 0)).unwrap();
    assert_eq!([after_empty.page, prefix.page, after_middle.page], [0, 1, 1]);
    assert!((after_empty.top - prefix.top - 12.0).abs() < 0.01, "empty page section: {after_empty:?}, reference: {prefix:?}");
    assert!((after_middle.top - prefix.top - 12.0).abs() < 0.01, "middle mark: {after_middle:?}, reference: {prefix:?}");
}

#[test]
fn footnotes_carried_onto_a_filler_page_keep_the_ending_sections_footnote_placement() {
    use doc4me_doc::section::{NotePos, NoteProps, SectionProps, SectionStart};
    // Section one puts its footnotes beneath the text; section two (the default) puts
    // them at the page bottom. The short rest of a note carried onto the blank page
    // that puts section two on an odd page is section one's: it sits beneath that
    // page's text, at its top, not down at the bottom where section two's placement
    // would put it.
    let mut d = Document::from_text("Section one text.\nTwo");
    let id = footnote(&mut d, &Pos::body(0, 5), &"A long footnote that runs on and on. ".repeat(100));
    let first = SectionProps { footnote_pr: NoteProps { pos: Some(NotePos::BeneathText), ..Default::default() }, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
    d.last_section.start = SectionStart::OddPage;
    d.last_section.margin_left = 144.0;
    d.last_section.margin_right = 36.0;
    // Section two's own note, on its own page: the filler's placement swap must have
    // been undone by then, or this note would sit beneath the text too.
    let id2 = footnote(&mut d, &Pos::body(1, 0), "Section two's own note.");
    let l = lay(&d);
    let pieces = note_pieces(&l, id);
    assert_eq!(pieces.len(), 2, "the note starts on section one's page and its rest carries onto the filler: {pieces:?}");
    assert_eq!(pieces[1].0, 1, "the rest is on the filler page: {pieces:?}");
    assert!(pieces[1].3 < 200.0, "the rest sits beneath the filler page's text (top {}), not at its bottom", pieces[1].3);
    let own = note_pieces(&l, id2);
    assert_eq!(own.len(), 1, "section two's short note fits on its own page: {own:?}");
    assert_eq!(own[0].0, 2, "section two's note is on section two's page: {own:?}");
    assert!(own[0].3 > 400.0, "section two's note sits at its page bottom (top {}), not beneath its text", own[0].3);
}

#[test]
fn footnotes_carried_onto_a_filler_page_keep_the_ending_sections_margins() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    // Section one (72 pt margins, 468 pt of text) ends with a footnote too long for its last
    // page; section two starts on an odd or even page, with 144 pt and 36 pt margins (432 pt of
    // text). The blank page put in between is section one's: the rest of the note on it and the
    // continuation separator above it keep section one's margin and width.
    let sep = |cont: bool| {
        let mut p = doc4me_doc::Paragraph::new();
        p.props.space_after = Some(0.0);
        p.insert_object(0, InlineObject::note_separator(cont), &Default::default()).unwrap();
        Some(vec![doc4me_doc::para_block(p)])
    };
    for (start, custom) in
        [(SectionStart::OddPage, false), (SectionStart::EvenPage, false), (SectionStart::OddPage, true), (SectionStart::EvenPage, true)]
    {
        let tag = format!("{start:?}, document separators: {custom}");
        // Section one ends on page 1 (odd start) or page 2 (even start): the next is the filler.
        let even = start == SectionStart::EvenPage;
        let mut d = Document::from_text(if even { "Intro\nSection one text.\nTwo" } else { "Section one text.\nTwo" });
        let end = usize::from(even);
        if even {
            d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
        }
        let id = footnote(&mut d, &Pos::body(end, 5), &"A long footnote that runs on and on. ".repeat(130));
        d.para_mut(StoryRef::Body, &Path::top(end)).unwrap().section = Some(Box::new(SectionProps::default()));
        d.last_section.start = start;
        d.last_section.margin_left = 144.0;
        d.last_section.margin_right = 36.0;
        if custom {
            d.footnote_separators =
                doc4me_doc::NoteSeparators { separator: sep(false), continuation_separator: sep(true), continuation_notice: None };
        }
        // A footnote of the following section, long enough to continue past its first page:
        // its continuation separator must be restored to that section's own width.
        let following = if custom {
            Some(footnote(&mut d, &Pos::body(end + 1, 0), &"A long section-two footnote that runs on and on. ".repeat(200)))
        } else {
            None
        };
        let l = lay(&d);
        let filler = end + 1;
        assert_eq!(l.pages.get(filler).map(|p| p.section), Some(0), "{tag}: the blank page is section one's");
        // The page after it still starts section two with section two's margins.
        assert_eq!(l.pages.get(filler + 1).map(|p| (p.section, p.body.x)), Some((1, 144.0)), "{tag}: section two's first page");
        if let Some(following) = following {
            let pieces = note_pieces(&l, following);
            assert_eq!(pieces.first().map(|p| p.0), Some(filler + 1), "{tag}: section-two note starts on section two's page");
            let continuation_page = pieces.iter().find_map(|p| (p.0 > filler + 1).then_some(p.0)).expect("section-two note continues");
            let rules: Vec<f32> = l.pages[continuation_page]
                .items
                .iter()
                .filter_map(|it| if let Placed::Rule { x0, y0, x1, y1, .. } = it { (y0 == y1).then_some(x1 - x0) } else { None })
                .collect();
            assert!(rules.iter().any(|w| (w - 432.0).abs() < 0.01), "{tag}: section-two continuation separator: {rules:?}");
        }
        let page = &l.pages[filler];
        let notes: Vec<(f32, f32)> = page
            .items
            .iter()
            .filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Part(n), x, para, l0, l1, .. } if *n == id => {
                    let lines = para.lines.get(*l0..*l1).unwrap_or(&[]);
                    let right = lines.iter().flat_map(|ln| (ln.c0..ln.c1).filter_map(|k| ln.cl_right(k))).fold(0.0f32, f32::max);
                    Some((*x, *x + right))
                }
                _ => None,
            })
            .collect();
        assert!(!notes.is_empty(), "{tag}: the note continues onto the blank page");
        for (x, right) in &notes {
            assert!((x - 72.0).abs() < 0.01, "{tag}: the note sits at section one's margin, not {x}");
            // (A space may hang past the end of a line.)
            assert!(*right <= 545.0, "{tag}: the note stays inside section one's text, ends at {right}");
        }
        let rules: Vec<(f32, f32)> = page
            .items
            .iter()
            .filter_map(|it| if let Placed::Rule { x0, y0, x1, y1, .. } = it { (y0 == y1).then_some((*x0, x1 - x0)) } else { None })
            .collect();
        assert!(
            matches!(rules.as_slice(), [(x, w)] if (x - 72.0).abs() < 0.01 && (w - 468.0).abs() < 0.01),
            "{tag}: section one's continuation separator, at its margin and across its text: {rules:?}"
        );
    }
}

/// Keep with next at a page bottom, measured in Word for Windows (`plan/word` R19, 20 cases): a
/// paragraph that would fit on the page by itself moves over with the next one, but one that
/// doesn't fit anyway breaks as usual, its last lines going over with the next paragraph (with
/// Keep lines together it moves whole); a chain of kept paragraphs moves together. NIH's
/// five-line kept paragraph left a third of a page empty.
#[test]
fn keep_with_next_moves_a_paragraph_only_when_it_would_fit() {
    // Page of each of the kept paragraph's 5 lines and of the first paragraph after it.
    let pages = |fillers: usize, kept: ParaProps, next: ParaProps| {
        let mut d = Document::new();
        let plain = ParaProps {
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(doc4me_doc::props::LineSpacing::Multiple(1.0)),
            ..Default::default()
        };
        let para = |text: &str, p: &ParaProps| {
            let mut x = doc4me_doc::Paragraph::with_text(text, Default::default());
            x.props = ParaProps { keep_next: p.keep_next, keep_lines: p.keep_lines, ..plain.clone() };
            doc4me_doc::para_block(x)
        };
        d.body = (0..fillers).map(|i| para(&format!("F{i}"), &plain)).collect();
        d.body.push(para("Ka\nKb\nKc\nKd\nKe", &kept));
        d.body.push(para("NX", &next));
        d.body.push(para("NY", &plain));
        let l = lay(&d);
        let k = fillers;
        [0, 3, 6, 9, 12]
            .map(|off| l.caret(&Pos::body(k, off)).unwrap().page)
            .into_iter()
            .chain([l.caret(&Pos::body(k + 1, 0)).unwrap().page])
            .collect::<Vec<_>>()
    };
    let none = ParaProps::default();
    let kn = ParaProps { keep_next: Some(true), ..Default::default() };
    let kl = ParaProps { keep_lines: Some(true), ..kn.clone() };
    // Find where the kept paragraph just fits: its last line on page 1, the next one's on page 2.
    let fit = (20..80).find(|n| pages(*n, none.clone(), none.clone()) == [0, 0, 0, 0, 0, 1]).expect("a filler count that fills the page");
    assert_eq!(pages(fit, kn.clone(), none.clone()), [1, 1, 1, 1, 1, 1], "fits by itself: moves with the next");
    let split = pages(fit + 1, none.clone(), none.clone());
    assert!(split[0] == 0 && split[4] == 1, "one more line splits it: {split:?}");
    assert_eq!(pages(fit + 1, kn.clone(), none.clone()), split, "doesn't fit anyway: breaks as usual");
    assert_eq!(pages(fit + 1, kl.clone(), none.clone()), [1, 1, 1, 1, 1, 1], "with keep lines together it moves whole");
    assert_eq!(pages(fit - 1, kn.clone(), kn.clone()), [1, 1, 1, 1, 1, 1], "a kept chain moves together");
}

#[test]
fn multiple_spacing_adds_a_multiple_of_the_tallest_run_not_of_the_mixed_line() {
    // A line mixing fonts is taller than either font's own line; Word adds (m - 1) x the tallest
    // run's own height to it, not (m - 1) x the line's (Word for Mac and Windows: 10pt Times New
    // Roman with 10pt Courier New, 18.09pt at 1.5 spacing where 1.5 x the 12.34pt line gives 18.51).
    let font = |(f, size): (&str, f32)| doc4me_doc::CharProps { font: Some(f.into()), size: Some(size), ..Default::default() };
    let height = |fonts: &[(&str, f32)], m: f32, with_picture: bool| {
        let mut p = doc4me_doc::Paragraph::with_text("run ", font(fonts[0]));
        for &f in &fonts[1..] {
            p.append(doc4me_doc::Paragraph::with_text("run ", font(f)));
        }
        if with_picture {
            p.insert_object(p.len(), picture(30.0, 40.0, Default::default()), &font(fonts[0])).unwrap();
        }
        p.props = ParaProps { line_spacing: Some(doc4me_doc::props::LineSpacing::Multiple(m)), ..Default::default() };
        let mut d = Document::new();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = lay(&d);
        l.pages[0].items.iter().find_map(|i| if let Placed::Lines { para, .. } = i { Some(para.lines[0].height) } else { None }).unwrap()
    };
    // The larger sans has the taller ascent, the serif the deeper descent.
    let (sans, serif) = (("Inter", 12.0), ("Source Serif 4", 10.5));
    let tallest = height(&[sans], 1.0, false).max(height(&[serif], 1.0, false));
    let mixed = height(&[sans, serif], 1.0, false);
    assert!(mixed > tallest + 0.1, "the fonts don't make a taller line together: {mixed} vs {tallest}");
    let with_picture = height(&[sans, serif], 1.0, true);
    assert!(with_picture > mixed, "the tall picture raises the line height");
    for (with_picture, single_height) in [(false, mixed), (true, with_picture)] {
        for m in [1.5, 2.0] {
            let got = height(&[sans, serif], m, with_picture);
            assert!(
                (got - (single_height + (m - 1.0) * tallest)).abs() < 0.01,
                "{m}, picture {with_picture}: {got}, line {single_height}, tallest run {tallest}"
            );
        }
    }
}

#[test]
fn section_mark_hidden_styles() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    use doc4me_doc::{CharProps, Style, StyleKind};

    let position = |kind: Option<StyleKind>, show_hidden| {
        let mut doc = Document::from_text("\nAfter marker");
        Arc::make_mut(&mut doc.styles).upsert(Style {
            id: "HiddenMark".into(),
            name: "Hidden mark".into(),
            kind: kind.unwrap_or(StyleKind::Character),
            chr: CharProps { hidden: Some(true), ..Default::default() },
            ..Default::default()
        });
        for index in 0..2 {
            let p = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
            p.props.line_spacing = Some(LineSpacing::Exactly(12.0));
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
        }
        let p = doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.section = Some(Box::new(SectionProps::default()));
        match kind {
            None => p.mark.hidden = Some(true),
            Some(StyleKind::Character) => p.mark.style = Some("HiddenMark".into()),
            Some(StyleKind::Paragraph) => p.props.style = Some("HiddenMark".into()),
            _ => panic!("expected a character or paragraph style"),
        }
        let p = doc.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert!(doc.styles.resolve_char(p.props.style.as_deref(), &p.mark).hidden);
        doc.last_section.start = SectionStart::Continuous;
        let laid = layout(&doc, &mut LayoutCache::new(), &LayoutOptions { show_hidden, ..Default::default() });
        laid.caret(&Pos::body(1, 0)).unwrap().top
    };
    for show_hidden in [false, true] {
        let direct = position(None, show_hidden);
        let character = position(Some(StyleKind::Character), show_hidden);
        let paragraph = position(Some(StyleKind::Paragraph), show_hidden);
        assert!((character - direct).abs() < 0.01, "show_hidden={show_hidden}: direct={direct}, character={character}");
        assert!((paragraph - direct).abs() < 0.01, "show_hidden={show_hidden}: direct={direct}, paragraph={paragraph}");
    }
    assert!((position(None, true) - position(None, false) - 12.0).abs() < 0.01);
}

/// Bulleted empty marks past a full page's bottom draw nothing there, not even their bullets;
/// those that fit keep theirs.
#[test]
fn stacked_marks_past_the_bottom_draw_no_label() {
    use doc4me_doc::ListKind;
    use doc4me_doc::section::{SectionProps, SectionStart};
    let marks = 100;
    let mut d = Document::from_text(&format!("Start\n{}End", "\n".repeat(marks)));
    let id = Arc::make_mut(&mut d.numbering).add_list(ListKind::Bullet);
    for i in 1..=marks {
        let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
        p.section = Some(Box::new(SectionProps { start: SectionStart::Continuous, ..Default::default() }));
        p.props.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
    }
    d.last_section.start = SectionStart::Continuous;
    let l = lay(&d);
    let page = &l.pages[0];
    let bottom = page.body.y + page.body.h;
    let (mut inside, mut below) = (0, 0);
    for it in &page.items {
        let Placed::Lines { para, y, .. } = it else { continue };
        if para.label.is_none() {
            continue;
        }
        if *y < bottom - 0.01 { inside += 1 } else { below += 1 }
    }
    assert!(inside > 10, "marks that fit keep their bullets: {inside}");
    // Nor their line numbers (CodeRabbit).
    for i in 1..=marks {
        if let Some(s) = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().section.as_mut() {
            s.line_numbers = Some(Default::default());
        }
    }
    d.last_section.line_numbers = Some(Default::default());
    let numbered = lay(&d);
    let page = &numbered.pages[0];
    let low = page.items.iter().filter(|it| matches!(it, Placed::Lines { story, y, .. } if *story == DECOR_STORY && *y >= bottom - 0.01)).count();
    assert_eq!(low, 0, "no line number at or below the body's bottom ({bottom})");
    assert!(page.items.iter().any(|it| matches!(it, Placed::Lines { story, .. } if *story == DECOR_STORY)), "the marks that fit are numbered");
    assert_eq!(below, 0, "no bullet at or below the body's bottom ({bottom})");
    assert_eq!(l.caret(&Pos::body(marks + 1, 0)).unwrap().page, 1, "End still starts page 2");
}

/// A text box is no picture: a line of one, alone or beside a picture, keeps the font's descent
/// below it like a line with text, multiple spacing adding its share of the font's height.
#[test]
fn textbox_keeps_line_descent() {
    use doc4me_doc::props::LineSpacing;
    let mut failures = Vec::new();
    for multiple in [1.0, 1.15, 2.0] {
        for with_picture in [false, true] {
            let mut d = Document::from_text("");
            let id = d.add_part(
                doc4me_doc::PartKind::TextBox,
                vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Box text", Default::default()))],
            );
            let mut object = picture(90.0, 144.0, Default::default());
            if let InlineObject::Shape { kind, story, .. } = &mut object {
                *kind = doc4me_doc::para::ShapeKind::TextBox;
                *story = Some(id);
            }
            let chr = doc4me_doc::CharProps { font: Some("Arial".into()), size: Some(10.0), ..Default::default() };
            let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
            p.props.line_spacing = Some(LineSpacing::Multiple(multiple));
            p.insert_object(0, object, &chr).unwrap();
            if with_picture {
                p.insert_object(p.len(), picture(90.0, 144.0, Default::default()), &chr).unwrap();
            }
            let l = lay(&d);
            let para = l.pages[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Placed::Lines { story: StoryRef::Body, para, .. } => Some(para),
                    _ => None,
                })
                .unwrap();
            let line = &para.lines[0];
            let style = &para.styles[para.clusters[0].style as usize];
            let tallest = para.clusters.iter().map(|c| c.obj_h).fold(0.0f32, f32::max);
            assert!(tallest > style.ascent, "the fixture must exceed the text ascent");
            assert!(line.height.is_finite());
            let natural = style.ascent + style.descent;
            let expected = (tallest + style.descent + (multiple - 1.0) * natural).max(natural * multiple);
            if (line.height - expected).abs() >= 0.01 {
                failures.push(format!("picture={with_picture}, spacing={multiple}: {} vs {expected}", line.height));
            }
            assert!((line.baseline - line.top - tallest).abs() < 0.01);
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// With no room beside an object, Square text starts at its bottom, but Tight and Through
/// text goes down the line slots above it (one line pitch apart), to the first slot at or below
/// the bottom, whatever the spacing; a tall object ends on the same slot.
#[test]
fn tight_text_below_an_object_starts_on_a_line_slot() {
    use doc4me_doc::para::Wrap;
    use doc4me_doc::props::LineSpacing;
    let y = 100.0;
    for spacing in [LineSpacing::AtLeast(20.0), LineSpacing::AtLeast(5.0), LineSpacing::Exactly(14.0), LineSpacing::Multiple(1.5)] {
        let above: Vec<f32> = tops_around(Wrap::Square, spacing, &[(y, 100.0, 468.0)]).into_iter().filter(|t| *t < y).collect();
        assert!(above.len() >= 3, "{spacing:?}: {above:?}");
        let pitch = above[2] - above[1];
        let last = *above.last().unwrap();
        // The first line below the object, from its top, and the slot it should be on.
        let below = |wrap: Wrap, h: f32, w: f32| tops_around(wrap, spacing, &[(y, h, w)]).into_iter().find(|t| *t >= y + h - 0.01).unwrap();
        let slot = |h: f32| last + ((y + h - last) / pitch - 1e-3).ceil() * pitch;
        // The last three are the heights of an object far taller than the stepping budget.
        for h in [100.0, 100.0 + pitch * 0.4, 100.0 + pitch * 0.9, 100.0 + pitch * 3.0 + 1.0, pitch * 70.0 + 3.0] {
            let square = below(Wrap::Square, h, 468.0);
            assert!((square - (y + h)).abs() < 0.5, "{spacing:?}, h {h}: square starts at the bottom {}: {square}", y + h);
            for wrap in [Wrap::Tight, Wrap::Through] {
                let tight = below(wrap, h, 468.0);
                assert!((tight - slot(h)).abs() < 0.5, "{spacing:?}, h {h}, {wrap:?}: the first slot at or below {} is {}: {tight}", y + h, slot(h));
            }
        }
        // A 29pt span beside the object (a word fits, the next doesn't: `skip_row`).
        let h = 100.0 + pitch * 0.4;
        let narrow = below(Wrap::Tight, h, 430.0);
        assert!((narrow - slot(h)).abs() < 0.5, "{spacing:?}, beside: the first slot at or below {} is {}: {narrow}", y + h, slot(h));
        assert!((below(Wrap::Square, h, 430.0) - (y + h)).abs() < 0.5, "{spacing:?}, Square beside");
    }
}

/// A minimum height is the turned text's length only while the lines wrapped to it fit across the
/// column. In a narrow cell they would pile up sideways, so the text keeps its unwrapped length
/// instead: it runs on past the minimum and the row grows to hold it, rather than spilling out.
#[test]
fn turned_text_in_a_narrow_cell_keeps_its_unwrapped_length() {
    use doc4me_doc::props::HeightRule;
    for turn in [TextDirection::Up, TextDirection::Down] {
        let mut d = Document::from_text("After");
        let mut t = Table::new(1, 2, 60.0);
        t.props.style = None;
        t.rows[0].props.height = Some(80.0);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[0].cells[1].props.text_direction = turn;
        t.rows[0].cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text(&"word ".repeat(12), Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let it = l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { path, .. } if path.0 == [0, 0, 1, 0])).unwrap();
        let lines = if let Placed::Lines { l0, l1, .. } = it { l1 - l0 } else { 0 };
        assert_eq!(lines, 1, "{turn:?}: the lines at 80pt would not fit across the narrow cell");
        let b = it.turned_bounds().unwrap();
        assert!(b.w < 30.0, "{turn:?}: one line across the cell, not a stack spilling sideways: {b:?}");
        assert!(b.h > 80.0, "{turn:?}: the text keeps its unwrapped length and the row grows: {b:?}");
    }
}

#[test]
fn footer_border_limits_body() {
    use doc4me_doc::props::{Border, Borders, HeightRule};
    let mut d = Document::from_text(&"Body line\n".repeat(40));
    d.last_section.page_h = 400.0;
    d.last_section.margin_bottom = 36.0;
    d.last_section.footer = 16.0;
    let mut table = doc4me_doc::Table::new(1, 1, d.last_section.text_width());
    table.rows[0].props.height = Some(160.0);
    table.rows[0].props.height_rule = HeightRule::Exact;
    table.props.borders = Some(Borders::all(Border::single(4.0)));
    let id = d.add_part(doc4me_doc::PartKind::Footer, vec![Arc::new(Block::Table(table))]);
    d.last_section.footers.default = Some(id);
    for page in &lay(&d).pages {
        let top = page
            .footer
            .iter()
            .filter_map(|item| match item {
                Placed::Rule { y0, y1, border, .. } if (y0 - y1).abs() < 0.01 => Some(y0 - border.width / 2.0),
                _ => None,
            })
            .fold(f32::MAX, f32::min);
        assert!(page.body.bottom() <= top + 0.01, "body {}, footer stroke {top}", page.body.bottom());
    }
}

/// A section mark that stacks past the end of the page draws nothing there: no bullet, no line
/// number at or below the body's bottom.
#[test]
fn stacked_marks_past_the_page_end_are_not_numbered() {
    use doc4me_doc::section::{SectionProps, SectionStart};
    let marks = 100;
    let mut d = Document::from_text(&format!("Start\n{}End", "\n".repeat(marks)));
    for i in 1..=marks {
        let numbered = SectionProps { start: SectionStart::Continuous, line_numbers: Some(Default::default()), ..Default::default() };
        d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().section = Some(Box::new(numbered));
    }
    d.last_section.start = SectionStart::Continuous;
    d.last_section.line_numbers = Some(Default::default());
    let l = lay(&d);
    let page = &l.pages[0];
    let bottom = page.body.y + page.body.h;
    let numbers = |low: bool| {
        page.items.iter().filter(|it| matches!(it, Placed::Lines { story, y, .. } if *story == DECOR_STORY && (*y >= bottom - 0.01) == low)).count()
    };
    assert_eq!(numbers(true), 0, "none past the page's end");
    assert!(numbers(false) > 10, "those that fit are numbered: {}", numbers(false));
}

/// Automatic spacing drops out only between items of lists that exist: a paragraph naming a
/// missing list has no label and keeps the space above it.
#[test]
fn automatic_spacing_stays_before_a_paragraph_of_a_missing_list() {
    use doc4me_doc::props::NumRef;
    let gap = |missing: bool| {
        let mut d = Document::from_text("Item\nNext");
        let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
        for (i, num) in [(0, num), (1, if missing { 9999 } else { num })] {
            let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
            p.props.numbering = Some(NumRef { num, level: 0 });
            p.props.space_before = Some(0.0);
            p.props.space_after_auto = Some(true);
        }
        let l = lay(&d);
        l.caret(&Pos::body(1, 0)).unwrap().top - l.caret(&Pos::body(0, 0)).unwrap().top
    };
    assert!((gap(true) - gap(false) - doc4me_doc::resolve::AUTO_SPACING).abs() < 0.01, "{} {}", gap(true), gap(false));
}

/// A minimum row height longer than turned text is ever measured (648 pt) in a cell too narrow
/// for its lines: the row keeps its minimum, and nothing panics.
#[test]
fn turned_text_in_a_very_tall_narrow_row_is_laid_out() {
    use doc4me_doc::props::HeightRule;
    for height in [600.0, 700.0, 5000.0, f32::MAX] {
        let mut d = Document::from_text("After");
        let mut t = Table::new(2, 2, 60.0);
        for row in &mut t.rows {
            row.props.height = Some(height);
            row.props.height_rule = HeightRule::AtLeast;
            row.cells[1].props.text_direction = TextDirection::Up;
            row.cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text(&"word ".repeat(400), Default::default()))];
        }
        t.rows[0].cells[0].props.vmerge = doc4me_doc::props::VMerge::Restart;
        t.rows[1].cells[0].props.vmerge = doc4me_doc::props::VMerge::Continue;
        t.rows[0].cells[0].props.text_direction = TextDirection::Down;
        t.rows[0].cells[0].blocks = t.rows[0].cells[1].blocks.clone();
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        assert!(!lay(&d).pages.is_empty(), "{height}");
    }
}

#[test]
fn a_chain_of_hidden_marks_keeps_the_first_paragraphs_bottom() {
    for cell in [false, true] {
        for bordered in [false, true] {
            let mut d = Document::from_text("Heading\na\nb\nAfter");
            let heading = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
            heading.mark.hidden = Some(true);
            if bordered {
                heading.props.borders = Some(Borders { bottom: Some(Border { space: 6.0, ..Border::single(1.5) }), ..Default::default() });
            } else {
                d.format_range(&Pos::body(0, 0), &Pos::body(0, 7), &|c| c.size = Some(40.0)).unwrap();
            }
            d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark.hidden = Some(true);
            if cell {
                in_cell(&mut d);
            }
            let l = lay(&d);
            let page = &l.pages[0];
            let lines = hit::page_lines(page, StoryRef::Body);
            let line = |i| lines.iter().find(|h| h.path.0.last() == Some(&i)).unwrap();
            let floor = if bordered {
                page.items
                    .iter()
                    .find_map(|it| match it {
                        Placed::Rule { y0, y1, border, .. } if y0 == y1 && border.width == 1.5 => Some(*y0),
                        _ => None,
                    })
                    .expect("heading bottom border")
            } else {
                line(0).bottom
            };
            assert!(line(2).top < line(0).bottom, "the third paragraph shares the heading line");
            assert!(
                line(3).top >= floor - 0.01,
                "cell {cell}, border {bordered}: next line at {} overlaps the heading ending at {floor}",
                line(3).top
            );
        }
    }
}

#[test]
fn a_joined_first_line_aligns_when_its_word_moves_below_the_shared_line() {
    use doc4me_doc::props::Align;

    // Neither word is wider than the text area, but the two do not fit together.
    let word = "W".repeat(27);
    for cell in [false, true] {
        let position = |paragraph| {
            let path = if cell { Path(vec![0, 0, 0, paragraph]) } else { Path::top(paragraph as usize) };
            Pos::new(StoryRef::Body, path, 0)
        };
        let make = |align, hidden, long| {
            let (before, after) = if long { (word.as_str(), word.as_str()) } else { ("Alpha", "Beta") };
            let mut d = Document::from_text(&format!("{before}\n{after}"));
            super::tests_flow::in_wrap_test_font(&mut d);
            d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.hidden = Some(hidden);
            d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.align = Some(align);
            if cell {
                in_cell(&mut d);
            }
            lay(&d)
        };
        for align in [Align::Center, Align::Right] {
            let moved = make(align, true, true);
            let separate = make(align, false, true);
            let before = moved.caret(&position(0)).unwrap();
            let after = moved.caret(&position(1)).unwrap();
            let reference = separate.caret(&position(1)).unwrap();
            assert!(after.top > before.top + 1.0, "setup: first word moved below (cell {cell})");
            assert!((after.x - reference.x).abs() < 0.5, "{align:?}, cell {cell}: moved {} vs separate {}", after.x, reference.x);

            let shared = make(align, true, false);
            let left = make(Align::Left, true, false);
            let shared_before = shared.caret(&position(0)).unwrap();
            let shared_after = shared.caret(&position(1)).unwrap();
            let left_after = left.caret(&position(1)).unwrap();
            assert!((shared_after.top - shared_before.top).abs() < 1.0, "setup: short word shares the line");
            assert!((shared_after.x - left_after.x).abs() < 0.5, "{align:?}, cell {cell}: shared text follows the preceding text");
        }
    }
}

#[test]
fn numbered_bidirectional_text_after_a_hidden_mark_keeps_its_label() {
    use doc4me_doc::props::NumRef;

    for cell in [false, true] {
        let path = |i: u32| if cell { Path(vec![0, 0, 0, i]) } else { Path::top(i as usize) };
        let make = |text: &str, hidden: bool| {
            let mut d = Document::from_text(&format!("Alpha\n{text}\nAfter"));
            let num = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Numbered);
            for i in 0..3 {
                let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
                p.props.numbering = Some(NumRef { num, level: 0 });
                p.props.bidi = Some(false);
            }
            d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().mark.hidden = Some(hidden);
            if cell {
                in_cell(&mut d);
            }
            lay(&d)
        };
        let label = |l: &DocLayout, i| {
            l.pages
                .iter()
                .flat_map(|p| &p.items)
                .find_map(|it| match it {
                    Placed::Lines { story: StoryRef::Body, path: at, para, .. } if *at == path(i) => {
                        Some(para.label.as_ref().map(|label| label.text.clone()))
                    }
                    _ => None,
                })
                .expect("paragraph is laid out")
        };
        let pos = |i| Pos::new(StoryRef::Body, path(i), 0);
        for text in ["שלום עולם", "abc שלום"] {
            let joined = make(text, true);
            let separate = make(text, false);
            let before = joined.caret(&pos(0)).unwrap();
            let after = joined.caret(&pos(1)).unwrap();
            assert!(after.top > before.top + 1.0, "bidirectional text stays on its own line (cell {cell})");
            assert!(label(&joined, 1).is_some(), "the incoming number is visible (cell {cell})");
            assert_eq!(label(&joined, 1), label(&separate, 1));
            assert_eq!(label(&joined, 2), label(&separate, 2), "the following number is unchanged");
        }
        let ltr = make("Beta", true);
        let before = ltr.caret(&pos(0)).unwrap();
        let after = ltr.caret(&pos(1)).unwrap();
        assert!((after.top - before.top).abs() < 1.0, "plain LTR text still shares the line (cell {cell})");
        assert!(label(&ltr, 1).is_none(), "the shared line still suppresses its number");
        assert_eq!(label(&ltr, 2), label(&make("Beta", false), 2));
    }
}
