//! Connectors and the shape properties beyond fill and outline: a shape's drawing id, its text
//! warp, and a connector's ends.
//!
//! A connector (DrawingML `straightConnector1`, `bentConnector3`, `curvedConnector3`) is a line
//! from its frame's top-left to its bottom-right corner (flips swap the corners). Each end may be
//! glued to a connection site of another shape (`a:stCxn` / `a:endCxn`, ECMA-376 §20.1.2.2.36 and
//! §20.1.2.2.13: the shape's drawing id and a site index). When a glued shape moves, [`route`]
//! gives the connector's new frame from its ends.

use serde::{Deserialize, Serialize};

use crate::graphic::PathSeg;
use crate::para::{InlineObject, ShapeKind};
use crate::wordart::TextWarp;

/// An arrowhead's width across its line or length along it (ST_LineEndWidth and
/// ST_LineEndLength, ECMA-376 §20.1.10.39–40): 2, 3 or 5 times the line's width, as Word draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArrowSize {
    Small,
    #[default]
    Medium,
    Large,
}

impl ArrowSize {
    /// Read a DrawingML size (`sm`, `med`, `lg`); absent or unknown values are medium.
    pub fn from_ooxml(value: &str) -> Self {
        match value {
            "sm" => Self::Small,
            "lg" => Self::Large,
            _ => Self::Medium,
        }
    }

    /// The DrawingML spelling.
    pub fn ooxml(self) -> &'static str {
        match self {
            Self::Small => "sm",
            Self::Medium => "med",
            Self::Large => "lg",
        }
    }

    /// Read a VML width (`narrow`, `medium`, `wide`) or length (`short`, `medium`, `long`).
    pub fn from_vml(value: &str) -> Self {
        match value {
            "narrow" | "short" => Self::Small,
            "wide" | "long" => Self::Large,
            _ => Self::Medium,
        }
    }

    /// How many [`arrow_unit`]s the arrowhead measures.
    pub fn factor(self) -> f32 {
        match self {
            Self::Small => 2.0,
            Self::Medium => 3.0,
            Self::Large => 5.0,
        }
    }
}

/// The kind of an arrowhead (ST_LineEndType, ECMA-376 §20.1.10.33), each drawn as its
/// own head.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ArrowKind {
    #[default]
    Triangle,
    Stealth,
    Diamond,
    Oval,
    Arrow,
}

impl ArrowKind {
    /// Read a DrawingML end type other than `none`; unknown values are triangles.
    pub fn from_ooxml(value: &str) -> Self {
        match value {
            "stealth" => Self::Stealth,
            "diamond" => Self::Diamond,
            "oval" => Self::Oval,
            "arrow" => Self::Arrow,
            _ => Self::Triangle,
        }
    }

    /// The DrawingML spelling.
    pub fn ooxml(self) -> &'static str {
        match self {
            Self::Triangle => "triangle",
            Self::Stealth => "stealth",
            Self::Diamond => "diamond",
            Self::Oval => "oval",
            Self::Arrow => "arrow",
        }
    }

    /// Read a VML arrow (`block`, `classic`, `diamond`, `oval`, `open`) other than `none`.
    pub fn from_vml(value: &str) -> Self {
        match value {
            "classic" => Self::Stealth,
            "diamond" => Self::Diamond,
            "oval" => Self::Oval,
            "open" => Self::Arrow,
            _ => Self::Triangle,
        }
    }
}

/// An arrowhead's kind and size (`a:headEnd` / `a:tailEnd`). The default is a medium triangle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ArrowStyle {
    pub kind: ArrowKind,
    pub width: ArrowSize,
    pub length: ArrowSize,
}

impl ArrowStyle {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The arrowhead's length along its line and width across it, for a line `line_width` wide.
    pub fn dims(self, line_width: f32) -> (f32, f32) {
        let unit = arrow_unit(line_width);
        (self.length.factor() * unit, self.width.factor() * unit)
    }
}

/// What an arrowhead's size is a multiple of: the line's width, but at least 2 points (Word draws
/// a thinner line's arrowheads as for a 2-point line).
pub fn arrow_unit(line_width: f32) -> f32 {
    let w = if line_width.is_finite() { line_width.clamp(0.25, 200.0) } else { 0.75 };
    w.max(2.0)
}

/// The rest of a shape's properties. Empty (the default) for most shapes.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ShapeExtra {
    /// The drawing id connectors refer to (`wp:docPr/@id`, `wps:cNvPr/@id`); 0 = none. Kept only
    /// for shapes a connector is glued to.
    #[serde(skip_serializing_if = "is_zero")]
    pub id: u32,
    /// The text's warp (Text Effects › Transform).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub warp: Option<TextWarp>,
    /// What a connector's start and end are glued to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<ConnEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<ConnEnd>,
    /// Arrowheads at a line's or connector's start (`a:headEnd`) and end (`a:tailEnd`).
    #[serde(skip_serializing_if = "is_false")]
    pub arrow_start: bool,
    #[serde(skip_serializing_if = "is_false")]
    pub arrow_end: bool,
    /// The kind and size of the start and end arrowheads, when there are any.
    #[serde(skip_serializing_if = "ArrowStyle::is_default")]
    pub start_style: ArrowStyle,
    #[serde(skip_serializing_if = "ArrowStyle::is_default")]
    pub end_style: ArrowStyle,
    /// A rounded rectangle's corner as a proportion of its shorter side, in 100000ths. A
    /// [`ShapeKind::Frame`]'s border width (`frame`'s `adj1`), in the same units; `None` draws
    /// [`DEFAULT_FRAME`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corner: Option<u32>,
    /// A [`ShapeKind::Preset`]'s adjust values, as its file has them; empty for the usual ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub adjust: Vec<crate::preset::Adjust>,
    /// A horizontal rule (VML `o:hr`: a web page's `<hr>` pasted into Word): it takes its whole
    /// line, and is drawn across [`HorizontalRule::pct`] of it or at the shape's own width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hr: Option<HorizontalRule>,
    /// Fill and outline transparency, percent from 0 (opaque) to 100 (clear).
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub fill_transparency: f32,
    #[serde(skip_serializing_if = "is_zero_f32")]
    pub line_transparency: f32,
    /// Outline dash; solid when absent.
    #[serde(skip_serializing_if = "LineDash::is_solid")]
    pub dash: LineDash,
    /// How the outline's dashes and open ends finish.
    #[serde(skip_serializing_if = "LineCap::is_flat")]
    pub cap: LineCap,
    /// A gradient painted instead of the shape's fill colour, which stands for it wherever one
    /// colour is needed. Ignored for a shape without a fill.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gradient: Option<std::sync::Arc<crate::fill::Gradient>>,
    /// The outline's own gradient, kept for saving while the outline keeps the colour that stands
    /// for it, which is the one drawn.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_gradient: Option<std::sync::Arc<crate::fill::Gradient>>,
}

/// How a horizontal rule sits on its line (VML `o:hrpct`, `o:hralign`), as Word draws one:
/// across `pct` percent of the line's width (the paragraph's, inside its indents), or at the
/// shape's own width when `pct` is 0; `align` places it when it is narrower than the line.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct HorizontalRule {
    pub pct: f32,
    pub align: crate::props::Align,
    /// Word's standard look (`o:hrstd`), kept for saving.
    pub standard: bool,
}

impl HorizontalRule {
    /// The rule's width on a line `line` wide, for a shape `own` wide.
    pub fn width(&self, line: f32, own: f32) -> f32 {
        let line = line.max(0.0);
        if self.pct.is_finite() && self.pct > 0.0 { line * (self.pct.min(100.0) / 100.0) } else { own.clamp(0.0, line) }
    }

    /// Where a rule `w` wide starts on a line from `x`, `line` wide.
    pub fn left(&self, x: f32, line: f32, w: f32) -> f32 {
        match self.align {
            crate::props::Align::Center => x + (line - w) / 2.0,
            crate::props::Align::Right => x + line - w,
            _ => x,
        }
    }
}

/// DrawingML outline ends (ST_LineCap); missing and unknown values use flat ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineCap {
    #[default]
    Flat,
    Square,
    Round,
}

impl LineCap {
    /// Read an ST_LineCap value; absent or unrecognized values use the flat default.
    pub fn from_ooxml(value: &str) -> Self {
        match value {
            "sq" => Self::Square,
            "rnd" => Self::Round,
            _ => Self::Flat,
        }
    }

    /// Return the canonical DrawingML spelling used when saving the outline.
    pub fn ooxml(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::Square => "sq",
            Self::Round => "rnd",
        }
    }

    /// Whether the cap can be omitted from older-compatible serialized shape properties.
    pub fn is_flat(&self) -> bool {
        *self == Self::Flat
    }
}

/// An outline's dash pattern: DrawingML's presets (`a:prstDash`). `Dot` and `Dash` are its
/// `sysDot` and `sysDash`; its own `dot` and `dash` are `WideDot` and `MediumDash`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LineDash {
    #[default]
    Solid,
    Dot,
    Dash,
    LongDash,
    DashDot,
    WideDot,
    MediumDash,
    LongDashDot,
    LongDashDotDot,
    SystemDashDot,
    SystemDashDotDot,
    /// The file's own dashes and gaps (`a:custDash`): (dash, gap) in 1000ths of a percent of the
    /// outline's width.
    Custom(Vec<(u32, u32)>),
}

/// Most dash and gap pairs kept of a custom dash.
pub const MAX_DASH_STOPS: usize = 32;

impl LineDash {
    /// Every dash with its command name and `a:prstDash` value.
    const NAMES: [(LineDash, &'static str, &'static str); 11] = [
        (LineDash::Solid, "solid", "solid"),
        (LineDash::Dot, "dot", "sysDot"),
        (LineDash::Dash, "dash", "sysDash"),
        (LineDash::LongDash, "longDash", "lgDash"),
        (LineDash::DashDot, "dashDot", "dashDot"),
        (LineDash::WideDot, "wideDot", "dot"),
        (LineDash::MediumDash, "mediumDash", "dash"),
        (LineDash::LongDashDot, "longDashDot", "lgDashDot"),
        (LineDash::LongDashDotDot, "longDashDotDot", "lgDashDotDot"),
        (LineDash::SystemDashDot, "systemDashDot", "sysDashDot"),
        (LineDash::SystemDashDotDot, "systemDashDotDot", "sysDashDotDot"),
    ];

    pub fn is_solid(&self) -> bool {
        *self == LineDash::Solid
    }

    /// The dash with this command name, or this DrawingML name where the two don't clash.
    pub fn from_name(name: &str) -> Option<LineDash> {
        let by = |f: fn(&(LineDash, &'static str, &'static str)) -> &'static str| Self::NAMES.iter().find(|n| f(n) == name).map(|n| n.0.clone());
        by(|n| n.1).or_else(|| by(|n| n.2))
    }

    /// Its `a:prstDash` value; a custom dash has none (`solid`).
    pub fn ooxml(&self) -> &'static str {
        Self::NAMES.iter().find(|n| n.0 == *self).map_or("solid", |n| n.2)
    }

    pub fn from_ooxml(value: &str) -> LineDash {
        Self::NAMES.iter().find(|n| n.2 == value).map_or(LineDash::Solid, |n| n.0.clone())
    }

    /// The on/off lengths in multiples of the outline width; empty for a solid line.
    pub fn pattern(&self) -> std::borrow::Cow<'static, [f32]> {
        std::borrow::Cow::Borrowed(match self {
            LineDash::Custom(stops) => {
                // Bounded, and never a pattern that goes nowhere.
                let v: Vec<f32> =
                    stops.iter().take(MAX_DASH_STOPS).flat_map(|(d, sp)| [d, sp]).map(|v| (*v as f32 / 100_000.0).min(1000.0)).collect();
                return std::borrow::Cow::Owned(if v.iter().sum::<f32>() > 0.0 { v } else { Vec::new() });
            }
            LineDash::Solid => &[],
            LineDash::Dot => &[1.0, 1.0],
            LineDash::Dash => &[3.0, 1.0],
            LineDash::LongDash => &[8.0, 3.0],
            LineDash::DashDot => &[4.0, 3.0, 1.0, 3.0],
            LineDash::WideDot => &[1.0, 3.0],
            LineDash::MediumDash => &[4.0, 3.0],
            LineDash::LongDashDot => &[8.0, 3.0, 1.0, 3.0],
            LineDash::LongDashDotDot => &[8.0, 3.0, 1.0, 3.0, 1.0, 3.0],
            LineDash::SystemDashDot => &[3.0, 1.0, 1.0, 1.0],
            LineDash::SystemDashDotDot => &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0],
        })
    }

    /// The on/off lengths in points for an outline `width` wide drawn with `cap`. Word keeps a
    /// round or square cap inside its dash, while the painters add it past each end, which would
    /// close a dotted line's gaps: each dash is shortened by the width, each gap widened by it.
    pub fn lengths(&self, width: f32, cap: LineCap) -> Vec<f32> {
        let width = if width.is_finite() { width.clamp(0.25, 200.0) } else { 0.75 };
        let ext = if cap.is_flat() { 0.0 } else { width };
        self.pattern().iter().enumerate().map(|(i, v)| if i % 2 == 0 { (v * width - ext).max(0.01) } else { v * width + ext }).collect()
    }
}

/// Maximum radius: half the shorter side, producing round ends.
pub const MAX_CORNER: u32 = 50_000;

/// Default rounded-rectangle radius: a sixth of the shorter side, the preset's default `adj` of
/// 16667 (ECMA-376 §20.1.10.56).
pub const DEFAULT_CORNER: f32 = 16_667.0 / 100_000.0;

/// A frame's border width without its own: `frame`'s default `adj1`, 12.5% of the shorter side.
pub const DEFAULT_FRAME: f32 = 0.125;

/// The border width, in points, of a `w` × `h` [`ShapeKind::Frame`] with `corner` (see
/// [`ShapeExtra::corner`]): at most half the shorter side, which leaves no hole.
pub fn frame_width(corner: Option<u32>, w: f32, h: f32) -> f32 {
    let side = doc4me_geom::finite(w).min(doc4me_geom::finite(h)).max(0.0);
    side * corner.map_or(DEFAULT_FRAME, |c| c.min(MAX_CORNER) as f32 / 100_000.0)
}

pub fn corner_radius(corner: Option<u32>, w: f32, h: f32) -> f32 {
    let side = doc4me_geom::finite(w).min(doc4me_geom::finite(h)).max(0.0);
    side * corner.map_or(DEFAULT_CORNER, |c| c.min(MAX_CORNER) as f32 / 100_000.0)
}

pub fn corner_from_radius(radius: f32, w: f32, h: f32) -> u32 {
    let side = doc4me_geom::finite(w).min(doc4me_geom::finite(h)).max(0.0);
    if side <= 0.0 {
        return 0;
    }
    ((doc4me_geom::finite(radius).max(0.0) / side) * 100_000.0).round().clamp(0.0, MAX_CORNER as f32) as u32
}

fn is_zero(v: &u32) -> bool {
    *v == 0
}
fn is_zero_f32(v: &f32) -> bool {
    *v == 0.0
}
fn is_false(v: &bool) -> bool {
    !*v
}

impl ShapeExtra {
    pub fn is_empty(&self) -> bool {
        *self == ShapeExtra::default()
    }
}

/// One glued end of a connector: the drawing id of the shape and its connection site index.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnEnd {
    pub id: u32,
    pub site: u32,
}

/// Largest connection site index read from a file.
pub const MAX_SITE: u32 = 64;

impl ShapeKind {
    /// A connector (straight, elbow or curved): a line that can be glued to shapes.
    pub fn is_connector(self) -> bool {
        matches!(self, ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector)
    }
    /// A line or connector: drawn as an open path, never filled.
    pub fn is_open(self) -> bool {
        self == ShapeKind::Line || self.is_connector()
    }
}

/// The connection sites of a `kind` shape `w` × `h`, in its own unrotated frame, by index. The
/// order follows the preset shapes' connection lists (for a rectangle: top, left, bottom, right).
pub fn sites(kind: ShapeKind, w: f32, h: f32) -> Vec<(f32, f32)> {
    let (w, h) = (doc4me_geom::finite(w), doc4me_geom::finite(h));
    let (cx, cy) = (w / 2.0, h / 2.0);
    match kind {
        ShapeKind::Ellipse => {
            // The four sides, and the points of the ellipse at 45° between them.
            let (dx, dy) = (cx * std::f32::consts::FRAC_1_SQRT_2, cy * std::f32::consts::FRAC_1_SQRT_2);
            vec![(cx, 0.0), (cx - dx, cy - dy), (0.0, cy), (cx - dx, cy + dy), (cx, h), (cx + dx, cy + dy), (w, cy), (cx + dx, cy - dy)]
        }
        // The corners, the legs' midpoints and the hypotenuse's.
        ShapeKind::RightTriangle => vec![(0.0, 0.0), (0.0, cy), (0.0, h), (cx, h), (w, h), (cx, cy)],
        ShapeKind::Triangle => vec![(cx, 0.0), (cx / 2.0, cy), (0.0, h), (cx, h), (w, h), (cx + cx / 2.0, cy)],
        ShapeKind::Line | ShapeKind::StraightConnector | ShapeKind::ElbowConnector | ShapeKind::CurvedConnector => vec![(0.0, 0.0), (w, h)],
        // Where the standard puts them; a shape without any takes a box's.
        ShapeKind::Preset(id) => {
            let own: Vec<(f32, f32)> = id
                .geometry(f64::from(w), f64::from(h), &[])
                .map(|g| g.sites.iter().filter(|p| p.is_finite()).map(|p| (p.x as f32, p.y as f32)).collect())
                .unwrap_or_default();
            if own.is_empty() { vec![(cx, 0.0), (0.0, cy), (cx, h), (w, cy)] } else { own }
        }
        _ => vec![(cx, 0.0), (0.0, cy), (cx, h), (w, cy)],
    }
}

/// Site `site` of a `kind` shape with frame `rect` (x, y, w, h) on the page, turned and flipped by
/// `spin` about its centre. `None` for a site the shape doesn't have.
pub fn site_point(kind: ShapeKind, rect: [f32; 4], spin: doc4me_geom::Spin, site: u32) -> Option<(f32, f32)> {
    let [x, y, w, h] = rect;
    let (sx, sy) = *sites(kind, w, h).get(site as usize)?;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let (px, py) = spin.apply(cx, cy, x + sx, y + sy);
    (px.is_finite() && py.is_finite()).then_some((px, py))
}

/// The site of a `kind` shape (frame `rect`, `spin`) nearest to page point `at`: its index, point
/// and distance.
pub fn nearest_site(kind: ShapeKind, rect: [f32; 4], spin: doc4me_geom::Spin, at: (f32, f32)) -> Option<(u32, (f32, f32), f32)> {
    let n = sites(kind, rect[2], rect[3]).len() as u32;
    (0..n)
        .filter_map(|i| site_point(kind, rect, spin, i).map(|p| (i, p, ((p.0 - at.0).powi(2) + (p.1 - at.1).powi(2)).sqrt())))
        .min_by(|a, b| a.2.total_cmp(&b.2))
}

/// A connector's frame: top-left corner, size and flips.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

/// The frame of a connector from `start` to `end`.
pub fn route(start: (f32, f32), end: (f32, f32)) -> Frame {
    let f = doc4me_geom::finite;
    let (x0, y0, x1, y1) = (f(start.0), f(start.1), f(end.0), f(end.1));
    Frame { x: x0.min(x1), y: y0.min(y1), w: (x1 - x0).abs(), h: (y1 - y0).abs(), flip_h: x1 < x0, flip_v: y1 < y0 }
}

/// A connector's start and end from its frame (the inverse of [`route`]).
pub fn ends(x: f32, y: f32, w: f32, h: f32, flip_h: bool, flip_v: bool) -> ((f32, f32), (f32, f32)) {
    let (xa, xb) = if flip_h { (x + w, x) } else { (x, x + w) };
    let (ya, yb) = if flip_v { (y + h, y) } else { (y, y + h) };
    ((xa, ya), (xb, yb))
}

/// The path of a connector `kind` in a `w` × `h` frame at the origin, from its top-left to its
/// bottom-right corner (flips are the frame's turn): straight, an elbow through the middle (out
/// horizontally, across, in horizontally), or an S-curve. `None` for other kinds.
pub fn connector_segs(kind: ShapeKind, w: f32, h: f32) -> Option<Vec<PathSeg>> {
    let (w, h) = (doc4me_geom::finite(w), doc4me_geom::finite(h));
    let mx = w / 2.0;
    Some(match kind {
        ShapeKind::StraightConnector => vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(w, h)],
        ShapeKind::ElbowConnector => vec![PathSeg::Move(0.0, 0.0), PathSeg::Line(mx, 0.0), PathSeg::Line(mx, h), PathSeg::Line(w, h)],
        ShapeKind::CurvedConnector => vec![PathSeg::Move(0.0, 0.0), PathSeg::Cubic(mx, 0.0, mx, h, w, h)],
        _ => return None,
    })
}

/// The direction (unit vector) a line or connector `kind` arrives at its end (`at_end`) or
/// leaves its start, in its unflipped `w` × `h` frame: where an arrowhead points.
pub fn end_direction(kind: ShapeKind, w: f32, h: f32, at_end: bool) -> (f32, f32) {
    let (dx, dy) = match kind {
        ShapeKind::ElbowConnector | ShapeKind::CurvedConnector => {
            if w.abs() > 0.01 || h.abs() < 0.01 {
                (1.0, 0.0)
            } else {
                (0.0, 1.0)
            }
        }
        _ => (w, h),
    };
    let len = (dx * dx + dy * dy).sqrt();
    let (ux, uy) = if len > 1e-6 && len.is_finite() { (dx / len, dy / len) } else { (1.0, 0.0) };
    if at_end { (ux, uy) } else { (-ux, -uy) }
}

/// Re-route a group's glued connectors. Resolved ends use the shapes' connection sites in child
/// coordinates; free or unresolved ends keep their displayed position after child scaling and spin.
/// Returns whether any moved. Non-groups and connectors needing a non-invertible or display-capped
/// fallback are unchanged.
pub fn reroute_group(group: &mut InlineObject) -> bool {
    let InlineObject::Group { w, h, ch_w, ch_h, children, .. } = group else { return false };
    let fin = doc4me_geom::finite;
    // Match group_rects: invalid child extents use unit scale; invalid display extents become zero.
    let sx = if fin(*ch_w) > 0.0 { fin(*w) / *ch_w } else { 1.0 };
    let sy = if fin(*ch_h) > 0.0 { fin(*h) / *ch_h } else { 1.0 };
    let shapes: Vec<(u32, ShapeKind, [f32; 4], doc4me_geom::Spin)> = children
        .iter()
        .filter_map(|c| match &c.obj {
            InlineObject::Shape { kind, w, h, float, extra, .. } if extra.id != 0 => Some((extra.id, *kind, [c.x, c.y, *w, *h], float.spin())),
            _ => None,
        })
        .collect();
    if shapes.is_empty() {
        return false;
    }
    let find = |e: Option<ConnEnd>| {
        let e = e?;
        let (_, kind, rect, spin) = shapes.iter().find(|s| s.0 == e.id)?;
        site_point(*kind, *rect, *spin, e.site)
    };
    let mut moved = false;
    for c in children.iter_mut() {
        let InlineObject::Shape { kind, w, h, float, extra, .. } = &mut c.obj else { continue };
        if !kind.is_connector() || (extra.start.is_none() && extra.end.is_none()) {
            continue;
        }
        let (s, e, fallback) = match (find(extra.start), find(extra.end)) {
            (Some(s), Some(e)) => (s, e, false),
            (s, e) => {
                if !sx.is_finite() || !sy.is_finite() || sx <= 0.0 || sy <= 0.0 {
                    continue;
                }
                // Rendering scales the rectangle before spinning it. Undo only the group scale
                // so route can rebuild an unrotated child frame without moving fallback ends.
                let (x, y) = (fin(c.x) * sx, fin(c.y) * sy);
                let (cw, ch) = ((fin(*w) * sx).clamp(0.0, 4000.0), (fin(*h) * sy).clamp(0.0, 4000.0));
                let (cx, cy) = (x + cw / 2.0, y + ch / 2.0);
                let spin = float.spin();
                let s0 = spin.apply(cx, cy, x, y);
                let e0 = spin.apply(cx, cy, x + cw, y + ch);
                (s.unwrap_or((s0.0 / sx, s0.1 / sy)), e.unwrap_or((e0.0 / sx, e0.1 / sy)), true)
            }
        };
        if ![s.0, s.1, e.0, e.1].into_iter().all(f32::is_finite) {
            continue;
        }
        let f = route(s, e);
        if ![f.x, f.y, f.w, f.h].into_iter().all(f32::is_finite) {
            continue;
        }
        // group_rects caps displayed child sizes. A larger fallback span cannot be represented
        // by an unrotated frame, so keep the original instead of moving its free/unresolved end.
        if fallback && (f.w * sx > 4000.0 || f.h * sy > 4000.0) {
            continue;
        }
        let same = (f.x - c.x).abs() < 0.01 && (f.y - c.y).abs() < 0.01 && (f.w - *w).abs() < 0.01 && (f.h - *h).abs() < 0.01;
        if same && f.flip_h == float.flip_h && f.flip_v == float.flip_v && float.rot == 0.0 {
            continue;
        }
        c.x = f.x;
        c.y = f.y;
        *w = f.w;
        *h = f.h;
        float.rot = 0.0;
        float.flip_h = f.flip_h;
        float.flip_v = f.flip_v;
        moved = true;
    }
    moved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_radius_follows_the_shorter_side() {
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(corner_radius(None, 200.0, 100.0), 16.667));
        assert!(near(corner_radius(None, 300.0, 40.0), 6.6668));
        assert!(near(corner_radius(None, 60.0, 150.0), 10.0002));
        assert!(near(corner_radius(None, 200.0, 100.0), corner_radius(Some(16_667), 200.0, 100.0)), "the preset's default");
        assert!(near(corner_radius(Some(0), 200.0, 100.0), 0.0));
        assert!(near(corner_radius(Some(3_565), 100.0, 200.0), 3.565));
        assert!(near(corner_radius(Some(MAX_CORNER), 200.0, 100.0), 50.0));
        assert!(near(corner_radius(Some(u32::MAX), 200.0, 100.0), 50.0), "capped at a half-circle end");
        assert!(near(corner_radius(Some(10_000), f32::NAN, 100.0), 0.0));
        assert!(near(corner_radius(Some(10_000), -5.0, 100.0), 0.0));
    }
    use crate::para::{Float, GroupChild};

    fn shape(kind: ShapeKind, w: f32, h: f32, extra: ShapeExtra) -> InlineObject {
        InlineObject::Shape {
            kind,
            w,
            h,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float: Float::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra,
        }
    }

    #[test]
    fn route_and_ends_are_inverse() {
        for (s, e) in [((0.0, 0.0), (10.0, 5.0)), ((10.0, 5.0), (0.0, 0.0)), ((3.0, 9.0), (7.0, 1.0))] {
            let f = route(s, e);
            assert_eq!(ends(f.x, f.y, f.w, f.h, f.flip_h, f.flip_v), (s, e));
        }
    }

    #[test]
    fn group_connectors_follow_their_shapes() {
        let a = ShapeExtra { id: 7, ..Default::default() };
        let b = ShapeExtra { id: 9, ..Default::default() };
        let link = ShapeExtra { start: Some(ConnEnd { id: 7, site: 3 }), end: Some(ConnEnd { id: 9, site: 2 }), ..Default::default() };
        let kids = vec![
            GroupChild { x: 0.0, y: 0.0, obj: shape(ShapeKind::Rectangle, 20.0, 10.0, a) },
            GroupChild { x: 100.0, y: 50.0, obj: shape(ShapeKind::Ellipse, 20.0, 10.0, b) },
            GroupChild { x: 0.0, y: 0.0, obj: shape(ShapeKind::ElbowConnector, 1.0, 1.0, link) },
        ];
        let mut group = InlineObject::Group { w: 120.0, h: 60.0, float: Float::default(), ch_w: 120.0, ch_h: 60.0, children: kids, canvas: None };
        fn members(g: &mut InlineObject) -> &mut Vec<GroupChild> {
            let InlineObject::Group { children, .. } = g else { panic!() };
            children
        }
        assert!(reroute_group(&mut group));
        // From the rectangle's right side (20, 5) to the ellipse's left side (100, 55).
        let c = &members(&mut group)[2];
        let InlineObject::Shape { w, h, float, .. } = &c.obj else { panic!() };
        assert_eq!((c.x, c.y, *w, *h, float.flip_h, float.flip_v), (20.0, 5.0, 80.0, 50.0, false, false));
        assert!(!reroute_group(&mut group), "settled");
        // A connection to a missing id or site keeps that end where it was.
        if let InlineObject::Shape { extra, .. } = &mut members(&mut group)[2].obj {
            extra.end = Some(ConnEnd { id: 404, site: 0 });
            extra.start = Some(ConnEnd { id: 7, site: 99 });
        }
        assert!(!reroute_group(&mut group));
    }
}
