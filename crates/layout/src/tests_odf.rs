//! A document opened from ODF: where the standard's layout differs from Word's.

use doc4me_doc::props::{Border, BorderStyle, Borders, LineSpacing, ParaProps};
use doc4me_doc::{Block, Document, OdfLayout, Path, Pos, StoryRef};

use super::tests::{lay, picture};
use crate::*;

fn para(d: &mut Document, i: usize) -> &mut doc4me_doc::Paragraph {
    d.para_mut(StoryRef::Body, &Path::top(i)).unwrap()
}

#[test]
fn padding_without_a_border_takes_room() {
    // LibreOffice keeps a paragraph's padding on a side without a line; Word drops it.
    let place = |odf: bool| {
        let mut d = Document::from_text("Above\nPadded\nBelow");
        d.settings.odf = odf.then_some(OdfLayout::default());
        for b in d.body.iter_mut() {
            if let Block::Para(p) = Arc::make_mut(b) {
                (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
            }
        }
        let pad = Border { style: BorderStyle::None, width: 0.0, color: None, space: 20.0 };
        para(&mut d, 1).props.borders = Some(Borders::box_(pad));
        let l = lay(&d);
        let padded = l.caret(&Pos::body(1, 0)).unwrap();
        (padded.x, padded.top, l.caret(&Pos::body(2, 0)).unwrap().top)
    };
    let (x, top, below) = place(false);
    let (px, ptop, pbelow) = place(true);
    assert!((px - x - 20.0).abs() < 0.01 && (ptop - top - 20.0).abs() < 0.01, "{x} {top} → {px} {ptop}");
    assert!((pbelow - below - 40.0).abs() < 0.01, "{below} → {pbelow}");
}

/// Padding is physical: a right-to-left paragraph's left padding widens its end indent (the
/// indents being logical), a left-to-right one's its start indent.
#[test]
fn a_right_to_left_paragraphs_left_padding_is_at_its_end() {
    let place = |bidi: bool| {
        let mut d = Document::from_text("Sample");
        d.settings.odf = Some(OdfLayout::default());
        let side = |space: f32| Some(Border { style: BorderStyle::None, width: 0.0, color: None, space });
        let p = para(&mut d, 0);
        p.props.bidi = Some(bidi);
        p.props.borders = Some(Borders { top: side(1.0), left: side(10.0), bottom: side(2.0), right: side(3.0), ..Default::default() });
        let plain = d.styles.resolve_para(&ParaProps::default());
        let rp = lay(&d).para_props_at(&Pos::body(0, 0), 0).cloned().unwrap();
        assert!((rp.space_before - plain.space_before - 1.0).abs() < 0.01 && (rp.space_after - plain.space_after - 2.0).abs() < 0.01);
        (rp.indent_left - plain.indent_left, rp.indent_right - plain.indent_right)
    };
    assert_eq!(place(false), (10.0, 3.0));
    assert_eq!(place(true), (3.0, 10.0));
}

#[test]
fn a_side_with_a_line_keeps_its_space_in_the_border() {
    // The border's own space is not counted twice.
    let mut d = Document::from_text("Sample");
    d.settings.odf = Some(OdfLayout::default());
    let line = Border { space: 9.0, ..Border { style: BorderStyle::Single, width: 1.0, color: None, space: 0.0 } };
    para(&mut d, 0).props.borders = Some(Borders::box_(line));
    let rp = lay(&d).para_props_at(&Pos::body(0, 0), 0).cloned().unwrap();
    assert_eq!((rp.padding, rp.indent_left, rp.indent_right), ([0.0; 4], 0.0, 0.0));
}

#[test]
fn hostile_padding_is_held_to_a_page() {
    for space in [f32::NAN, f32::INFINITY, -50.0, 1e30] {
        let mut d = Document::from_text("Above\nPadded");
        d.settings.odf = Some(OdfLayout { tabs_from_indent: true });
        let p = para(&mut d, 1);
        p.props.indent_left = Some(space);
        p.props.borders = Some(Borders::box_(Border { style: BorderStyle::None, width: 0.0, color: None, space }));
        assert!(lay(&d).pages.len() < 10, "{space}");
    }
}

#[test]
fn inline_pictures_keep_their_whole_height() {
    let mut d = Document::new();
    let height = 72.0 * 2.5 / 2.54;
    para(&mut d, 0).insert_object(0, picture(100.0, height, Default::default()), &Default::default()).unwrap();
    // One cache throughout: opening from ODF lays the paragraph out afresh.
    let mut cache = LayoutCache::new();
    let mut ascent = |d: &Document| {
        layout(d, &mut cache, &LayoutOptions::default()).pages[0]
            .items
            .iter()
            .find_map(|item| match item {
                Placed::Lines { para, l0, .. } => Some(para.lines[*l0].baseline - para.lines[*l0].top),
                _ => None,
            })
            .unwrap()
    };
    let word = ascent(&d);
    d.settings.odf = Some(OdfLayout::default());
    let odf = ascent(&d);
    assert!((odf - height).abs() < 0.001, "{odf} should keep the full {height} pt");
    assert!(word < odf && odf - word < 0.05);
    d.settings.odf = None;
    assert_eq!(ascent(&d), word);
}

#[test]
fn a_line_of_only_pictures_keeps_its_fonts_height() {
    // The standard has no line-height algorithm: as in Word, the line keeps the font's height, and
    // takes a taller picture's.
    let height = |h: f32| {
        let mut d = Document::from_text("");
        d.settings.odf = Some(OdfLayout::default());
        let p = para(&mut d, 0);
        p.props.space_after = Some(0.0);
        p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        p.insert_object(0, picture(200.0, h, Default::default()), &Default::default()).unwrap();
        let l = lay(&d);
        let Some(Placed::Lines { para, .. }) = l.pages[0].items.iter().find(|i| matches!(i, Placed::Lines { .. })) else { panic!() };
        para.lines[0].height
    };
    assert!(height(3.5) > 10.0);
    assert!((height(40.0) - 40.0).abs() < 0.01, "{}", height(40.0));
}

#[test]
fn default_tab_stops_count_from_the_indent_where_the_file_says_so() {
    // LibreOffice with `TabsRelativeToIndent` (its default): default stops every interval from
    // the paragraph's left indent; the hanging indent still a stop. Word, and ODT documents
    // measuring from the margin: from the margin.
    let x_of_b = |from_indent: bool, left: f32, first: f32| {
        let mut d = Document::from_text("a\tb");
        d.settings.default_tab = 36.0;
        d.settings.odf = Some(OdfLayout { tabs_from_indent: from_indent });
        let p = para(&mut d, 0);
        (p.props.indent_left, p.props.indent_first) = (Some(left), Some(first));
        lay(&d).caret(&Pos::body(0, 2)).unwrap().x - 72.0
    };
    assert!((x_of_b(true, 17.0, 0.0) - 53.0).abs() < 0.5, "{}", x_of_b(true, 17.0, 0.0));
    assert!((x_of_b(false, 17.0, 0.0) - 36.0).abs() < 0.5, "{}", x_of_b(false, 17.0, 0.0));
    // Hanging: the indent is the first stop either way.
    assert!((x_of_b(true, 85.0, -85.0) - 85.0).abs() < 0.5, "{}", x_of_b(true, 85.0, -85.0));
}

/// The layout's own answer has what the styles' doesn't: the list level's indents, and indents
/// in characters as points.
#[test]
fn the_layouts_paragraph_formatting_has_the_list_levels_indents() {
    let mut d = Document::from_text("Item\nPlain");
    let id = Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    let p = para(&mut d, 0);
    p.props.numbering = Some(doc4me_doc::props::NumRef { num: id, level: 0 });
    p.props.indent_right_chars = Some(2.0);
    let l = lay(&d);
    let styles = d.styles.resolve_para(&d.para(StoryRef::Body, &Path::top(0)).unwrap().props);
    let shown = l.para_props_at(&Pos::body(0, 1), 0).unwrap();
    assert_eq!(styles.indent_left, 0.0);
    assert!(shown.indent_left > 0.0 && shown.indent_first < 0.0, "{} {}", shown.indent_left, shown.indent_first);
    assert!(shown.indent_right > 10.0, "{}", shown.indent_right);
    assert_eq!(l.para_props_at(&Pos::body(1, 0), 0).unwrap().indent_left, 0.0);
    assert!(l.para_props_at(&Pos::body(9, 0), 0).is_none());
}

/// A table's own space above and below (`fo:margin-top`, `fo:margin-bottom`) is added to the spacing
/// of the text around it, and counts for the heading kept with it.
#[test]
fn a_tables_own_space_above_and_below_moves_the_text() {
    let lay_with = |space: Option<(f32, f32)>| {
        let mut d = Document::from_text("before\nafter");
        let mut t = doc4me_doc::Table::new(1, 2, 468.0);
        if let Some((a, b)) = space {
            (t.props.space_before, t.props.space_after) = (Some(a), Some(b));
        }
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        let l = lay(&d);
        let top = l.pages[0].items.iter().find_map(|i| if let Placed::Cell { rect, .. } = i { Some(rect.y) } else { None }).unwrap();
        (top, l.caret(&Pos::body(2, 0)).unwrap().top)
    };
    let (top, after) = lay_with(None);
    let (spaced_top, spaced_after) = lay_with(Some((10.0, 20.0)));
    assert!((spaced_top - top - 10.0).abs() < 0.01, "{top} {spaced_top}");
    assert!((spaced_after - after - 30.0).abs() < 0.01, "{after} {spaced_after}");
    // Junk is ignored.
    assert_eq!(lay_with(Some((f32::NAN, -5.0))), (top, after));
}

#[test]
fn a_tables_space_above_is_dropped_at_the_top_of_a_page_and_kept_with_its_heading() {
    let make = |gap: f32, above: f32| {
        let mut d = Document::from_text("Filler\nHeading");
        let p = para(&mut d, 0);
        (p.props.space_before, p.props.space_after) = (Some(gap), Some(0.0));
        para(&mut d, 1).props.keep_next = Some(true);
        let mut t = doc4me_doc::Table::new(1, 1, 468.0);
        t.props.space_before = Some(above);
        d.insert_block(StoryRef::Body, &Path::top(2), Block::Table(t)).unwrap();
        let l = lay(&d);
        let cell = l
            .pages
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.items.iter().find_map(|it| if let Placed::Cell { rect, .. } = it { Some((i, rect.y)) } else { None }))
            .unwrap();
        (l.caret(&Pos::body(1, 0)).unwrap().page, cell, l.pages[0].body.y)
    };
    // The heading and the table fit under the filler; with 100 pt between them they do not, and go
    // over together, the space still between them.
    let (heading, (page, y), _) = make(540.0, 0.0);
    assert_eq!((heading, page), (0, 0));
    let (heading, (page, spaced), _) = make(540.0, 100.0);
    assert_eq!((heading, page), (1, 1), "the heading goes with its table");
    assert!(spaced < y, "{y} {spaced}");
    // A table that starts a page starts at its top.
    let mut d = Document::from_text("before");
    let mut t = doc4me_doc::Table::new(1, 1, 468.0);
    t.props.space_before = Some(50.0);
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let l = lay(&d);
    let top = l.pages[0].items.iter().find_map(|i| if let Placed::Cell { rect, .. } = i { Some(rect.y) } else { None }).unwrap();
    assert!((top - l.pages[0].body.y).abs() < 1.0, "{top}");
}
