//! A line with a check box is as tall as the box's font, MS Gothic, makes it, whichever face draws
//! the box: the font isn't an open one, so here another always does.

use crate::Document;
use crate::fields::FieldCtx;
use crate::para::{Grid, Line, ParaEnv, layout_para};
use doc4me_doc::props::LineSpacing;
use doc4me_doc::{CharProps, Paragraph};

fn chars(font: &str) -> CharProps {
    CharProps { font: Some(font.into()), size: Some(11.0), ..Default::default() }
}

fn first_line(para: &Paragraph, grid: Grid) -> Line {
    let (doc, fields) = (Document::new(), FieldCtx::default());
    let env = ParaEnv {
        doc: &doc,
        width: 468.0,
        label: None,
        fields: &fields,
        show_hidden: false,
        field_codes: false,
        form_shading: false,
        hide_deleted: Default::default(),
        table: None,
        proofing: None,
        typing_word: None,
        numeral: Default::default(),
        exclusions: &[],
        eq_number: 0,
        read_line_spacing: None,
        grid,
        fit_objects: false,
        fitted: &[],
        joined: false,
    };
    layout_para(para, &env).lines[0].clone()
}

/// The line of "Item" in Inter, after a check box in MS Gothic if `boxed`.
fn item(spacing: LineSpacing, boxed: bool) -> Line {
    let mut para = Paragraph::with_text("Item", chars("Inter"));
    if boxed {
        para.insert_text(0, "☐ ", &chars("MS Gothic")).unwrap();
    }
    para.props.line_spacing = Some(spacing);
    first_line(&para, Grid::default())
}

#[test]
fn a_check_boxs_line_is_as_tall_as_its_font_makes_it() {
    for multiple in [1.0, 1.15] {
        let (text, boxed) = (item(LineSpacing::Multiple(multiple), false), item(LineSpacing::Multiple(multiple), true));
        assert!(boxed.height > text.height + 0.5, "the box makes its line taller than the text's");
        assert!((boxed.height - 332.0 / 256.0 * 11.0 * multiple).abs() < 0.01, "1.297 em at {multiple}: {}", boxed.height);
    }
}

/// Its Japanese name, and a charset name, which stands for the font itself.
#[test]
fn the_boxs_font_has_the_same_line_by_its_other_names() {
    let height = |font: &str| first_line(&Paragraph::with_text("☐", chars(font)), Grid::default()).height;
    for font in ["ＭＳ ゴシック", "MS Gothic Cyr"] {
        assert!((height(font) - height("MS Gothic")).abs() < 0.01, "{font}: {} pt, {} pt as MS Gothic", height(font), height("MS Gothic"));
    }
}

/// Japanese documents set body text and headings in the font too, often on a document grid.
#[test]
fn plain_text_in_the_boxs_font_has_the_boxs_line() {
    let height = |text: &str, font: &str, size: f32, grid: Grid| {
        let mut para = Paragraph::with_text(text, CharProps { size: Some(size), ..chars(font) });
        para.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        first_line(&para, grid).height
    };
    let row = 18.0;
    // On the grid a line takes whole rows. The font's one em would fit in one row at both sizes.
    for (size, rows) in [(11.0, 1.0), (14.0, 2.0)] {
        let text = |grid| height("x", "ＭＳ ゴシック", size, grid);
        assert_eq!(text(Grid::default()), height("☐", "MS Gothic", size, Grid::default()), "{size} pt");
        assert_eq!(text(Grid { line: Some(row), ..Default::default() }), rows * row, "{size} pt, on a grid with rows of {row} pt");
    }
}
