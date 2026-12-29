//! Styles: paragraph, character, table and linked styles with `based on` chains, plus the
//! built-in style set (our own values in the spirit of a modern word processor's defaults).

use serde::{Deserialize, Serialize};

use crate::props::{
    Align, Border, BorderStyle, Borders, CharProps, LineSpacing, NumRef, ParaProps, PropChange, Rgb, TabAlign, TabLeader, TabStop, TextColor,
    Underline,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum StyleKind {
    #[default]
    Paragraph,
    Character,
    Table,
    Numbering,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    /// Stable id (`Heading1`), referenced by `ParaProps::style` / `CharProps::style`.
    pub id: String,
    /// Display name (`Heading 1`).
    pub name: String,
    pub kind: StyleKind,
    pub based_on: Option<String>,
    /// Style for the paragraph after this one (Enter at the end).
    pub next: Option<String>,
    /// Linked character/paragraph style id.
    pub linked: Option<String>,
    pub para: ParaProps,
    pub chr: CharProps,
    /// Gallery order (lower first).
    pub priority: Option<u32>,
    /// Shown in the Styles gallery on the Home tab.
    pub quick: bool,
    pub hidden: bool,
    /// Built in (cannot be deleted).
    pub builtin: bool,
    /// Can't be applied while Restrict Editing limits formatting to a selection of styles
    /// (`w:locked`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// Table style: conditional formatting for header row, banding etc.
    pub table: Option<TableStyleParts>,
    /// Tracked change of the paragraph properties (`w:pPrChange` in the style's `w:pPr`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub para_change: Option<Box<PropChange<ParaProps>>>,
    /// Tracked change of the run properties (`w:rPrChange` in the style's `w:rPr`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chr_change: Option<Box<PropChange<CharProps>>>,
    /// The style gives only a list level (`w:numPr` with `w:ilvl` and no `w:numId`); its list, in
    /// `para.numbering`, is the one the styles it is based on give it, and follows theirs
    /// ([`StyleSheet::follow_base_lists`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub numbering_from_base: bool,
    /// The same of the numbering before the tracked change (`para_change`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub old_numbering_from_base: bool,
}

impl Style {
    pub fn has_changes(&self) -> bool {
        self.para_change.is_some() || self.chr_change.is_some()
    }

    /// The style as it is now, without its tracked changes: for another document, where their
    /// revisions mean nothing.
    pub fn without_changes(&self) -> Style {
        Style { para_change: None, chr_change: None, old_numbering_from_base: false, ..self.clone() }
    }
}

/// Table style conditional formats (shading + character formatting per region).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TableStyleParts {
    pub borders: Option<Borders>,
    /// Shading of every cell (`w:tblPr/w:shd`, or the `wholeTable` region's cell shading).
    pub fill: Option<Rgb>,
    /// Cell margins, points: [top, left, bottom, right] (`w:tblCellMar`).
    pub cell_margins: Option<[f32; 4]>,
    /// Indent of the table from the leading margin, points (`w:tblInd`), for tables that set none
    /// themselves. Kept even when 0: Word places a table whose style sets no indent differently in
    /// documents of earlier versions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent: Option<f32>,
    /// Spacing between cells, points (`w:tblCellSpacing`), for tables that set none themselves.
    pub cell_spacing: Option<f32>,
    pub header_fill: Option<Rgb>,
    pub header_chr: CharProps,
    /// Cell borders of the header row (`firstRow` region's `w:tcBorders`): `between` is the
    /// border between header rows, `inside_v` between its cells.
    pub header_borders: Option<Borders>,
    pub band_fill: Option<Rgb>,
    /// Character formatting of the odd row bands (`band1Horz` region).
    pub band_chr: CharProps,
    /// Cell borders of the odd row bands (`band1Horz` region's `w:tcBorders`).
    pub band_borders: Option<Borders>,
    /// Rows per band (`w:tblStyleRowBandSize`). A style that sets none, or zero, has no row
    /// bands, as in Word.
    pub band_size: Option<u32>,
    /// Columns per band (`w:tblStyleColBandSize`), likewise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub col_band_size: Option<u32>,
    /// The even row bands (`band2Horz` region) and column bands (`band2Vert`).
    #[serde(skip_serializing_if = "PartFormat::is_empty")]
    pub band2: PartFormat,
    #[serde(skip_serializing_if = "PartFormat::is_empty")]
    pub col_band2: PartFormat,
    /// The corner cells where the header or total row meets the first or last column: top right,
    /// top left, bottom right, bottom left (`neCell`, `nwCell`, `seCell`, `swCell` regions).
    #[serde(skip_serializing_if = "no_corners")]
    pub corners: [PartFormat; 4],
    /// Horizontal alignment of the text in a region (`w:pPr/w:jc`), by [`Region::parts`] name.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub aligns: std::collections::BTreeMap<String, crate::props::Align>,
    /// Vertical alignment in the cells of a region (`w:tcPr/w:vAlign`), likewise, or of the whole
    /// table (`wholeTable`). A cell's own alignment wins.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub v_aligns: std::collections::BTreeMap<String, crate::props::VAlign>,
    pub first_col_chr: CharProps,
    pub total_chr: CharProps,
    pub total_border_top: Option<Border>,
    /// Shading and cell borders of the first column (`firstCol` region).
    pub first_col_fill: Option<Rgb>,
    pub first_col_borders: Option<Borders>,
    /// The last column (`lastCol` region).
    pub last_col_fill: Option<Rgb>,
    pub last_col_chr: CharProps,
    pub last_col_borders: Option<Borders>,
    /// Shading and cell borders of the total (last) row (`lastRow` region); a top edge left
    /// unset falls back to `total_border_top`.
    pub total_fill: Option<Rgb>,
    pub total_borders: Option<Borders>,
    /// The odd column bands (`band1Vert` region).
    pub col_band_fill: Option<Rgb>,
    pub col_band_chr: CharProps,
    pub col_band_borders: Option<Borders>,
}

fn no_corners(c: &[PartFormat; 4]) -> bool {
    c.iter().all(PartFormat::is_empty)
}

/// What a table style gives the cells of one region.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct PartFormat {
    pub fill: Option<Rgb>,
    pub chr: CharProps,
    pub borders: Option<Borders>,
    /// Horizontal and vertical alignment in the cells, as [`TableStyleParts::part`] gives them: a
    /// style stores them in [`TableStyleParts::aligns`] and [`TableStyleParts::v_aligns`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<crate::props::Align>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_align: Option<crate::props::VAlign>,
}

impl PartFormat {
    pub fn is_empty(&self) -> bool {
        *self == PartFormat::default()
    }

    fn overlay(&mut self, patch: &PartFormat) {
        self.fill = patch.fill.or(self.fill);
        self.chr.overlay(&patch.chr);
        self.borders = match (self.borders, patch.borders) {
            (Some(mut b), Some(p)) => {
                b.overlay(&p);
                Some(b)
            }
            (b, p) => p.or(b),
        };
        self.align = patch.align.or(self.align);
        self.v_align = patch.v_align.or(self.v_align);
    }
}

impl TableStyleParts {
    /// The character formatting of every region.
    pub fn chrs(&self) -> impl Iterator<Item = &CharProps> {
        [
            &self.header_chr,
            &self.band_chr,
            &self.first_col_chr,
            &self.total_chr,
            &self.last_col_chr,
            &self.col_band_chr,
            &self.band2.chr,
            &self.col_band2.chr,
        ]
        .into_iter()
        .chain(self.corners.iter().map(|c| &c.chr))
    }

    pub fn chrs_mut(&mut self) -> impl Iterator<Item = &mut CharProps> {
        [
            &mut self.header_chr,
            &mut self.band_chr,
            &mut self.first_col_chr,
            &mut self.total_chr,
            &mut self.last_col_chr,
            &mut self.col_band_chr,
            &mut self.band2.chr,
            &mut self.col_band2.chr,
        ]
        .into_iter()
        .chain(self.corners.iter_mut().map(|c| &mut c.chr))
    }

    /// Whether the style formats row bands, and column bands.
    pub fn has_bands(&self) -> (bool, bool) {
        let odd = |fill: Option<Rgb>, chr: &CharProps, b: Option<Borders>| fill.is_some() || b.is_some() || *chr != CharProps::default();
        (
            odd(self.band_fill, &self.band_chr, self.band_borders) || !self.band2.is_empty(),
            odd(self.col_band_fill, &self.col_band_chr, self.col_band_borders) || !self.col_band2.is_empty(),
        )
    }

    /// The regions of a cell in `r` that have [`PartFormat`]s of their own above the header and
    /// total rows: its corner.
    pub fn corner(&self, r: Region) -> Option<&PartFormat> {
        let at = match (r.header, r.total, r.first_col, r.last_col) {
            (_, true, true, _) => 3,
            (_, true, _, true) => 2,
            (true, _, true, _) => 1,
            (true, _, _, true) => 0,
            _ => return None,
        };
        self.corners.get(at)
    }

    /// Apply `patch` (a style further down a based-on chain) over these parts: what it sets wins,
    /// the rest is inherited; borders merge edge by edge.
    pub fn overlay(&mut self, patch: &TableStyleParts) {
        let merge = |b: Option<Borders>, p: Option<Borders>| match (b, p) {
            (Some(mut b), Some(p)) => {
                b.overlay(&p);
                Some(b)
            }
            (b, p) => p.or(b),
        };
        self.borders = merge(self.borders, patch.borders);
        self.header_borders = merge(self.header_borders, patch.header_borders);
        self.band_borders = merge(self.band_borders, patch.band_borders);
        self.band_size = patch.band_size.or(self.band_size);
        self.col_band_size = patch.col_band_size.or(self.col_band_size);
        self.band2.overlay(&patch.band2);
        self.aligns.extend(patch.aligns.iter().map(|(k, v)| (k.clone(), *v)));
        self.v_aligns.extend(patch.v_aligns.iter().map(|(k, v)| (k.clone(), *v)));
        self.col_band2.overlay(&patch.col_band2);
        self.corners.iter_mut().zip(&patch.corners).for_each(|(c, p)| c.overlay(p));
        self.band_chr.overlay(&patch.band_chr);
        self.fill = patch.fill.or(self.fill);
        self.cell_margins = patch.cell_margins.or(self.cell_margins);
        self.cell_spacing = patch.cell_spacing.or(self.cell_spacing);
        self.indent = patch.indent.or(self.indent);
        self.header_fill = patch.header_fill.or(self.header_fill);
        self.header_chr.overlay(&patch.header_chr);
        self.band_fill = patch.band_fill.or(self.band_fill);
        self.first_col_chr.overlay(&patch.first_col_chr);
        self.total_chr.overlay(&patch.total_chr);
        self.total_border_top = patch.total_border_top.or(self.total_border_top);
        self.first_col_fill = patch.first_col_fill.or(self.first_col_fill);
        self.first_col_borders = merge(self.first_col_borders, patch.first_col_borders);
        self.last_col_fill = patch.last_col_fill.or(self.last_col_fill);
        self.last_col_chr.overlay(&patch.last_col_chr);
        self.last_col_borders = merge(self.last_col_borders, patch.last_col_borders);
        self.total_fill = patch.total_fill.or(self.total_fill);
        self.total_borders = merge(self.total_borders, patch.total_borders);
        self.col_band_fill = patch.col_band_fill.or(self.col_band_fill);
        self.col_band_chr.overlay(&patch.col_band_chr);
        self.col_band_borders = merge(self.col_band_borders, patch.col_band_borders);
    }
}

/// A table style with its based-on chain merged: what it gives the text in the table's cells
/// (`para`, `chr`) and the table itself (`parts`).
#[derive(Clone, Debug, PartialEq, Default)]
pub struct TableStyleProps {
    pub para: ParaProps,
    pub chr: CharProps,
    pub parts: TableStyleParts,
}

/// A cell's regions for table-style conditional formatting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Region {
    pub header: bool,
    pub total: bool,
    pub first_col: bool,
    pub last_col: bool,
    /// In an odd row band, or an even one.
    pub band: bool,
    pub band2: bool,
    /// In an odd column band, or an even one.
    pub col_band: bool,
    pub col_band2: bool,
}

/// The regions besides the whole table, as OOXML names them (`w:tblStylePr/@w:type`), lowest
/// precedence first.
pub const TABLE_REGIONS: [&str; 12] =
    ["band1Vert", "band2Vert", "band1Horz", "band2Horz", "firstCol", "lastCol", "firstRow", "lastRow", "neCell", "nwCell", "seCell", "swCell"];

impl Region {
    /// The names ([`TABLE_REGIONS`]) of the regions the cell is in, lowest precedence first.
    pub fn parts(self) -> impl Iterator<Item = &'static str> {
        let r = self;
        let on = [
            r.col_band,
            r.col_band2,
            r.band,
            r.band2,
            r.first_col,
            r.last_col,
            r.header,
            r.total,
            r.header && r.last_col,
            r.header && r.first_col,
            r.total && r.last_col,
            r.total && r.first_col,
        ];
        TABLE_REGIONS.into_iter().zip(on).filter_map(|(name, on)| on.then_some(name))
    }
}

/// The region of the cell at grid column `g` spanning `span` of `ncols` columns in row `ri`.
pub fn region_of(t: &crate::table::Table, style: Option<&TableStyleProps>, ri: usize, g: usize, span: usize, ncols: usize) -> Region {
    let (look, nrows) = (&t.props.look, t.rows.len());
    let first_col = look.first_column && g == 0;
    let last_col = look.last_column && g.saturating_add(span) >= ncols && ncols > 1;
    let header = look.header_row && ri == 0;
    // Bands count from below the header row and after the first column.
    let odd = |size: Option<u32>, at: usize, skip: bool| {
        let size = size.filter(|n| *n > 0)?.min(1000) as usize;
        Some((at.saturating_sub(usize::from(skip)) / size).is_multiple_of(2))
    };
    let parts = style.map(|s| &s.parts);
    let row = parts.filter(|_| look.banded_rows && !header).and_then(|p| odd(p.band_size, ri, look.header_row));
    let col = parts.filter(|_| look.banded_columns && !first_col).and_then(|p| odd(p.col_band_size, g, look.first_column));
    Region {
        header,
        total: look.total_row && ri + 1 == nrows && nrows > 1,
        first_col,
        last_col,
        band: row == Some(true),
        band2: row == Some(false),
        col_band: col == Some(true),
        col_band2: col == Some(false),
    }
}

/// The table style's character formatting in `region`: the whole table's, then the column band's, the
/// row band's, the first/last column's and the header/total row's (later regions win,
/// ECMA-376 §17.7.6).
pub fn region_chr(st: &TableStyleProps, r: Region) -> CharProps {
    let p = &st.parts;
    let mut chr = st.chr.clone();
    for (on, c) in [
        (r.col_band, &p.col_band_chr),
        (r.col_band2, &p.col_band2.chr),
        (r.band, &p.band_chr),
        (r.band2, &p.band2.chr),
        (r.first_col, &p.first_col_chr),
        (r.last_col, &p.last_col_chr),
        (r.header, &p.header_chr),
        (r.total && !r.header, &p.total_chr),
    ] {
        if on {
            chr.overlay(c);
        }
    }
    if let Some(c) = p.corner(r) {
        chr.overlay(&c.chr);
    }
    chr
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct StyleSheet {
    /// Document defaults (`w:docDefaults`).
    pub default_chr: CharProps,
    pub default_para: ParaProps,
    /// Preserve an explicit `w:pPrDefault`, even when empty. Omission leaves defaults to
    /// the application; nonempty `default_para` is always written after spacing edits.
    pub default_para_present: bool,
    pub styles: Vec<Style>,
}

impl Default for StyleSheet {
    fn default() -> Self {
        StyleSheet::builtin()
    }
}

/// The default heading colour.
pub const HEADING_BLUE: Rgb = Rgb(0x0F, 0x47, 0x61);
/// Default body/heading fonts (theme minor/major): Sarabun, bundled with Doc4Me, draws Thai and
/// Latin text alike. Substituted by layout when not installed.
pub const BODY_FONT: &str = "Sarabun";
pub const HEADING_FONT: &str = "Sarabun";
/// The font of text that no run, style or document default names a font for: Word draws it in Times
/// New Roman, so a file that names none opens as it does there. New documents name [`BODY_FONT`] in
/// their defaults and never come to this.
pub const UNNAMED_FONT: &str = "Times New Roman";

fn chr() -> CharProps {
    CharProps::default()
}
fn para() -> ParaProps {
    ParaProps::default()
}
fn color(c: Rgb) -> Option<TextColor> {
    Some(TextColor::Rgb(c))
}

impl StyleSheet {
    pub fn empty() -> Self {
        StyleSheet { default_chr: CharProps::default(), default_para: ParaProps::default(), default_para_present: true, styles: Vec::new() }
    }

    /// The built-in style set used for new documents.
    pub fn builtin() -> Self {
        let mut s = StyleSheet {
            default_chr: CharProps { font: Some(BODY_FONT.into()), size: Some(12.0), kern: Some(0.0), lang: Some("en-US".into()), ..chr() },
            default_para: ParaProps {
                space_after: Some(8.0),
                space_before: Some(0.0),
                line_spacing: Some(LineSpacing::Multiple(1.15)),
                widow_control: Some(true),
                ..para()
            },
            default_para_present: true,
            styles: Vec::new(),
        };
        let mut add = |st: Style| s.styles.push(st);
        add(Style { id: "Normal".into(), name: "Normal".into(), priority: Some(0), quick: true, ..p_style() });
        add(Style {
            id: "DefaultParagraphFont".into(),
            name: "Default Paragraph Font".into(),
            kind: StyleKind::Character,
            priority: Some(1),
            hidden: true,
            builtin: true,
            ..Default::default()
        });
        add(Style {
            id: "NoSpacing".into(),
            name: "No Spacing".into(),
            based_on: Some("Normal".into()),
            para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            priority: Some(1),
            quick: true,
            ..p_style()
        });
        let heads: [(f32, f32, f32, Option<bool>, Rgb, &str); 9] = [
            (20.0, 18.0, 4.0, None, HEADING_BLUE, HEADING_FONT),
            (16.0, 8.0, 4.0, None, HEADING_BLUE, HEADING_FONT),
            (14.0, 8.0, 4.0, None, HEADING_BLUE, BODY_FONT),
            (12.0, 4.0, 2.0, Some(true), HEADING_BLUE, BODY_FONT),
            (12.0, 4.0, 2.0, None, HEADING_BLUE, BODY_FONT),
            (12.0, 2.0, 0.0, Some(true), Rgb(0x59, 0x59, 0x59), BODY_FONT),
            (12.0, 2.0, 0.0, None, Rgb(0x59, 0x59, 0x59), BODY_FONT),
            (12.0, 0.0, 0.0, Some(true), Rgb(0x27, 0x27, 0x27), BODY_FONT),
            (12.0, 0.0, 0.0, None, Rgb(0x27, 0x27, 0x27), BODY_FONT),
        ];
        for (i, (size, before, after, italic, c, font)) in heads.into_iter().enumerate() {
            let n = i + 1;
            add(Style {
                id: format!("Heading{n}"),
                name: format!("Heading {n}"),
                based_on: Some("Normal".into()),
                next: Some("Normal".into()),
                linked: Some(format!("Heading{n}Char")),
                para: ParaProps {
                    space_before: Some(before),
                    space_after: Some(after),
                    keep_next: Some(true),
                    keep_lines: Some(true),
                    outline_level: Some(i as u8),
                    ..para()
                },
                chr: CharProps { font: Some(font.into()), size: Some(size), italic, color: color(c), ..chr() },
                priority: Some(9 + n as u32),
                quick: n <= 3,
                ..p_style()
            });
        }
        add(Style {
            id: "Title".into(),
            name: "Title".into(),
            based_on: Some("Normal".into()),
            next: Some("Normal".into()),
            para: ParaProps { space_after: Some(4.0), contextual_spacing: Some(true), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            chr: CharProps { font: Some(HEADING_FONT.into()), size: Some(28.0), spacing: Some(-0.5), kern: Some(14.0), ..chr() },
            priority: Some(10),
            quick: true,
            ..p_style()
        });
        add(Style {
            id: "Subtitle".into(),
            name: "Subtitle".into(),
            based_on: Some("Normal".into()),
            next: Some("Normal".into()),
            chr: CharProps { size: Some(14.0), spacing: Some(0.75), color: color(Rgb(0x59, 0x59, 0x59)), ..chr() },
            priority: Some(11),
            quick: true,
            ..p_style()
        });
        let c_style = |id: &str, name: &str, prio: u32, c: CharProps| Style {
            id: id.into(),
            name: name.into(),
            kind: StyleKind::Character,
            based_on: Some("DefaultParagraphFont".into()),
            chr: c,
            priority: Some(prio),
            quick: true,
            builtin: true,
            ..Default::default()
        };
        add(c_style("SubtleEmphasis", "Subtle Emphasis", 19, CharProps { italic: Some(true), color: color(Rgb(0x40, 0x40, 0x40)), ..chr() }));
        add(c_style("Emphasis", "Emphasis", 20, CharProps { italic: Some(true), ..chr() }));
        add(c_style("IntenseEmphasis", "Intense Emphasis", 21, CharProps { italic: Some(true), color: color(HEADING_BLUE), ..chr() }));
        add(c_style("Strong", "Strong", 22, CharProps { bold: Some(true), ..chr() }));
        add(Style {
            id: "Quote".into(),
            name: "Quote".into(),
            based_on: Some("Normal".into()),
            next: Some("Normal".into()),
            para: ParaProps { align: Some(Align::Center), space_before: Some(8.0), ..para() },
            chr: CharProps { italic: Some(true), color: color(Rgb(0x40, 0x40, 0x40)), ..chr() },
            priority: Some(29),
            quick: true,
            ..p_style()
        });
        let blue_line = Border { style: BorderStyle::Single, width: 0.5, color: Some(HEADING_BLUE), space: 10.0 };
        add(Style {
            id: "IntenseQuote".into(),
            name: "Intense Quote".into(),
            based_on: Some("Normal".into()),
            next: Some("Normal".into()),
            para: ParaProps {
                align: Some(Align::Center),
                space_before: Some(18.0),
                space_after: Some(18.0),
                indent_left: Some(43.2),
                indent_right: Some(43.2),
                borders: Some(Borders { top: Some(blue_line), bottom: Some(blue_line), ..Default::default() }),
                ..para()
            },
            chr: CharProps { italic: Some(true), color: color(HEADING_BLUE), ..chr() },
            priority: Some(30),
            quick: true,
            ..p_style()
        });
        add(c_style("SubtleReference", "Subtle Reference", 31, CharProps { small_caps: Some(true), color: color(Rgb(0x5A, 0x5A, 0x5A)), ..chr() }));
        add(c_style(
            "IntenseReference",
            "Intense Reference",
            32,
            CharProps { bold: Some(true), small_caps: Some(true), spacing: Some(0.25), color: color(HEADING_BLUE), ..chr() },
        ));
        add(c_style("BookTitle", "Book Title", 33, CharProps { bold: Some(true), italic: Some(true), spacing: Some(0.25), ..chr() }));
        add(Style {
            id: "ListParagraph".into(),
            name: "List Paragraph".into(),
            based_on: Some("Normal".into()),
            para: ParaProps { indent_left: Some(36.0), contextual_spacing: Some(true), ..para() },
            priority: Some(34),
            quick: true,
            ..p_style()
        });
        let mut hl =
            c_style("Hyperlink", "Hyperlink", 99, CharProps { color: color(Rgb(0x46, 0x78, 0x86)), underline: Some(Underline::Single), ..chr() });
        hl.quick = false;
        add(hl);
        add(Style {
            id: "Caption".into(),
            name: "Caption".into(),
            based_on: Some("Normal".into()),
            next: Some("Normal".into()),
            para: ParaProps { space_after: Some(10.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            chr: CharProps { italic: Some(true), size: Some(9.0), color: color(Rgb(0x0E, 0x28, 0x41)), ..chr() },
            priority: Some(35),
            ..p_style()
        });
        for (id, name) in [("Header", "Header"), ("Footer", "Footer")] {
            add(Style {
                id: id.into(),
                name: name.into(),
                based_on: Some("Normal".into()),
                para: ParaProps {
                    space_after: Some(0.0),
                    line_spacing: Some(LineSpacing::Multiple(1.0)),
                    tabs: Some(vec![
                        TabStop { pos: 234.0, align: TabAlign::Center, leader: TabLeader::None },
                        TabStop { pos: 468.0, align: TabAlign::Right, leader: TabLeader::None },
                    ]),
                    ..para()
                },
                priority: Some(99),
                ..p_style()
            });
        }
        add(Style {
            id: "FootnoteText".into(),
            name: "Footnote Text".into(),
            based_on: Some("Normal".into()),
            para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            chr: CharProps { size: Some(10.0), ..chr() },
            priority: Some(99),
            ..p_style()
        });
        let mut fr =
            c_style("FootnoteReference", "Footnote Reference", 99, CharProps { vert_align: Some(crate::props::VertAlign::Superscript), ..chr() });
        fr.quick = false;
        add(fr);
        add(Style {
            id: "EndnoteText".into(),
            name: "Endnote Text".into(),
            based_on: Some("Normal".into()),
            para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            chr: CharProps { size: Some(10.0), ..chr() },
            priority: Some(99),
            ..p_style()
        });
        let mut er =
            c_style("EndnoteReference", "Endnote Reference", 99, CharProps { vert_align: Some(crate::props::VertAlign::Superscript), ..chr() });
        er.quick = false;
        add(er);
        add(Style {
            id: "TOCHeading".into(),
            name: "TOC Heading".into(),
            based_on: Some("Heading1".into()),
            next: Some("Normal".into()),
            para: ParaProps { outline_level: Some(9), space_before: Some(12.0), ..para() },
            priority: Some(39),
            ..p_style()
        });
        for n in 1..=9u32 {
            add(Style {
                id: format!("TOC{n}"),
                name: format!("TOC {n}"),
                based_on: Some("Normal".into()),
                next: Some("Normal".into()),
                para: ParaProps { space_after: Some(5.0), indent_left: Some(12.0 * (n - 1) as f32), ..para() },
                priority: Some(39),
                ..p_style()
            });
        }
        add(Style {
            id: "TableGrid".into(),
            name: "Table Grid".into(),
            kind: StyleKind::Table,
            para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..para() },
            priority: Some(59),
            builtin: true,
            table: Some(TableStyleParts { borders: Some(Borders::all(Border::single(0.5))), ..Default::default() }),
            ..Default::default()
        });
        s.styles.extend(table_styles());
        s
    }

    pub fn get(&self, id: &str) -> Option<&Style> {
        self.styles.iter().find(|s| s.id == id)
    }
    pub fn get_mut(&mut self, id: &str) -> Option<&mut Style> {
        self.styles.iter_mut().find(|s| s.id == id)
    }
    /// Find by display name (case-insensitive) or id.
    pub fn find(&self, name_or_id: &str) -> Option<&Style> {
        self.get(name_or_id).or_else(|| self.styles.iter().find(|s| s.name.eq_ignore_ascii_case(name_or_id)))
    }
    /// Would naming the style `id` `name` give it another style's name (in any case) or id? Not when
    /// it only keeps its own name.
    pub fn name_taken(&self, id: &str, name: &str) -> bool {
        !self.get(id).is_some_and(|s| s.name.eq_ignore_ascii_case(name))
            && self.styles.iter().any(|s| s.id != id && (s.id == name || s.name.eq_ignore_ascii_case(name)))
    }
    /// For a file from a producer that never writes `w:qFormat` (LibreOffice): give it Word's
    /// usual Quick Styles gallery. Each built-in style whose id or name matches a quick style of
    /// [`StyleSheet::builtin`] becomes quick (taking the built-in's priority when it has none), and
    /// the quick built-ins the file lacks are added with their linked styles. Existing ids and
    /// names are never overwritten. Callers use it only when no style in the file is quick.
    pub fn add_default_gallery(&mut self) {
        let builtin = StyleSheet::builtin();
        for q in builtin.styles.iter().filter(|s| s.quick && s.kind != StyleKind::Table) {
            let found =
                self.styles.iter().position(|s| s.id == q.id).or_else(|| self.styles.iter().position(|s| s.name.eq_ignore_ascii_case(&q.name)));
            if let Some(st) = found.and_then(|i| self.styles.get_mut(i)) {
                if st.builtin && st.kind == q.kind {
                    st.quick = true;
                    st.priority = st.priority.or(q.priority);
                }
                continue;
            }
            for sid in std::iter::once(q.id.as_str()).chain(q.linked.as_deref()) {
                if let Some(b) = builtin.get(sid)
                    && self.get(sid).is_none()
                    && self.find(&b.name).is_none()
                {
                    self.styles.push(b.clone());
                }
            }
        }
    }

    /// The Quick Styles gallery, in priority order.
    pub fn gallery(&self) -> Vec<&Style> {
        let mut v: Vec<&Style> = self.styles.iter().filter(|s| s.quick && !s.hidden && s.kind != StyleKind::Table).collect();
        v.sort_by_key(|s| (s.priority.unwrap_or(99), s.name.clone()));
        v
    }
    /// The `based_on` chain from the root down to `id` (bounded, cycle-safe).
    pub fn chain(&self, id: &str) -> Vec<&Style> {
        let mut out = Vec::new();
        let mut cur = self.get(id);
        while let Some(s) = cur {
            if out.len() >= 32 || out.iter().any(|o: &&Style| o.id == s.id) {
                break;
            }
            out.push(s);
            cur = s.based_on.as_deref().and_then(|b| self.get(b));
        }
        out.reverse();
        out
    }
    /// Table style `id` with its based-on chain merged, base styles first (`None` when there is no
    /// such table style). Styles of other kinds in the chain are skipped.
    pub fn table_style(&self, id: &str) -> Option<TableStyleProps> {
        let chain: Vec<&Style> = self.chain(id).into_iter().filter(|s| s.kind == StyleKind::Table).collect();
        if chain.last().is_none_or(|s| s.id != id) {
            return None;
        }
        let mut out = TableStyleProps::default();
        for s in chain {
            // Word gives a table nothing from Normal Table, whatever the file's definition of it
            // says, whether the table names it or a style based on it: no paragraph or text
            // formatting, lines, margins or shading. The styles based on it add theirs to that.
            if s.is_normal_table() {
                out = TableStyleProps::default();
                continue;
            }
            out.para.overlay(&s.para);
            out.chr.overlay(&s.chr);
            if let Some(t) = &s.table {
                out.parts.overlay(t);
            }
        }
        out.para.style = None;
        out.chr.style = None;
        Some(out)
    }
    /// Add or replace a style.
    /// Whether a style has a tracked change.
    pub fn has_changes(&self) -> bool {
        self.styles.iter().any(Style::has_changes)
    }
    /// These styles as they are now, without tracked changes ([`Style::without_changes`]).
    pub fn without_changes(&self) -> StyleSheet {
        let mut sheet = self.clone();
        for st in &mut sheet.styles {
            (st.para_change, st.chr_change, st.old_numbering_from_base) = (None, None, false);
        }
        sheet
    }
    pub fn upsert(&mut self, st: Style) {
        match self.styles.iter_mut().find(|s| s.id == st.id) {
            Some(s) => *s = st,
            None => self.styles.push(st),
        }
    }
    /// Remove style `id` and return it. Styles based on it are rebased onto its own base, and
    /// `next` / `linked` references to it are dropped. Text that uses it is the document's to
    /// retarget ([`crate::Document::restyle`]).
    pub fn remove(&mut self, id: &str) -> Option<Style> {
        let i = self.styles.iter().position(|s| s.id == id)?;
        let gone = self.styles.remove(i);
        for s in &mut self.styles {
            if s.based_on.as_deref() == Some(id) {
                s.based_on = gone.based_on.clone().filter(|b| *b != s.id);
            }
            if s.next.as_deref() == Some(id) {
                s.next = None;
            }
            if s.linked.as_deref() == Some(id) {
                s.linked = None;
            }
        }
        self.follow_base_lists();
        Some(gone)
    }
    /// Give every style that sets only a list level ([`Style::numbering_from_base`]) the list of
    /// the nearest style under it that has one of its own. Returns the ids of the styles whose
    /// numbering changed.
    pub fn follow_base_lists(&mut self) -> Vec<String> {
        let follows = |s: &Style| s.numbering_from_base && s.para.numbering.is_some();
        if !self.styles.iter().any(follows) {
            return Vec::new();
        }
        let mut index: std::collections::HashMap<&str, usize> = std::collections::HashMap::with_capacity(self.styles.len());
        for (i, s) in self.styles.iter().enumerate() {
            index.entry(s.id.as_str()).or_insert(i);
        }
        let base = |s: &Style| s.based_on.as_deref().and_then(|b| index.get(b)).and_then(|i| self.styles.get(*i));
        let mut changes: Vec<(usize, Option<NumRef>)> = Vec::new();
        for (i, s) in self.styles.iter().enumerate().filter(|(_, s)| follows(s)) {
            let Some(own) = s.para.numbering else { continue };
            let mut at = base(s);
            let mut list = None;
            // As deep as [`StyleSheet::chain`] goes; a circle ends there.
            for _ in 0..32 {
                let Some(b) = at else { break };
                if let Some(n) = b.para.numbering.filter(|_| !b.numbering_from_base) {
                    list = Some(NumRef { num: n.num, level: own.level });
                    break;
                }
                at = base(b);
            }
            if s.para.numbering != list {
                changes.push((i, list));
            }
        }
        let mut changed = Vec::with_capacity(changes.len());
        for (i, list) in changes {
            if let Some(s) = self.styles.get_mut(i) {
                s.para.numbering = list;
                changed.push(s.id.clone());
            }
        }
        changed
    }
    /// An id not used yet, derived from a display name.
    pub fn new_id(&self, name: &str) -> String {
        let base: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
        let base = if base.is_empty() { "Style".to_string() } else { base };
        if self.get(&base).is_none() {
            return base;
        }
        (1..10_000).map(|i| format!("{base}{i}")).find(|id| self.get(id).is_none()).unwrap_or(base)
    }
}

fn p_style() -> Style {
    Style { kind: StyleKind::Paragraph, builtin: true, ..Default::default() }
}

/// A few table styles of our own (grid, plain, light/medium accents).
fn table_styles() -> Vec<Style> {
    let thin = |c: Rgb| Border { style: BorderStyle::Single, width: 0.5, color: Some(c), space: 0.0 };
    let mk = |id: &str, name: &str, parts: TableStyleParts| Style {
        id: id.into(),
        name: name.into(),
        kind: StyleKind::Table,
        based_on: Some("TableNormal".into()),
        para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..ParaProps::default() },
        priority: Some(60),
        builtin: true,
        // Bands of one row and one column, written out so Word bands them too.
        table: Some(TableStyleParts { band_size: Some(1), col_band_size: Some(1), ..parts }),
        ..Default::default()
    };
    let accents = [
        ("Blue", Rgb(0x15, 0x60, 0x82), Rgb(0xC1, 0xE4, 0xF5)),
        ("Orange", Rgb(0xE9, 0x71, 0x32), Rgb(0xFB, 0xE2, 0xD5)),
        ("Green", Rgb(0x19, 0x6B, 0x24), Rgb(0xC1, 0xF0, 0xC8)),
        ("Purple", Rgb(0x71, 0x2E, 0x8D), Rgb(0xE5, 0xD2, 0xEE)),
    ];
    let mut v = vec![
        Style { id: "TableNormal".into(), name: "Normal Table".into(), kind: StyleKind::Table, hidden: true, builtin: true, ..Default::default() },
        mk(
            "PlainTable1",
            "Plain Table 1",
            TableStyleParts {
                borders: Some(Borders::all(thin(Rgb(0xBF, 0xBF, 0xBF)))),
                header_chr: CharProps { bold: Some(true), bold_cs: Some(true), ..CharProps::default() },
                band_fill: Some(Rgb(0xF2, 0xF2, 0xF2)),
                first_col_chr: CharProps { bold: Some(true), bold_cs: Some(true), ..CharProps::default() },
                ..Default::default()
            },
        ),
        mk(
            "GridTable1Light",
            "Grid Table 1 Light",
            TableStyleParts {
                borders: Some(Borders::all(thin(Rgb(0x99, 0x99, 0x99)))),
                header_chr: CharProps { bold: Some(true), bold_cs: Some(true), ..CharProps::default() },
                first_col_chr: CharProps { bold: Some(true), bold_cs: Some(true), ..CharProps::default() },
                ..Default::default()
            },
        ),
    ];
    for (name, dark, light) in accents {
        v.push(mk(
            &format!("GridTable4Accent{name}"),
            &format!("Grid Table 4 – {name}"),
            TableStyleParts {
                borders: Some(Borders::all(thin(light))),
                header_fill: Some(dark),
                header_chr: CharProps { bold: Some(true), bold_cs: Some(true), color: Some(TextColor::Rgb(Rgb::WHITE)), ..CharProps::default() },
                band_fill: Some(light),
                first_col_chr: CharProps { bold: Some(true), bold_cs: Some(true), ..CharProps::default() },
                ..Default::default()
            },
        ));
        v.push(mk(
            &format!("ListTable3Accent{name}"),
            &format!("List Table 3 – {name}"),
            TableStyleParts {
                borders: Some(Borders::box_(thin(dark))),
                header_fill: Some(dark),
                header_chr: CharProps { bold: Some(true), bold_cs: Some(true), color: Some(TextColor::Rgb(Rgb::WHITE)), ..CharProps::default() },
                total_border_top: Some(thin(dark)),
                ..Default::default()
            },
        ));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A style giving only a level follows the list of the nearest style under it with one of its
    /// own, through styles like it, in any order; a circle of styles gives none.
    #[test]
    fn level_only_styles_follow_their_bases_list() {
        let style = |id: &str, base: &str, num: Option<(u32, u8)>, from_base: bool| Style {
            id: id.into(),
            based_on: (!base.is_empty()).then(|| base.into()),
            para: ParaProps { numbering: num.map(|(num, level)| NumRef { num, level }), ..Default::default() },
            numbering_from_base: from_base,
            ..Default::default()
        };
        let mut s = StyleSheet {
            styles: vec![
                style("H3", "H2", Some((1, 2)), true),
                style("H2", "Plain", Some((1, 1)), true),
                style("Plain", "H1", None, false),
                style("H1", "", Some((7, 0)), false),
                style("A", "B", Some((3, 1)), true),
                style("B", "A", Some((3, 2)), true),
            ],
            ..Default::default()
        };
        assert_eq!(s.follow_base_lists(), ["H3", "H2", "A", "B"]);
        let num = |s: &StyleSheet, id: &str| s.get(id).and_then(|s| s.para.numbering).map(|n| (n.num, n.level));
        assert_eq!((num(&s, "H3"), num(&s, "H2"), num(&s, "A")), (Some((7, 2)), Some((7, 1)), None));
        assert!(s.follow_base_lists().is_empty(), "settled");
        // It is kept in the document's own format, and the list goes when the style that gave it does.
        let json = serde_json::to_string(&s).unwrap();
        let mut back: StyleSheet = serde_json::from_str(&json).unwrap();
        assert!(back.get("H3").is_some_and(|s| s.numbering_from_base) && !json.contains("oldNumberingFromBase"));
        back.remove("H1");
        assert_eq!((num(&back, "H3"), num(&back, "H2")), (None, None));
    }

    #[test]
    fn builtins_present() {
        let s = StyleSheet::builtin();
        for id in ["Normal", "Heading1", "Heading9", "Title", "Strong", "TableGrid", "TOC3", "Hyperlink", "ListParagraph"] {
            assert!(s.get(id).is_some(), "{id}");
        }
        assert_eq!(s.find("heading 2").map(|s| s.id.as_str()), Some("Heading2"));
        let g = s.gallery();
        assert_eq!(g.first().map(|s| s.id.as_str()), Some("Normal"));
        assert!(g.iter().any(|s| s.id == "Heading1"));
    }

    #[test]
    fn older_serialized_styles_keep_explicit_defaults() {
        let mut value = serde_json::to_value(StyleSheet::empty()).unwrap();
        value.as_object_mut().unwrap().remove("defaultParaPresent");
        let sheet: StyleSheet = serde_json::from_value(value).unwrap();
        assert!(sheet.default_para_present);
        let mut omitted = sheet;
        omitted.default_para_present = false;
        let again: StyleSheet = serde_json::from_str(&serde_json::to_string(&omitted).unwrap()).unwrap();
        assert_eq!(again, omitted);
    }

    #[test]
    fn chain_is_cycle_safe() {
        let mut s = StyleSheet::builtin();
        if let Some(n) = s.get_mut("Normal") {
            n.based_on = Some("Heading1".into());
        }
        let c = s.chain("Heading1");
        assert!(c.len() <= 2);
    }

    /// A table style based on another inherits what it doesn't set itself; borders merge edge by
    /// edge.
    #[test]
    fn table_style_merges_based_on_chain() {
        let mut s = StyleSheet::builtin();
        let red = Rgb(0xC0, 0, 0);
        let thick = Border::single(2.0);
        s.upsert(Style {
            id: "RedGrid".into(),
            kind: StyleKind::Table,
            based_on: Some("TableGrid".into()),
            chr: CharProps { bold: Some(true), color: color(red), ..chr() },
            table: Some(TableStyleParts {
                borders: Some(Borders { top: Some(thick), ..Default::default() }),
                header_fill: Some(red),
                ..Default::default()
            }),
            ..Default::default()
        });
        let t = s.table_style("RedGrid").unwrap();
        assert_eq!((t.para.space_after, t.para.line_spacing), (Some(0.0), Some(LineSpacing::Multiple(1.0))), "from Table Grid");
        assert_eq!((t.chr.bold, t.chr.color), (Some(true), color(red)));
        let b = t.parts.borders.unwrap();
        assert_eq!(b.top, Some(thick));
        assert_eq!(b.left, Some(Border::single(0.5)), "Table Grid's other edges");
        assert_eq!(t.parts.header_fill, Some(red));
        // Not a table style, unknown, or a based-on loop: no panic.
        assert!(s.table_style("Normal").is_none());
        assert!(s.table_style("Nope").is_none());
        if let Some(g) = s.get_mut("TableGrid") {
            g.based_on = Some("RedGrid".into());
        }
        assert!(s.table_style("RedGrid").is_some());
    }

    #[test]
    fn new_ids_unique() {
        let s = StyleSheet::builtin();
        assert_eq!(s.new_id("My Style"), "MyStyle");
        assert_eq!(s.new_id("Normal"), "Normal1");
        assert_eq!(s.new_id("!!!"), "Style");
    }
}
