//! The parts of a table style: the whole table and the twelve conditional formats
//! (`w:tblStylePr`, ECMA-376 §17.7.6), read and replaced one at a time, and Word's Normal Table.

use serde::{Deserialize, Serialize};

use crate::CharProps;
use crate::props::{Border, Borders, Rgb};
use crate::styles::{PartFormat, Style, StyleKind, TableStyleParts, TableStyleProps};

/// A part of a table style (`w:tblStylePr/@w:type`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TablePart {
    WholeTable,
    Band1Vert,
    Band2Vert,
    Band1Horz,
    Band2Horz,
    FirstCol,
    LastCol,
    FirstRow,
    LastRow,
    NeCell,
    NwCell,
    SeCell,
    SwCell,
}

impl TablePart {
    /// Every part, lowest precedence first: the whole table, then the regions as
    /// [`crate::styles::TABLE_REGIONS`] has them.
    pub const ALL: [TablePart; 13] = [
        TablePart::WholeTable,
        TablePart::Band1Vert,
        TablePart::Band2Vert,
        TablePart::Band1Horz,
        TablePart::Band2Horz,
        TablePart::FirstCol,
        TablePart::LastCol,
        TablePart::FirstRow,
        TablePart::LastRow,
        TablePart::NeCell,
        TablePart::NwCell,
        TablePart::SeCell,
        TablePart::SwCell,
    ];
    /// The `w:type` value.
    pub fn ooxml(self) -> &'static str {
        match self {
            TablePart::WholeTable => "wholeTable",
            TablePart::Band1Vert => "band1Vert",
            TablePart::Band2Vert => "band2Vert",
            TablePart::Band1Horz => "band1Horz",
            TablePart::Band2Horz => "band2Horz",
            TablePart::FirstCol => "firstCol",
            TablePart::LastCol => "lastCol",
            TablePart::FirstRow => "firstRow",
            TablePart::LastRow => "lastRow",
            TablePart::NeCell => "neCell",
            TablePart::NwCell => "nwCell",
            TablePart::SeCell => "seCell",
            TablePart::SwCell => "swCell",
        }
    }
    pub fn from_ooxml(s: &str) -> Option<TablePart> {
        TablePart::ALL.into_iter().find(|p| p.ooxml() == s)
    }
    /// A part spanning whole rows: its left and right edges are the table's sides, `inside_v` the
    /// edges between its cells.
    pub fn is_row(self) -> bool {
        matches!(self, TablePart::FirstRow | TablePart::LastRow | TablePart::Band1Horz | TablePart::Band2Horz)
    }
    /// A part spanning whole columns: its top and bottom edges are the table's, `between` the
    /// edges between its cells.
    pub fn is_column(self) -> bool {
        matches!(self, TablePart::FirstCol | TablePart::LastCol | TablePart::Band1Vert | TablePart::Band2Vert)
    }
    /// Where [`TableStyleParts::corners`] has a corner cell.
    fn corner(self) -> Option<usize> {
        match self {
            TablePart::NeCell => Some(0),
            TablePart::NwCell => Some(1),
            TablePart::SeCell => Some(2),
            TablePart::SwCell => Some(3),
            _ => None,
        }
    }
}

impl TableStyleParts {
    /// Part `p`'s formatting. The whole table's text formatting and paragraph alignment are the
    /// style's own ([`Style::table_part`] adds them); its borders are the table's.
    pub fn part(&self, p: TablePart) -> PartFormat {
        let of = |chr: &CharProps, fill: Option<Rgb>, borders: Option<Borders>| PartFormat { chr: chr.clone(), fill, borders, ..Default::default() };
        let mut f = match p {
            TablePart::WholeTable => of(&CharProps::default(), self.fill, self.borders),
            TablePart::FirstRow => of(&self.header_chr, self.header_fill, self.header_borders),
            TablePart::LastRow => of(&self.total_chr, self.total_fill, self.total_row_borders()),
            TablePart::FirstCol => of(&self.first_col_chr, self.first_col_fill, self.first_col_borders),
            TablePart::LastCol => of(&self.last_col_chr, self.last_col_fill, self.last_col_borders),
            TablePart::Band1Vert => of(&self.col_band_chr, self.col_band_fill, self.col_band_borders),
            TablePart::Band1Horz => of(&self.band_chr, self.band_fill, self.band_borders),
            TablePart::Band2Vert => self.col_band2.clone(),
            TablePart::Band2Horz => self.band2.clone(),
            _ => p.corner().and_then(|i| self.corners.get(i)).cloned().unwrap_or_default(),
        };
        f.align = self.aligns.get(p.ooxml()).copied().or(f.align);
        f.v_align = self.v_aligns.get(p.ooxml()).copied().or(f.v_align);
        f
    }

    /// The total row's borders; the top edge falls back to the built-in top rule.
    pub fn total_row_borders(&self) -> Option<Borders> {
        match (self.total_borders, self.total_border_top) {
            (Some(b), top) => Some(Borders { top: b.top.or(top), ..b }),
            (None, top) => top.map(|t| Borders { top: Some(t), ..Borders::default() }),
        }
    }

    /// Replace part `p`'s formatting: for the whole table its fill, borders and vertical alignment
    /// only ([`Style::set_table_part`] stores the rest).
    pub fn set_part(&mut self, p: TablePart, f: PartFormat) {
        let name = p.ooxml();
        match f.align.filter(|_| p != TablePart::WholeTable) {
            Some(a) => drop(self.aligns.insert(name.into(), a)),
            None => drop(self.aligns.remove(name)),
        }
        match f.v_align {
            Some(a) => drop(self.v_aligns.insert(name.into(), a)),
            None => drop(self.v_aligns.remove(name)),
        }
        let f = PartFormat { align: None, v_align: None, ..f };
        match p {
            TablePart::WholeTable => (self.fill, self.borders) = (f.fill, f.borders),
            TablePart::FirstRow => (self.header_chr, self.header_fill, self.header_borders) = (f.chr, f.fill, f.borders),
            TablePart::LastRow => {
                (self.total_chr, self.total_fill) = (f.chr, f.fill);
                self.total_border_top = f.borders.and_then(|b| b.top);
                self.total_borders = f.borders.map(|b| Borders { top: None, ..b }).filter(|b| *b != Borders::default());
            }
            TablePart::FirstCol => (self.first_col_chr, self.first_col_fill, self.first_col_borders) = (f.chr, f.fill, f.borders),
            TablePart::LastCol => (self.last_col_chr, self.last_col_fill, self.last_col_borders) = (f.chr, f.fill, f.borders),
            TablePart::Band1Vert => (self.col_band_chr, self.col_band_fill, self.col_band_borders) = (f.chr, f.fill, f.borders),
            TablePart::Band1Horz => (self.band_chr, self.band_fill, self.band_borders) = (f.chr, f.fill, f.borders),
            TablePart::Band2Vert => self.col_band2 = f,
            TablePart::Band2Horz => self.band2 = f,
            _ => {
                if let Some(c) = p.corner().and_then(|i| self.corners.get_mut(i)) {
                    *c = f;
                }
            }
        }
    }
}

/// Whether a table style named `name` is Word's built-in Normal Table (see
/// [`Style::is_normal_table`]).
pub fn is_normal_table_name(name: &str) -> bool {
    ["Normal Table", "Table Normal"].iter().any(|n| name.eq_ignore_ascii_case(n))
}

impl Style {
    /// Whether this is Word's built-in Normal Table. Word goes by the name, in either order and
    /// any case, not by the id or `w:default`; `TableNormal` in one word is just another style.
    pub fn is_normal_table(&self) -> bool {
        self.kind == StyleKind::Table && is_normal_table_name(&self.name)
    }
    /// Table style part `p` as this style alone sets it (the whole table's text formatting and
    /// paragraph alignment are the style's own).
    pub fn table_part(&self, p: TablePart) -> PartFormat {
        let mut f = self.table.as_ref().map(|t| t.part(p)).unwrap_or_default();
        if p == TablePart::WholeTable {
            f.chr = self.chr.clone();
            f.align = self.para.align;
        }
        f
    }
    /// Replace part `p` of this table style.
    pub fn set_table_part(&mut self, p: TablePart, f: PartFormat) {
        if p == TablePart::WholeTable {
            self.chr = f.chr.clone();
            self.para.align = f.align;
        }
        let mut t = self.table.take().unwrap_or_default();
        t.set_part(p, f);
        self.table = (t != TableStyleParts::default()).then_some(t);
    }
}

impl crate::Document {
    /// How far table `t` is indented from the leading margin, points: its own indent, else its
    /// style's.
    pub fn table_indent(&self, t: &crate::Table) -> f32 {
        let of_style = || self.styles.table_style(t.props.style.as_deref()?)?.parts.indent;
        t.props.indent.or_else(of_style).filter(|i| i.is_finite()).unwrap_or(0.0)
    }
}

impl TableStyleProps {
    /// Part `p` with the based-on chain merged (see [`Style::table_part`]).
    pub fn part(&self, p: TablePart) -> PartFormat {
        let mut f = self.parts.part(p);
        if p == TablePart::WholeTable {
            f.chr = self.chr.clone();
            f.align = self.para.align;
        }
        f
    }
    /// The vertical alignment the style gives a cell in `region`: the whole table's, then each
    /// region's, the later winning.
    pub fn v_align(&self, region: crate::styles::Region) -> Option<crate::props::VAlign> {
        let v = &self.parts.v_aligns;
        if v.is_empty() {
            return None;
        }
        region.parts().filter_map(|p| v.get(p)).last().or_else(|| v.get(TablePart::WholeTable.ooxml())).copied()
    }
}

/// An explicit "no border" edge (`w:val="nil"`), which hides what a lower part draws.
pub const NO_LINE: Border = Border { style: crate::props::BorderStyle::None, width: 0.0, color: None, space: 0.0 };

#[cfg(test)]
mod tests {
    use super::*;
    use crate::props::{Align, ParaProps, VAlign};
    use crate::styles::{StyleSheet, TABLE_REGIONS};

    /// Every part comes back as it was set, without touching the others.
    #[test]
    fn a_part_is_replaced_on_its_own() {
        assert!(TablePart::ALL.iter().skip(1).map(|p| p.ooxml()).eq(TABLE_REGIONS));
        let mut st = Style { kind: StyleKind::Table, ..Default::default() };
        let full = |i: usize| PartFormat {
            fill: Some(Rgb(i as u8, 1, 2)),
            chr: CharProps { size: Some(10.0 + i as f32), ..Default::default() },
            borders: Some(Borders { top: Some(Border::single(i as f32 + 0.5)), left: Some(NO_LINE), ..Default::default() }),
            align: Some(if i.is_multiple_of(2) { Align::Center } else { Align::Right }),
            v_align: Some(if i.is_multiple_of(2) { VAlign::Bottom } else { VAlign::Top }),
        };
        for (i, p) in TablePart::ALL.into_iter().enumerate() {
            assert_eq!(TablePart::from_ooxml(p.ooxml()), Some(p));
            st.set_table_part(p, full(i));
        }
        for (i, p) in TablePart::ALL.into_iter().enumerate() {
            assert_eq!(st.table_part(p), full(i), "{}", p.ooxml());
        }
        let sheet = StyleSheet { styles: vec![Style { id: "T".into(), ..st.clone() }], ..Default::default() };
        let merged = sheet.table_style("T").unwrap();
        for (i, p) in TablePart::ALL.into_iter().enumerate() {
            assert_eq!(merged.part(p), full(i), "{} merged", p.ooxml());
        }
        for p in TablePart::ALL {
            st.set_table_part(p, PartFormat::default());
        }
        assert_eq!(st, Style { kind: StyleKind::Table, ..Default::default() });
    }

    /// Word gives a table nothing from Normal Table, whatever the file says, and goes by the name.
    #[test]
    fn normal_table_gives_a_table_nothing() {
        let mut s = StyleSheet::builtin();
        let parts = || TableStyleParts {
            borders: Some(Borders::all(Border::single(2.0))),
            fill: Some(Rgb(0xFF, 0, 0)),
            cell_margins: Some([0.0, 10.0, 0.0, 10.0]),
            header_fill: Some(Rgb(0xFF, 0, 0)),
            ..Default::default()
        };
        let table = |id: &str, name: &str, based_on: Option<&str>, table: Option<TableStyleParts>| Style {
            id: id.into(),
            name: name.into(),
            kind: StyleKind::Table,
            based_on: based_on.map(Into::into),
            para: ParaProps { align: table.as_ref().map(|_| Align::Center), ..Default::default() },
            chr: CharProps { size: table.as_ref().map(|_| 24.0), ..Default::default() },
            table,
            ..Default::default()
        };
        // Nor from Normal Table's own base.
        s.upsert(Style {
            para: ParaProps { space_after: Some(7.0), ..Default::default() },
            table: Some(TableStyleParts { band_fill: Some(Rgb(0, 0, 0xFF)), ..Default::default() }),
            ..table("Base", "Base", None, None)
        });
        assert_eq!(s.table_style("Base").unwrap().parts.band_fill, Some(Rgb(0, 0, 0xFF)));
        s.upsert(table("TableNormal", "Normal Table", Some("Base"), Some(parts())));
        s.upsert(table("Child", "Child", Some("TableNormal"), None));
        s.upsert(table("Own", "Own", Some("TableNormal"), Some(parts())));
        s.upsert(table("Grandchild", "Grandchild", Some("Own"), None));
        for id in ["TableNormal", "Child"] {
            assert_eq!(s.table_style(id).unwrap(), TableStyleProps::default(), "{id}");
        }
        for id in ["Own", "Grandchild"] {
            let st = s.table_style(id).unwrap();
            assert_eq!((st.parts, st.para.align, st.chr.size), (parts(), Some(Align::Center), Some(24.0)), "{id}");
            assert_eq!(st.para.space_after, None, "{id}: nothing from Normal Table's base");
        }
        let named = |name: &str| table("X", name, None, None).is_normal_table();
        assert!(named("Normal Table") && named("normal table") && named("Table Normal"));
        assert!(!named("TableNormal") && !named("Foo"), "one word, or another name");
        assert!(!Style { name: "Normal Table".into(), ..Default::default() }.is_normal_table());
    }
}
