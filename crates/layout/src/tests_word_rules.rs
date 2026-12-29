//! Word's rules for text boxes in groups, narrow and turned table cells, row borders, and notes that
//! run on: tests adapted from WordCraft's.

use doc4me_doc::props::{Border, BorderStyle, Borders, TextDirection};
use doc4me_doc::{Block, Document, InlineObject, Paragraph, Path, Pos, StoryRef, Table};
use doc4me_geom::Rect;

use super::tests::{box_rect, lay, note_pieces, para_at, rect_shape, rules_on_page0, shapes, text_box};
use super::tests_rows::in_wrap_test_font;
use super::*;

/// A document of `body` one-line paragraphs, the last of them referencing a footnote of `note`
/// sentences, with widow control `widow` in the note; the note's id.
fn long_note_after(body: usize, note: usize, widow: bool) -> (Document, u32) {
    let mut d = Document::from_text(&"Body text line.\n".repeat(body));
    in_wrap_test_font(&mut d);
    let mut p = doc4me_doc::Paragraph::with_text(&"A long footnote that runs on. ".repeat(note), Default::default());
    p.props.widow_control = Some(widow);
    p.props.space_after = Some(0.0);
    let id = d.add_part(doc4me_doc::PartKind::Footnote, vec![doc4me_doc::para_block(p)]);
    d.insert_object(
        &Pos::body(body.saturating_sub(1), 4),
        InlineObject::NoteRef { kind: doc4me_doc::para::NoteKind::Footnote, id, custom: String::new() },
        &Default::default(),
    )
    .unwrap();
    (d, id)
}

/// A single word longer than an at-least row's minimum height (0.3 cm / ~8.5 pt) breaks across
/// multiple lines instead of growing the row, and letters wider than that minimum overhang the
/// row along its length, as long as the wrapped lines fit across the column.
#[test]
fn a_word_longer_than_min_height_does_not_grow_an_at_least_row() {
    use doc4me_doc::props::HeightRule;
    let min_h = 8.5;
    for turn in [TextDirection::Up, TextDirection::Down] {
        let mut d = Document::from_text("After");
        let mut t = Table::new(1, 1, 160.0);
        t.props.style = None;
        t.rows[0].props.height = Some(min_h);
        t.rows[0].props.height_rule = HeightRule::AtLeast;
        t.rows[0].cells[0].props.text_direction = turn;
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("WWWW", Default::default()))];
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let (rect, clip) = l.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                Placed::Cell { rect, cell: 0, .. } => Some((*rect, false)),
                _ => None,
            })
            .unwrap();
        assert!((rect.h - min_h).abs() < 0.01, "{turn:?}: cell grew past min height {min_h}: {rect:?}");
        assert!(!clip, "{turn:?}: an at-least row does not clip overflowing text");
        let (lines, extent) = l.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                Placed::Lines { para, l0, l1, path, .. } if path.0 == [0, 0, 0, 0] => {
                    let lines = l1 - l0;
                    let extent = para.lines.get(*l0..*l1).unwrap_or(&[]).iter().filter_map(|line| line.xs.last().copied()).fold(0.0f32, f32::max);
                    Some((lines, extent))
                }
                _ => None,
            })
            .unwrap();
        assert!(lines > 1, "{turn:?}: word should break across multiple lines, got {lines}");
        assert!(extent > min_h, "{turn:?}: letters should overhang the min height {min_h}, got {extent}");
    }
}

#[test]
fn a_reformatted_empty_paragraphs_pilcrow_takes_its_new_font_in_a_warm_layout() {
    // Select all of "A", "", "B" and change the font: the empty paragraph's ¶ changes with it,
    // even when the layout cache still holds the paragraph from before.
    let mut d = Document::from_text("A\n\nB");
    let opts = display::DisplayOptions { marks: true, ..Default::default() };
    let pilcrows = |d: &Document, l: &DocLayout| -> Vec<Option<u32>> {
        display::page_display(d, &l.pages[0], &opts)
            .iter()
            .filter_map(|i| match i {
                display::Draw::Mark { ch: '¶', font, .. } => Some(font.map(|f| f.face.id())),
                _ => None,
            })
            .collect()
    };
    let mut cache = LayoutCache::new();
    let before = pilcrows(&d, &layout(&d, &mut cache, &LayoutOptions::default()));
    d.format_range(&Pos::body(0, 0), &Pos::body(2, 1), &|c| c.font = Some("Source Serif 4".into())).unwrap();
    let warm = pilcrows(&d, &layout(&d, &mut cache, &LayoutOptions::default()));
    let fresh = pilcrows(&d, &lay(&d));
    assert_ne!(before[1], fresh[1], "the new font changes the empty paragraph's ¶: {before:?} {fresh:?}");
    assert_eq!(warm, fresh, "a warm layout draws the marks as a fresh one does");
}

/// A text box inside a group (Word's cards of a coloured bar and a text box) is text to
/// a click, as a text box on its own is: the click edits its text instead of grabbing the
/// group. The group's other members still grab the group.
#[test]
fn a_grouped_text_box_is_text_to_a_click() {
    let mut d = Document::from_text("body text");
    let id = d.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("inside", Default::default()))]);
    let shape = |kind, w, h, story| InlineObject::Shape {
        kind,
        w,
        h,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float: Default::default(),
        story,
        freeform: None,
        effects: Default::default(),
        extra: Default::default(),
    };
    let float = doc4me_doc::para::Float {
        wrap: doc4me_doc::para::Wrap::InFrontOfText,
        h_rel: doc4me_doc::para::Anchor::Page,
        v_rel: doc4me_doc::para::Anchor::Page,
        x: 100.0,
        y: 300.0,
        ..Default::default()
    };
    let group = InlineObject::Group {
        w: 200.0,
        h: 100.0,
        float,
        ch_w: 200.0,
        ch_h: 100.0,
        children: vec![
            doc4me_doc::para::GroupChild { x: 0.0, y: 0.0, obj: shape(doc4me_doc::para::ShapeKind::Rectangle, 200.0, 30.0, None) },
            doc4me_doc::para::GroupChild { x: 0.0, y: 40.0, obj: shape(doc4me_doc::para::ShapeKind::TextBox, 200.0, 60.0, Some(id)) },
        ],
        canvas: None,
    };
    d.insert_object(&Pos::body(0, 0), group, &Default::default()).unwrap();
    let l = lay(&d);
    // Inside the text box: its story, and no object to grab.
    assert_eq!(l.story_at(0, 200.0, 370.0), Some(StoryRef::Part(id)));
    assert_eq!(l.object_at(0, 200.0, 370.0, 4.0), None);
    assert_eq!(l.text_box_story(id, 0), Some(StoryRef::Body), "the box's text sits in the body");
    // On the bar, and on the text box's border: the group.
    for (x, y) in [(200.0, 315.0), (200.0, 340.5)] {
        let hit = l.object_at(0, x, y, 4.0).unwrap_or_else(|| panic!("the group at {x}, {y}"));
        assert_eq!((hit.path.clone(), hit.text_box), (Path::top(0), None));
    }
    assert_ne!(l.story_at(0, 200.0, 315.0), Some(StoryRef::Part(id)));
    // The group keeps its text box's area relative to itself, so the area moves with it.
    let Some(Placed::Object { rect, group_boxes, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Object { .. })) else { panic!() };
    assert_eq!((rect.x, rect.y), (100.0, 300.0));
    assert_eq!(group_boxes.as_slice(), [(doc4me_geom::Rect::new(0.0, 40.0, 200.0, 60.0), id)]);
}

/// A group's text box areas turn with the group (a group in a cell or text box whose
/// text runs down the page) and are found in headers and footers too.
#[test]
fn grouped_text_box_areas_turn_with_the_group_and_work_in_headers() {
    let id = 7;
    let group = |rect| Placed::Object {
        rect,
        spin: Default::default(),
        story: StoryRef::Part(1),
        path: Path::top(0),
        off: 0,
        text_box: None,
        wrap: Default::default(),
        origin: Default::default(),
        group_boxes: vec![(doc4me_geom::Rect::new(0.0, 40.0, 200.0, 60.0), id)],
    };
    let mut g = group(doc4me_geom::Rect::new(0.0, 0.0, 200.0, 100.0));
    g.turn(TextDirection::Down, 300.0, 50.0);
    let Placed::Object { rect, group_boxes, .. } = &g else { panic!() };
    let want = crate::turn_rect(TextDirection::Down, 300.0, 50.0, doc4me_geom::Rect::new(0.0, 40.0, 200.0, 60.0));
    let (r, _) = group_boxes[0];
    assert_eq!(doc4me_geom::Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h), want);
    // A header's group: its box is where a click in the header edits text.
    let page = Page { header: vec![group(doc4me_geom::Rect::new(100.0, 30.0, 200.0, 100.0))], ..Default::default() };
    let l = DocLayout { pages: vec![page], ..Default::default() };
    assert_eq!(l.header_footer_text_box_at(0, 150.0, 100.0), Some(id));
    assert_eq!(l.header_footer_text_box_at(0, 150.0, 40.0), None, "the group's bar is not text");
}

/// Where two text boxes of one group overlap, a click enters the one painted on top (the
/// last member), in the body and in a header alike.
#[test]
fn click_in_overlapping_grouped_text_boxes_enters_the_top_one() {
    let (low, top) = (3, 4);
    let group = |rect| Placed::Object {
        rect,
        spin: Default::default(),
        story: StoryRef::Part(1),
        path: Path::top(0),
        off: 0,
        text_box: None,
        wrap: Default::default(),
        origin: Default::default(),
        group_boxes: vec![(doc4me_geom::Rect::new(0.0, 0.0, 100.0, 100.0), low), (doc4me_geom::Rect::new(50.0, 50.0, 100.0, 100.0), top)],
    };
    let page = Page {
        items: vec![group(doc4me_geom::Rect::new(100.0, 100.0, 150.0, 150.0))],
        header: vec![group(doc4me_geom::Rect::new(100.0, 100.0, 150.0, 150.0))],
        ..Default::default()
    };
    let l = DocLayout { pages: vec![page], ..Default::default() };
    // Overlap (page 175, 175 is inside both boxes): the top box takes the click, and typing.
    assert_eq!(l.story_at(0, 175.0, 175.0), Some(StoryRef::Part(top)));
    assert_eq!(l.header_footer_text_box_at(0, 175.0, 175.0), Some(top));
    // Outside the overlap each box still answers for itself.
    assert_eq!(l.story_at(0, 110.0, 110.0), Some(StoryRef::Part(low)));
    assert_eq!(l.story_at(0, 240.0, 240.0), Some(StoryRef::Part(top)));
}

#[test]
fn a_press_inside_a_text_box_over_a_picture_goes_to_its_text() {
    // A form scanned as a picture, with text boxes laid over it to fill in: a press inside a box
    // grabbed the picture under it, so the box's text could not be reached.
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let float = |wrap: Wrap, z: u32| Float {
        wrap,
        h_rel: Anchor::Column,
        v_rel: Anchor::Paragraph,
        x: 0.0,
        y: 0.0,
        dist: 0.0,
        z_order: z,
        ..Default::default()
    };
    let form = |wrap: Wrap, picture_z: u32, rot: f32| {
        let mut d = Document::from_text("Form");
        let picture = InlineObject::Image {
            media: "form".into(),
            w: 300.0,
            h: 400.0,
            alt: String::new(),
            float: float(wrap, picture_z),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        d.insert_object(&Pos::body(0, 0), picture, &Default::default()).unwrap();
        let id = text_box(&mut d, 0, "Name", 200.0, 100.0, Float { x: 50.0, y: 150.0, rot, ..float(wrap, 2) });
        (lay(&d), id)
    };
    let (l, id) = form(Wrap::InFrontOfText, 1, 0.0);
    let b = box_rect(&l, id);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    // Inside the box: its text, not the picture under it.
    assert!(l.object_at(0, cx, cy, 4.0).is_none());
    assert_eq!(l.story_at(0, cx, cy), Some(StoryRef::Part(id)));
    // The box's border grabs the box; the picture around the box grabs the picture.
    assert_eq!(l.object_at(0, b.x + 1.0, cy, 4.0).map(|o| o.text_box), Some(Some(id)));
    assert_eq!(l.object_at(0, cx, b.y - 40.0, 4.0).map(|o| o.text_box), Some(None));
    // A picture in front of the box still grabs where it covers it.
    let (l, id) = form(Wrap::InFrontOfText, 3, 0.0);
    let b = box_rect(&l, id);
    assert_eq!(l.object_at(0, b.x + b.w / 2.0, b.y + b.h / 2.0, 4.0).map(|o| o.text_box), Some(None));
    // A box turned a quarter covers a tall strip: a press in it, below its unturned frame, is its
    // text for both the object and the story hit test.
    let (l, id) = form(Wrap::InFrontOfText, 1, 90.0);
    let b = box_rect(&l, id);
    let (cx, y) = (b.x + b.w / 2.0, b.y + b.h / 2.0 + 80.0);
    assert!(!b.contains(doc4me_geom::Point::new(cx, y)), "{b:?}");
    assert!(l.object_at(0, cx, y, 4.0).is_none());
    assert_eq!(l.story_at(0, cx, y), Some(StoryRef::Part(id)));
    assert_eq!(l.hit(0, cx, y, StoryRef::Part(id)).map(|p| p.story), Some(StoryRef::Part(id)));
    // Both behind the text, away from the body text: the same, and a picture stacked above the
    // box still grabs.
    let (l, id) = form(Wrap::BehindText, 1, 0.0);
    let b = box_rect(&l, id);
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    assert!(l.object_at(0, cx, cy, 4.0).is_none());
    assert_eq!(l.story_at(0, cx, cy), Some(StoryRef::Part(id)));
    let (l, id) = form(Wrap::BehindText, 3, 0.0);
    let b = box_rect(&l, id);
    assert_eq!(l.object_at(0, b.x + b.w / 2.0, b.y + b.h / 2.0, 4.0).map(|o| o.text_box), Some(None));
}

/// Cell confinement uses the finite, nonnegative width that float placement actually draws.
#[test]
fn cell_float_bounds_use_the_placed_width() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let place = |width, x, wrap, outside_cell| {
        let mut d = Document::from_text("Body");
        let mut t = Table::new(1, 2, 468.0);
        let mut p = doc4me_doc::Paragraph::with_text("cell", Default::default());
        let f = Float { wrap, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x, dist: 9.0, outside_cell, ..Default::default() };
        p.insert_object(0, rect_shape(width, 48.0, f), &Default::default()).unwrap();
        t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(p)];
        d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
        let objects = shapes(&lay(&d).pages[0].items);
        assert_eq!(objects.len(), 1);
        objects[0]
    };
    // Invalid stored widths are placed as zero-width objects; offsets at either side must
    // match an explicitly zero-width object, rather than inventing extra room in the cell.
    for offset in [-95.0, 300.0] {
        let zero = place(0.0, offset, Wrap::Tight, false);
        for stored in [-100.0, f32::NEG_INFINITY, f32::NAN] {
            let placed = place(stored, offset, Wrap::Tight, false);
            assert_eq!(placed.w, 0.0);
            assert!((placed.x - zero.x).abs() < 0.01, "stored width {stored}, offset {offset}: {placed:?} vs {zero:?}");
        }
        // Neither opt-out path gains confinement from the width normalization.
        for (wrap, outside_cell) in [(Wrap::InFrontOfText, false), (Wrap::Tight, true)] {
            let zero = place(0.0, offset, wrap, outside_cell);
            let negative = place(-100.0, offset, wrap, outside_cell);
            assert_eq!(negative.w, zero.w);
            assert!((negative.x - zero.x).abs() < 0.01);
        }
    }
}

#[test]
fn a_footnote_beneath_the_text_stays_under_it_when_it_continues() {
    // Footnotes placed beneath the text (`w:pos w:val="beneathText"`) start right under the page's
    // last line even when one continues on the next page: the room left stays below them, not
    // above the separator as for notes at the page bottom.
    use doc4me_doc::section::{NotePos, NoteProps};
    let mut gaps = Vec::new();
    for body in 11..24 {
        let (mut d, id) = long_note_after(body, 60, false);
        d.settings.footnote_pr = NoteProps { pos: Some(NotePos::BeneathText), ..Default::default() };
        let l = lay(&d);
        let pieces = note_pieces(&l, id);
        assert!(pieces.len() >= 2 && pieces[0].0 == 0, "{body}: {pieces:?}");
        let body_bottom = l.pages[0]
            .items
            .iter()
            .filter_map(
                |it| if let Placed::Lines { story: StoryRef::Body, y, para, l0, l1, .. } = it { item_bottom(*y, para, *l0, *l1) } else { None },
            )
            .fold(0.0f32, f32::max);
        gaps.push(pieces[0].3 - body_bottom);
    }
    // Under the last line by the default separator's height, whatever the body's length.
    assert!(gaps.iter().all(|g| (g - crate::NOTE_SEP).abs() < 0.05), "the note starts the separator's height under the text: {gaps:?}");
}

#[test]
fn a_footnote_continued_onto_pages_of_notes_stays_above_the_bottom_margin_when_centred() {
    // A centred (or bottom-aligned) section whose last page's note runs on over pages of notes
    // alone: each page is aligned once, before its notes are placed, so no note line is moved
    // past the bottom margin by aligning a page again after its notes went on it.
    use doc4me_doc::props::VAlign as PageVAlign;
    let bottom = Document::default().last_section.page_h - Document::default().last_section.margin_bottom;
    for va in [PageVAlign::Center, PageVAlign::Bottom] {
        let (mut d, id) = long_note_after(3, 400, false);
        d.last_section.valign = va;
        let l = lay(&d);
        let pieces = note_pieces(&l, id);
        assert!(pieces.iter().map(|p| p.0).max().unwrap_or(0) >= 2, "{va:?}: the note runs over pages of notes alone: {pieces:?}");
        for (pi, p) in l.pages.iter().enumerate() {
            for it in &p.items {
                if let Placed::Lines { story: StoryRef::Part(s), para, l0, l1, y, .. } = it
                    && *s == id
                {
                    let end = item_bottom(*y, para, *l0, *l1).unwrap();
                    assert!(end <= bottom + 0.05, "{va:?}: page {pi} note lines end at {end}, below the bottom margin {bottom}");
                }
            }
        }
    }
}

#[test]
fn percentage_cell_widths_size_the_columns_whichever_rows_ask() {
    // Measured in Word (A4, 451.3 pt between the margins; 468 pt here): a 40/10/10/40 header row
    // over rows without cell widths lays out 40/10/10/40 of the table, from the grid
    // 107.3/37.2/32/283.9 pt a document saved. The same with the row in the middle, in a fixed
    // table, with the table 100% wide or without a width; 144 pt for 40% of a 360 pt table; and
    // 20/5/5/20 scaled up to fill the table.
    let starts = |t: Table| {
        let mut d = Document::from_text("After");
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let x: Vec<f32> = (0..4)
            .map(|c| {
                let [(x, _, _)] = para_at(&l, &[0, 2, c, 0])[..] else { panic!("cell {c} missing") };
                x
            })
            .collect();
        x.iter().map(|v| v - x[0]).collect::<Vec<_>>()
    };
    let table = |pct_row: usize, pcts: [f32; 4]| {
        let mut t = Table::new(4, 4, 460.3);
        t.grid = vec![107.3, 37.2, 31.95, 283.85];
        for (r, row) in t.rows.iter_mut().enumerate() {
            for (cell, p) in row.cells.iter_mut().zip(pcts) {
                cell.props.width = None;
                cell.props.width_pct = (r == pct_row).then_some(p);
                cell.blocks = vec![doc4me_doc::para_block(Paragraph::with_text("A", Default::default()))];
            }
        }
        t
    };
    let near = |got: Vec<f32>, want: [f32; 4]| {
        assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.01), "columns start at {got:?}, not {want:?}");
    };
    let of = |w: f32| [0.0, w * 0.4, w * 0.5, w * 0.6];
    near(starts(table(0, [40.0, 10.0, 10.0, 40.0])), of(468.0));
    near(starts(table(1, [40.0, 10.0, 10.0, 40.0])), of(468.0));
    near(starts(table(0, [20.0, 5.0, 5.0, 20.0])), of(468.0));
    // A fixed table without a width of its own keeps its grid's 460.3 pt; 100% wide, it takes
    // the text width.
    let mut fixed = table(0, [40.0, 10.0, 10.0, 40.0]);
    fixed.props.fixed = true;
    near(starts(fixed.clone()), of(460.3));
    fixed.props.width_pct = Some(100.0);
    near(starts(fixed), of(468.0));
    let mut full = table(0, [40.0, 10.0, 10.0, 40.0]);
    full.props.width_pct = Some(100.0);
    near(starts(full), of(468.0));
    let mut narrow = table(0, [20.0, 5.0, 5.0, 20.0]);
    narrow.props.width = Some(360.0);
    near(starts(narrow), of(360.0));
    // A row that starts one column in gives its percentages to the columns it covers: 10/10/40
    // there agree with the header row's 10/10/40 over the last three columns.
    let mut shifted = table(0, [40.0, 10.0, 10.0, 40.0]);
    shifted.rows[1].props.grid_before = 1;
    shifted.rows[1].cells.remove(0);
    for (cell, p) in shifted.rows[1].cells.iter_mut().zip([10.0, 10.0, 40.0]) {
        cell.props.width_pct = Some(p);
    }
    near(starts(shifted), of(468.0));
    // Past 100% Word gives every column but the last its share of the table and the last what
    // is left: 44/11/11/44 starts the columns at 44%, 55% and 66%. At 60/20/20/60 nothing is left,
    // so the last column takes its longest word and the other three give up the same width.
    near(starts(table(0, [44.0, 11.0, 11.0, 44.0])), [0.0, 0.44, 0.55, 0.66].map(|f| f * 468.0));
    let over = starts(table(0, [60.0, 20.0, 20.0, 60.0]));
    let lost = [0.6 * 468.0 - over[1], 0.2 * 468.0 - (over[2] - over[1]), 0.2 * 468.0 - (over[3] - over[2])];
    assert!(lost[0] > 1.0 && lost.iter().all(|l| (l - lost[0]).abs() < 0.01), "columns start at {over:?}");
    // A fixed table gives the last column 2 pt and clips its text to the cell instead; the
    // others share the rest of its 460.3 pt (Word: 275.5, 91.5, 91 and 2 pt).
    let mut fixed_over = table(0, [60.0, 20.0, 20.0, 60.0]);
    fixed_over.props.fixed = true;
    for row in &mut fixed_over.rows {
        row.cells[3].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("Lorem ipsum", Default::default()))];
    }
    near(starts(fixed_over.clone()), [0.0, 0.6, 0.8, 1.0].map(|f| f * (460.3 - 2.0)));
    let mut d = Document::from_text("After");
    d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(fixed_over)).unwrap();
    let l = lay(&d);
    let cells: Vec<(usize, f32, bool)> = l.pages[0]
        .items
        .iter()
        .filter_map(|i| {
            if let Placed::Cell { cell, rect, row: 0, .. } = i {
                let clip = display::page_display(&d, &l.pages[0], &Default::default())
                    .iter()
                    .any(|c| matches!(c, display::Draw::Clip { rect: r, .. } if (r.x - rect.x).abs() < 0.1));
                Some((*cell, rect.w, clip))
            } else {
                None
            }
        })
        .collect();
    assert!(cells.iter().any(|&(c, w, clip)| c == 3 && (w - 2.0).abs() < 0.01 && clip), "the last cell is 2 pt and clipped: {cells:?}");
    assert!(cells.iter().all(|&(c, _, clip)| c == 3 || !clip), "only the last cell is clipped: {cells:?}");
    // When the columns before the last already pass 100% (80/40/40/20), Word gives them their
    // shares left to right until the width runs out, and the table keeps its width: in a fixed
    // table the third and fourth columns get 2 pt, the shares being of 460.3 - 4 pt; in an
    // autofit table they get their longest words, the first two giving up the same width.
    let widths = |t: Table| {
        let mut d = Document::from_text("After");
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let mut w: Vec<(usize, f32)> = l.pages[0]
            .items
            .iter()
            .filter_map(|i| if let Placed::Cell { cell, rect, row: 0, .. } = i { Some((*cell, rect.w)) } else { None })
            .collect();
        w.sort_by_key(|c| c.0);
        w.into_iter().map(|c| c.1).collect::<Vec<f32>>()
    };
    let mut fixed_far = table(0, [80.0, 40.0, 40.0, 20.0]);
    fixed_far.props.fixed = true;
    let got = widths(fixed_far);
    let room = 460.3 - 4.0;
    let want = [0.8 * room, 0.2 * room, 2.0, 2.0];
    assert!(got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.01), "fixed 80/40/40/20: {got:?}, not {want:?}");
    assert!((got.iter().sum::<f32>() - 460.3).abs() < 0.01, "fixed 80/40/40/20 is {} wide", got.iter().sum::<f32>());
    // A fixed grid narrower than 2 pt a column keeps its width: the columns share it.
    let mut fixed_narrow = table(0, [80.0, 40.0, 40.0, 20.0]);
    fixed_narrow.props.fixed = true;
    fixed_narrow.grid = vec![1.5; 4];
    let got = widths(fixed_narrow);
    assert!(got.iter().all(|w| (w - 1.5).abs() < 0.01), "a fixed 6 pt grid of 80/40/40/20: {got:?}");
    let got = widths(table(0, [80.0, 40.0, 40.0, 20.0]));
    assert!((got.iter().sum::<f32>() - 468.0).abs() < 0.01, "autofit 80/40/40/20 is {} wide: {got:?}", got.iter().sum::<f32>());
    let lost = [0.8 * 468.0 - got[0], 0.2 * 468.0 - got[1]];
    assert!(lost[0] > 1.0 && (lost[0] - lost[1]).abs() < 0.01 && got[2] > 1.0 && got[3] > 1.0, "autofit 80/40/40/20: {got:?}");
    // A smaller percentage in another row of a column changes nothing: the column takes its
    // largest. A merged cell's 20% goes to the two columns under it, which ask none.
    let mut disagreeing = table(0, [40.0, 10.0, 10.0, 40.0]);
    disagreeing.rows[1].cells[0].props.width_pct = Some(10.0);
    near(starts(disagreeing), of(468.0));
    let mut spanned = table(0, [40.0, 10.0, 10.0, 40.0]);
    spanned.rows[0].cells.remove(2);
    spanned.rows[0].cells[1].props.span = 2;
    spanned.rows[0].cells[1].props.width_pct = Some(20.0);
    let got = starts(spanned);
    assert!((got[1] - 0.4 * 468.0).abs() < 0.01 && (got[3] - 0.6 * 468.0).abs() < 0.01, "merged 20%: columns start at {got:?}");
    // A column no cell sizes and an absolute width alongside keep the grid.
    let grid = [0.0, 107.3, 144.5, 176.45];
    let mut unsized_column = table(0, [40.0, 10.0, 10.0, 40.0]);
    unsized_column.rows[0].cells[3].props.width_pct = None;
    let mut absolute = table(0, [40.0, 10.0, 10.0, 40.0]);
    absolute.rows[1].cells[0].props.width = Some(100.0);
    for t in [unsized_column, absolute] {
        let got = starts(t);
        let k = got[3] / grid[3];
        near(got, grid.map(|g| g * k));
    }
}

#[test]
fn row_borders_stay_on_row() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(2, 2, 200.0);
    t.props.style = None;
    t.rows[0].props.exceptions = Some(doc4me_doc::props::TableProps { borders: Some(Borders::all(Border::single(1.0))), ..Default::default() });
    t.rows[0].cells[0].props.borders = Some(Borders { top: Some(Border::single(2.0)), ..Default::default() });
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let rules = rules_on_page0(&lay(&d));
    assert_eq!(rules.len(), 8);
    assert_eq!(rules.iter().filter(|w| **w == 2.0).count(), 1);
    assert_eq!(rules.iter().filter(|w| **w == 1.0).count(), 7);
}

#[test]
fn row_nil_overrides_style() {
    let mut d = Document::from_text("before\nafter");
    let mut t = Table::new(1, 1, 200.0);
    t.rows[0].props.exceptions = Some(doc4me_doc::props::TableProps {
        borders: Some(Borders::all(Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0 })),
        ..Default::default()
    });
    t.rows[0].cells[0].props.borders = Some(Borders { right: Some(Border::single(2.0)), ..Default::default() });
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    assert_eq!(rules_on_page0(&lay(&d)), vec![2.0]);
}

/// Page-end trimming in `table_flow` must cut only continuing merged-cell areas, not
/// unrelated `Clip` items (such as a floating drawing canvas anchored in a row).
#[test]
fn page_end_trimming_does_not_cut_a_floating_canvas_clip_in_a_table_row() {
    use doc4me_doc::para::{Anchor, CanvasStyle, Float, GroupChild, ShapeKind, Wrap};
    use doc4me_doc::props::{Rgb, VMerge};
    let mut d = Document::new();
    let mut t = doc4me_doc::Table::new(50, 2, 200.0);
    t.rows[0].cells[0].props.vmerge = VMerge::Restart;
    t.rows[0].cells[0].props.shading = Some(Rgb(10, 20, 30));
    for (r, row) in t.rows.iter_mut().enumerate() {
        if r > 0 {
            row.cells[0].props.vmerge = VMerge::Continue;
        }
        row.cells[1].blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(&format!("Row {r}"), Default::default()))];
    }
    d.body = vec![std::sync::Arc::new(doc4me_doc::Block::Table(t)), doc4me_doc::para_block(doc4me_doc::Paragraph::new())];
    let probe = lay(&d);
    assert!(probe.pages.len() >= 2);
    let last_row = probe.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Cell { row, .. } => Some(*row),
            _ => None,
        })
        .max()
        .expect("page 0 has table rows");

    let member = InlineObject::Shape {
        kind: ShapeKind::Rectangle,
        w: 40.0,
        h: 30.0,
        fill: Some(Rgb(40, 50, 60)),
        stroke: None,
        stroke_width: 0.0,
        float: Float::default(),
        story: None,
        effects: Default::default(),
        freeform: None,
        extra: Default::default(),
    };
    let canvas = InlineObject::Group {
        w: 80.0,
        h: 120.0,
        float: Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, y: 40.0, ..Default::default() },
        ch_w: 80.0,
        ch_h: 120.0,
        children: vec![GroupChild { x: 10.0, y: 10.0, obj: member }],
        canvas: Some(CanvasStyle { fill: Some(Rgb(0xF0, 0xF4, 0xFF)), stroke: None, stroke_width: 0.0 }),
    };
    let mut p = doc4me_doc::Paragraph::with_text(&format!("Row {last_row}"), Default::default());
    p.insert_object(0, canvas, &Default::default()).unwrap();
    if let doc4me_doc::Block::Table(tbl) = std::sync::Arc::make_mut(&mut d.body[0]) {
        tbl.rows[last_row].cells[1].blocks = vec![doc4me_doc::para_block(p)];
    }

    let l = lay(&d);
    let clips: Vec<Rect> = l.pages[0].items.iter().filter_map(|it| if let Placed::Clip { rect, .. } = it { Some(*rect) } else { None }).collect();
    assert!(clips.iter().any(|r| (r.h - 120.0).abs() < 0.01), "floating canvas clip must keep its full 120 pt height: {clips:?}");
}

/// Cell confinement must not change page-vertical placement through the rotated text axis.
#[test]
fn turned_cell_float_keeps_its_along_text_offset() {
    use doc4me_doc::para::{Anchor, Float, Wrap};
    let place = |direction, outside_cell| {
        let mut doc = Document::from_text("Synthetic body");
        let mut table = Table::new(1, 2, 468.0);
        table.rows[0].props.height = Some(100.0);
        table.rows[0].props.height_rule = doc4me_doc::props::HeightRule::Exact;
        table.rows[0].cells[0].props.text_direction = direction;
        let mut para = Paragraph::with_text("Synthetic cell", Default::default());
        let float = Float { wrap: Wrap::Tight, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 150.0, outside_cell, ..Default::default() };
        para.insert_object(0, rect_shape(20.0, 10.0, float), &Default::default()).unwrap();
        table.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(para)];
        doc.insert_block(StoryRef::Body, &Path::top(1), Block::Table(table)).unwrap();
        let objects = shapes(&lay(&doc).pages[0].items);
        assert_eq!(objects.len(), 1);
        objects[0]
    };
    for direction in [TextDirection::Down, TextDirection::Up] {
        let confined = place(direction, false);
        let reference = place(direction, true);
        assert!((confined.y - reference.y).abs() < 0.01, "{direction:?}: {confined:?} vs {reference:?}");
    }
}

/// From Word 2013 a table moves in by half its first cell's left border, and a first row's
/// `w:tblPrEx` border is that border (measured in Word for Windows): with an 8 pt table border and
/// a 2 pt exception the first cell's text is at 78.38, 1 pt in; without the exception at 81.38.
/// The same inline and floating, and for every row.
#[test]
fn a_first_rows_exception_border_is_the_half_border_a_table_moves_in_by() {
    use doc4me_doc::para::Anchor;
    use doc4me_doc::props::TableFloat;
    let text_x = |float: bool, exception: bool| {
        let mut t = Table::new(2, 2, 300.0);
        t.props.fixed = true;
        t.props.style = None;
        t.props.cell_margins = Some([0.0, 5.4, 0.0, 5.4]);
        t.props.borders = Some(Borders { left: Some(Border::single(8.0)), ..Default::default() });
        if float {
            t.props.float = Some(TableFloat { h_rel: Anchor::Margin, v_rel: Anchor::Paragraph, ..Default::default() });
        }
        if exception {
            t.rows[0].props.exceptions = Some(doc4me_doc::props::TableProps {
                borders: Some(Borders { left: Some(Border::single(2.0)), ..Default::default() }),
                ..Default::default()
            });
        }
        for r in &mut t.rows {
            for c in &mut r.cells {
                c.blocks = vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Cell", Default::default()))];
            }
        }
        let mut d = Document::from_text("Below");
        d.settings.compat_mode = 15;
        d.insert_block(StoryRef::Body, &Path::top(0), doc4me_doc::Block::Table(t)).unwrap();
        let l = lay(&d);
        let at = |row: u32| {
            l.pages[0]
                .items
                .iter()
                .find_map(|i| match i {
                    Placed::Lines { path, x, .. } if path.0 == [0, row, 0, 0] => Some(*x),
                    _ => None,
                })
                .expect("the first cell's text")
        };
        (at(0), at(1))
    };
    for float in [false, true] {
        for (exception, want) in [(false, 72.0 + 4.0 + 5.4), (true, 72.0 + 1.0 + 5.4)] {
            let (first, second) = text_x(float, exception);
            assert!((first - want).abs() < 0.01, "float {float}, exception {exception}: {first}");
            assert!((second - want).abs() < 0.01, "float {float}, exception {exception}, row 2: {second}");
        }
    }
}
