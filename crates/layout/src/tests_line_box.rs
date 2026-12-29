//! A line's box and what stands on it: runs, pictures and check boxes raised or lowered
//! (`w:position`), picture heights in whole twips, tab leaders, the ¶ in its own font, lines two
//! paragraphs share; and text in merged cells and headers.

use doc4me_doc::{Block, Document, Paragraph, Path, Pos, StoryRef, Table};

use super::tests::{lay, picture, rect_shape, shapes};
use crate::*;

/// The lines at `at`, also inside a clip (turned text of a merge the page cuts).
fn label_of<'a>(items: &'a [Placed], at: &[u32]) -> Option<&'a Placed> {
    items.iter().find_map(|it| match it {
        Placed::Lines { path, .. } if path.0 == at => Some(it),
        Placed::Clip { items, .. } => label_of(items, at),
        _ => None,
    })
}
fn checkbox(size: Option<f32>) -> doc4me_doc::form::FormField {
    doc4me_doc::form::FormField {
        name: "Box".into(),
        enabled: true,
        calc_on_exit: false,
        entry_macro: String::new(),
        exit_macro: String::new(),
        help: Default::default(),
        status: Default::default(),
        kind: doc4me_doc::form::FormKind::CheckBox { size, default: false, checked: None },
    }
}

fn boundary_header_para() -> Paragraph {
    let mut p = Paragraph::with_text("One\nTwo\nThree\nFour\nFive", Default::default());
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(10.0));
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p
}

/// Measured in Word: leader dots are spaced by the dot's advance in whole 600-dpi pixels, sit on
/// the page's grid of that pitch from the first place after the text before the tab, and stop at
/// the last one that ends before the text after it.
#[test]
fn leader_dots_are_spaced_and_placed_as_in_word() {
    use doc4me_doc::props::{TabAlign, TabLeader, TabStop};
    // TH SarabunPSK at 16 pt, Tahoma at 22 pt, Times New Roman at 12 pt and Arial at 10 pt; Arial
    // at 14 pt and Tahoma at 20 pt, whose sizes (116.7 and 166.7 pixels) round up to 117 and 167.
    let pitch = |units, upem, size| display::leader_pitch(units, upem, size);
    for (got, want) in [
        (pitch(162.0, 1000.0, 16.0), 2.64),
        (pitch(620.0, 2048.0, 22.0), 6.6),
        (pitch(512.0, 2048.0, 12.0), 3.0),
        (pitch(569.0, 2048.0, 10.0), 2.76),
        (pitch(569.0, 2048.0, 14.0), 3.96),
        (pitch(620.0, 2048.0, 20.0), 6.12),
    ] {
        assert!((got - want).abs() < 1e-4, "pitch {got}, not {want}");
    }
    // A leader across most of the page keeps its last dot: from 72 to 528 pt at 2.64 pt the dots
    // go from 73.92 to 525.36, the last ending on 528, each place worked out from its grid index.
    let xs = display::leader_xs(72.0, 528.0, pitch(162.0, 1000.0, 16.0));
    assert_eq!(xs.len(), 172, "{} dots, from {:?} to {:?}", xs.len(), xs.first(), xs.last());
    assert!((xs[0] - 73.92).abs() < 1e-3 && (xs[171] - 525.36).abs() < 1e-3, "{:?} to {:?}", xs.first(), xs.last());
    assert!(display::leader_xs(72.0, 528.0, f32::NAN).is_empty() && display::leader_xs(72.0, 528.0, 0.0).is_empty());
    // Labels of several lengths and stops at several places: the text before the tab and the
    // number after it end and start anywhere against the grid.
    for label in ["E", "Entr", "Entry one", "Entry number two"] {
        for k in 0..12 {
            let pos = 300.0 + 9.7 * k as f32;
            let mut d = Document::from_text(&format!("{label}\t12"));
            d.format_paragraphs(&Pos::body(0, 0), &Pos::body(0, 0), &|p| {
                p.tabs = Some(vec![TabStop { pos, align: TabAlign::Right, leader: TabLeader::Dot }]);
            })
            .unwrap();
            let l = lay(&d);
            let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions::default());
            let dots: Vec<f32> = items
                .iter()
                .filter_map(|i| {
                    if let display::Draw::Glyphs { text, glyphs, .. } = i {
                        text.is_empty().then(|| glyphs.iter().map(|g| g.1).collect::<Vec<_>>())
                    } else {
                        None
                    }
                })
                .next()
                .expect("a leader");
            let step = dots[1] - dots[0];
            let case = format!("{label:?} stop {pos}");
            assert!(dots.windows(2).all(|w| (w[1] - w[0] - step).abs() < 1e-3), "{case}: evenly spaced: {dots:?}");
            assert!((step * 600.0 / 72.0 - (step * 600.0 / 72.0).round()).abs() < 1e-3, "{case}: {step} pt is a whole number of 600-dpi pixels");
            let n = label.len();
            let (text_end, number) = (l.caret(&Pos::body(0, n)).unwrap().x, l.caret(&Pos::body(0, n + 1)).unwrap().x);
            let first = (text_end / step - 0.001).ceil() * step;
            let last = ((number - step) / step + 0.001).floor() * step;
            assert!((dots[0] - first).abs() < 1e-2, "{case}: the first dot is at {}, not the first grid place after {text_end}: {first}", dots[0]);
            let end = *dots.last().unwrap();
            assert!((end - last).abs() < 1e-2, "{case}: the last dot is at {end}, not the last that ends before {number}: {last}");
        }
    }
}

#[test]
fn a_shared_line_is_one_line_for_line_numbers_and_vertical_alignment() {
    // Word (#3986): the line two paragraphs share through a hidden mark is one line. Line
    // numbering gives it one number ("Line one", the shared line, "After": 1, 2, 3), and justified
    // vertical alignment keeps the two paragraphs together as one block.
    let doc = |valign: doc4me_doc::props::VAlign| {
        let mut d = Document::from_text("Line one\nAlpha\nOmega\nAfter");
        for b in d.body.iter_mut() {
            if let Block::Para(p) = std::sync::Arc::make_mut(b) {
                p.props.space_before = Some(0.0);
                p.props.space_after = Some(0.0);
            }
        }
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().mark.hidden = Some(true);
        d.last_section.valign = valign;
        d
    };
    let mut d = doc(doc4me_doc::props::VAlign::Top);
    d.last_section.line_numbers = Some(Default::default());
    let l = lay(&d);
    let numbers: Vec<f32> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story, y, .. } if *story == DECOR_STORY => Some(*y),
            _ => None,
        })
        .collect();
    assert_eq!(numbers.len(), 3, "one number per shown line: {numbers:?}");
    assert!(numbers.windows(2).all(|w| w[1] > w[0] + 5.0), "no two numbers on one line: {numbers:?}");

    let l = lay(&doc(doc4me_doc::props::VAlign::Justify));
    let y = |off: (usize, usize)| l.caret(&Pos::body(off.0, off.1)).unwrap().top;
    assert!((y((2, 0)) - y((1, 0))).abs() < 0.01, "Omega stays on Alpha's line: {} vs {}", y((2, 0)), y((1, 0)));
    let (g1, g2) = (y((1, 0)) - y((0, 0)), y((3, 0)) - y((1, 0)));
    assert!(g1 > 100.0 && (g1 - g2).abs() < 0.05, "equal gaps around the shared line: {g1} {g2}");
}

#[test]
fn a_vertical_merge_keeps_center_bottom_and_turned_text_in_first_page_body() {
    use doc4me_doc::props::{HeightRule, VAlign, VMerge};
    for valign in [VAlign::Center, VAlign::Bottom] {
        for direction in [TextDirection::Horizontal, TextDirection::Up] {
            let mut d = Document::from_text("before");
            let mut t = Table::new(60, 2, 468.0);
            for (i, row) in t.rows.iter_mut().enumerate() {
                row.props.height = Some(40.0);
                row.props.height_rule = HeightRule::Exact;
                row.cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("row", Default::default()))];
                row.cells[0].blocks =
                    vec![doc4me_doc::para_block(Paragraph::with_text(if i == 0 { "MERGED LABEL" } else { "" }, Default::default()))];
                row.cells[0].props.vmerge = if i == 0 { VMerge::Restart } else { VMerge::Continue };
            }
            t.rows[0].cells[0].props.valign = Some(valign);
            t.rows[0].cells[0].props.text_direction = direction;
            d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
            let l = lay(&d);
            let body = l.pages[0].body;
            let restart_top = l.pages[0]
                .items
                .iter()
                .find_map(|item| match item {
                    Placed::Cell { rect, row: 0, cell: 0, .. } => Some(rect.y),
                    _ => None,
                })
                .unwrap();
            // The bottom of the last row placed on the first page: the merge's part there ends at it (#8529).
            let rows_bottom = l.pages[0]
                .items
                .iter()
                .filter_map(|item| match item {
                    Placed::Cell { rect, cell: 1, .. } => Some(rect.bottom()),
                    _ => None,
                })
                .fold(f32::MIN, f32::max);
            assert!(rows_bottom < body.bottom() - 1.0, "{valign:?} {direction:?}: the rows end above the body bottom: {rows_bottom}, body {body:?}");
            let item = label_of(&l.pages[0].items, &[1, 0, 0, 0]);
            assert!(
                item.is_some(),
                "{valign:?} {direction:?}: label is missing from the first page: {:?} {:?}",
                l.pages.iter().map(|p| p.items.iter().filter(|i| format!("{i:?}").contains("MERGED")).count()).collect::<Vec<_>>(),
                l.pages[0]
                    .items
                    .iter()
                    .filter_map(|i| if let Placed::Lines { path, .. } = i { Some(path.0.clone()) } else { None })
                    .collect::<Vec<_>>()
            );
            if direction.is_turned() {
                let bounds = item.and_then(Placed::turned_bounds).unwrap();
                assert!(
                    bounds.y >= restart_top && bounds.bottom() <= rows_bottom + 0.01,
                    "{valign:?} {direction:?}: {bounds:?}, rows end at {rows_bottom}"
                );
            } else {
                let Some(Placed::Lines { para, l0, l1, y: top, .. }) = item else {
                    continue;
                };
                let bottom = para.lines[*l1 - 1].top + para.lines[*l1 - 1].height;
                let height = para.lines[*l0].height;
                assert!(*top >= body.y && bottom <= rows_bottom + 0.01, "{valign:?} {direction:?}: {top}..{bottom}, rows end at {rows_bottom}");
                let expected = match valign {
                    VAlign::Center => restart_top + (rows_bottom - restart_top - height) / 2.0,
                    VAlign::Bottom => rows_bottom - height,
                    _ => restart_top,
                };
                assert!((*top - expected).abs() < 1.0, "{valign:?} {direction:?}: top {top}, expected {expected}, body {body:?}");
            }
        }
    }
}

/// #8526: adjusting only the restart row's merged cells keeps multi-page grouped merges aligned
/// inside the page where each restart row lands, without disturbing adjacent non-merged cells.
#[test]
fn grouped_vertical_merges_align_within_each_page_and_keep_neighbour_cells() {
    use doc4me_doc::props::{HeightRule, VAlign, VMerge};
    for valign in [VAlign::Center, VAlign::Bottom] {
        for direction in [TextDirection::Horizontal, TextDirection::Up, TextDirection::Down] {
            let mut d = Document::from_text("before");
            let mut t = Table::new(60, 2, 468.0);
            for (i, row) in t.rows.iter_mut().enumerate() {
                row.props.height = Some(40.0);
                row.props.height_rule = HeightRule::Exact;
                let start = i % 5 == 0;
                row.cells[0].props.vmerge = if start { VMerge::Restart } else { VMerge::Continue };
                if start {
                    row.cells[0].props.valign = Some(valign);
                    row.cells[0].props.text_direction = direction;
                    row.cells[0].blocks = vec![doc4me_doc::para_block(Paragraph::with_text(&format!("GROUP {i} LABEL"), Default::default()))];
                }
                row.cells[1].props.valign = Some(VAlign::Center);
                row.cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("neighbour", Default::default()))];
            }
            d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
            let l = lay(&d);
            assert!(l.pages.len() >= 3, "table spans several pages: {}", l.pages.len());
            let mut crossed = 0usize;
            for page in &l.pages {
                let body = page.body;
                for item in &page.items {
                    let Placed::Cell { rect, row, cell: 0, covered: false, .. } = item else { continue };
                    if *row % 5 != 0 {
                        continue;
                    }
                    let room = body.bottom() - rect.y;
                    let span_h = 200.0f32;
                    // The merge's part on the page ends with its last row there, not the body bottom (#8529).
                    let visible_h = span_h.min(rect.h);
                    let crosses = span_h > room + 0.01;
                    if crosses {
                        crossed += 1;
                    }
                    let label = label_of(&page.items, &[1, *row as u32, 0, 0]);
                    let Some(label) = label else {
                        panic!("{valign:?} {direction:?} row {row}: label missing on page {}", page.number);
                    };
                    if direction.is_turned() {
                        let b = label.turned_bounds().unwrap();
                        assert!(
                            b.y >= rect.y - 0.5 && b.bottom() <= body.bottom() + 0.5,
                            "{valign:?} {direction:?} row {row}: turned bounds {b:?} outside {rect:?} / {body:?}"
                        );
                        let mid = rect.x + rect.w / 2.0;
                        if direction == TextDirection::Up {
                            assert!(
                                (b.bottom() - (rect.y + visible_h)).abs() < 2.0,
                                "{valign:?} {direction:?} row {row}: Up bottom {} vs expected {}",
                                b.bottom(),
                                rect.y + visible_h
                            );
                            match valign {
                                VAlign::Center => assert!(
                                    (b.x + b.w / 2.0 - mid).abs() < 2.0,
                                    "{valign:?} {direction:?} row {row}: Up center {} vs {mid}",
                                    b.x + b.w / 2.0
                                ),
                                VAlign::Bottom => assert!(
                                    b.x > mid,
                                    "{valign:?} {direction:?} row {row}: Up bottom-aligned should lie on right half ({b:?} vs mid {mid})"
                                ),
                                _ => {}
                            }
                        } else {
                            match valign {
                                VAlign::Center => assert!(
                                    (b.x + b.w / 2.0 - mid).abs() < 2.0,
                                    "{valign:?} {direction:?} row {row}: Down center {} vs {mid}",
                                    b.x + b.w / 2.0
                                ),
                                VAlign::Bottom => assert!(
                                    b.right() < mid,
                                    "{valign:?} {direction:?} row {row}: Down bottom-aligned should lie on left half ({b:?} vs mid {mid})"
                                ),
                                _ => {}
                            }
                        }
                    } else if let Placed::Lines { para, l0, l1, y: top, .. } = label {
                        let line_h = para.lines[*l1 - 1].top + para.lines[*l1 - 1].height - para.lines[*l0].top;
                        let bottom = top + line_h;
                        assert!(
                            *top >= rect.y - 0.5 && bottom <= body.bottom() + 0.5,
                            "{valign:?} {direction:?} row {row}: {top}..{bottom} outside {rect:?} / {body:?}"
                        );
                        let expected_top = match valign {
                            VAlign::Center => rect.y + (visible_h - line_h) / 2.0,
                            VAlign::Bottom => rect.y + visible_h - line_h,
                            _ => rect.y,
                        };
                        assert!(
                            (*top - expected_top).abs() < 1.0,
                            "{valign:?} {direction:?} row {row}: top {top}, expected {expected_top} (visible_h {visible_h}, rect {rect:?})"
                        );
                    }
                    // Adjacent non-merged cell stays inside its own row and vertically centred.
                    let neighbour = page.items.iter().find_map(|it| match it {
                        Placed::Lines { path, para, l0, y, .. } if path.0 == [1, *row as u32, 1, 0] => Some((*y, para.lines[*l0].height)),
                        _ => None,
                    });
                    let Some((ny, nh)) = neighbour else {
                        panic!("{valign:?} {direction:?} row {row}: neighbour missing on page {}", page.number);
                    };
                    let expected_ny = rect.y + (40.0 - nh) / 2.0;
                    assert!((ny - expected_ny).abs() < 1.0, "{valign:?} {direction:?} row {row}: neighbour shifted to {ny}, expected {expected_ny}");
                }
            }
            assert!(crossed >= 2, "{valign:?} {direction:?}: expected multiple crossing merges, saw {crossed}");
        }
    }
}

#[test]
fn a_pilcrow_is_drawn_in_its_paragraph_marks_font() {
    // Each paragraph's text and mark share a font, weight and slant: the ¶ is drawn as its text is.
    let mut d = Document::from_text("Serif\nSans");
    for (i, font) in ["Source Serif 4", "Source Sans 3"].into_iter().enumerate() {
        let len = if i == 0 { 5 } else { 4 };
        let set = |c: &mut doc4me_doc::props::CharProps| {
            c.font = Some(font.into());
            c.bold = Some(true);
            c.italic = Some(true);
        };
        d.format_range(&Pos::body(i, 0), &Pos::body(i, len), &set).unwrap();
        set(&mut d.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(i)).unwrap().mark);
    }
    let l = lay(&d);
    let items = display::page_display(&d, &l.pages[0], &display::DisplayOptions { marks: true, ..Default::default() });
    let text: Vec<(u32, bool, bool)> = items
        .iter()
        .filter_map(|i| match i {
            display::Draw::Glyphs { face, synth_bold, synth_italic, .. } => Some((face.id(), *synth_bold, *synth_italic)),
            _ => None,
        })
        .collect();
    let marks: Vec<Option<(u32, bool, bool)>> = items
        .iter()
        .filter_map(|i| match i {
            display::Draw::Mark { ch: '¶', font, .. } => Some(font.map(|f| (f.face.id(), f.synth_bold, f.synth_italic))),
            _ => None,
        })
        .collect();
    assert_eq!(text.len(), 2, "one glyph run per paragraph: {text:?}");
    assert_ne!(text[0].0, text[1].0, "the two paragraphs are in different faces");
    assert_eq!(marks, [Some(text[0]), Some(text[1])], "each ¶ in its paragraph's face");
}

#[test]
fn a_picture_is_as_high_as_its_whole_twips_and_fits_by_them_at_the_page_bottom() {
    // Word drops the EMUs past a whole twip: a picture 1 EMU short of a twip taller than the room
    // left is 400pt high and stays, one 1.2tw taller is 400.05pt and moves on (Word for Mac and
    // Windows: a 209.552pt picture is drawn 209.55pt high).
    use doc4me_doc::props::LineSpacing;
    let room = 400.0;
    let doc = |pic: f32| {
        let mut d = Document::from_text("Text");
        let s = d.last_section.clone();
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(s.page_h - s.margin_bottom - s.margin_top - 20.0 - room);
        let mut q = doc4me_doc::Paragraph::with_text("", Default::default());
        q.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        q.props.space_before = Some(0.0);
        q.insert_object(0, picture(100.0, pic, Default::default()), &Default::default()).unwrap();
        d.body.push(doc4me_doc::para_block(q));
        d
    };
    let first_line = |l: &DocLayout| {
        l.pages[0].items.iter().find_map(|i| match i {
            Placed::Lines { para, l0, .. } if para.lines[*l0].caret.0 >= room - 1.0 => Some(para.lines[*l0].caret.0),
            _ => None,
        })
    };
    // 1 EMU short of a whole twip still drops the twip.
    let l = lay(&doc(room + 0.05 - 1.0 / 12_700.0));
    let Some(asc) = first_line(&l) else { panic!("a picture 1 EMU under 400.05pt should stay on page 1 ({} pages)", l.pages.len()) };
    assert!((asc - room).abs() < 0.001, "the picture is {asc}pt high, want {room}");
    assert!(first_line(&lay(&doc(room + 0.06))).is_none(), "a picture of 400.05pt should move on");
}

#[test]
fn a_picture_alone_in_multiple_spacing_fits_at_the_page_foot_without_its_leading() {
    // Word for Mac 16.93, a 56.7 pt picture alone in 1.5-spaced 12 pt text: at the foot of a page
    // it stays as soon as the picture fits above the bottom margin (57 pt of room: its bottom
    // 0.4 pt above it), the spacing and the font's descent running into the margin; at 56 pt it
    // moves on.
    use doc4me_doc::props::LineSpacing;
    let pic = 56.7;
    let doc = |spare: f32| {
        let mut d = Document::from_text("Text");
        let s = d.last_section.clone();
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(s.page_h - s.margin_bottom - s.margin_top - 20.0 - pic - spare);
        let mut q = doc4me_doc::Paragraph::with_text("", Default::default());
        q.props.line_spacing = Some(LineSpacing::Multiple(1.5));
        q.props.space_before = Some(0.0);
        q.insert_object(0, picture(56.7, pic, Default::default()), &Default::default()).unwrap();
        d.body.push(doc4me_doc::para_block(q));
        d
    };
    let on_first = |spare: f32| {
        let l = lay(&doc(spare));
        l.pages[0].items.iter().any(|i| matches!(i, Placed::Lines { para, l0, .. } if para.lines.get(*l0).is_some_and(|x| x.caret.0 >= pic)))
    };
    assert!(on_first(0.3), "the picture fits: it should stay on page 1");
    assert!(!on_first(-0.3), "the picture ends past the margin: it should move on");
}

#[test]
fn an_inline_picture_moves_with_its_runs_position() {
    // Word moves an inline picture up or down with its run's position (`w:position`): lowered,
    // it reaches below the baseline and the line grows down to hold it; raised, it rises off it.
    let line_of = |position: f32| {
        let mut d = Document::from_text("");
        let props = doc4me_doc::CharProps { position: Some(position), ..Default::default() };
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.insert_object(0, picture(40.0, 30.0, Default::default()), &props).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        let c = para.clusters.iter().find(|c| matches!(c.kind, para::ClKind::Object(_))).unwrap().clone();
        let line = para.lines[0].clone();
        let desc = para.styles[c.style as usize].descent;
        (c, line, desc)
    };
    // On the baseline.
    let (c, _, _) = line_of(0.0);
    assert_eq!((c.obj_h - c.obj_d, c.obj_d), (30.0, 0.0));
    // Lowered by its whole height: its top on the baseline, the line deep enough for it.
    let (c, line, _) = line_of(-30.0);
    assert_eq!((c.obj_h - c.obj_d, c.obj_d), (0.0, 30.0));
    assert!(line.top + line.height - line.baseline >= 30.0 - 0.01, "{line:?}");
    let r = display::inline_rect(Some(&picture(40.0, 30.0, Default::default())), 0.0, c.object_base(100.0), c.adv, c.obj_h, c.adv, true);
    assert_eq!((r.y, r.h), (100.0, 30.0));
    // Lowered further than that: the line reaches as far down, the picture's top staying on the
    // baseline (Word).
    let (c, line, _) = line_of(-500.0);
    assert_eq!((c.obj_h - c.obj_d, c.obj_d), (-470.0, 500.0));
    assert!(line.top + line.height - line.baseline >= 500.0 - 0.01, "{line:?}");
    let r = display::inline_rect(Some(&picture(40.0, 30.0, Default::default())), 0.0, c.object_base(100.0), c.adv, c.obj_h, c.adv, true);
    assert_eq!((r.y, r.h), (100.0, 30.0));
    // Raised: it stands clear of the baseline, as tall as before.
    let (c, _, _) = line_of(6.0);
    assert_eq!((c.obj_h - c.obj_d, c.obj_d), (36.0, -6.0));
    let r = display::inline_rect(Some(&picture(40.0, 30.0, Default::default())), 0.0, c.object_base(100.0), c.adv, c.obj_h, c.adv, true);
    assert_eq!((r.y, r.h), (64.0, 30.0));
}

#[test]
fn a_position_shift_moves_the_line_box_instead_of_growing_it() {
    use doc4me_doc::props::VertAlign;
    // docxide-pdf `shifted-text-position-7-mixed0` and `raised-empty-size12-position7`: Word moves
    // both edges of a raised or lowered run's box (ascent + raise, descent - raise, neither below
    // zero), so a line of only lowered text keeps the plain line's height, a line of only raised
    // text loses its descent, and a raised paragraph mark moves an empty line's box the same way.
    let props = |position: f32, vert_align: VertAlign| doc4me_doc::CharProps {
        font: Some("Source Sans 3".into()),
        size: Some(12.0),
        position: Some(position),
        vert_align: Some(vert_align),
        ..Default::default()
    };
    // Each line's (height, baseline below its top) for `text` at `text_pos` and a mark at
    // `mark_pos` aligned `mark_va`.
    let lines_va = |text: &str, (text_pos, mark_pos): (f32, f32), mark_va: VertAlign| {
        let mut p = doc4me_doc::Paragraph::new();
        p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
        if !text.is_empty() {
            p.runs.push(doc4me_doc::para::Run { len: text.len(), props: props(text_pos, VertAlign::Baseline) });
            p.text.push_str(text);
        }
        p.mark = props(mark_pos, mark_va);
        let mut d = Document::new();
        d.body = vec![doc4me_doc::para_block(p)];
        let l = lay(&d);
        let para = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.clone()) } else { None }).unwrap();
        para.lines.iter().map(|x| (x.height, x.baseline - x.top)).collect::<Vec<_>>()
    };
    let lines = |text: &str, pos: (f32, f32)| lines_va(text, pos, VertAlign::Baseline);
    let close = |a: (f32, f32), b: (f32, f32), what: &str| assert!((a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01, "{what}: {a:?} vs {b:?}");
    // The (height, baseline) of a line whose box is (`a`, `d`) moved by `r`.
    let moved = |(a, d): (f32, f32), r: f32| {
        let (a, d) = ((a + r).max(0.0), (d - r).max(0.0));
        (a + d, a)
    };
    let (h, asc) = lines("Hxg", (0.0, 0.0))[0];
    let desc = h - asc;
    // 7pt is more than the descent: a line of only raised text loses all of it.
    assert!(desc < 7.0 && asc > 7.0, "{asc} {desc}");
    let raised = (asc + 7.0, asc + 7.0);
    close(moved((asc, desc), 7.0), raised, "the helper");
    close(lines("Hxg", (-7.0, -7.0))[0], (h, asc - 7.0), "lowered text");
    close(lines("Hxg", (7.0, 7.0))[0], raised, "raised text");
    // Lowered further than its ascent: the ascent stops at nothing and the line grows by the rest.
    assert!(asc < 20.0);
    close(lines("Hxg", (-20.0, -20.0))[0], (desc + 20.0, 0.0), "text lowered past its ascent");
    close(lines("", (0.0, 0.0))[0], (h, asc), "empty paragraph");
    close(lines("", (0.0, 7.0))[0], raised, "raised empty mark");
    close(lines("", (0.0, -7.0))[0], (h, asc - 7.0), "lowered empty mark");
    // The empty line after a line break holds the mark.
    let br = |pos: (f32, f32), va: VertAlign| lines_va(&format!("Hxg{}", doc4me_doc::para::LINE_BREAK), pos, va);
    let broken = br((0.0, 7.0), VertAlign::Baseline);
    close(broken[0], (h, asc), "text before the break");
    close(*broken.last().unwrap(), raised, "raised mark after a line break");
    close(*br((0.0, -7.0), VertAlign::Baseline).last().unwrap(), (h, asc - 7.0), "lowered mark after a line break");
    // A superscript or subscript mark is as tall as a plain one (zenodo-022), moved by its position.
    for va in [VertAlign::Superscript, VertAlign::Subscript] {
        for r in [7.0, -7.0] {
            close(lines_va("", (0.0, r), va)[0], moved((asc, desc), r), &format!("{va:?} empty mark at {r}"));
            close(*br((0.0, r), va).last().unwrap(), moved((asc, desc), r), &format!("{va:?} mark at {r} after a line break"));
        }
    }
    // Unshifted text beside raised text keeps its descent: each run's box counts on its own.
    let mut p = doc4me_doc::Paragraph::new();
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
    for (text, position) in [("Hxg ", 0.0), ("max", 7.0)] {
        let props = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), position: Some(position), ..Default::default() };
        p.runs.push(doc4me_doc::para::Run { len: text.len(), props });
        p.text.push_str(text);
    }
    let mut d = Document::new();
    d.body = vec![doc4me_doc::para_block(p)];
    let l = lay(&d);
    let mixed = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.lines[0].clone()) } else { None }).unwrap();
    close((mixed.height, mixed.baseline - mixed.top), (asc + 7.0 + desc, asc + 7.0), "unshifted text beside raised text");
    // Unshifted text beside lowered text keeps its ascent, the lowered run its deeper descent.
    let mut p = doc4me_doc::Paragraph::new();
    p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
    for (text, position) in [("Hxg ", 0.0), ("max", -7.0)] {
        p.runs.push(doc4me_doc::para::Run { len: text.len(), props: props(position, VertAlign::Baseline) });
        p.text.push_str(text);
    }
    let mut d = Document::new();
    d.body = vec![doc4me_doc::para_block(p)];
    let l = lay(&d);
    let mixed = l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, .. } = it { Some(para.lines[0].clone()) } else { None }).unwrap();
    close((mixed.height, mixed.baseline - mixed.top), (asc + desc + 7.0, asc), "unshifted text beside lowered text");
}

/// A line's height with pictures raised or lowered and with legacy check boxes, in Word's numbers
/// (Arial at 10 and 20 pt, single, 1.15 and 1.5 spacing).
#[test]
fn lowered_pictures_and_check_boxes_take_words_line_heights() {
    use doc4me_doc::props::LineSpacing;
    // A paragraph at `m` spacing from a lead, a picture and how far its run is raised: the line's
    // height, its picture's top under the line's, and the font's height.
    let line_of = |lead: &str, m: f32, h: f32, raise: f32| {
        let mut d = Document::from_text(lead);
        let props = doc4me_doc::CharProps { position: Some(raise), ..Default::default() };
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(LineSpacing::Multiple(m));
        let at = p.len();
        p.insert_object(at, picture(40.0, h, Default::default()), &props).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        let c = para.clusters.iter().find(|c| matches!(c.kind, para::ClKind::Object(_))).unwrap();
        let (line, st) = (&para.lines[0], &para.styles[c.style as usize]);
        (line.height, line.baseline - (c.obj_h - c.obj_d).max(0.0) - line.top, st.ascent + st.descent)
    };
    for m in [1.0, 1.15, 1.5] {
        let share = |font: f32| (m - 1.0) * font;
        // Alone, lowered or not: the picture's height and the spacing's share, its top the line's.
        for lowered in [0.0, 10.0, 30.0] {
            let (h, top, font) = line_of("", m, 30.0, -lowered);
            assert!((h - 30.0 - share(font)).abs() < 0.01 && top.abs() < 0.01, "lowered {lowered} at {m}: {h}, {top}");
        }
        // Raised: as far as it reaches.
        let (h, top, font) = line_of("", m, 30.0, 10.0);
        assert!((h - 40.0 - share(font)).abs() < 0.01 && top.abs() < 0.01, "raised at {m}: {h}, {top}");
        // Shorter than the font: the font's height, and it ends at the font's bottom.
        for (raise, reach) in [(0.0, 6.0), (-3.0, 6.0), (3.0, 9.0)] {
            let (h, top, font) = line_of("", m, 6.0, raise);
            assert!((h - font * m).abs() < 0.01 && (top - (font - reach)).abs() < 0.01, "{raise} at {m}: {h}, {top}");
        }
        // Lowered further than its height: as far down as it's lowered, the font's height at least,
        // its top on the baseline (Word: a 6 pt picture lowered 10 pt takes the font's 11.5 pt,
        // lowered 30 pt 30 pt; beside text, the text's ascent and the 30 pt).
        let (h, top, font) = line_of("", m, 6.0, -10.0);
        assert!((h - font * m).abs() < 0.01 && (top - (font - 10.0)).abs() < 0.01, "6 lowered 10 at {m}: {h}, {top}");
        let (h, top, font) = line_of("", m, 6.0, -30.0);
        assert!((h - 30.0 - share(font)).abs() < 0.01 && top.abs() < 0.01, "6 lowered 30 at {m}: {h}, {top}");
        let (h, top, font) = line_of("x", m, 6.0, -30.0);
        let asc = h - 30.0 - share(font);
        assert!(asc > 0.0 && asc < font && (top - asc).abs() < 0.01, "6 lowered 30 beside text at {m}: {h}, {top}");
        // Beside text, lowered: the text's ascent is no matter, the picture reaching further.
        let (h, top, font) = line_of("x", m, 30.0, -10.0);
        assert!((h - 30.0 - share(font)).abs() < 0.01 && top.abs() < 0.01, "beside text at {m}: {h}, {top}");
    }
    // Exact spacing keeps the line's box and its baseline: a picture lowered past its height sits
    // where one lowered by its height does.
    let exact = |raise: f32| {
        let mut d = Document::from_text("x");
        let props = doc4me_doc::CharProps { position: Some(raise), ..Default::default() };
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
        let at = p.len();
        p.insert_object(at, picture(40.0, 6.0, Default::default()), &props).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        (para.lines[0].height, para.lines[0].baseline - para.lines[0].top)
    };
    let (h, base) = exact(-6.0);
    assert!((h - 20.0).abs() < 0.01, "{h}");
    assert_eq!(exact(-30.0), (h, base));
    // A check box sizes its line as text of its size, alone or beside text.
    let box_line = |lead: &str, m: f32, size: u32| {
        let mut d = Document::from_text(lead);
        let form = checkbox(Some(size as f32 / 2.0));
        let field = InlineObject::Field {
            instr: "FORMCHECKBOX".into(),
            result: String::new(),
            locked: false,
            dirty: false,
            code: false,
            form: Some(Box::new(form)),
        };
        let props = doc4me_doc::CharProps { size: Some(10.0), ..Default::default() };
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        p.props.line_spacing = Some(LineSpacing::Multiple(m));
        let at = p.len();
        p.insert_object(at, field, &props).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        let st = &para.styles[para.clusters.last().unwrap().style as usize];
        (para.lines[0].height, st.ascent + st.descent)
    };
    for m in [1.0, 1.5] {
        let (h, font) = box_line("", m, 40);
        assert!((h - font * 2.0 * m).abs() < 0.01, "a 20 pt box in 10 pt text at {m}: {h}, font {font}");
    }
}

/// A tall picture bottom-aligned on the Margin in the header: the rendered body bottom (a footer
/// taller than its margin) lifts it into the header's lines. The body top was measured with the
/// declared margins, where it stays clear of them, so a picture that wraps text keeps that
/// placement and the header's lines stay above the body; one behind the text follows the body.
#[test]
fn header_margin_wrap_keeps_measured_header_height() {
    use doc4me_doc::para::{Anchor, Float, FloatAlign, Wrap};
    for wrap in [Wrap::BehindText, Wrap::Square] {
        let mut doc = Document::from_text("Body on page one\nBody on page two");
        doc.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
        doc.settings.even_odd_headers = true;
        let s = &mut doc.last_section;
        s.margin_top = 20.0;
        s.margin_bottom = 20.0;
        s.header = 36.0;
        s.footer = 36.0;
        let (pw, ph) = (s.page_w, s.page_h);
        // Five 10 pt header lines from 36 to 86; the footer's five lines top at ph - 86. Bottom
        // on the declared margin the picture's top is 116, below the lines; on the footer's top
        // it is 50, across them.
        let h = ph - 136.0;
        let mut hp = boundary_header_para();
        let float = Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Margin, v_align: Some(FloatAlign::End), ..Default::default() };
        hp.insert_object(0, rect_shape(pw, h, float), &Default::default()).unwrap();
        let header = doc.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp)]);
        doc.last_section.headers.default = Some(header);
        doc.last_section.headers.even = Some(header);
        let footer = doc.add_part(doc4me_doc::PartKind::Footer, vec![doc4me_doc::para_block(boundary_header_para())]);
        doc.last_section.footers.default = Some(footer);
        let laid = lay(&doc);
        assert_eq!(laid.pages.len(), 2);
        assert_eq!(laid.pages[1].hf_slot, HfSlot::Even);
        for page in &laid.pages {
            assert_eq!(page.header_story, Some(header));
            assert_eq!((page.body.y, page.body.bottom()), (86.0, ph - 86.0), "{wrap:?}: body {:?}", page.body);
            let tops: Vec<f32> = page.header.iter().filter_map(|i| if let Placed::Lines { y, .. } = i { Some(*y) } else { None }).collect();
            assert_eq!(tops, [36.0], "{wrap:?}, page {}: header stays where its height was measured", page.number);
            let expected = if wrap == Wrap::Square { ph - 20.0 - h } else { page.body.bottom() - h };
            let rects = shapes(&page.header);
            assert_eq!(rects.len(), 1);
            assert!((rects[0].y - expected).abs() < 0.01, "{wrap:?}, page {}: {:?}, expected {expected}", page.number, rects[0]);
        }
    }
}

/// #9226: a distinct even-page header is not measured for `page.body.y`, so it keeps its
/// rendered margin-area layout.
#[test]
fn even_page_header_does_not_retry_with_declared_margins() {
    use doc4me_doc::para::{Anchor, Float, FloatAlign, Wrap};
    let even_shape_y = |wrap: Wrap| {
        let mut doc = Document::from_text(&"Body\n".repeat(120));
        doc.settings.even_odd_headers = true;
        let s = &mut doc.last_section;
        s.margin_top = 20.0;
        s.margin_bottom = 20.0;
        s.header = 36.0;
        s.footer = 36.0;
        let (pw, ph) = (s.page_w, s.page_h);
        // Short default header/footer so `page.body.y == 36.0 + 10.0 = 46.0` (smaller than the even header).
        let def_h =
            doc.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Odd", Default::default()))]);
        let def_f = doc.add_part(doc4me_doc::PartKind::Footer, vec![doc4me_doc::para_block(boundary_header_para())]);
        let mut hp = boundary_header_para();
        let float = Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Margin, v_align: Some(FloatAlign::End), ..Default::default() };
        hp.insert_object(0, rect_shape(pw, ph - 136.0, float), &Default::default()).unwrap();
        let even_h = doc.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(hp)]);
        let s = &mut doc.last_section;
        s.headers.default = Some(def_h);
        s.headers.even = Some(even_h);
        s.footers.default = Some(def_f);
        let laid = lay(&doc);
        assert!(laid.pages.len() >= 2);
        let page = &laid.pages[1];
        assert_eq!(page.header_story, Some(even_h));
        assert_eq!(page.hf_slot, HfSlot::Even);
        let rect = shapes(&page.header)[0];
        let expected = page.body.bottom() - (ph - 136.0);
        assert!((rect.y - expected).abs() < 0.01, "{wrap:?}: {rect:?}, expected {expected}");
        rect.y
    };
    assert!((even_shape_y(Wrap::Square) - even_shape_y(Wrap::BehindText)).abs() < 0.01);
}

/// A cell that sets only some of its margins takes the others from the table: a row of a line 11 pt
/// high grows with the table's top and bottom margins though its cell has a left one of its own.
#[test]
fn a_cells_partial_margins_leave_the_others_to_the_table() {
    let height = |top, bottom| {
        let mut table = Table::new(1, 1, 200.0);
        table.props.style = None;
        table.props.cell_margins = Some([top, 2.25, bottom, 2.75]);
        let cell = &mut table.rows[0].cells[0];
        cell.props.partial_margins = Some([None, Some(0.0), None, None]);
        assert_eq!(cell.props.resolved_margins([top, 2.25, bottom, 2.75]), [top, 0.0, bottom, 2.75]);
        let mut para = Paragraph::with_text("Point", Default::default());
        para.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(11.0));
        (para.props.space_before, para.props.space_after) = (Some(0.0), Some(0.0));
        cell.blocks = vec![doc4me_doc::para_block(para)];
        let mut doc = Document::new();
        doc.body = vec![std::sync::Arc::new(Block::Table(table))];
        let l = lay(&doc);
        l.pages[0].items.iter().find_map(|i| if let Placed::Cell { rect, .. } = i { Some(rect.h) } else { None }).unwrap()
    };
    assert!((height(2.75, 2.75) - 16.5).abs() < 0.01);
    assert!((height(6.0, 8.0) - 25.0).abs() < 0.01);
}

/// A turned inline picture whose file kept no room for the turn: Word keeps its line to the frame
/// (Word 2007 layout), or to the frame with width and height exchanged near a quarter turn (Word
/// 2013 and later), and cuts what overhangs the line at its top and bottom.
#[test]
fn a_turned_inline_picture_without_room_keeps_its_line_to_the_frame() {
    use doc4me_doc::para::Float;
    let room = |rot: f32, effect: [f32; 4], compat: u32| {
        let float = Float { rot, effect, ..Default::default() };
        let mut d = Document::from_text("");
        d.settings.compat_mode = compat;
        if let Some(Block::Para(p)) = d.body.get_mut(0).map(std::sync::Arc::make_mut) {
            p.insert_object(0, picture(120.0, 60.0, float.clone()), &Default::default()).unwrap();
        }
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        let c = para.clusters.iter().find(|c| matches!(c.kind, para::ClKind::Object(_))).unwrap();
        // Drawn unscaled, centred in that room.
        let r = display::inline_rect(Some(&picture(120.0, 60.0, float)), 0.0, 200.0, c.adv, c.obj_h, c.adv, compat >= 15);
        assert!((r.w - 120.0).abs() < 0.01 && (r.h - 60.0).abs() < 0.01, "{rot}° compat {compat}: {r:?}");
        assert!((r.x + r.w / 2.0 - c.adv / 2.0).abs() < 0.01 && (r.y + r.h / 2.0 - (200.0 - c.obj_h / 2.0)).abs() < 0.01, "{rot}°: {r:?}");
        // Only one that overhangs its line is cut.
        let (sin, cos) = (rot.to_radians().sin().abs(), rot.to_radians().cos().abs());
        let overhangs = effect == [0.0; 4] && c.obj_h < 120.0 * sin + 60.0 * cos - 0.1;
        let clips: Vec<Rect> = display::page_display(&d, &l.pages[0], &Default::default())
            .iter()
            .filter_map(|i| if let display::Draw::Clip { rect, .. } = i { Some(*rect) } else { None })
            .collect();
        assert_eq!(clips.len(), usize::from(overhangs), "{rot}° compat {compat}: {clips:?}");
        if let Some(band) = clips.first() {
            assert!(band.h >= c.obj_h && band.w > 4000.0, "{band:?}");
        }
        (c.adv.round(), c.obj_h.round())
    };
    let bare = [0.0; 4];
    assert_eq!(room(90.0, bare, 12), (120.0, 60.0));
    assert_eq!(room(45.0, bare, 12), (120.0, 60.0));
    assert_eq!(room(180.0, bare, 12), (120.0, 60.0));
    assert_eq!(room(90.0, bare, 15), (60.0, 120.0));
    assert_eq!(room(45.0, bare, 15), (60.0, 120.0));
    assert_eq!(room(135.0, bare, 15), (120.0, 60.0));
    assert_eq!(room(270.0, bare, 15), (60.0, 120.0));
    // Room recorded, as Word and Doc4Me write it: the turned bounds, in any layout.
    assert_eq!(room(90.0, [-30.0, 30.0, -30.0, 30.0], 12), (60.0, 120.0));
    let pad = |w: f32, h: f32| (Float { rot: 45.0, ..Default::default() }).spin_pad(w, h);
    let (x, y) = pad(120.0, 60.0);
    assert_eq!(room(45.0, [x, y, x, y], 15), (127.0, 127.0));
}
