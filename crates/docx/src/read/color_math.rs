//! DrawingML colour transforms (ECMA-376 Part 1 §20.1.2.3) and preset colour names, ported from
//! craft-drawingml.

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

fn channel_from_f64(value: f64) -> u8 {
    value.round().clamp(0.0, 255.0) as u8
}

impl Rgba {
    pub(crate) const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Rgba { r, g, b }
    }
    pub(crate) fn from_f64(red: f64, green: f64, blue: f64) -> Self {
        let channel = |value: f64| {
            if value.is_finite() { channel_from_f64(value * 255.0) } else { 0 }
        };
        Rgba { r: channel(red), g: channel(green), b: channel(blue) }
    }
    pub(crate) fn to_hsl(self) -> (f64, f64, f64) {
        let red = f64::from(self.r) / 255.0;
        let green = f64::from(self.g) / 255.0;
        let blue = f64::from(self.b) / 255.0;
        let max = red.max(green).max(blue);
        let min = red.min(green).min(blue);
        let lightness = f64::midpoint(max, min);
        if (max - min).abs() < 1e-12 {
            return (0.0, 0.0, lightness);
        }
        let delta = max - min;
        let saturation = if lightness > 0.5 { delta / (2.0 - max - min) } else { delta / (max + min) };
        let hue = if (max - red).abs() < 1e-12 {
            (green - blue) / delta + if green < blue { 6.0 } else { 0.0 }
        } else if (max - green).abs() < 1e-12 {
            (blue - red) / delta + 2.0
        } else {
            (red - green) / delta + 4.0
        };
        (hue * 60.0, saturation, lightness)
    }
    pub(crate) fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> Self {
        let hue = ((hue % 360.0) + 360.0) % 360.0 / 360.0;
        let saturation = saturation.clamp(0.0, 1.0);
        let lightness = lightness.clamp(0.0, 1.0);
        if saturation == 0.0 {
            return Rgba::from_f64(lightness, lightness, lightness);
        }
        let upper = if lightness < 0.5 { lightness * (1.0 + saturation) } else { lightness + saturation - lightness * saturation };
        let lower = 2.0 * lightness - upper;
        let channel = |position: f64| {
            let position = if position < 0.0 {
                position + 1.0
            } else if position > 1.0 {
                position - 1.0
            } else {
                position
            };
            if position < 1.0 / 6.0 {
                lower + (upper - lower) * 6.0 * position
            } else if position < 0.5 {
                upper
            } else if position < 2.0 / 3.0 {
                lower + (upper - lower) * (2.0 / 3.0 - position) * 6.0
            } else {
                lower
            }
        };
        Rgba::from_f64(channel(hue + 1.0 / 3.0), channel(hue), channel(hue - 1.0 / 3.0))
    }
}

/// A colour transform; values in 1000ths of a percent (`hueOff` in 60 000ths of a degree).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ColorTransform {
    Tint(i32),
    Shade(i32),
    LumMod(i32),
    LumOff(i32),
    SatMod(i32),
    SatOff(i32),
    HueMod(i32),
    HueOff(i32),
    Comp,
    Inv,
    Gray,
    RedMod(i32),
    GreenMod(i32),
    BlueMod(i32),
}

impl ColorTransform {
    pub(crate) fn from_xml(name: &str, val: Option<i32>) -> Option<Self> {
        let v = val.unwrap_or(0);
        Some(match name {
            "tint" => ColorTransform::Tint(v),
            "shade" => ColorTransform::Shade(v),
            "lumMod" => ColorTransform::LumMod(v),
            "lumOff" => ColorTransform::LumOff(v),
            "satMod" => ColorTransform::SatMod(v),
            "satOff" => ColorTransform::SatOff(v),
            "hueMod" => ColorTransform::HueMod(v),
            "hueOff" => ColorTransform::HueOff(v),
            "comp" => ColorTransform::Comp,
            "inv" => ColorTransform::Inv,
            "gray" => ColorTransform::Gray,
            "redMod" => ColorTransform::RedMod(v),
            "greenMod" => ColorTransform::GreenMod(v),
            "blueMod" => ColorTransform::BlueMod(v),
            _ => return None,
        })
    }
}

pub(crate) fn apply(base: Rgba, transforms: &[ColorTransform]) -> Rgba {
    let mut color = base;
    for transform in transforms {
        color = apply_one(color, *transform);
    }
    color
}

fn pct(value: i32) -> f64 {
    f64::from(value) / 100_000.0
}

fn apply_one(color: Rgba, transform: ColorTransform) -> Rgba {
    match transform {
        // tint: towards white by (1 - value); shade: towards black by (1 - value). Office applies
        // these in linear light, which keeps mid-tones from washing out.
        ColorTransform::Tint(value) => {
            let factor = pct(value).clamp(0.0, 1.0);
            map_linear(color, |channel| channel * factor + (1.0 - factor))
        }
        ColorTransform::Shade(value) => {
            let factor = pct(value).clamp(0.0, 1.0);
            map_linear(color, |channel| channel * factor)
        }
        ColorTransform::LumMod(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue, saturation, lightness * pct(value))
        }
        ColorTransform::LumOff(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue, saturation, lightness + pct(value))
        }
        ColorTransform::SatMod(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue, saturation * pct(value), lightness)
        }
        ColorTransform::SatOff(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue, saturation + pct(value), lightness)
        }
        ColorTransform::HueMod(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue * pct(value), saturation, lightness)
        }
        ColorTransform::HueOff(value) => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue + f64::from(value) / 60_000.0, saturation, lightness)
        }
        ColorTransform::Comp => {
            let (hue, saturation, lightness) = color.to_hsl();
            Rgba::from_hsl(hue + 180.0, saturation, lightness)
        }
        ColorTransform::Inv => Rgba { r: 255 - color.r, g: 255 - color.g, b: 255 - color.b },
        ColorTransform::Gray => {
            let intensity = channel_from_f64(0.299 * f64::from(color.r) + 0.587 * f64::from(color.g) + 0.114 * f64::from(color.b));
            Rgba { r: intensity, g: intensity, b: intensity }
        }
        ColorTransform::RedMod(value) => Rgba { r: channel_from_f64(f64::from(color.r) * pct(value)), ..color },
        ColorTransform::GreenMod(value) => Rgba { g: channel_from_f64(f64::from(color.g) * pct(value)), ..color },
        ColorTransform::BlueMod(value) => Rgba { b: channel_from_f64(f64::from(color.b) * pct(value)), ..color },
    }
}

fn to_lin(value: u8) -> f64 {
    let value = f64::from(value) / 255.0;
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}
fn from_lin(value: f64) -> f64 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}
fn map_linear(color: Rgba, map: impl Fn(f64) -> f64) -> Rgba {
    Rgba::from_f64(from_lin(map(to_lin(color.r))), from_lin(map(to_lin(color.g))), from_lin(map(to_lin(color.b))))
}

/// A preset colour (`a:prstClr/@val`, `ST_PresetColorVal`), with
/// the CSS colour of the same name. Case does not matter, and the `dk`, `lt` and `med`
/// abbreviations are the `dark`, `light` and `medium` names (writers vary both).
pub(crate) fn preset(name: &str) -> Option<Rgba> {
    let mut lower = name.to_ascii_lowercase();
    for (short, long) in [("dk", "dark"), ("lt", "light"), ("med", "medium")] {
        if lower.starts_with(short) && !lower.starts_with(long) {
            lower.replace_range(..short.len(), long);
        }
    }
    let i = PRESET_RGB.binary_search_by(|(n, _)| (*n).cmp(lower.as_str())).ok()?;
    PRESET_RGB.get(i).map(|(_, v)| rgb24(*v))
}

fn rgb24(v: u32) -> Rgba {
    Rgba::rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

/// The preset colours by lower-case long name, sorted.
const PRESET_RGB: [(&str, u32); 147] = [
    ("aliceblue", 0xF0F8FF),
    ("antiquewhite", 0xFAEBD7),
    ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF),
    ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4),
    ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0),
    ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50),
    ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400),
    ("darkgrey", 0xA9A9A9),
    ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F),
    ("darkslategrey", 0x2F4F4F),
    ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969),
    ("dimgrey", 0x696969),
    ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222),
    ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF),
    ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700),
    ("goldenrod", 0xDAA520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xADFF2F),
    ("grey", 0x808080),
    ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90),
    ("lightgrey", 0xD3D3D3),
    ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A),
    ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899),
    ("lightslategrey", 0x778899),
    ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00),
    ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC),
    ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA),
    ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080),
    ("oldlace", 0xFDF5E6),
    ("olive", 0x808000),
    ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500),
    ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F),
    ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6),
    ("purple", 0x800080),
    ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1),
    ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460),
    ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB),
    ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090),
    ("slategrey", 0x708090),
    ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C),
    ("teal", 0x008080),
    ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347),
    ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF),
    ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];
