//! The standard DrawingML shapes Doc4Me has no kind of its own for (ECMA-376 Part 1 §20.1.10.56):
//! their names, their adjust values and what is drawn of them, from the shared library
//! (`craft_drawingml::preset`).
//!
//! The idea of one catalogue behind Insert › Shapes, and [`PresetId`], are from KhianKrub
//! (MIT OR Apache-2.0); see `NOTICE`.

use craft_drawingml::preset::{self, CATALOG, FillMode, Geometry};
use kurbo::BezPath;
use serde::{Deserialize, Serialize};

use crate::para::ShapeKind;

/// Most adjust values kept for one shape (no standard shape has more than eight).
pub const MAX_ADJUST: usize = 16;
/// Largest adjust value either way: angles reach 21 600 000.
const MAX_ADJUST_VALUE: i64 = 100_000_000;

/// A standard DrawingML shape (`star24`, `flowChartDecision`…): its place in the shared library's
/// catalogue, written to files and JSON by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PresetId(u16);

impl PresetId {
    /// The shape called `name` in the shared catalogue, if it is one.
    pub fn from_name(name: &str) -> Option<PresetId> {
        CATALOG.iter().position(|i| i.name == name).and_then(|i| u16::try_from(i).ok()).map(PresetId)
    }

    /// Its DrawingML name (`rect` should the catalogue ever be shorter, which it isn't).
    pub fn name(self) -> &'static str {
        CATALOG.get(usize::from(self.0)).map_or("rect", |i| i.name)
    }

    /// Its English name for people.
    pub fn label(self) -> &'static str {
        CATALOG.get(usize::from(self.0)).map_or("Rectangle", |i| i.label)
    }

    /// The shape drawn `w` × `h` points, with the adjust values a file gives it.
    pub fn geometry(self, w: f64, h: f64, adjust: &[Adjust]) -> Option<Geometry> {
        let size = |v: f64| if v.is_finite() { v.clamp(0.0, 1.0e6) } else { 0.0 };
        let name = self.name();
        let mut values = preset::info(name).map_or(&[][..], |i| i.defaults).to_vec();
        for (i, a) in adjust.iter().filter_map(|a| a.index().map(|i| (i, a))) {
            if let Some(v) = values.get_mut(i) {
                *v = a.value.clamp(-MAX_ADJUST_VALUE, MAX_ADJUST_VALUE) as f64;
            }
        }
        preset::build(name, size(w), size(h), &values)
    }

    /// It is only lines (an arc, a bracket), so a new one starts without a fill.
    pub fn is_lines(self) -> bool {
        matches!(self.name(), "arc" | "bracketPair" | "bracePair" | "leftBracket" | "rightBracket" | "leftBrace" | "rightBrace")
            || self.geometry(100.0, 100.0, &[]).is_some_and(|g| g.is_open())
    }

    /// What is drawn of the shape in a `w` × `h` box, from back to front: the faces' coordinates
    /// start at the box's top left corner.
    pub fn faces(self, w: f64, h: f64, adjust: &[Adjust]) -> Vec<Face> {
        let Some(g) = self.geometry(w, h, adjust) else { return Vec::new() };
        let usable = |p: &BezPath| !p.elements().is_empty() && p.is_finite();
        g.paths
            .into_iter()
            .filter(|s| usable(&s.path))
            .map(|s| {
                let (fill, shade) = match s.fill {
                    FillMode::None => (false, 0.0),
                    FillMode::Norm => (true, 0.0),
                    FillMode::Lighten => (true, 0.4),
                    FillMode::LightenLess => (true, 0.2),
                    FillMode::Darken => (true, -0.4),
                    FillMode::DarkenLess => (true, -0.2),
                };
                Face { path: s.path, fill, shade, stroke: s.stroke, even_odd: s.even_odd }
            })
            .collect()
    }
}

impl Serialize for PresetId {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for PresetId {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        PresetId::from_name(&name).ok_or_else(|| serde::de::Error::custom(format!("unknown shape `{name}`")))
    }
}

/// One adjust value of a standard shape (`a:gd name="adj2" fmla="val 62500"`), as its file has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Adjust {
    pub name: String,
    pub value: i64,
}

impl Adjust {
    /// The adjust value `name` with formula `fmla`; `None` unless it is a plain value.
    pub fn read(name: &str, fmla: &str) -> Option<Adjust> {
        let plain = !name.is_empty() && name.len() <= 16 && name.bytes().all(|b| b.is_ascii_alphanumeric());
        let value = fmla.trim().strip_prefix("val ")?.trim().parse::<i64>().ok()?;
        plain.then(|| Adjust { name: name.to_string(), value: value.clamp(-MAX_ADJUST_VALUE, MAX_ADJUST_VALUE) })
    }

    /// Its place among the shape's values: `adj` and `adj1` are the first. `None` for the
    /// scaling constants some shapes carry (`hf`, `vf`).
    fn index(&self) -> Option<usize> {
        match self.name.strip_prefix("adj")? {
            "" => Some(0),
            n => n.parse::<usize>().ok()?.checked_sub(1),
        }
    }
}

/// One outline of a standard shape.
#[derive(Clone, Debug)]
pub struct Face {
    pub path: BezPath,
    /// Painted with the shape's fill.
    pub fill: bool,
    /// How much white (above 0) or black (below 0) goes over its fill.
    pub shade: f32,
    /// Drawn with the shape's outline.
    pub stroke: bool,
    /// Filled by the even-odd rule (a hole in a ring).
    pub even_odd: bool,
}

/// What a file's shape looks like besides its kind: a rounded corner and the adjust values.
#[derive(Clone, Copy, Debug, Default)]
pub struct Form<'a> {
    pub corner: Option<u32>,
    pub adjust: &'a [Adjust],
}

impl ShapeKind {
    /// The kind for the standard shape `name`: the one Doc4Me has of its own, else
    /// [`ShapeKind::Preset`]. `None` for a name that isn't one.
    pub fn from_preset(name: &str) -> Option<ShapeKind> {
        Some(match name {
            "rect" => ShapeKind::Rectangle,
            "roundRect" => ShapeKind::RoundedRectangle,
            "ellipse" => ShapeKind::Ellipse,
            "flowChartOr" => ShapeKind::FlowchartOr,
            "triangle" => ShapeKind::Triangle,
            "rtTriangle" => ShapeKind::RightTriangle,
            "diamond" => ShapeKind::Diamond,
            "line" => ShapeKind::Line,
            "rightArrow" => ShapeKind::Arrow,
            "leftArrow" => ShapeKind::ArrowLeft,
            "upArrow" => ShapeKind::ArrowUp,
            "downArrow" => ShapeKind::ArrowDown,
            "star5" => ShapeKind::Star,
            "heart" => ShapeKind::Heart,
            "frame" => ShapeKind::Frame,
            "textBox" => ShapeKind::TextBox,
            "straightConnector1" => ShapeKind::StraightConnector,
            "bentConnector3" => ShapeKind::ElbowConnector,
            "curvedConnector3" => ShapeKind::CurvedConnector,
            other => ShapeKind::Preset(PresetId::from_name(other)?),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_standard_shape_draws_something_at_any_size_and_adjustment() {
        let sizes = [(0.0, 0.0), (72.0, 72.0), (300.0, 2.0), (0.0, 50.0), (1.0e9, 1.0e9), (f64::NAN, 10.0), (-5.0, f64::INFINITY)];
        for (i, info) in CATALOG.iter().enumerate() {
            let id = PresetId::from_name(info.name).unwrap();
            assert_eq!((usize::from(id.0), id.name(), id.label()), (i, info.name, info.label));
            assert!(!id.faces(72.0, 72.0, &[]).is_empty(), "{}", info.name);
            for v in [i64::MIN, -1, 0, 50_000, 21_600_000, i64::MAX] {
                let adjust: Vec<Adjust> = (1..=8).map(|n| Adjust { name: format!("adj{n}"), value: v }).collect();
                for (w, h) in sizes {
                    assert!(id.faces(w, h, &adjust).iter().all(|f| f.path.is_finite()), "{} {w} {h} {v}", info.name);
                }
            }
        }
    }

    #[test]
    fn adjust_values_move_the_shape_and_bad_ones_are_left_out() {
        let callout = PresetId::from_name("wedgeRectCallout").unwrap();
        let low = |a: &[Adjust]| callout.faces(100.0, 100.0, a).iter().map(|f| kurbo::Shape::bounding_box(&f.path).y1).fold(0.0, f64::max);
        let down = [Adjust::read("adj2", "val 150000").unwrap()];
        assert!((low(&[]) - 112.5).abs() < 0.5 && (low(&down) - 200.0).abs() < 0.5, "{} {}", low(&[]), low(&down));
        assert_eq!(Adjust::read("adj", "val 99999999999999"), Some(Adjust { name: "adj".into(), value: MAX_ADJUST_VALUE }));
        for (name, fmla) in [("adj", "*/ h 1 2"), ("", "val 1"), ("a\"b", "val 1"), ("adj", "val x"), ("aaaaaaaaaaaaaaaaaaaaaaaaaaaa", "val 1")] {
            assert_eq!(Adjust::read(name, fmla), None, "{name} {fmla}");
        }
        assert_eq!(Adjust { name: "adj0".into(), value: 1 }.index(), None);
    }

    #[test]
    fn kinds_are_named_by_their_standard_shape() {
        assert_eq!(ShapeKind::from_preset("star5"), Some(ShapeKind::Star));
        let star: ShapeKind = ShapeKind::from_preset("star24").unwrap();
        let json = serde_json::to_string(&star).unwrap();
        assert_eq!(json, r#"{"preset":"star24"}"#);
        assert_eq!(serde_json::from_str::<ShapeKind>(&json).unwrap(), star);
        assert!(serde_json::from_str::<ShapeKind>(r#"{"preset":"no such"}"#).is_err());
        assert_eq!(ShapeKind::from_preset("no such"), None);
        assert!(PresetId::from_name("arc").unwrap().is_lines() && !PresetId::from_name("cube").unwrap().is_lines());
    }
}
