//! Character, paragraph, table and cell properties.
//!
//! Every field is an `Option`: `None` means "inherit" (from the style chain, then document
//! defaults). [`CharProps::overlay`] and friends apply a patch on top of a base.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// Character-size fallback used when document defaults do not specify a size.
pub const DEFAULT_FONT_SIZE: f32 = 11.0;

/// An sRGB colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Default)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl<'de> Deserialize<'de> for Rgb {
    /// Reads what it writes (`[r, g, b]`) and also a string [`Rgb::parse`] reads, so the colours in
    /// `CharProps` / `ParaProps` take the `RRGGBB` that `para.borders` and `table.shading` take.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, SeqAccess, Unexpected, Visitor};
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Rgb;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("`[r, g, b]`, `RRGGBB` or `#RRGGBB`")
            }
            fn visit_str<E: Error>(self, s: &str) -> Result<Rgb, E> {
                Rgb::parse(s).ok_or_else(|| E::invalid_value(Unexpected::Str(s), &self))
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Rgb, A::Error> {
                let mut c = [0u8; 3];
                for (i, x) in c.iter_mut().enumerate() {
                    *x = a.next_element()?.ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                if a.next_element::<serde::de::IgnoredAny>()?.is_some() {
                    return Err(A::Error::invalid_length(4, &self));
                }
                Ok(Rgb(c[0], c[1], c[2]))
            }
        }
        d.deserialize_any(V)
    }
}

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);
    /// `RRGGBB` (no `#`).
    pub fn hex(self) -> String {
        format!("{:02X}{:02X}{:02X}", self.0, self.1, self.2)
    }
    /// Parse `RRGGBB` or `#RRGGBB`.
    pub fn parse(s: &str) -> Option<Rgb> {
        let s = s.trim();
        let s = s.strip_prefix('#').unwrap_or(s);
        if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let p = |i: usize| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok());
        Some(Rgb(p(0)?, p(2)?, p(4)?))
    }
    pub fn luma(self) -> f32 {
        0.299 * self.0 as f32 + 0.587 * self.1 as f32 + 0.114 * self.2 as f32
    }
}

/// A text colour: automatic (black on light backgrounds, white on dark) or a fixed colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Default)]
pub enum TextColor {
    #[default]
    Auto,
    Rgb(Rgb),
}

impl TextColor {
    /// `auto` or `automatic` (any case), or a colour [`Rgb::parse`] reads.
    pub fn parse(s: &str) -> Option<TextColor> {
        if s.eq_ignore_ascii_case("auto") || s.eq_ignore_ascii_case("automatic") { Some(TextColor::Auto) } else { Rgb::parse(s).map(TextColor::Rgb) }
    }
}

impl<'de> Deserialize<'de> for TextColor {
    /// Reads what it writes (`"Auto"`, `{"Rgb": [r, g, b]}`) and also a string [`TextColor::parse`]
    /// reads, so `styles.modify` and `format.set` take the colours `format.color` takes.
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{Error, Unexpected};
        #[derive(Deserialize)]
        enum Written {
            Auto,
            Rgb(Rgb),
        }
        match serde_json::Value::deserialize(d)? {
            serde_json::Value::String(s) => {
                TextColor::parse(&s).ok_or_else(|| D::Error::invalid_value(Unexpected::Str(&s), &"`auto`, `RRGGBB` or `#RRGGBB`"))
            }
            v => Ok(match serde_json::from_value(v).map_err(D::Error::custom)? {
                Written::Auto => TextColor::Auto,
                Written::Rgb(c) => TextColor::Rgb(c),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Underline {
    #[default]
    None,
    Single,
    Words,
    Double,
    Thick,
    Dotted,
    Dash,
    DotDash,
    DotDotDash,
    Wave,
    DoubleWave,
    DottedHeavy,
    DashHeavy,
    LongDash,
    LongDashHeavy,
    DotDashHeavy,
    DotDotDashHeavy,
    WaveHeavy,
}

impl Underline {
    pub const ALL: [Underline; 18] = [
        Underline::None,
        Underline::Single,
        Underline::Words,
        Underline::Double,
        Underline::Thick,
        Underline::Dotted,
        Underline::Dash,
        Underline::DotDash,
        Underline::DotDotDash,
        Underline::Wave,
        Underline::DoubleWave,
        Underline::DottedHeavy,
        Underline::DashHeavy,
        Underline::LongDash,
        Underline::LongDashHeavy,
        Underline::DotDashHeavy,
        Underline::DotDotDashHeavy,
        Underline::WaveHeavy,
    ];
    /// The OOXML `w:u/@w:val` name.
    pub fn ooxml(self) -> &'static str {
        match self {
            Underline::None => "none",
            Underline::Single => "single",
            Underline::Words => "words",
            Underline::Double => "double",
            Underline::Thick => "thick",
            Underline::Dotted => "dotted",
            Underline::Dash => "dash",
            Underline::DotDash => "dotDash",
            Underline::DotDotDash => "dotDotDash",
            Underline::Wave => "wave",
            Underline::DoubleWave => "wavyDouble",
            Underline::DottedHeavy => "dottedHeavy",
            Underline::DashHeavy => "dashedHeavy",
            Underline::LongDash => "dashLong",
            Underline::LongDashHeavy => "dashLongHeavy",
            Underline::DotDashHeavy => "dashDotHeavy",
            Underline::DotDotDashHeavy => "dashDotDotHeavy",
            Underline::WaveHeavy => "wavyHeavy",
        }
    }
    pub fn from_ooxml(s: &str) -> Underline {
        Underline::ALL.iter().copied().find(|u| u.ooxml() == s).unwrap_or(match s {
            "thickDash" => Underline::DashHeavy,
            _ => Underline::Single,
        })
    }
    /// Is it drawn twice as thick as its plain style?
    pub fn is_heavy(self) -> bool {
        use Underline as U;
        matches!(self, U::Thick | U::DottedHeavy | U::DashHeavy | U::LongDashHeavy | U::DotDashHeavy | U::DotDotDashHeavy | U::WaveHeavy)
    }
}

/// What a hyperlink says besides its target (`w:hyperlink`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LinkInfo {
    /// ScreenTip shown over the link (`w:tooltip`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tooltip: Option<String>,
    /// Location in the target document (`w:docLocation`), kept for round trip.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
    /// `w:history` when a file had it off or left it out; a new link has it on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<LinkHistory>,
}

/// A hyperlink's `w:history` other than on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkHistory {
    Off,
    /// The hyperlink had no `w:history`, so none is written back.
    Omitted,
}

/// The floating objects a text-wrapping line break clears (`w:br/@w:clear`, ECMA-376
/// §17.18.3 ST_BrClear): the line after the break starts below those on this side.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BreakClear {
    None,
    Left,
    Right,
    All,
}

impl BreakClear {
    /// The `w:clear` value, or `None` for an unknown one.
    pub fn from_ooxml(value: &str) -> Option<Self> {
        match value.trim() {
            "none" => Some(Self::None),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "all" => Some(Self::All),
            _ => None,
        }
    }

    pub fn ooxml(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Left => "left",
            Self::Right => "right",
            Self::All => "all",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VertAlign {
    #[default]
    Baseline,
    Superscript,
    Subscript,
}

/// Word's 16 highlighter colours (plus none).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Highlight {
    #[default]
    None,
    Yellow,
    BrightGreen,
    Turquoise,
    Pink,
    Blue,
    Red,
    DarkBlue,
    Teal,
    Green,
    Violet,
    DarkRed,
    DarkYellow,
    Gray50,
    Gray25,
    Black,
    White,
}

impl Highlight {
    pub const ALL: [Highlight; 17] = [
        Highlight::None,
        Highlight::Yellow,
        Highlight::BrightGreen,
        Highlight::Turquoise,
        Highlight::Pink,
        Highlight::Blue,
        Highlight::Red,
        Highlight::DarkBlue,
        Highlight::Teal,
        Highlight::Green,
        Highlight::Violet,
        Highlight::DarkRed,
        Highlight::DarkYellow,
        Highlight::Gray50,
        Highlight::Gray25,
        Highlight::Black,
        Highlight::White,
    ];
    pub fn rgb(self) -> Option<Rgb> {
        Some(match self {
            Highlight::None => return None,
            Highlight::Yellow => Rgb(255, 255, 0),
            Highlight::BrightGreen => Rgb(0, 255, 0),
            Highlight::Turquoise => Rgb(0, 255, 255),
            Highlight::Pink => Rgb(255, 0, 255),
            Highlight::Blue => Rgb(0, 0, 255),
            Highlight::Red => Rgb(255, 0, 0),
            Highlight::DarkBlue => Rgb(0, 0, 128),
            Highlight::Teal => Rgb(0, 128, 128),
            Highlight::Green => Rgb(0, 128, 0),
            Highlight::Violet => Rgb(128, 0, 128),
            Highlight::DarkRed => Rgb(128, 0, 0),
            Highlight::DarkYellow => Rgb(128, 128, 0),
            Highlight::Gray50 => Rgb(128, 128, 128),
            Highlight::Gray25 => Rgb(192, 192, 192),
            Highlight::Black => Rgb(0, 0, 0),
            Highlight::White => Rgb(255, 255, 255),
        })
    }
    /// OOXML `w:highlight/@w:val`.
    pub fn ooxml(self) -> &'static str {
        match self {
            Highlight::None => "none",
            Highlight::Yellow => "yellow",
            Highlight::BrightGreen => "green",
            Highlight::Turquoise => "cyan",
            Highlight::Pink => "magenta",
            Highlight::Blue => "blue",
            Highlight::Red => "red",
            Highlight::DarkBlue => "darkBlue",
            Highlight::Teal => "darkCyan",
            Highlight::Green => "darkGreen",
            Highlight::Violet => "darkMagenta",
            Highlight::DarkRed => "darkRed",
            Highlight::DarkYellow => "darkYellow",
            Highlight::Gray50 => "darkGray",
            Highlight::Gray25 => "lightGray",
            Highlight::Black => "black",
            Highlight::White => "white",
        }
    }
    pub fn from_ooxml(s: &str) -> Highlight {
        Highlight::ALL.iter().copied().find(|h| h.ooxml() == s).unwrap_or(Highlight::None)
    }
    pub fn name(self) -> &'static str {
        match self {
            Highlight::None => "No Color",
            Highlight::Yellow => "Yellow",
            Highlight::BrightGreen => "Bright Green",
            Highlight::Turquoise => "Turquoise",
            Highlight::Pink => "Pink",
            Highlight::Blue => "Blue",
            Highlight::Red => "Red",
            Highlight::DarkBlue => "Dark Blue",
            Highlight::Teal => "Teal",
            Highlight::Green => "Green",
            Highlight::Violet => "Violet",
            Highlight::DarkRed => "Dark Red",
            Highlight::DarkYellow => "Dark Yellow",
            Highlight::Gray50 => "Gray-50%",
            Highlight::Gray25 => "Gray-25%",
            Highlight::Black => "Black",
            Highlight::White => "White",
        }
    }
}

/// Fit Text (`w:fitText`, ECMA-376 Part 1 §17.3.2.14; Home › Paragraph › Asian Layout › Fit
/// Text): the run's text is set this wide, each character widened or narrowed by the same amount.
/// Neighbouring runs with the same value (width and `id`) are one piece of fitted text.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FitText {
    /// Points.
    pub width: f32,
    /// Ties the runs of one fitted piece together (`w:id`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
}

/// The widest Fit Text Word allows (22 inches), points.
pub const MAX_FIT_TEXT: f32 = 1584.0;

impl FitText {
    /// Within Word's limits: a width above zero and at most [`MAX_FIT_TEXT`]; `None` otherwise.
    pub fn sanitized(self) -> Option<FitText> {
        (self.width.is_finite() && self.width > 0.0).then(|| FitText { width: self.width.min(MAX_FIT_TEXT), id: self.id })
    }
}

/// The brackets around text combined into one line (`w:combineBrackets`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum CombineBrackets {
    #[default]
    None,
    Round,
    Square,
    Angle,
    Curly,
}

impl CombineBrackets {
    pub fn ooxml(self) -> &'static str {
        match self {
            CombineBrackets::None => "none",
            CombineBrackets::Round => "round",
            CombineBrackets::Square => "square",
            CombineBrackets::Angle => "angle",
            CombineBrackets::Curly => "curly",
        }
    }
    pub fn from_ooxml(v: &str) -> CombineBrackets {
        match v {
            "round" => CombineBrackets::Round,
            "square" => CombineBrackets::Square,
            "angle" => CombineBrackets::Angle,
            "curly" => CombineBrackets::Curly,
            _ => CombineBrackets::None,
        }
    }
    /// The opening and closing bracket drawn around the two lines.
    pub fn chars(self) -> Option<(char, char)> {
        match self {
            CombineBrackets::None => None,
            CombineBrackets::Round => Some(('(', ')')),
            CombineBrackets::Square => Some(('[', ']')),
            CombineBrackets::Angle => Some(('<', '>')),
            CombineBrackets::Curly => Some(('{', '}')),
        }
    }
}

/// East Asian typography of a run (`w:eastAsianLayout`, ECMA-376 Part 1 §17.3.2.10; Home ›
/// Paragraph › Asian Layout): Two Lines in One (`combine`) and Horizontal in Vertical (`vert`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct EastAsianLayout {
    /// Ties the runs of one piece together (`w:id`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u32>,
    /// Two Lines in One: the text set as two lines of half size within one line.
    pub combine: bool,
    /// Brackets around the combined lines.
    pub brackets: CombineBrackets,
    /// Horizontal in Vertical: the text stays horizontal within vertical text.
    pub vert: bool,
    /// …and is compressed to the width of the vertical line.
    pub vert_compress: bool,
}

impl EastAsianLayout {
    /// Does it change anything? (an element with neither setting has no effect).
    pub fn is_set(&self) -> bool {
        self.combine || self.vert
    }
}

/// Character formatting (direct or in a style). `None` = inherit.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CharProps {
    /// Character style id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font: Option<String>,
    /// The symbol's own font (OOXML `w:sym/@w:font`, ECMA-376 §17.3.3.30), set on a symbol
    /// character from a `w:sym` or Insert › Symbol: it is shown in this font whatever `font` is,
    /// so changing the text's font keeps the symbol. `None` = the run's font.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sym_font: Option<String>,
    /// Points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline: Option<Underline>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub underline_color: Option<Rgb>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub emphasis: Option<EmphasisMark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub double_strike: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<TextColor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlight: Option<Highlight>,
    /// Character shading (background fill).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Rgb>,
    /// Character border (`w:bdr`); `style: None` = explicitly no border.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border: Option<Border>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vert_align: Option<VertAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub caps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub small_caps: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// Hidden in Web Layout (`w:webHidden`); distinct from `w:vanish` (`hidden`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub web_hidden: Option<bool>,
    /// Snap characters to the document grid (`w:snapToGrid`). Unset inherits; Word's default is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_to_grid: Option<bool>,
    /// Character spacing (expanded/condensed), points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f32>,
    /// Horizontal scale, percent (100 = normal).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    /// Raised (+) / lowered (−) position, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub position: Option<f32>,
    /// Kerning for fonts at or above this size (points); 0 = off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kern: Option<f32>,
    /// OpenType ligatures the run asks for (`w14:ligatures`): `none`, `standard`, `contextual`,
    /// `historical`, `discretional`, their combinations (`standardContextual` …) or `all`. Word
    /// sets none unless asked, and neither does Doc4Me.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ligatures: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emboss: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub engrave: Option<bool>,
    /// WordArt text effects: fill, outline, shadow, glow, reflection ([MS-DOCX] `w14:` run
    /// properties). Overlaid effect by effect.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_effects: Option<Box<crate::wordart::TextEffects>>,
    /// BCP 47 language tag (proofing).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_proof: Option<bool>,
    /// Right-to-left run (OOXML `w:rtl`): its characters are complex script and read right to left.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtl: Option<bool>,
    /// Format the whole run with the complex-script properties below (OOXML `w:cs`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cs: Option<bool>,
    /// Complex-script font (Arabic, Persian, Hebrew…; OOXML `w:rFonts/@w:cs`). `None` = `font`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_cs: Option<String>,
    /// East Asian font (Chinese, Japanese and Korean text; OOXML `w:rFonts/@w:eastAsia`). `None` =
    /// inherit, then `font`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_ea: Option<String>,
    /// The theme font slots `font`, `font_ea` and `font_cs` were named by (`w:rFonts/@w:asciiTheme`,
    /// `@w:hAnsiTheme`, `@w:eastAsiaTheme`, `@w:cstheme`), kept so saving writes them back while they
    /// still name those fonts: the text goes on following the theme in Word. A slot belongs to its
    /// font ([`CharProps::overlay`]); an East Asian slot the theme gives no font for has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_ascii_theme: Option<ThemeFont>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_hansi_theme: Option<ThemeFont>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_ea_theme: Option<ThemeFont>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_cs_theme: Option<ThemeFont>,
    /// The run is hinted as East Asian (`w:rFonts/@w:hint="eastAsia"`): characters both Latin and
    /// East Asian fonts hold (±, ×, °, curly quotes…) use the East Asian font. Latin letters keep
    /// the Latin font.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint_ea: Option<bool>,
    /// Complex-script size, points (`w:szCs`). `None` leaves the inherited value unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_cs: Option<f32>,
    /// Complex-script bold / italic (`w:bCs`, `w:iCs`). `None` leaves the inherited value unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold_cs: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic_cs: Option<bool>,
    /// BCP 47 language of complex-script text (`w:lang/@w:bidi`, e.g. `fa-IR`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang_bidi: Option<String>,
    /// BCP 47 language of East Asian text (`w:lang/@w:eastAsia`, e.g. `zh-CN`, `ja-JP`, `ko-KR`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang_ea: Option<String>,
    /// Fit Text (`w:fitText`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fit_text: Option<FitText>,
    /// Two Lines in One and Horizontal in Vertical (`w:eastAsianLayout`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub east_asian: Option<EastAsianLayout>,
    /// Hyperlink target: a URL, or `#bookmark` for an internal link.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
    /// What else the hyperlink says: its ScreenTip, destination location and history setting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_info: Option<Arc<LinkInfo>>,
    /// The floating objects a text-wrapping line break in this run clears. Read on line breaks
    /// only, and not formatting.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub break_clear: Option<BreakClear>,
    /// Tracked insertion: index into `Document::revisions`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ins: Option<u32>,
    /// Tracked deletion: index into `Document::revisions`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub del: Option<u32>,
    /// Tracked formatting change (`w:rPrChange`): the formatting before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<CharProps>>>,
}

/// A tracked formatting change (ECMA-376 §17.13.5: `w:rPrChange`, `w:pPrChange`,
/// `w:tblPrChange`, `w:trPrChange`, `w:tcPrChange`, `w:sectPrChange`): the properties as they
/// were before the change, and the revision (author, date) that made it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PropChange<T> {
    /// Index into `Document::revisions`.
    pub rev: u32,
    /// The properties before the change (formatting only: no revision or link marks).
    pub old: T,
}

impl<T> PropChange<T> {
    pub fn boxed(rev: u32, old: T) -> Option<Box<PropChange<T>>> {
        Some(Box::new(PropChange { rev, old }))
    }
}

/// A tracked change of a paragraph's list numbering (`w:numberingChange`, kept for round trip):
/// `original` is the number as it was shown before the change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct NumChange {
    /// Index into `Document::revisions`.
    pub rev: u32,
    pub original: String,
}

macro_rules! overlay_fields {
    ($dst:ident, $src:ident; $($f:ident),*) => {
        $( if $src.$f.is_some() { $dst.$f = $src.$f.clone(); } )*
    };
}

macro_rules! drop_same_fields {
    ($dst:ident, $base:ident; $($f:ident),*) => {
        $( if $dst.$f == $base.$f { $dst.$f = None; } )*
    };
}

impl CharProps {
    /// The same formatting outside a hyperlink: no link target, and no "Hyperlink" character
    /// style that came with it. What a paragraph mark or text typed next to a link gets.
    pub fn unlinked(&self) -> CharProps {
        let mut c = self.clone();
        (c.link_info, c.break_clear) = (None, None);
        if c.link.take().is_some() && c.style.as_deref() == Some("Hyperlink") {
            c.style = None;
        }
        c
    }

    /// The fields of `self` that differ from `base` (equal ones unset): what `self` adds when
    /// overlaid on `base`.
    pub fn minus(mut self, base: &CharProps) -> CharProps {
        // A font and its theme slots are one value: they differ, or are unset, together.
        if (&self.font, self.font_ascii_theme, self.font_hansi_theme) == (&base.font, base.font_ascii_theme, base.font_hansi_theme) {
            (self.font, self.font_ascii_theme, self.font_hansi_theme) = (None, None, None);
        }
        if (&self.font_ea, self.font_ea_theme) == (&base.font_ea, base.font_ea_theme) {
            (self.font_ea, self.font_ea_theme) = (None, None);
        }
        if (&self.font_cs, self.font_cs_theme) == (&base.font_cs, base.font_cs_theme) {
            (self.font_cs, self.font_cs_theme) = (None, None);
        }
        drop_same_fields!(self, base; style, sym_font, size, bold, italic, underline, underline_color, emphasis, strike, double_strike, color, highlight,
            shading, border, vert_align, caps, small_caps, hidden, web_hidden, snap_to_grid, spacing, scale, position, kern, outline, shadow, emboss, engrave, lang, no_proof, rtl,
            cs, hint_ea, size_cs, bold_cs, italic_cs, lang_bidi, lang_ea, ligatures, fit_text, east_asian, link, link_info, break_clear, ins, del);
        self
    }

    /// Apply every `Some` field of `patch` on top of `self`.
    ///
    /// Plain and complex-script properties inherit independently. Commands that intend to
    /// format both scripts must set both values explicitly.
    pub fn overlay(&mut self, patch: &CharProps) {
        // A font brings its theme slots, or none: a slot left from the text below would name
        // another font, and Word reads it over the named one. An East Asian slot can come alone
        // (the theme has no font for it), and then replaces the font named below too.
        if patch.font.is_some() {
            self.font.clone_from(&patch.font);
            (self.font_ascii_theme, self.font_hansi_theme) = (patch.font_ascii_theme, patch.font_hansi_theme);
        }
        if patch.font_ea.is_some() || patch.font_ea_theme.is_some() {
            self.font_ea.clone_from(&patch.font_ea);
            self.font_ea_theme = patch.font_ea_theme;
        }
        if patch.font_cs.is_some() {
            self.font_cs.clone_from(&patch.font_cs);
            self.font_cs_theme = patch.font_cs_theme;
        }
        overlay_fields!(self, patch; style, sym_font, size, bold, italic, underline, underline_color, emphasis, strike, double_strike, color, highlight,
            shading, border, vert_align, caps, small_caps, hidden, web_hidden, snap_to_grid, spacing, scale, position, kern, outline, shadow, emboss, engrave, lang, no_proof, rtl,
            cs, hint_ea, size_cs, bold_cs, italic_cs, lang_bidi, lang_ea, ligatures, fit_text, east_asian, link, ins, del, fmt_change, break_clear);
        // A link brings its own details, or none.
        if patch.link.is_some() || patch.link_info.is_some() {
            self.link_info = patch.link_info.clone();
        }
        if let Some(p) = &patch.text_effects {
            self.text_effects.get_or_insert_with(Default::default).overlay(p);
        }
    }
    pub fn overlaid(mut self, patch: &CharProps) -> CharProps {
        self.overlay(patch);
        self
    }
    pub fn is_empty(&self) -> bool {
        *self == CharProps::default()
    }
    /// Set the font by name (`None`: inherit it), so it no longer follows the theme.
    pub fn set_font(&mut self, font: Option<String>) {
        (self.font, self.font_ascii_theme, self.font_hansi_theme) = (font, None, None);
    }
    /// Set the complex-script font by name (`None`: inherit it).
    pub fn set_font_cs(&mut self, font: Option<String>) {
        (self.font_cs, self.font_cs_theme) = (font, None);
    }
    /// Set the East Asian font by name (`None`: inherit it).
    pub fn set_font_ea(&mut self, font: Option<String>) {
        (self.font_ea, self.font_ea_theme) = (font, None);
    }
    /// The font a character of this run is shown in: the symbol's own font when it has one
    /// ([`Self::sym_font`]), else the run's font.
    pub fn shown_font(&self) -> Option<&str> {
        self.sym_font.as_deref().filter(|f| !f.trim().is_empty()).or(self.font.as_deref())
    }
    /// The same formatting for text typed or painted next to a symbol: without the symbol's own
    /// font.
    pub fn without_symbol(mut self) -> CharProps {
        self.sym_font = None;
        self
    }
    /// Clear direct formatting but keep what isn't "formatting" (links, revisions, character style
    /// is cleared too, as Word's Clear Formatting does).
    pub fn cleared(&self) -> CharProps {
        CharProps {
            link: self.link.clone(),
            link_info: self.link_info.clone(),
            break_clear: self.break_clear,
            ins: self.ins,
            del: self.del,
            fmt_change: self.fmt_change.clone(),
            // A symbol stays the symbol it is.
            sym_font: self.sym_font.clone(),
            ..Default::default()
        }
    }
    /// Just the formatting: without the link, revision marks and tracked formatting change.
    pub fn formatting(&self) -> CharProps {
        CharProps { link: None, link_info: None, break_clear: None, ins: None, del: None, fmt_change: None, ..self.clone() }
    }
    /// Link the text to `target` (`None`: to nothing). The details of a link it was part of go.
    pub fn set_link(&mut self, target: Option<String>) {
        self.link = target;
        self.link_info = None;
    }
    /// The hyperlink's ScreenTip.
    pub fn link_tooltip(&self) -> Option<&str> {
        self.link_info.as_ref().and_then(|i| i.tooltip.as_deref()).filter(|t| !t.is_empty())
    }
}

/// A theme font slot of `w:rFonts` (`ST_Theme`, ECMA-376 §17.18.96): the theme's heading (major) or
/// body (minor) font for one kind of text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ThemeFont {
    MajorEastAsia,
    MajorBidi,
    MajorAscii,
    MajorHAnsi,
    MinorEastAsia,
    MinorBidi,
    MinorAscii,
    MinorHAnsi,
}

impl ThemeFont {
    pub const ALL: [ThemeFont; 8] = [
        ThemeFont::MajorEastAsia,
        ThemeFont::MajorBidi,
        ThemeFont::MajorAscii,
        ThemeFont::MajorHAnsi,
        ThemeFont::MinorEastAsia,
        ThemeFont::MinorBidi,
        ThemeFont::MinorAscii,
        ThemeFont::MinorHAnsi,
    ];
    /// The OOXML `ST_Theme` value.
    pub fn ooxml(self) -> &'static str {
        match self {
            ThemeFont::MajorEastAsia => "majorEastAsia",
            ThemeFont::MajorBidi => "majorBidi",
            ThemeFont::MajorAscii => "majorAscii",
            ThemeFont::MajorHAnsi => "majorHAnsi",
            ThemeFont::MinorEastAsia => "minorEastAsia",
            ThemeFont::MinorBidi => "minorBidi",
            ThemeFont::MinorAscii => "minorAscii",
            ThemeFont::MinorHAnsi => "minorHAnsi",
        }
    }
    /// The slot an `ST_Theme` value names; `None` for any value outside the schema.
    pub fn from_ooxml(v: &str) -> Option<ThemeFont> {
        ThemeFont::ALL.into_iter().find(|t| t.ooxml() == v)
    }
    /// One of the heading fonts (`major…`) rather than the body ones.
    pub fn is_major(self) -> bool {
        matches!(self, ThemeFont::MajorEastAsia | ThemeFont::MajorBidi | ThemeFont::MajorAscii | ThemeFont::MajorHAnsi)
    }
}

/// The fonts a document's theme gives East Asian and complex-script text, for the theme languages
/// of its settings (`w:themeFontLang`); empty where it gives none. The Latin ones are
/// [`Settings::major_font`](crate::Settings) and `minor_font`.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ThemeScriptFonts {
    pub major_ea: String,
    pub minor_ea: String,
    pub major_cs: String,
    pub minor_cs: String,
}

/// The font Word draws a complex-script theme slot in when the settings name no such language, or
/// the theme has no font for it.
pub const BIDI_THEME_FALLBACK_FONT: &str = "Times New Roman";

impl ThemeScriptFonts {
    pub fn is_empty(&self) -> bool {
        *self == ThemeScriptFonts::default()
    }
}

/// The values of `w14:ligatures` ([MS-DOCX] ST_Ligatures).
pub const LIGATURE_VALUES: [&str; 16] = [
    "none",
    "standard",
    "contextual",
    "historical",
    "discretional",
    "standardContextual",
    "standardHistorical",
    "contextualHistorical",
    "standardDiscretional",
    "contextualDiscretional",
    "historicalDiscretional",
    "standardContextualHistorical",
    "standardContextualDiscretional",
    "standardHistoricalDiscretional",
    "contextualHistoricalDiscretional",
    "all",
];

/// A `w14:ligatures` value as Doc4Me stores it, `None` for anything else.
pub fn ligatures_value(v: &str) -> Option<&'static str> {
    LIGATURE_VALUES.iter().copied().find(|l| *l == v)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
    Justify,
    Distribute,
    /// Thai Distributed (`w:jc="thaiDistribute"`): justified like [`Align::Justify`] (the last
    /// line isn't stretched), with the extra room spread between characters as Thai text has few
    /// spaces, as in [`Align::Distribute`].
    ThaiDistribute,
}

impl Align {
    /// Alignment is logical (`Left` is the start edge, ISO 29500 `start`): the alignment as seen
    /// on the page, or the logical one for a visual choice, in a paragraph that reads right to
    /// left when `rtl` (Left and Right swap; the swap is its own inverse).
    pub fn visual(self, rtl: bool) -> Align {
        match self {
            Align::Left if rtl => Align::Right,
            Align::Right if rtl => Align::Left,
            a => a,
        }
    }
}

/// Vertical alignment of text within a paragraph line (`w:textAlignment`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextAlignment {
    /// Use the default alignment for the line.
    #[default]
    Auto,
    /// Align to the top of the line box.
    Top,
    /// Center within the line box.
    Center,
    /// Align to the baseline.
    Baseline,
    /// Align to the bottom of the line box.
    Bottom,
}

impl TextAlignment {
    /// The OOXML `w:textAlignment/@w:val` name.
    pub fn ooxml(self) -> &'static str {
        match self {
            TextAlignment::Auto => "auto",
            TextAlignment::Top => "top",
            TextAlignment::Center => "center",
            TextAlignment::Baseline => "baseline",
            TextAlignment::Bottom => "bottom",
        }
    }

    /// Parse an OOXML `w:textAlignment/@w:val` name.
    pub fn from_ooxml(value: &str) -> Option<TextAlignment> {
        Some(match value {
            "auto" => TextAlignment::Auto,
            "top" => TextAlignment::Top,
            "center" => TextAlignment::Center,
            "baseline" => TextAlignment::Baseline,
            "bottom" => TextAlignment::Bottom,
            _ => return None,
        })
    }
}

/// Line spacing rule.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "rule", content = "value")]
pub enum LineSpacing {
    /// Multiple of single spacing (1.0 = single, 1.15, 1.5, 2.0 = double).
    Multiple(f32),
    /// At least this many points.
    AtLeast(f32),
    /// Exactly this many points.
    Exactly(f32),
}

impl Default for LineSpacing {
    fn default() -> Self {
        LineSpacing::Multiple(1.0)
    }
}

/// Positions within this many points refer to the same tab stop.
pub const TAB_POS_EPS: f32 = 0.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TabAlign {
    #[default]
    Left,
    Center,
    Right,
    Decimal,
    Bar,
    /// Clears an inherited stop at this position.
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TabLeader {
    #[default]
    None,
    Dot,
    Hyphen,
    Underscore,
    MiddleDot,
}

impl TabLeader {
    pub fn char(self) -> Option<char> {
        match self {
            TabLeader::None => None,
            TabLeader::Dot => Some('.'),
            TabLeader::Hyphen => Some('-'),
            TabLeader::Underscore => Some('_'),
            TabLeader::MiddleDot => Some('·'),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TabStop {
    /// Points from the paragraph's left indent origin (the text column's left edge).
    pub pos: f32,
    #[serde(default)]
    pub align: TabAlign,
    #[serde(default)]
    pub leader: TabLeader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum BorderStyle {
    #[default]
    None,
    Single,
    Double,
    Dotted,
    Dashed,
    Thick,
    Triple,
    DotDash,
    Wave,
    /// Compound strokes are retained on save and drawn as a single border line.
    ThinThickSmallGap,
    ThickThinSmallGap,
    ThinThickThinSmallGap,
    ThinThickMediumGap,
    ThickThinMediumGap,
    ThinThickThinMediumGap,
    ThinThickLargeGap,
    ThickThinLargeGap,
    ThinThickThinLargeGap,
}

impl BorderStyle {
    pub fn ooxml(self) -> &'static str {
        match self {
            BorderStyle::None => "nil",
            BorderStyle::Single => "single",
            BorderStyle::Double => "double",
            BorderStyle::Dotted => "dotted",
            BorderStyle::Dashed => "dashed",
            BorderStyle::Thick => "thick",
            BorderStyle::Triple => "triple",
            BorderStyle::DotDash => "dotDash",
            BorderStyle::Wave => "wave",
            BorderStyle::ThinThickSmallGap => "thinThickSmallGap",
            BorderStyle::ThickThinSmallGap => "thickThinSmallGap",
            BorderStyle::ThinThickThinSmallGap => "thinThickThinSmallGap",
            BorderStyle::ThinThickMediumGap => "thinThickMediumGap",
            BorderStyle::ThickThinMediumGap => "thickThinMediumGap",
            BorderStyle::ThinThickThinMediumGap => "thinThickThinMediumGap",
            BorderStyle::ThinThickLargeGap => "thinThickLargeGap",
            BorderStyle::ThickThinLargeGap => "thickThinLargeGap",
            BorderStyle::ThinThickThinLargeGap => "thinThickThinLargeGap",
        }
    }
    pub fn from_ooxml(s: &str) -> BorderStyle {
        match s {
            "nil" | "none" => BorderStyle::None,
            "double" => BorderStyle::Double,
            "dotted" => BorderStyle::Dotted,
            "dashed" | "dashSmallGap" => BorderStyle::Dashed,
            "thick" => BorderStyle::Thick,
            "triple" => BorderStyle::Triple,
            "dotDash" | "dotDotDash" => BorderStyle::DotDash,
            "wave" | "doubleWave" => BorderStyle::Wave,
            "thinThickSmallGap" => BorderStyle::ThinThickSmallGap,
            "thickThinSmallGap" => BorderStyle::ThickThinSmallGap,
            "thinThickThinSmallGap" => BorderStyle::ThinThickThinSmallGap,
            "thinThickMediumGap" => BorderStyle::ThinThickMediumGap,
            "thickThinMediumGap" => BorderStyle::ThickThinMediumGap,
            "thinThickThinMediumGap" => BorderStyle::ThinThickThinMediumGap,
            "thinThickLargeGap" => BorderStyle::ThinThickLargeGap,
            "thickThinLargeGap" => BorderStyle::ThickThinLargeGap,
            "thinThickThinLargeGap" => BorderStyle::ThinThickThinLargeGap,
            _ => BorderStyle::Single,
        }
    }
}

/// One border line.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Border {
    pub style: BorderStyle,
    /// Line width, points.
    pub width: f32,
    pub color: Option<Rgb>,
    /// Distance from the text, points.
    pub space: f32,
}

impl Border {
    pub fn single(width: f32) -> Border {
        Border { style: BorderStyle::Single, width, color: None, space: 0.0 }
    }
    pub fn is_visible(&self) -> bool {
        self.style != BorderStyle::None && self.width > 0.0
    }
}

/// Borders on the four sides (plus inner borders for tables and runs of bordered paragraphs).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Borders {
    pub top: Option<Border>,
    pub left: Option<Border>,
    pub bottom: Option<Border>,
    pub right: Option<Border>,
    /// Between paragraphs / inside horizontal (tables).
    pub between: Option<Border>,
    /// Inside vertical (tables).
    pub inside_v: Option<Border>,
}

impl Borders {
    pub fn all(b: Border) -> Borders {
        Borders { top: Some(b), left: Some(b), bottom: Some(b), right: Some(b), between: Some(b), inside_v: Some(b) }
    }
    pub fn box_(b: Border) -> Borders {
        Borders { top: Some(b), left: Some(b), bottom: Some(b), right: Some(b), between: None, inside_v: None }
    }
    pub fn any_visible(&self) -> bool {
        [self.top, self.left, self.bottom, self.right, self.between, self.inside_v].iter().flatten().any(Border::is_visible)
    }
    /// Apply every `Some` side of `patch` on top of `self`.
    pub fn overlay(&mut self, patch: &Borders) {
        if patch.top.is_some() {
            self.top = patch.top;
        }
        if patch.left.is_some() {
            self.left = patch.left;
        }
        if patch.bottom.is_some() {
            self.bottom = patch.bottom;
        }
        if patch.right.is_some() {
            self.right = patch.right;
        }
        if patch.between.is_some() {
            self.between = patch.between;
        }
        if patch.inside_v.is_some() {
            self.inside_v = patch.inside_v;
        }
    }
}

/// A reference to a numbering definition and level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NumRef {
    /// `Numbering::nums` id; 0 removes numbering inherited from a style.
    pub num: u32,
    pub level: u8,
}

/// Paragraph-level text flow (`w:pPr/w:textDirection`, ECMA-376 §17.3.1.41).
///
/// Kept separate from [`super::TextDirection`], whose three values model the table-cell direction
/// control. These values preserve the exact OOXML direction through JSON and DOCX saves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ParagraphTextDirection {
    LrTb,
    LrTbV,
    Tb,
    TbRl,
    TbRlV,
    TbLr,
    TbLrV,
    BtLr,
    TbV,
    Rl,
    RlV,
    Lr,
    LrV,
}

impl ParagraphTextDirection {
    pub fn from_ooxml(value: &str) -> Option<Self> {
        match value {
            "lrTb" => Some(Self::LrTb),
            "lrTbV" => Some(Self::LrTbV),
            "tb" => Some(Self::Tb),
            "tbRl" => Some(Self::TbRl),
            "tbRlV" => Some(Self::TbRlV),
            "tbLr" => Some(Self::TbLr),
            "tbLrV" => Some(Self::TbLrV),
            "btLr" => Some(Self::BtLr),
            "tbV" => Some(Self::TbV),
            "rl" => Some(Self::Rl),
            "rlV" => Some(Self::RlV),
            "lr" => Some(Self::Lr),
            "lrV" => Some(Self::LrV),
            _ => None,
        }
    }

    pub fn ooxml(self) -> &'static str {
        match self {
            Self::LrTb => "lrTb",
            Self::LrTbV => "lrTbV",
            Self::Tb => "tb",
            Self::TbRl => "tbRl",
            Self::TbRlV => "tbRlV",
            Self::TbLr => "tbLr",
            Self::TbLrV => "tbLrV",
            Self::BtLr => "btLr",
            Self::TbV => "tbV",
            Self::Rl => "rl",
            Self::RlV => "rlV",
            Self::Lr => "lr",
            Self::LrV => "lrV",
        }
    }
}

/// Paragraph formatting. `None` = inherit.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ParaProps {
    /// Paragraph style id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<Align>,
    /// `w:textAlignment`: vertical alignment within the paragraph's line box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_alignment: Option<TextAlignment>,
    /// Paragraph text direction (`w:textDirection`); `None` inherits from the paragraph style.
    /// Kept for the file: Word lays text out by the section's, cell's or text box's direction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_direction: Option<ParagraphTextDirection>,
    /// Left indent, points.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_left: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_right: Option<f32>,
    /// First-line indent, points; negative = hanging.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_first: Option<f32>,
    /// Left (start) indent in characters (`w:leftChars` / `w:startChars`, stored by Word in
    /// hundredths). A non-zero value wins over `indent_left`; one character is the size of the
    /// paragraph mark's font. `Some(0.0)` cancels an inherited value. Common in East Asian documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_left_chars: Option<f32>,
    /// Right (end) indent in characters (`w:rightChars` / `w:endChars`), like `indent_left_chars`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_right_chars: Option<f32>,
    /// First-line indent in characters (`w:firstLineChars`; negative = `w:hangingChars`), like
    /// `indent_left_chars`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub indent_first_chars: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after: Option<f32>,
    /// `w:beforeAutospacing`: the space before is Word's automatic (HTML) spacing, 14 pt, in place
    /// of `space_before` (which is kept for writing back).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before_auto: Option<bool>,
    /// Space before in lines (`w:beforeLines`), which wins over `space_before` unless it is 0.
    pub space_before_lines: Option<f32>,
    /// Space after in lines (`w:afterLines`), like `space_before_lines`.
    pub space_after_lines: Option<f32>,
    /// `w:afterAutospacing`: the same for the space after.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after_auto: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line_spacing: Option<LineSpacing>,
    /// Ignore space before/after between paragraphs of the same style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual_spacing: Option<bool>,
    /// `w:mirrorIndents` (ECMA-376 §17.3.1.18): the left and right indents are the inside and
    /// outside ones, so they swap sides on even (left-hand) pages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mirror_indents: Option<bool>,
    /// `w:adjustRightInd`: whether the right indent adjusts to the document grid.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adjust_right_indent: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_next: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_lines: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_break_before: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub widow_control: Option<bool>,
    /// 0..=8 = Level 1..9; 9 = body text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline_level: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub numbering: Option<NumRef>,
    /// Tab stops (replaces the inherited list; `TabAlign::Clear` stops remove inherited ones).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tabs: Option<Vec<TabStop>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shading: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub borders: Option<Borders>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppress_hyphens: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suppress_line_numbers: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bidi: Option<bool>,
    /// Drop cap: lines to drop (0 = none) — applies to the first character(s).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap: Option<u8>,
    /// The drop cap hangs in the margin rather than in the text (`w:dropCap="margin"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_margin: Option<bool>,
    /// Space between the drop cap and the text, points (`w:hSpace`); unset: a third of the
    /// text's size in the text, none in the margin.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drop_cap_distance: Option<f32>,
    /// Asian typography (`w:kinsoku`): East Asian line-breaking rules — no line starts with
    /// closing punctuation such as 、。」 or ends with opening punctuation such as 「（.
    /// Unset = on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kinsoku: Option<bool>,
    /// `w:wordWrap`: Latin words wrap whole; `false` lets them break at any character (Word's
    /// "Allow Latin text to wrap in the middle of a word"). Unset = on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub word_wrap: Option<bool>,
    /// `w:overflowPunct`: punctuation may hang past the line end. Unset = on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub overflow_punct: Option<bool>,
    /// `w:topLinePunct`: compress punctuation at the start of a line. Unset = off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_line_punct: Option<bool>,
    /// `w:autoSpaceDE`: automatic space between Asian and Latin text. Unset = on.
    #[serde(rename = "autoSpaceDE", skip_serializing_if = "Option::is_none")]
    pub auto_space_de: Option<bool>,
    /// `w:autoSpaceDN`: automatic space between Asian text and numbers. Unset = on.
    #[serde(rename = "autoSpaceDN", skip_serializing_if = "Option::is_none")]
    pub auto_space_dn: Option<bool>,
    /// Tracked change of the list numbering (`w:numberingChange`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_change: Option<Box<NumChange>>,
    /// Tracked formatting change (`w:pPrChange`): the paragraph properties before it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<ParaProps>>>,
    /// `w:snapToGrid`: lines snap to the section's document grid. Unset = on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snap_to_grid: Option<bool>,
    /// A text frame (`w:framePr` without a drop cap): see [`FrameProps`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<FrameProps>,
    /// A list item's paragraph after its first (or a list header's), with no number of its own,
    /// at this list level (0..=8): formats with list items (ODT, HTML, Markdown) keep it in the
    /// item. Set only directly, never by a style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_item: Option<u8>,
}

/// A text frame (`w:framePr`, Word's Insert Frame and Format › Frame…): the paragraph — with the
/// paragraphs next to it that have the same frame — stands at its own position, out of the text
/// flow, and the text around it wraps around it (or stays above and below it, or runs under it).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FrameProps {
    /// Width, points (`None`: as wide as its widest line, up to the column's width).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w: Option<f32>,
    /// Height, points (`None`: as tall as its text); `h_rule` says how it applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h: Option<f32>,
    pub h_rule: HeightRule,
    pub wrap: FrameWrap,
    /// What `x` is measured from: the column (`Column`, Word's "text"), the margin or the page.
    pub h_rel: crate::para::Anchor,
    /// What `y` is measured from: the paragraph after the frame (`Paragraph`, Word's "text"), the
    /// margin or the page.
    pub v_rel: crate::para::Anchor,
    /// Offsets, points (used when the matching alignment is `None`).
    pub x: f32,
    pub y: f32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub h_align: Option<crate::para::FloatAlign>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_align: Option<crate::para::FloatAlign>,
    /// `w:yAlign="inline"`: vertically where the text is.
    #[serde(skip_serializing_if = "is_false")]
    pub v_inline: bool,
    /// Distance from the text beside it (left and right) and above and below it, points.
    pub h_space: f32,
    pub v_space: f32,
    /// `w:anchorLock`: the anchor stays with its paragraph when the frame moves.
    #[serde(skip_serializing_if = "is_false")]
    pub anchor_lock: bool,
    /// No frame: set on a paragraph (or a style) to cancel the frame its style gives it.
    /// Word files say it with a frame of no width and no height.
    #[serde(skip_serializing_if = "is_false")]
    pub off: bool,
}

fn is_false(v: &bool) -> bool {
    !*v
}

impl Default for FrameProps {
    /// Word's defaults: as wide and tall as its text, wrapped around, at the column's left edge
    /// and the top of the paragraph after it.
    fn default() -> Self {
        FrameProps {
            w: None,
            h: None,
            h_rule: HeightRule::Auto,
            wrap: FrameWrap::Around,
            h_rel: crate::para::Anchor::Column,
            v_rel: crate::para::Anchor::Paragraph,
            x: 0.0,
            y: 0.0,
            h_align: None,
            v_align: None,
            v_inline: false,
            h_space: 0.0,
            v_space: 0.0,
            anchor_lock: false,
            off: false,
        }
    }
}

impl FrameProps {
    /// The frame's width and height (points, finite and in range; `None` for automatic ones),
    /// offsets and distances from text.
    pub fn clamped(mut self) -> FrameProps {
        let fin = |v: f32, lo: f32, hi: f32| if v.is_finite() { v.clamp(lo, hi) } else { 0.0 };
        self.w = self.w.filter(|v| v.is_finite() && *v > 0.0).map(|v| v.clamp(1.0, 1584.0));
        self.h = self.h.filter(|v| v.is_finite() && *v > 0.0).map(|v| v.clamp(1.0, 1584.0));
        self.x = fin(self.x, -1584.0, 1584.0);
        self.y = fin(self.y, -1584.0, 1584.0);
        self.h_space = fin(self.h_space, 0.0, 1584.0);
        self.v_space = fin(self.v_space, 0.0, 1584.0);
        self
    }
}

/// How the text around a frame wraps (`w:wrap`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum FrameWrap {
    /// Around it (`around`; `auto`, `tight` and `through` wrap the same way here).
    #[default]
    Around,
    Auto,
    Tight,
    Through,
    /// Above and below it only (`notBeside`).
    NotBeside,
    /// Under it: the frame stands over the text (`none`).
    None,
}

impl FrameWrap {
    pub fn from_ooxml(v: &str) -> Option<FrameWrap> {
        Some(match v {
            "around" => FrameWrap::Around,
            "auto" => FrameWrap::Auto,
            "tight" => FrameWrap::Tight,
            "through" => FrameWrap::Through,
            "notBeside" => FrameWrap::NotBeside,
            "none" => FrameWrap::None,
            _ => return None,
        })
    }

    pub fn ooxml(self) -> &'static str {
        match self {
            FrameWrap::Around => "around",
            FrameWrap::Auto => "auto",
            FrameWrap::Tight => "tight",
            FrameWrap::Through => "through",
            FrameWrap::NotBeside => "notBeside",
            FrameWrap::None => "none",
        }
    }
}

impl ParaProps {
    pub fn overlay(&mut self, patch: &ParaProps) {
        overlay_fields!(self, patch; style, align, text_alignment, text_direction, indent_left, indent_right, indent_first, indent_left_chars, indent_right_chars, indent_first_chars, space_before, space_after, space_before_auto, space_after_auto, space_before_lines, space_after_lines, line_spacing,
            contextual_spacing, mirror_indents, adjust_right_indent, keep_next, keep_lines, page_break_before, widow_control, outline_level, numbering, tabs, shading, borders,
            suppress_hyphens, suppress_line_numbers, bidi, drop_cap, drop_cap_margin, drop_cap_distance, kinsoku, word_wrap, overflow_punct, top_line_punct, auto_space_de, auto_space_dn,
            snap_to_grid, frame);
    }
    pub fn overlaid(mut self, patch: &ParaProps) -> ParaProps {
        self.overlay(patch);
        self
    }
    pub fn is_empty(&self) -> bool {
        *self == ParaProps::default()
    }
    /// After setting indents in points: keep the indents in characters (left, right, first line)
    /// an inherited style may set from winning over them, as Word does (`w:firstLineChars="0"`).
    pub fn cancel_char_indents(&mut self, left: bool, right: bool, first: bool) {
        for (on, chars) in [(left, &mut self.indent_left_chars), (right, &mut self.indent_right_chars), (first, &mut self.indent_first_chars)] {
            if on {
                *chars = Some(0.0);
            }
        }
    }
    /// Just the formatting: without the tracked changes.
    pub fn formatting(&self) -> ParaProps {
        ParaProps { num_change: None, fmt_change: None, ..self.clone() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VAlign {
    #[default]
    Top,
    Center,
    /// Justified vertically (`w:vAlign w:val="both"` in a section or table cell).
    Justify,
    Bottom,
}

/// Which way a table cell's text runs (`w:textDirection`, ECMA-376 §17.4.72).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextDirection {
    /// Left to right, lines stacking downwards.
    #[default]
    Horizontal,
    /// Turned 90° clockwise: lines read top to bottom and stack from right to left (`tbRl`).
    Down,
    /// Turned 90° counter-clockwise: lines read bottom to top and stack from left to right (`btLr`).
    Up,
}

impl TextDirection {
    /// The direction an OOXML `ST_TextDirection` value names (transitional and strict names).
    /// The East Asian vertical layouts turn like `Down`; unknown values are horizontal.
    pub fn from_ooxml(v: &str) -> TextDirection {
        match v {
            "tbRl" | "tbRlV" | "tbLrV" | "rl" | "rlV" | "lrV" => TextDirection::Down,
            "btLr" | "lr" => TextDirection::Up,
            _ => TextDirection::Horizontal,
        }
    }
    /// The transitional OOXML name.
    pub fn ooxml(self) -> &'static str {
        match self {
            TextDirection::Horizontal => "lrTb",
            TextDirection::Down => "tbRl",
            TextDirection::Up => "btLr",
        }
    }
    /// Word's Text Direction button: horizontal → down → up → horizontal.
    pub fn next(self) -> TextDirection {
        match self {
            TextDirection::Horizontal => TextDirection::Down,
            TextDirection::Down => TextDirection::Up,
            TextDirection::Up => TextDirection::Horizontal,
        }
    }
    pub fn is_turned(self) -> bool {
        self != TextDirection::Horizontal
    }
}

/// Which way a text box's text runs (Shape Format › Text › Text Direction; DrawingML
/// `a:bodyPr/@vert`, ECMA-376 §21.1.10.83 `ST_TextVerticalType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum TextVert {
    /// Upright, lines stacking downwards (`horz`).
    #[default]
    Horz,
    /// Turned 90° clockwise (`vert`).
    Vert,
    /// Turned 270° (`vert270`).
    Vert270,
    /// Upright letters stacked one above the other (`wordArtVert`).
    Stacked,
}

impl TextVert {
    /// The direction an `ST_TextVerticalType` value names; the East Asian and Mongolian vertical
    /// layouts turn like `vert`, unknown values are horizontal.
    pub fn from_ooxml(v: &str) -> TextVert {
        match v {
            "vert" | "eaVert" | "mongolianVert" => TextVert::Vert,
            "vert270" => TextVert::Vert270,
            "wordArtVert" | "wordArtVertRtl" => TextVert::Stacked,
            _ => TextVert::Horz,
        }
    }
    pub fn ooxml(self) -> &'static str {
        match self {
            TextVert::Horz => "horz",
            TextVert::Vert => "vert",
            TextVert::Vert270 => "vert270",
            TextVert::Stacked => "wordArtVert",
        }
    }
    /// How its lines turn on the page (stacked text stays upright).
    pub fn turn(self) -> TextDirection {
        match self {
            TextVert::Vert => TextDirection::Down,
            TextVert::Vert270 => TextDirection::Up,
            TextVert::Horz | TextVert::Stacked => TextDirection::Horizontal,
        }
    }
}

/// Where a text box's text sits between its top and bottom (Align Text; `a:bodyPr/@anchor`,
/// `ST_TextAnchoringType`): reuses [`VAlign`]. Justified and distributed anchoring read as top
/// and middle.
pub fn valign_from_anchor(v: &str) -> VAlign {
    match v {
        "ctr" | "dist" => VAlign::Center,
        "b" => VAlign::Bottom,
        _ => VAlign::Top,
    }
}

/// The `ST_TextAnchoringType` value for `a`.
pub fn anchor_ooxml(a: VAlign) -> &'static str {
    match a {
        VAlign::Top => "t",
        VAlign::Center => "ctr",
        VAlign::Justify => "t",
        VAlign::Bottom => "b",
    }
}

/// Table-wide properties.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableProps {
    pub style: Option<String>,
    /// Preferred width: points (`Some`) or automatic (`None`).
    pub width: Option<f32>,
    /// Preferred width as a percentage of the text column (overrides `width`).
    pub width_pct: Option<f32>,
    pub align: Option<Align>,
    /// Indent from the left margin, points.
    pub indent: Option<f32>,
    pub borders: Option<Borders>,
    /// Default cell margins (top, left, bottom, right), points.
    pub cell_margins: Option<[f32; 4]>,
    /// Spacing between cells (`w:tblCellSpacing`), points: Word insets each cell by it within
    /// its grid column and row, and the table's content by it again from its edge.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cell_spacing: Option<f32>,
    /// Fixed column widths (no auto-fit).
    pub fixed: bool,
    /// Table style options ("look"): header row, total row, banded rows, first column, last
    /// column, banded columns.
    pub look: TableLook,
    pub shading: Option<Rgb>,
    /// Alternative text: the title (`w:tblCaption`).
    pub caption: Option<String>,
    /// Alternative text: the description (`w:tblDescription`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Floating placement (`w:tblpPr`); `None` for a table in the text flow.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub float: Option<TableFloat>,
    /// Tracked formatting change (`w:tblPrChange`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<TableProps>>>,
    /// Right-to-left table (`w:bidiVisual`): the first logical column stands at the right edge,
    /// cell margins and left/right borders mirror, and the alignment and indent are measured from
    /// the right margin.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub bidi_visual: bool,
    /// Where the table goes on to another page or column, the label and number of the caption
    /// above it stand over it again with this after them ("Table 1 (continued)"); empty picks the
    /// words from the caption's script. `None`, the default, repeats nothing. Doc4Me's own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub continued_caption: Option<String>,
    /// Space above and below a table in the text flow, points (an ODT table's `fo:margin-top` and
    /// `fo:margin-bottom`; Word has none). Added to the spacing of the paragraphs around it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space_after: Option<f32>,
}

impl TableProps {
    /// The space above and below it that counts, points: at most 22 inches, Word's largest
    /// paragraph spacing.
    pub fn own_space(&self) -> (f32, f32) {
        let of = |v: Option<f32>| v.filter(|v| v.is_finite() && *v > 0.0).map_or(0.0, |v| v.min(1584.0));
        (of(self.space_before), of(self.space_after))
    }
}

/// Where a floating table sits; the text after it wraps around it.
#[derive(Clone, Copy, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableFloat {
    /// What `x` is measured from: the column (`Column`), the margin or the page.
    pub h_rel: crate::para::Anchor,
    /// What `y` is measured from: the text where the table stands (`Paragraph`), the margin or
    /// the page.
    pub v_rel: crate::para::Anchor,
    /// Offsets, points (used when the matching alignment is `None`).
    pub x: f32,
    pub y: f32,
    pub h_align: Option<crate::para::FloatAlign>,
    pub v_align: Option<crate::para::FloatAlign>,
    /// Distance from surrounding text: left, top, right, bottom (points).
    pub dist: [f32; 4],
    /// Whether it may overlap other floating tables (`w:tblOverlap`); Word's default is yes.
    pub overlap: bool,
}

impl TableFloat {
    /// The distances from text, finite and clamped (left, top, right, bottom).
    pub fn dist_from_text(&self) -> [f32; 4] {
        self.dist.map(|v| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TableLook {
    pub header_row: bool,
    pub total_row: bool,
    pub banded_rows: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub banded_columns: bool,
}

impl Default for TableLook {
    fn default() -> Self {
        TableLook { header_row: true, total_row: false, banded_rows: true, first_column: true, last_column: false, banded_columns: false }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum HeightRule {
    #[default]
    Auto,
    AtLeast,
    Exact,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RowProps {
    /// Row-specific table properties from `w:tblPrEx`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exceptions: Option<TableProps>,
    /// Points (meaning depends on `height_rule`).
    pub height: Option<f32>,
    pub height_rule: HeightRule,
    /// Number of leading grid columns omitted from this row (`w:gridBefore`).
    pub grid_before: u32,
    /// Number of trailing grid columns omitted from this row (`w:gridAfter`).
    pub grid_after: u32,
    /// Preferred widths of the omitted columns before and after the row's cells, points
    /// (`w:wBefore`, `w:wAfter` in twips; kept for saving, the layout uses the grid's widths).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w_before: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub w_after: Option<f32>,
    /// Repeat as a header row at the top of each page.
    pub header: bool,
    /// Don't let the row break across pages.
    pub cant_split: bool,
    /// The end-of-row mark is hidden text (`w:hidden`, ECMA-376 §17.4.20). When everything in the
    /// row is hidden too, Word doesn't show the row while hidden text isn't shown or printed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Tracked insertion of the row (`w:trPr/w:ins`), a document revision index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ins: Option<u32>,
    /// Tracked deletion of the row (`w:trPr/w:del`), a document revision index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub del: Option<u32>,
    /// Tracked formatting change (`w:trPrChange`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<RowProps>>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum VMerge {
    #[default]
    None,
    /// First cell of a vertically merged range.
    Restart,
    /// Continues the merge from the cell above.
    Continue,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CellProps {
    /// Preferred width, points.
    pub width: Option<f32>,
    /// Preferred width as a percentage of the table's (`w:tcW w:type="pct"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width_pct: Option<f32>,
    /// Number of grid columns spanned (1 = no horizontal merge).
    pub span: u32,
    pub vmerge: VMerge,
    pub shading: Option<Rgb>,
    /// A picture behind the cell's content (an ODF cell's `style:background-image`; Word has
    /// nothing like it).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<Box<CellPicture>>,
    pub borders: Option<Borders>,
    /// The line from the cell's top left corner to its bottom right (`w:tl2br`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diag_down: Option<Border>,
    /// The line from the cell's bottom left corner to its top right (`w:tr2bl`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diag_up: Option<Border>,
    /// Vertical alignment of the content; `None` takes the table style's, else the top.
    pub valign: Option<VAlign>,
    /// Cell margins override (top, left, bottom, right), points.
    pub margins: Option<[f32; 4]>,
    /// An override of some sides only, `margins` being unset; the others follow the table's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partial_margins: Option<[Option<f32>; 4]>,
    /// Which way the cell's text runs.
    pub text_direction: TextDirection,
    /// The file states the horizontal direction (`lrTb`) outright; saving writes it back.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub text_direction_set: bool,
    pub no_wrap: bool,
    /// The end-of-cell mark doesn't count towards the row's height (`w:hideMark`, ECMA-376
    /// §17.4.21): an empty last paragraph takes no room, as in Word.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_mark: bool,
    /// Tracked merge or split of the cell (`w:cellMerge`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub merge_change: Option<CellMergeChange>,
    /// Tracked insertion of the cell (`w:cellIns`), a document revision index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ins: Option<u32>,
    /// Tracked deletion of the cell (`w:cellDel`), a document revision index.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub del: Option<u32>,
    /// Tracked formatting change (`w:tcPrChange`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fmt_change: Option<Box<PropChange<CellProps>>>,
}

impl CellProps {
    /// The cell's margins in a table whose own are `defaults` (top, left, bottom, right).
    pub fn resolved_margins(&self, defaults: [f32; 4]) -> [f32; 4] {
        self.margins.unwrap_or_else(|| {
            let mut m = defaults;
            for (to, side) in m.iter_mut().zip(self.partial_margins.unwrap_or_default()) {
                *to = side.unwrap_or(*to);
            }
            m
        })
    }
    /// Does the cell set no margins of its own?
    pub fn table_margins(&self) -> bool {
        self.margins.is_none() && self.partial_margins.is_none()
    }

    /// The background picture's media keys: its own, and those of the formats a tracked change had
    /// before it.
    pub fn picture_keys(&self) -> impl Iterator<Item = &str> {
        let formats = std::iter::successors(Some(self), |p| p.fmt_change.as_deref().map(|c| &c.old));
        formats.filter_map(|p| p.picture.as_ref()).map(|p| p.media.as_str())
    }

    /// Gives the pictures of [`Self::picture_keys`] the names `new` has for them.
    pub fn rename_pictures(&mut self, mut new: impl FnMut(&str) -> Option<String>) {
        let mut next = Some(self);
        while let Some(props) = next {
            if let Some(pic) = &mut props.picture
                && let Some(key) = new(&pic.media)
            {
                pic.media = key;
            }
            next = props.fmt_change.as_deref_mut().map(|c| &mut c.old);
        }
    }
}

/// A cell's background picture: drawn at its own size where `align` puts it, tiled, or stretched
/// over the cell, and cut off at the cell's edges.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CellPicture {
    /// Key into [`crate::Document::media`].
    pub media: String,
    /// Its own size, points.
    pub size: [f32; 2],
    pub repeat: PictureRepeat,
    /// Where an unrepeated picture sits: 0 the left (top) edge, 0.5 the middle, 1 the right
    /// (bottom) edge.
    pub align: [f32; 2],
}

/// How a background picture fills its area (ODF 1.3 §20.348 `style:repeat`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PictureRepeat {
    /// Once, at its own size.
    #[default]
    None,
    /// Repeated across the area.
    Tile,
    /// Stretched over the area.
    Stretch,
}

/// A tracked vertical merge or split of a cell (`w:cellMerge`, ECMA-376 §17.13.5.3): the
/// revision that made it, and the cell's vertical merge after it (`w:vMerge`) and before it
/// (`w:vMergeOrig`). The table already shows the change; accepting or rejecting it drops only
/// the record. One with `v_merge` is listed as merged cells, one without as split cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CellMergeChange {
    /// Index into `Document::revisions`.
    pub rev: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_merge: Option<MergeMark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub v_merge_orig: Option<MergeMark>,
}

/// A cell's vertical merge in a tracked merge or split (`ST_AnnotationVMerge`): it continues the
/// merge from the cell above (`cont`) or starts one (`rest`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeMark {
    Continue,
    Restart,
}

impl MergeMark {
    pub fn ooxml(self) -> &'static str {
        match self {
            MergeMark::Continue => "cont",
            MergeMark::Restart => "rest",
        }
    }

    /// The value for `s`, `None` for one the schema doesn't have.
    pub fn from_ooxml(s: &str) -> Option<MergeMark> {
        match s {
            "cont" => Some(MergeMark::Continue),
            "rest" => Some(MergeMark::Restart),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgb_hex() {
        assert_eq!(Rgb(255, 0, 16).hex(), "FF0010");
        assert_eq!(Rgb::parse("#FF0010"), Some(Rgb(255, 0, 16)));
        assert_eq!(Rgb::parse("zzzzzz"), None);
        assert_eq!(Rgb::parse("é1234"), None);
    }

    #[test]
    fn rgb_parse_rejects_non_hex() {
        assert_eq!(Rgb::parse("+1+2+3"), None);
        assert_eq!(Rgb::parse("-1-2-3"), None);
        assert_eq!(Rgb::parse("##ff0000"), None);
        assert_eq!(Rgb::parse("ff00 0"), None);
        assert_eq!(Rgb::parse("#ff0000"), Some(Rgb(255, 0, 0)));
        assert_eq!(Rgb::parse("ff0000"), Some(Rgb(255, 0, 0)));
    }

    #[test]
    fn overlay_keeps_unset() {
        let base = CharProps { bold: Some(true), size: Some(12.0), ..Default::default() };
        let patch = CharProps { size: Some(14.0), italic: Some(true), ..Default::default() };
        let r = base.overlaid(&patch);
        assert_eq!(r.bold, Some(true));
        assert_eq!(r.size, Some(14.0));
        assert_eq!(r.italic, Some(true));
    }

    #[test]
    fn borders_overlay_per_side() {
        let thin = Border::single(0.5);
        let thick = Border::single(2.0);
        let nil = Border { style: BorderStyle::None, width: 0.0, color: None, space: 0.0 };
        let mut b = Borders::all(thin);
        b.overlay(&Borders { top: Some(thick), ..Default::default() });
        assert_eq!(b.top, Some(thick));
        assert_eq!(b.bottom, Some(thin));
        b.overlay(&Borders::box_(nil));
        assert_eq!(b.left, Some(nil)); // explicit nil overrides that side
        assert_eq!(b.between, Some(thin)); // untouched sides survive
        b.overlay(&Borders::default());
        assert_eq!(b.left, Some(nil)); // empty patch changes nothing
    }

    #[test]
    fn ooxml_names_round_trip() {
        for u in Underline::ALL {
            assert_eq!(Underline::from_ooxml(u.ooxml()), u);
        }
        for h in Highlight::ALL {
            assert_eq!(Highlight::from_ooxml(h.ooxml()), h);
        }
    }

    #[test]
    fn text_direction_names() {
        let mut d = TextDirection::Horizontal;
        for _ in 0..3 {
            assert_eq!(TextDirection::from_ooxml(d.ooxml()), d);
            d = d.next();
        }
        assert_eq!(d, TextDirection::Horizontal, "the button cycles through three directions");
        // Strict names, East Asian vertical layouts and junk.
        assert_eq!(TextDirection::from_ooxml("rl"), TextDirection::Down);
        assert_eq!(TextDirection::from_ooxml("lr"), TextDirection::Up);
        assert_eq!(TextDirection::from_ooxml("tbRlV"), TextDirection::Down);
        assert_eq!(TextDirection::from_ooxml("tb"), TextDirection::Horizontal);
        assert_eq!(TextDirection::from_ooxml("lrTbV"), TextDirection::Horizontal);
        assert_eq!(TextDirection::from_ooxml("é?"), TextDirection::Horizontal);
    }

    /// #865: a colour reads as `format.color` takes it (`RRGGBB`, `#RRGGBB`, `auto`), while what
    /// documents and settings already hold reads and writes exactly as before.
    #[test]
    fn text_color_reads_hex_and_keeps_its_serialized_forms() {
        let read = |j: &str| serde_json::from_str::<TextColor>(j);
        let ink = TextColor::Rgb(Rgb(0x1B, 0x16, 0x11));
        assert_eq!(read(r#""1B1611""#).unwrap(), ink);
        assert_eq!(read(r##""#1b1611""##).unwrap(), ink);
        assert_eq!(read(r#""auto""#).unwrap(), TextColor::Auto);
        assert_eq!(read(r#""Automatic""#).unwrap(), TextColor::Auto);
        for (c, j) in [(TextColor::Auto, r#""Auto""#), (ink, r#"{"Rgb":[27,22,17]}"#)] {
            assert_eq!(serde_json::to_string(&c).unwrap(), j, "written as before");
            assert_eq!(read(j).unwrap(), c);
        }
        for bad in [r#""1B161""#, r#""zzzzzz""#, r#""""#, r#"{"Rgb":"1B16"}"#, r#"{"Rgb":[1,2]}"#, r#"{"Hex":[1,2,3]}"#, "7", "[27,22,17]"] {
            assert!(read(bad).is_err(), "{bad}");
        }
        assert_eq!(read(r#"{"Rgb":"1B1611"}"#).unwrap(), ink);
        let p: CharProps = serde_json::from_value(serde_json::json!({"color": "#1B1611", "bold": true})).unwrap();
        assert_eq!((p.color, p.bold), (Some(ink), Some(true)));
    }

    #[test]
    fn props_serde_skip_none() {
        let p = CharProps { bold: Some(true), ..Default::default() };
        let s = serde_json::to_string(&p).unwrap();
        assert_eq!(s, r#"{"bold":true}"#);
        let back: CharProps = serde_json::from_str(&s).unwrap();
        assert_eq!(back, p);
    }
}

/// A mark over or under each character (`ST_Em`, ECMA-376 §17.18.24): Word's Font › Emphasis
/// mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum EmphasisMark {
    #[default]
    None,
    /// A dot above.
    Dot,
    /// A comma (sesame) above.
    Comma,
    /// A hollow circle above.
    Circle,
    /// A dot below.
    UnderDot,
}

impl EmphasisMark {
    pub const ALL: [EmphasisMark; 5] = [EmphasisMark::None, EmphasisMark::Dot, EmphasisMark::Comma, EmphasisMark::Circle, EmphasisMark::UnderDot];
    /// OOXML `w:em` value.
    pub fn ooxml(self) -> &'static str {
        match self {
            EmphasisMark::None => "none",
            EmphasisMark::Dot => "dot",
            EmphasisMark::Comma => "comma",
            EmphasisMark::Circle => "circle",
            EmphasisMark::UnderDot => "underDot",
        }
    }
    /// The mark an OOXML `w:em` value names; unknown values are none.
    pub fn from_ooxml(v: &str) -> EmphasisMark {
        EmphasisMark::ALL.into_iter().find(|m| m.ooxml() == v.trim()).unwrap_or_default()
    }
}
