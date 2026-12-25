//! The `gradient` of Shape Format › Shape Fill.

use doc4me_doc::fill::{Gradient, GradientFlip, GradientKind, PathShape};
use doc4me_doc::props::Rgb;
use doc4me_doc::wordart::GradStop;
use serde_json::Value;

use crate::{CmdError, p};

/// Most stops read from a command (the fill keeps at most `MAX_STOPS` after sanitizing).
const MAX_PARAM_STOPS: usize = 64;

fn color(v: &Value) -> Result<Rgb, CmdError> {
    p::str(v, "color").and_then(Rgb::parse).ok_or_else(|| CmdError::Params("`color`: \"RRGGBB\"".into()))
}

/// The gradient described by a `shape.fill` command's `gradient`.
pub(super) fn gradient(g: &Value) -> Result<Gradient, CmdError> {
    let bad = |m: &str| CmdError::Params(format!("`gradient`: {m}"));
    if !g.is_object() {
        return Err(bad("an object"));
    }
    let stops = g
        .get("stops")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("`stops` is a list"))?
        .iter()
        .take(MAX_PARAM_STOPS)
        .map(|st| Ok(GradStop { pos: p::f32(st, "pos").unwrap_or(0.0), color: color(st)?, transparency: p::f32(st, "transparency").unwrap_or(0.0) }))
        .collect::<Result<Vec<_>, CmdError>>()?;
    if stops.len() < 2 {
        return Err(bad("two or more stops"));
    }
    let rect = |key: &str, default: f32| -> Option<[f32; 4]> {
        let a = g.get(key)?.as_array()?;
        let mut r = [default; 4];
        for (slot, x) in r.iter_mut().zip(a) {
            *slot = x.as_f64().map_or(default, |x| x as f32);
        }
        Some(r)
    };
    let path = |shape| GradientKind::Path { shape, focus: rect("focus", 50.0).unwrap_or([50.0; 4]) };
    let kind = match p::str(g, "type").unwrap_or("linear") {
        "linear" => {
            GradientKind::Linear { angle: p::f32(g, "angle").unwrap_or(90.0), scaled: g.get("scaled").and_then(Value::as_bool).unwrap_or(false) }
        }
        "radial" => path(PathShape::Circle),
        "rectangular" => path(PathShape::Rect),
        "path" => path(PathShape::Shape),
        t => return Err(bad(&format!("unknown type `{t}`"))),
    };
    let rot_with_shape = g.get("rotateWithShape").and_then(Value::as_bool).unwrap_or(true);
    let fill = Gradient { stops, kind, tile: rect("tile", 0.0), rot_with_shape, flip: GradientFlip::None };
    fill.sanitized().ok_or_else(|| bad("two or more stops"))
}
