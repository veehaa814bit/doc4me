//! A shape's gradient fill (DrawingML `a:gradFill`, ECMA-376 §20.1.8.33).
//!
//! Kept as the file states it (stops, linear angle or path focus, tile rectangle,
//! `rotWithShape`, flip) so saving writes it back; drawing approximates rectangular and
//! shape-following paths as circular. Transparencies are percent (0 = opaque); rectangles are
//! percent insets (left, top, right, bottom) from the shape's edges.

use serde::{Deserialize, Serialize};

use crate::props::Rgb;
use crate::wordart::{GradStop, clamp, sanitized_stops};

/// A gradient fill.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gradient {
    pub stops: Vec<GradStop>,
    pub kind: GradientKind,
    /// `a:tileRect`: where the gradient's area sits relative to the shape (percent insets).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tile: Option<[f32; 4]>,
    /// Turns with the shape (`rotWithShape`).
    #[serde(default)]
    pub rot_with_shape: bool,
    #[serde(default, skip_serializing_if = "GradientFlip::is_none")]
    pub flip: GradientFlip,
}

/// How a gradient runs.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum GradientKind {
    /// Along a line at `angle` degrees (0 = left to right, 90 = top to bottom). `scaled`: the
    /// angle is scaled with the shape's aspect ratio.
    Linear {
        angle: f32,
        #[serde(default)]
        scaled: bool,
    },
    /// Outwards from `focus` (percent insets from the shape's edges, `a:fillToRect`).
    Path { shape: PathShape, focus: [f32; 4] },
}

/// A path gradient's outline (`a:path/@path`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PathShape {
    Circle,
    Rect,
    Shape,
}

/// How the gradient's tile is mirrored when tiled (`a:gradFill/@flip`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GradientFlip {
    #[default]
    None,
    X,
    Y,
    Xy,
}

impl GradientFlip {
    pub fn is_none(&self) -> bool {
        *self == GradientFlip::None
    }
}

/// Largest rectangle inset kept, percent (hostile files).
const MAX_INSET: f32 = 1000.0;

fn rect(r: [f32; 4]) -> [f32; 4] {
    r.map(|v| clamp(v, -MAX_INSET, MAX_INSET, 0.0))
}

impl Gradient {
    /// Finite and in range: at most [`crate::wordart::MAX_STOPS`] stops, in order. Fewer than two
    /// stops are no gradient (`None`).
    pub fn sanitized(&self) -> Option<Gradient> {
        let stops = sanitized_stops(&self.stops);
        if stops.len() < 2 {
            return None;
        }
        let kind = match self.kind {
            GradientKind::Linear { angle, scaled } => GradientKind::Linear { angle: clamp(angle, -1e6, 1e6, 0.0).rem_euclid(360.0) % 360.0, scaled },
            GradientKind::Path { shape, focus } => GradientKind::Path { shape, focus: rect(focus) },
        };
        Some(Gradient { stops, kind, tile: self.tile.map(rect), rot_with_shape: self.rot_with_shape, flip: self.flip })
    }

    /// The one colour standing for the gradient where only one fits: its middle stop.
    pub fn main_color(&self) -> Rgb {
        self.stops.get(self.stops.len() / 2).map_or(Rgb::BLACK, |s| s.color)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_gradients_are_bounded() {
        let stop = |pos, transparency| GradStop { pos, color: Rgb::WHITE, transparency };
        let g = |stops, kind| Gradient { stops, kind, tile: Some([f32::NAN; 4]), rot_with_shape: true, flip: GradientFlip::None };
        let linear = GradientKind::Linear { angle: f32::INFINITY, scaled: false };
        assert!(g(vec![], linear).sanitized().is_none());
        assert!(g(vec![stop(0.0, 0.0)], linear).sanitized().is_none(), "one stop is a plain colour");
        let s = g((0..500).map(|i| stop(i as f32 * -7.0, f32::NAN)).collect(), linear).sanitized().unwrap();
        assert!(s.stops.len() <= crate::wordart::MAX_STOPS);
        assert!(s.stops.iter().all(|s| (0.0..=100.0).contains(&s.pos) && s.transparency == 0.0));
        assert_eq!((s.kind, s.tile), (GradientKind::Linear { angle: 0.0, scaled: false }, Some([0.0; 4])));
        let path = GradientKind::Path { shape: PathShape::Rect, focus: [1e9, -1e9, 50.0, f32::NAN] };
        let s = g(vec![stop(100.0, 0.0), stop(0.0, 50.0)], path).sanitized().unwrap();
        assert_eq!(s.kind, GradientKind::Path { shape: PathShape::Rect, focus: [1000.0, -1000.0, 50.0, 0.0] });
        assert_eq!((s.stops[0].pos, s.stops[1].pos), (0.0, 100.0), "in order");
    }
}
