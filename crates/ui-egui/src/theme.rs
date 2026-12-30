//! Design tokens (light and dark), UI fonts and the egui style.

use std::sync::Arc;

use egui::{Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Rect, Stroke, Visuals};

/// Doc4Me's app colour (and its darker ink for text on light backgrounds).
pub const APP_COLOR: Color32 = Color32::from_rgb(0x3B, 0x5B, 0xDB);
pub const APP_INK: Color32 = Color32::from_rgb(0x2B, 0x47, 0xB5);

/// The interface theme setting (File › Options › General, View › Interface Theme): a fixed light or
/// dark palette, or `System`, which follows the OS light/dark appearance live (#115). Dark page
/// (View › Switch Modes) is separate: it changes how pages are drawn, never the interface (#312).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Appearance {
    #[default]
    Light,
    Dark,
    System,
}

impl Appearance {
    /// In menu order.
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Light, Appearance::Dark];

    /// The value used in `ui.json` and by the `ui.theme` command.
    pub fn code(self) -> &'static str {
        match self {
            Appearance::Light => "light",
            Appearance::Dark => "dark",
            Appearance::System => "system",
        }
    }

    pub fn from_code(code: &str) -> Option<Appearance> {
        Appearance::ALL.into_iter().find(|a| a.code().eq_ignore_ascii_case(code.trim()))
    }

    /// The English label (translated with `tl!` where shown).
    pub fn label(self) -> &'static str {
        match self {
            Appearance::Light => "Light",
            Appearance::Dark => "Dark",
            Appearance::System => "Use system setting",
        }
    }

    /// Whether the interface is dark, given the OS appearance egui reports (`Context::system_theme`).
    /// `System` falls back to light when the OS reports none.
    pub fn is_dark(self, system: Option<egui::Theme>) -> bool {
        match self {
            Appearance::Light => false,
            Appearance::Dark => true,
            Appearance::System => system == Some(egui::Theme::Dark),
        }
    }

    /// The egui theme preference: `System` stays automatic rather than resolving to a fixed theme.
    pub fn preference(self) -> egui::ThemePreference {
        match self {
            Appearance::Light => egui::ThemePreference::Light,
            Appearance::Dark => egui::ThemePreference::Dark,
            Appearance::System => egui::ThemePreference::System,
        }
    }
}

/// An unknown saved value reads as the default rather than discarding the whole `ui.json`.
impl From<String> for Appearance {
    fn from(s: String) -> Self {
        Appearance::from_code(&s).unwrap_or_default()
    }
}

impl From<Appearance> for String {
    fn from(a: Appearance) -> Self {
        a.code().to_string()
    }
}

/// A faint Thai motif painted on the title bar and ribbon strip (`ui.bandMotif`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub enum BandMotif {
    #[default]
    None,
    PrajamYam,
    Krajang,
    KanKhod,
    Pikul,
    PhaKhaoMa,
}

impl BandMotif {
    pub const ALL: [BandMotif; 6] = [Self::None, Self::PrajamYam, Self::Krajang, Self::KanKhod, Self::Pikul, Self::PhaKhaoMa];

    pub fn code(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::PrajamYam => "prajamYam",
            Self::Krajang => "krajang",
            Self::KanKhod => "kanKhod",
            Self::Pikul => "pikul",
            Self::PhaKhaoMa => "phaKhaoMa",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|motif| motif.code().eq_ignore_ascii_case(code.trim()))
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::PrajamYam => "Prajam Yam",
            Self::Krajang => "Krajang",
            Self::KanKhod => "Kan Khod",
            Self::Pikul => "Pikul flowers",
            Self::PhaKhaoMa => "Pha khao ma",
        }
    }
}

impl From<String> for BandMotif {
    fn from(value: String) -> Self {
        Self::from_code(&value).unwrap_or_default()
    }
}

impl From<BandMotif> for String {
    fn from(value: BandMotif) -> Self {
        value.code().to_string()
    }
}

/// Interface size (File › Options › General, `ui.interfaceSize`), in percent (#475): scales the
/// ribbon, menus, panes and dialogs on top of the display scale the system reports, through
/// egui's zoom factor. Document zoom (View › Zoom) is a separate setting and never changes with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(from = "serde_json::Value", into = "u16")]
pub struct InterfaceSize(u16);

impl InterfaceSize {
    pub const MIN: u16 = 80;
    pub const MAX: u16 = 200;
    pub const DEFAULT: InterfaceSize = InterfaceSize(100);
    /// The choices in File › Options, in percent.
    pub const PRESETS: [u16; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

    /// A size from any number: rounded and clamped to 80–200 %; `None` for NaN or infinity.
    pub fn from_percent(percent: f64) -> Option<InterfaceSize> {
        percent.is_finite().then(|| InterfaceSize(percent.round().clamp(f64::from(Self::MIN), f64::from(Self::MAX)) as u16))
    }

    pub fn percent(self) -> u16 {
        self.0
    }

    /// The egui zoom factor (1.0 at 100 %).
    pub fn zoom_factor(self) -> f32 {
        f32::from(self.0) / 100.0
    }

    /// [`InterfaceSize::zoom_factor`] on a screen of `screen_px` pixels that the system scales by
    /// `native`. The untouched 100 % never draws the interface larger than leaves [`LEAST_POINTS`]
    /// on the screen (never below 1 pixel per point), so a system that reports a huge scale doesn't
    /// push the ribbon and the window's controls off it. A size the user chose is theirs.
    pub fn zoom_factor_on(self, native: f32, screen_px: Option<egui::Vec2>) -> f32 {
        let zoom = self.zoom_factor();
        let known = |v: f32| v.is_finite() && v > 0.0;
        match screen_px.filter(|s| known(s.x) && known(s.y)) {
            Some(s) if self == Self::DEFAULT && known(native) => {
                let limit = (s.x / LEAST_POINTS.0).min(s.y / LEAST_POINTS.1).max(1.0);
                zoom.min(limit / native)
            }
            _ => zoom,
        }
    }
}

/// The smallest screen, in points, the interface is laid out for at its own size.
const LEAST_POINTS: (f32, f32) = (900.0, 460.0);

impl Default for InterfaceSize {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// A saved value that isn't a number reads as 100 %, and an out-of-range one is clamped, rather than
/// discarding the whole `ui.json`.
impl From<serde_json::Value> for InterfaceSize {
    fn from(v: serde_json::Value) -> Self {
        v.as_f64().and_then(InterfaceSize::from_percent).unwrap_or_default()
    }
}

impl From<InterfaceSize> for u16 {
    fn from(s: InterfaceSize) -> Self {
        s.0
    }
}

/// The Animation effects setting (File › Options › Accessibility, `ui.animations`): on, off, or
/// `System`, which follows the system's own setting as the host reports it
/// ([`Services::animations_enabled`](crate::Services::animations_enabled): Windows' Animation
/// effects, macOS' Reduce motion, the Linux/BSD desktop's setting, a browser's
/// `prefers-reduced-motion`).
/// Off: wheel notches scroll and zoom at once ([`crate::scroll`]) and nothing fades or glides
/// ([`apply_animations`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "String")]
pub enum Animations {
    #[default]
    System,
    On,
    Off,
}

impl Animations {
    /// In menu order.
    pub const ALL: [Animations; 3] = [Animations::System, Animations::On, Animations::Off];

    /// The value used in `ui.json` and by the `ui.animations` command.
    pub fn code(self) -> &'static str {
        match self {
            Animations::System => "system",
            Animations::On => "on",
            Animations::Off => "off",
        }
    }

    pub fn from_code(code: &str) -> Option<Animations> {
        Animations::ALL.into_iter().find(|a| a.code().eq_ignore_ascii_case(code.trim()))
    }

    /// The English label (translated with `tl!` where shown).
    pub fn label(self) -> &'static str {
        match self {
            Animations::System => "Use system setting",
            Animations::On => "On",
            Animations::Off => "Off",
        }
    }

    /// Whether animation effects are on, given what the system reports (`None`: it doesn't say).
    /// `System` falls back to on when the system reports nothing.
    pub fn enabled(self, system: Option<bool>) -> bool {
        match self {
            Animations::System => system.unwrap_or(true),
            Animations::On => true,
            Animations::Off => false,
        }
    }
}

/// An unknown saved value reads as the default rather than discarding the whole `ui.json`.
impl From<String> for Animations {
    fn from(s: String) -> Self {
        Animations::from_code(&s).unwrap_or_default()
    }
}

impl From<Animations> for String {
    fn from(a: Animations) -> Self {
        a.code().to_string()
    }
}

/// Every colour the UI uses; widgets never hard-code colours.
#[derive(Clone, Copy, Debug)]
pub struct Tokens {
    pub dark: bool,
    pub title_bar: Color32,
    pub ribbon: Color32,
    pub tab_strip: Color32,
    pub canvas: Color32,
    pub panel: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_disabled: Color32,
    pub icon: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub checked: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    /// Text/icon colour drawn on top of `accent` (e.g. keytip badge letters).
    pub on_accent: Color32,
    pub input: Color32,
    pub input_border: Color32,
    pub group_label: Color32,
    pub ruler: Color32,
    pub ruler_margin: Color32,
    pub ruler_tick: Color32,
    pub status_bar: Color32,
    pub selection: Color32,
    /// Find › Reading Highlight.
    pub find_highlight: Color32,
    pub caret: Color32,
    pub page_shadow: Color32,
    /// Selection-frame handles (pictures, shapes, text boxes) and their shadow.
    pub handle: Color32,
    pub handle_shadow: Color32,
    /// Crop mode: handles, and the dim over the part of a picture cropped away.
    pub crop_handle: Color32,
    pub crop_dim: Color32,
    /// Alignment guides over the page while moving an object.
    pub guide: Color32,
    /// The markup area beside the page, its edge, and the cards of comments and changes in it.
    pub markup_area: Color32,
    pub markup_edge: Color32,
    pub balloon: Color32,
    /// "Resolved" on a card (`green` is too light for small text on the light one).
    pub resolved_text: Color32,
    /// The authors' colours on the cards; on white paper it is always the light theme's.
    pub author_colors: [Color32; 5],
    pub menu: Color32,
    pub blue: Color32,
    pub red: Color32,
    pub green: Color32,
    pub orange: Color32,
}

/// The authors of comments and changes on white paper and light cards.
pub const AUTHORS: [Color32; 5] = [
    Color32::from_rgb(0x2F, 0x6F, 0xD0),
    Color32::from_rgb(0xB0, 0x3A, 0x2E),
    Color32::from_rgb(0x2E, 0x7D, 0x32),
    Color32::from_rgb(0x8E, 0x44, 0xAD),
    Color32::from_rgb(0xE0, 0x7B, 0x1F),
];

impl Tokens {
    pub fn light() -> Self {
        Tokens {
            dark: false,
            title_bar: Color32::from_rgb(0xF0, 0xF0, 0xF0),
            ribbon: Color32::from_rgb(0xF9, 0xF9, 0xF9),
            tab_strip: Color32::from_rgb(0xF0, 0xF0, 0xF0),
            canvas: Color32::from_rgb(0xE6, 0xE6, 0xE6),
            panel: Color32::from_rgb(0xFA, 0xFA, 0xFA),
            border: Color32::from_rgb(0xE1, 0xE1, 0xE1),
            border_strong: Color32::from_rgb(0xC8, 0xC8, 0xC8),
            text: Color32::from_rgb(0x24, 0x24, 0x24),
            text_dim: Color32::from_rgb(0x61, 0x61, 0x61),
            text_disabled: Color32::from_rgb(0xA8, 0xA8, 0xA8),
            icon: Color32::from_rgb(0x42, 0x42, 0x42),
            hover: Color32::from_rgb(0xE6, 0xE6, 0xE6),
            pressed: Color32::from_rgb(0xD6, 0xD6, 0xD6),
            checked: Color32::from_rgb(0xDD, 0xE3, 0xF8),
            accent: APP_COLOR,
            accent_text: APP_INK,
            on_accent: Color32::WHITE,
            input: Color32::WHITE,
            input_border: Color32::from_rgb(0x8A, 0x8A, 0x8A),
            group_label: Color32::from_rgb(0x70, 0x70, 0x70),
            ruler: Color32::from_rgb(0xFF, 0xFF, 0xFF),
            ruler_margin: Color32::from_rgb(0xD4, 0xD4, 0xD4),
            ruler_tick: Color32::from_rgb(0x70, 0x70, 0x70),
            status_bar: Color32::from_rgb(0xF0, 0xF0, 0xF0),
            selection: Color32::from_rgba_unmultiplied(0x3B, 0x5B, 0xDB, 0x48),
            find_highlight: Color32::from_rgba_unmultiplied(0xFF, 0xE0, 0x3D, 0x90),
            caret: Color32::BLACK,
            page_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 0x22),
            handle: Color32::WHITE,
            handle_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 0x28),
            crop_handle: Color32::BLACK,
            crop_dim: Color32::from_rgba_unmultiplied(0x30, 0x30, 0x30, 0xE0),
            guide: Color32::from_rgb(0xC0, 0x28, 0x8C),
            markup_area: Color32::from_rgb(0xF3, 0xF3, 0xF3),
            markup_edge: Color32::from_rgb(0xE0, 0xE0, 0xE0),
            balloon: Color32::WHITE,
            resolved_text: Color32::from_rgb(0x1E, 0x6E, 0x45),
            author_colors: AUTHORS,
            menu: Color32::WHITE,
            blue: Color32::from_rgb(0x2F, 0x6F, 0xD0),
            red: Color32::from_rgb(0xD1, 0x3B, 0x3B),
            green: Color32::from_rgb(0x2E, 0x8B, 0x57),
            orange: Color32::from_rgb(0xE0, 0x7B, 0x1F),
        }
    }
    pub fn dark() -> Self {
        Tokens {
            dark: true,
            title_bar: Color32::from_rgb(0x1F, 0x1F, 0x1F),
            ribbon: Color32::from_rgb(0x29, 0x29, 0x29),
            tab_strip: Color32::from_rgb(0x1F, 0x1F, 0x1F),
            canvas: Color32::from_rgb(0x14, 0x14, 0x14),
            panel: Color32::from_rgb(0x26, 0x26, 0x26),
            border: Color32::from_rgb(0x3A, 0x3A, 0x3A),
            border_strong: Color32::from_rgb(0x55, 0x55, 0x55),
            text: Color32::from_rgb(0xEE, 0xEE, 0xEE),
            text_dim: Color32::from_rgb(0xC8, 0xC8, 0xC8),
            text_disabled: Color32::from_rgb(0x6A, 0x6A, 0x6A),
            icon: Color32::from_rgb(0xDD, 0xDD, 0xDD),
            hover: Color32::from_rgb(0x3D, 0x3D, 0x3D),
            pressed: Color32::from_rgb(0x4A, 0x4A, 0x4A),
            checked: Color32::from_rgb(0x2E, 0x3A, 0x66),
            accent: Color32::from_rgb(0x7A, 0x93, 0xF0),
            accent_text: Color32::from_rgb(0x9C, 0xB0, 0xF5),
            // Dark text on the light dark-theme accent: white on #7a93f0 is only 2.9:1 (#655).
            on_accent: Color32::from_rgb(0x11, 0x16, 0x2E),
            input: Color32::from_rgb(0x1E, 0x1E, 0x1E),
            input_border: Color32::from_rgb(0x7A, 0x7A, 0x7A),
            group_label: Color32::from_rgb(0xA0, 0xA0, 0xA0),
            // The text area is lighter than the margins, as in the light theme (#1148).
            ruler: Color32::from_rgb(0x45, 0x45, 0x45),
            ruler_margin: Color32::from_rgb(0x2E, 0x2E, 0x2E),
            ruler_tick: Color32::from_rgb(0xB4, 0xB4, 0xB4),
            status_bar: Color32::from_rgb(0x1F, 0x1F, 0x1F),
            selection: Color32::from_rgba_unmultiplied(0x7A, 0x93, 0xF0, 0x55),
            find_highlight: Color32::from_rgba_unmultiplied(0xC8, 0xA8, 0x00, 0x70),
            caret: Color32::BLACK,
            page_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 0x60),
            handle: Color32::from_rgb(0xF2, 0xF2, 0xF2),
            handle_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 0x5A),
            crop_handle: Color32::BLACK,
            crop_dim: Color32::from_rgba_unmultiplied(0x30, 0x30, 0x30, 0xE0),
            guide: Color32::from_rgb(0xE0, 0x4C, 0xB0),
            markup_area: Color32::from_rgb(0x1C, 0x1C, 0x1C),
            markup_edge: Color32::from_rgb(0x3A, 0x3A, 0x3A),
            balloon: Color32::from_rgb(0x2B, 0x2B, 0x2B),
            resolved_text: Color32::from_rgb(0x5B, 0xC0, 0x8A),
            author_colors: [
                Color32::from_rgb(0x7E, 0xA9, 0xF0),
                Color32::from_rgb(0xE8, 0x80, 0x74),
                Color32::from_rgb(0x74, 0xC4, 0x7A),
                Color32::from_rgb(0xC4, 0x96, 0xE4),
                Color32::from_rgb(0xF0, 0xA0, 0x50),
            ],
            menu: Color32::from_rgb(0x2B, 0x2B, 0x2B),
            blue: Color32::from_rgb(0x6C, 0x9B, 0xEA),
            red: Color32::from_rgb(0xEE, 0x6A, 0x6A),
            green: Color32::from_rgb(0x5B, 0xC0, 0x8A),
            orange: Color32::from_rgb(0xF0, 0xA0, 0x50),
        }
    }
    pub fn get(ctx: &egui::Context) -> Tokens {
        if ctx.global_style().visuals.dark_mode { Tokens::dark() } else { Tokens::light() }
    }
}

/// Install the UI fonts (Inter, JetBrains Mono) and the craft-fonts CJK interface faces if built
/// in, Japanese first.
pub fn install_fonts(ctx: &egui::Context) {
    install_fonts_for(ctx, false);
}

/// [`install_fonts`] with the CJK fallback order for the interface language: the Chinese face
/// first for Chinese (#8), the Japanese one otherwise. The new fonts apply from the next frame.
pub fn install_fonts_for(ctx: &egui::Context, prefer_hans: bool) {
    install_fonts_with(ctx, prefer_hans, false);
}

/// [`install_fonts_for`], also adding an installed CJK font after the embedded faces when
/// `system_cjk` is set and the embedded faces leave CJK characters of the interface text without
/// a glyph (#241, #486). Reading that font is a large file read, so callers ask for it only when
/// CJK text is on screen: a CJK interface language, or the language names in Options.
pub fn install_fonts_with(ctx: &egui::Context, prefer_hans: bool, system_cjk: bool) {
    install_fonts_extra(ctx, prefer_hans, system_cjk, &[]);
}

/// [`install_fonts_with`], also adding document-font `faces` as last-resort fallbacks (#565): the
/// faces that cover the text an input method is composing.
pub fn install_fonts_extra(ctx: &egui::Context, prefer_hans: bool, system_cjk: bool, faces: &[Arc<doc4me_fonts::FontFace>]) {
    let mut fonts = font_definitions(prefer_hans, system_cjk);
    add_fallback_faces(&mut fonts, faces);
    ctx.set_fonts(fonts);
    // A build without the CJK faces draws boxes for them, in its tests too.
    #[cfg(test)]
    if doc4me_fonts::ui_cjk_fonts(prefer_hans).is_empty() {
        ctx.set_missing_glyph_policy(egui::MissingGlyphPolicy::Tofu);
    }
}

/// Add `faces` after every other font of the interface families.
pub fn add_fallback_faces(fonts: &mut FontDefinitions, faces: &[Arc<doc4me_fonts::FontFace>]) {
    for f in faces {
        let name = format!("fallback {} {} {}", f.family, f.style, f.id());
        let mut data = FontData::from_owned(f.data().to_vec());
        data.index = f.index();
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Name("medium".into()), FontFamily::Name("semibold".into())] {
            if let Some(v) = fonts.families.get_mut(&fam) {
                v.push(name.clone());
            }
        }
    }
}

/// Document faces needed to draw `text` (the input method's composition), one for each character
/// the interface fonts cannot draw, skipping faces in `have` (#565). Characters of the embedded
/// interface fonts are not looked up; very large faces (system CJK collections) are left to the CJK
/// fallback.
pub fn faces_for_preedit(
    text: &str,
    have: &[Arc<doc4me_fonts::FontFace>],
    covered: impl Fn(char) -> bool,
    lookup: impl Fn(char) -> Option<Arc<doc4me_fonts::FontFace>>,
) -> Vec<Arc<doc4me_fonts::FontFace>> {
    let mut out: Vec<Arc<doc4me_fonts::FontFace>> = Vec::new();
    for c in text.chars().filter(|c| !c.is_ascii() && !c.is_whitespace() && !covered(*c)) {
        if have.iter().chain(&out).any(|f| f.covers(c)) {
            continue;
        }
        if let Some(f) = lookup(c).filter(|f| f.data().len() <= 16 << 20 && !have.iter().chain(&out).any(|h| h.id() == f.id())) {
            out.push(f);
        }
    }
    out
}

/// How far Sarabun's interface glyphs are lifted, as a fraction of the font size (negative = up).
const SARABUN_Y_OFFSET: f32 = -0.06;

/// Script faces used only after the established interface and CJK fonts lack a glyph.
/// Keep Regular and Bold together so the regular, medium and semibold interface families can
/// make the same fallback choice without changing the Latin or Thai faces.
struct UiScriptFont {
    family: &'static str,
    regular: &'static [u8],
    bold: &'static [u8],
}

const UI_SCRIPT_FONTS: &[UiScriptFont] = &[
    UiScriptFont {
        family: "Noto Arabic",
        regular: include_bytes!("../../../assets/fonts/NotoSansArabic-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansArabic-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Armenian",
        regular: include_bytes!("../../../assets/fonts/NotoSansArmenian-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansArmenian-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Bengali",
        regular: include_bytes!("../../../assets/fonts/NotoSansBengali-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansBengali-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Devanagari",
        regular: include_bytes!("../../../assets/fonts/NotoSansDevanagari-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansDevanagari-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Georgian",
        regular: include_bytes!("../../../assets/fonts/NotoSansGeorgian-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansGeorgian-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Gujarati",
        regular: include_bytes!("../../../assets/fonts/NotoSansGujarati-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansGujarati-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Gurmukhi",
        regular: include_bytes!("../../../assets/fonts/NotoSansGurmukhi-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansGurmukhi-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Hebrew",
        regular: include_bytes!("../../../assets/fonts/NotoSansHebrew-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansHebrew-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Kannada",
        regular: include_bytes!("../../../assets/fonts/NotoSansKannada-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansKannada-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Malayalam",
        regular: include_bytes!("../../../assets/fonts/NotoSansMalayalam-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansMalayalam-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Oriya",
        regular: include_bytes!("../../../assets/fonts/NotoSansOriya-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansOriya-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Sinhala",
        regular: include_bytes!("../../../assets/fonts/NotoSansSinhala-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansSinhala-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Tamil",
        regular: include_bytes!("../../../assets/fonts/NotoSansTamil-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansTamil-Bold.ttf"),
    },
    UiScriptFont {
        family: "Noto Telugu",
        regular: include_bytes!("../../../assets/fonts/NotoSansTelugu-Regular.ttf"),
        bold: include_bytes!("../../../assets/fonts/NotoSansTelugu-Bold.ttf"),
    },
    // Subset from Noto Sans CJK KR: Hangul, Jamo, common punctuation and UI ASCII only.
    UiScriptFont {
        family: "Doc4Me Hangul UI",
        regular: include_bytes!("../../../assets/fonts/Doc4MeHangul-Regular.otf"),
        bold: include_bytes!("../../../assets/fonts/Doc4MeHangul-Bold.otf"),
    },
];

/// The interface fonts; see [`install_fonts_with`].
pub fn font_definitions(prefer_hans: bool, system_cjk: bool) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes)));
    };
    // Sarabun (Thai and Latin) is the interface font; Inter and Source Sans 3 draw what it lacks.
    // Its tall ascent leaves room for Thai marks above the line, which would push Latin text
    // below the middle of its row: lift the glyphs a little.
    let sarabun = |fonts: &mut FontDefinitions, name: &str, bytes: &'static [u8]| {
        let tweak = FontTweak { y_offset_factor: SARABUN_Y_OFFSET, ..Default::default() };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_static(bytes).tweak(tweak)));
    };
    sarabun(&mut fonts, "Sarabun", include_bytes!("../../../assets/fonts/Sarabun-Regular.ttf"));
    sarabun(&mut fonts, "SarabunMedium", include_bytes!("../../../assets/fonts/Sarabun-Medium.ttf"));
    sarabun(&mut fonts, "SarabunSemiBold", include_bytes!("../../../assets/fonts/Sarabun-SemiBold.ttf"));
    add(&mut fonts, "Inter", include_bytes!("../../../assets/fonts/Inter-Regular.ttf"));
    add(&mut fonts, "InterMedium", include_bytes!("../../../assets/fonts/Inter-Medium.ttf"));
    add(&mut fonts, "InterSemiBold", include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"));
    add(&mut fonts, "SourceSans", include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf"));
    add(&mut fonts, "Mono", include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"));
    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.splice(0..0, ["Sarabun".to_string(), "Inter".to_string()]);
        prop.push("SourceSans".into());
    }
    if let Some(m) = fonts.families.get_mut(&FontFamily::Monospace) {
        m.insert(0, "Mono".into());
        // Thai in monospaced text (paths, codes) draws from Sarabun rather than as boxes.
        m.push("Sarabun".into());
    }
    let family = |names: [&str; 5]| names.map(String::from).to_vec();
    fonts.families.insert(FontFamily::Name("medium".into()), family(["SarabunMedium", "Sarabun", "InterMedium", "Inter", "SourceSans"]));
    fonts.families.insert(FontFamily::Name("semibold".into()), family(["SarabunSemiBold", "Sarabun", "InterSemiBold", "Inter", "SourceSans"]));
    let add_cjk = |fonts: &mut FontDefinitions, name: String, data: FontData| {
        fonts.font_data.insert(name.clone(), Arc::new(data));
        for fam in [FontFamily::Proportional, FontFamily::Name("medium".into()), FontFamily::Name("semibold".into())] {
            if let Some(v) = fonts.families.get_mut(&fam) {
                v.push(name.clone());
            }
        }
    };
    let cjk = doc4me_fonts::ui_cjk_fonts(prefer_hans);
    for f in &cjk {
        // The same static bytes the document fonts use: one copy in the binary.
        add_cjk(&mut fonts, format!("{} {}", f.family, f.style), FontData::from_static(f.bytes));
    }
    // Noto faces are appended after the established UI and optional CJK fallbacks. This keeps
    // Inter/Sarabun and the language-specific CJK faces first while covering the additional UI
    // scripts on every platform, including wasm. egui shapes
    // these scripts and orders right-to-left text itself.
    for f in UI_SCRIPT_FONTS {
        let regular = format!("{} Regular", f.family);
        let bold = format!("{} Bold", f.family);
        fonts.font_data.insert(regular.clone(), Arc::new(FontData::from_static(f.regular)));
        fonts.font_data.insert(bold.clone(), Arc::new(FontData::from_static(f.bold)));
        if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
            prop.push(regular.clone());
        }
        if let Some(monospace) = fonts.families.get_mut(&FontFamily::Monospace) {
            monospace.push(regular.clone());
        }
        if let Some(fallbacks) = fonts.families.get_mut(&FontFamily::Name("medium".into())) {
            fallbacks.push(regular.clone());
            fallbacks.push(bold.clone());
        }
        if let Some(fallbacks) = fonts.families.get_mut(&FontFamily::Name("semibold".into())) {
            fallbacks.push(bold);
            fallbacks.push(regular);
        }
    }
    // The embedded faces leave interface characters without a glyph (a build without craft-fonts,
    // without its Chinese face, #241, or with faces lacking catalog characters, #486): an
    // installed CJK font after them, so the menus don't show boxes or `?`.
    #[cfg(not(target_arch = "wasm32"))]
    if system_cjk && let Some(f) = system_cjk_font(prefer_hans) {
        let mut data = FontData::from_static(&f.bytes);
        data.index = f.index;
        add_cjk(&mut fonts, format!("system {}", f.family), data);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = system_cjk;
    // Symbols and emoji fall back to egui's defaults (kept in the families).
    fonts
}

/// The installed CJK interface font for a Chinese (`hans`) or other interface, chosen once:
/// `None` when the embedded faces already cover the interface text
/// ([`cjk_font_text`](crate::i18n::Lang::cjk_font_text)). The font is picked for the catalogs'
/// missing characters, or for the language names when only those are missing.
#[cfg(not(target_arch = "wasm32"))]
fn system_cjk_font(hans: bool) -> Option<&'static doc4me_fonts::SystemUiFont> {
    static ZH: std::sync::OnceLock<Option<doc4me_fonts::SystemUiFont>> = std::sync::OnceLock::new();
    static OTHER: std::sync::OnceLock<Option<doc4me_fonts::SystemUiFont>> = std::sync::OnceLock::new();
    (if hans { &ZH } else { &OTHER })
        .get_or_init(|| {
            let embedded = doc4me_fonts::ui_cjk_fonts(hans);
            let (catalogs, names) = crate::i18n::Lang::cjk_font_text(hans);
            let mut needed = doc4me_fonts::ui_uncovered_cjk(&catalogs, &embedded);
            if needed.is_empty() {
                needed = doc4me_fonts::ui_uncovered_cjk(&[&names], &embedded);
                if needed.is_empty() {
                    return None;
                }
            }
            log::debug!("interface: {} CJK characters lack an embedded glyph", needed.len());
            doc4me_fonts::system_cjk_ui_font(hans, &needed)
        })
        .as_ref()
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("medium".into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}
pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

/// A UI type rung: size, weight pairing, and size-specific letter-spacing (large text is
/// tightened, small text opened). Use these instead of raw `regular(size)`/`semibold(size)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypeRung {
    /// Tab strip, title bar, centred window title.
    Chrome,
    /// Ribbon buttons, menus, dialogs.
    Control,
    /// Group labels, status bar, tooltips.
    Caption,
}

impl TypeRung {
    /// Font size in points.
    pub fn size(self) -> f32 {
        match self {
            TypeRung::Chrome => 12.5,
            TypeRung::Control => 11.5,
            TypeRung::Caption => 11.0,
        }
    }
    /// Extra letter-spacing in points (em-relative, so it scales with the size).
    pub fn tracking(self) -> f32 {
        match self {
            TypeRung::Chrome => -0.012 * self.size(),
            TypeRung::Control => 0.0,
            TypeRung::Caption => 0.018 * self.size(),
        }
    }
    /// Line height in points; tighter leading as the text grows.
    pub fn line_height(self) -> f32 {
        match self {
            TypeRung::Chrome => 1.25 * self.size(),
            TypeRung::Control => 1.42 * self.size(),
            TypeRung::Caption => 1.5 * self.size(),
        }
    }

    pub fn regular(self) -> FontId {
        regular(self.size())
    }
    pub fn medium(self) -> FontId {
        medium(self.size())
    }
    pub fn semibold(self) -> FontId {
        semibold(self.size())
    }
}

/// Width in points of one line of `tracking`-spaced text. `layout_no_wrap` ignores
/// letter-spacing, so non-zero tracking goes through an explicit `LayoutJob`.
pub fn text_width(painter: &egui::Painter, text: &str, font: &FontId, tracking: f32, color: Color32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    if tracking.abs() <= 1e-6 {
        return painter.layout_no_wrap(text.to_string(), font.clone(), color).size().x;
    }
    painter.layout_job(tracked_job(text, font, tracking, color)).size().x
}

/// Paint one line of tracked text with the given anchor and return its rect.
pub fn paint_text(painter: &egui::Painter, pos: egui::Pos2, anchor: Align2, text: &str, font: &FontId, tracking: f32, color: Color32) -> Rect {
    if tracking.abs() <= 1e-6 {
        return painter.text(pos, anchor, text.to_string(), font.clone(), color);
    }
    let galley = painter.layout_job(tracked_job(text, font, tracking, color));
    let rect = anchor.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// A single-section, no-wrap `LayoutJob` carrying `tracking` (egui 0.36 has no `default_format`).
fn tracked_job(text: &str, font: &FontId, tracking: f32, color: Color32) -> egui::text::LayoutJob {
    let format = egui::text::TextFormat { font_id: font.clone(), extra_letter_spacing: tracking, line_height: None, color, ..Default::default() };
    egui::text::LayoutJob::single_section(text.to_string(), format)
}

/// Apply the interface theme setting to egui. Both palettes go in, our light one as egui's light
/// style and our dark one as its dark style, and egui picks between them each frame: `System`
/// leaves egui's theme preference on `System`, so it follows the OS appearance it reports (light
/// when the OS reports none, like [`Appearance::is_dark`]) and the native window keeps its own
/// appearance; a manual Light or Dark pins egui (and the window decorations) to that theme.
/// Setting a concrete theme for `System` would pin the native window too, and macOS then stops
/// reporting appearance changes (#311).
pub fn apply(ctx: &egui::Context, appearance: Appearance) {
    ctx.set_visuals_of(egui::Theme::Light, visuals(&Tokens::light()));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(&Tokens::dark()));
    ctx.all_styles_mut(|s| {
        s.spacing.item_spacing = egui::vec2(6.0, 4.0);
        s.spacing.button_padding = egui::vec2(8.0, 3.0);
        s.spacing.interact_size = egui::vec2(24.0, 22.0);
        s.spacing.menu_margin = egui::Margin::same(6);
        s.text_styles.insert(egui::TextStyle::Body, regular(12.5));
        s.text_styles.insert(egui::TextStyle::Button, regular(12.5));
        s.text_styles.insert(egui::TextStyle::Small, regular(10.5));
        s.text_styles.insert(egui::TextStyle::Heading, semibold(17.0));
        s.interaction.tooltip_delay = 0.45;
    });
    ctx.options_mut(|o| {
        o.fallback_theme = egui::Theme::Light;
        o.theme_preference = appearance.preference();
    });
}

/// Turn egui's own animations on or off: hover and press fades, menus, tooltips and windows fading
/// in, sections sliding open, and the glide when a scroll area brings the caret or a list item
/// into view. Off, each of them happens at once.
pub fn apply_animations(ctx: &egui::Context, on: bool) {
    let defaults = egui::Style::default();
    ctx.all_styles_mut(|s| {
        s.animation_time = if on { defaults.animation_time } else { 0.0 };
        s.scroll_animation = if on { defaults.scroll_animation } else { egui::style::ScrollAnimation::none() };
    });
}

/// egui's visuals for one of our palettes.
fn visuals(t: &Tokens) -> Visuals {
    let mut v = if t.dark { Visuals::dark() } else { Visuals::light() };
    // egui thickens light text on a dark background, which looks semi-bold beside other
    // programs' text on Linux and the BSDs; a lighter boost there.
    if t.dark && cfg!(all(unix, not(target_os = "macos"))) {
        v.text_options.color_transfer_function = egui::epaint::FontColorTransferFunction::Gamma(0.8);
    }
    v.panel_fill = t.ribbon;
    v.window_fill = t.menu;
    v.extreme_bg_color = t.input;
    v.faint_bg_color = t.panel;
    v.window_stroke = Stroke::new(1.0, t.border_strong);
    v.window_corner_radius = CornerRadius::same(8);
    v.menu_corner_radius = CornerRadius::same(6);
    v.selection.bg_fill = t.selection;
    v.selection.stroke = Stroke::new(1.0, t.accent);
    v.hyperlink_color = t.accent_text;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.inactive.bg_fill = t.input;
    v.widgets.inactive.weak_bg_fill = t.input;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, t.input_border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.inactive.corner_radius = CornerRadius::same(4);
    v.widgets.hovered.bg_fill = t.hover;
    v.widgets.hovered.weak_bg_fill = t.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, t.border_strong);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.hovered.corner_radius = CornerRadius::same(4);
    v.widgets.active.bg_fill = t.pressed;
    v.widgets.active.weak_bg_fill = t.pressed;
    v.widgets.active.fg_stroke = Stroke::new(1.0, t.text);
    v.widgets.active.corner_radius = CornerRadius::same(4);
    v.widgets.open.bg_fill = t.pressed;
    v.widgets.open.weak_bg_fill = t.pressed;
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if t.dark { 120 } else { 40 }) };
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if t.dark { 140 } else { 50 }) };
    v
}

pub fn c32(c: doc4me_doc::Rgb) -> Color32 {
    Color32::from_rgb(c.0, c.1, c.2)
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    /// WCAG contrast ratio between two opaque colours.
    pub(super) fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
        let lum = |c: egui::Color32| {
            let ch = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        };
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    /// #655: text and knobs on filled accent controls (Share, avatar, AutoSave, keytips) reach 4.5:1
    /// on the accent and on its hover shade, in both themes.
    #[test]
    fn on_accent_reads_on_the_accent() {
        for t in [super::Tokens::light(), super::Tokens::dark()] {
            for (name, bg) in [("accent", t.accent), ("hover", t.accent_text)] {
                let r = contrast(t.on_accent, bg);
                assert!(r >= 4.5, "dark={}: on_accent on {name} is {r:.2}:1", t.dark);
            }
        }
    }

    /// Everything written on a comment's or a change's card reads on it in both themes, and the
    /// authors' colours tell apart on the cards, beside them and, along the text, on the paper.
    #[test]
    fn balloons_read_in_both_themes() {
        for t in [super::Tokens::light(), super::Tokens::dark()] {
            for card in [t.balloon, t.checked] {
                for (what, ink) in [("text", t.text), ("dim text", t.text_dim), ("Resolved", t.resolved_text)] {
                    let r = contrast(ink, card);
                    assert!(r >= 4.5, "dark={}: {what} is {r:.2}:1", t.dark);
                }
            }
            let least = if t.dark { 3.0 } else { 2.2 };
            for (i, c) in t.author_colors.iter().enumerate() {
                for under in [t.balloon, t.checked, t.markup_area] {
                    let r = contrast(*c, under);
                    assert!(r >= least, "dark={}: author {i} is {r:.2}:1", t.dark);
                }
            }
            assert!(contrast(t.markup_edge, t.markup_area) > 1.1);
        }
        for (i, c) in super::AUTHORS.iter().enumerate() {
            assert!(contrast(*c, egui::Color32::WHITE) >= 2.9, "author {i} on paper");
        }
    }

    /// #657: text field and combo outlines reach 3:1 against the field and everything it sits on.
    #[test]
    fn input_borders_reach_three_to_one() {
        for t in [super::Tokens::light(), super::Tokens::dark()] {
            for (name, bg) in [("input", t.input), ("ribbon", t.ribbon), ("panel", t.panel), ("menu", t.menu), ("title bar", t.title_bar)] {
                let r = contrast(t.input_border, bg);
                assert!(r >= 3.0, "dark={}: input_border on {name} is {r:.2}:1", t.dark);
            }
        }
    }

    /// #1148: on both rulers the text area is lighter than the margins in both themes, as in the
    /// light theme, and the numbers drawn on it still reach 4.5:1.
    #[test]
    fn ruler_text_area_is_lighter_than_its_margins() {
        let lum = |c: egui::Color32| contrast(c, egui::Color32::BLACK);
        for t in [super::Tokens::light(), super::Tokens::dark()] {
            assert!(lum(t.ruler) > lum(t.ruler_margin), "dark={}: ruler text area is darker than its margins", t.dark);
            let r = contrast(t.ruler_tick, t.ruler);
            assert!(r >= 4.5, "dark={}: ruler numbers on the text area are {r:.2}:1", t.dark);
        }
    }

    /// #565: the composition of an input method (Bangla through ibus) drew as boxes because only the
    /// interface fonts were used. Faces found for the uncovered characters are added as fallbacks,
    /// once, and not for characters the interface fonts draw.
    #[test]
    fn preedit_gets_document_fallback_faces() {
        let face = doc4me_fonts::FontDb::global().face("Source Sans 3", "Regular");
        let lookup = |_: char| Some(face.clone());
        let bangla = "\u{0986}\u{09AE}\u{09BF}";
        let got = super::faces_for_preedit(bangla, &[], |_| false, lookup);
        assert_eq!(got.len(), 1, "one face, not one per character");
        assert!(super::faces_for_preedit(bangla, &got, |_| false, lookup).is_empty(), "already added");
        assert!(super::faces_for_preedit(bangla, &[], |_| true, lookup).is_empty(), "the interface fonts draw it");
        assert!(super::faces_for_preedit("abc", &[], |_| false, lookup).is_empty(), "ASCII never needs one");
        let mut defs = super::font_definitions(false, false);
        let before = defs.font_data.len();
        super::add_fallback_faces(&mut defs, &got);
        assert_eq!(defs.font_data.len(), before + 1);
        assert!(defs.families[&egui::FontFamily::Proportional].last().is_some_and(|n| n.starts_with("fallback ")));
    }

    /// Non-Latin UI scripts use bundled fallback faces in every interface weight. Arabic and
    /// Hebrew are glyph-covered here, while mixed-direction UI remains blocked on epaint bidi.
    #[test]
    fn bundled_ui_script_fonts_cover_catalog_letters_in_all_weights() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::font_definitions(false, false));
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();

        let samples = [
            ("Armenian", "Noto Armenian", "Հայերեն"),
            ("Assamese/Bengali", "Noto Bengali", "অসমীয়া ৰৱ বাংলা"),
            ("Georgian", "Noto Georgian", "ქართული"),
            ("Gujarati", "Noto Gujarati", "ગુજરાતી"),
            ("Devanagari", "Noto Devanagari", "हिन्दी मराठी नेपाली कोंकणी"),
            ("Kannada", "Noto Kannada", "ಕನ್ನಡ"),
            ("Malayalam", "Noto Malayalam", "മലയാളം"),
            ("Odia", "Noto Oriya", "ଓଡ଼ିଆ"),
            ("Gurmukhi", "Noto Gurmukhi", "ਪੰਜਾਬੀ"),
            ("Sinhala", "Noto Sinhala", "සිංහල"),
            ("Tamil", "Noto Tamil", "தமிழ்"),
            ("Telugu", "Noto Telugu", "తెలుగు"),
            ("Arabic", "Noto Arabic", "فارسی اردو پښتو"),
            ("Hebrew", "Noto Hebrew", "עברית"),
            ("Korean", "Doc4Me Hangul UI", "한국어"),
        ];

        // Check each regular and bold asset directly as well as through the production fallback
        // chain, so a missing face cannot be hidden by the other weight of the same script.
        for (script, family, text) in samples {
            let Some(face) = super::UI_SCRIPT_FONTS.iter().find(|font| font.family == family) else {
                panic!("no bundled font family for {script}");
            };
            for (weight, bytes) in [("Regular", face.regular), ("Bold", face.bold)] {
                let alias = format!("probe {family} {weight}");
                let mut face_defs = egui::FontDefinitions::default();
                face_defs.font_data.insert(alias.clone(), std::sync::Arc::new(egui::FontData::from_static(bytes)));
                // Put exactly this face in the proportional family. This checks its own
                // charmap and avoids another fallback face hiding a missing code point.
                face_defs.families.insert(egui::FontFamily::Proportional, vec![alias.clone()]);
                let face_ctx = egui::Context::default();
                face_ctx.set_fonts(face_defs);
                face_ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
                let missing = face_ctx.fonts_mut(|fonts| {
                    let font = egui::FontId::proportional(13.0);
                    text.chars().filter(|c| !c.is_whitespace() && !fonts.has_glyph(&font, *c)).collect::<Vec<_>>()
                });
                assert!(missing.is_empty(), "{script} face {family} {weight} lacks {missing:?}");
            }
        }

        let weights = [super::regular(13.0), super::medium(13.0), super::semibold(13.0), egui::FontId::monospace(13.0)];
        for (script, _family, text) in samples {
            for font in &weights {
                let expected = format!("{_family} ");
                let missing: Vec<char> = ctx.fonts_mut(|fonts| {
                    let chain = fonts.definitions().families.get(&font.family).cloned().unwrap_or_default();
                    assert!(chain.iter().any(|name| name.starts_with(&expected)), "{script}: {_family} is not in {font:?}");
                    text.chars().filter(|c| !c.is_whitespace() && !fonts.has_glyph(font, *c)).collect()
                });
                assert!(missing.is_empty(), "{script}, {font:?} lacks {missing:?}");
            }
        }
    }

    /// #656: dialog primary buttons, the table eraser and the Navigation search highlight take
    /// their colours from the theme, not fixed light-theme values.
    #[test]
    fn interface_colours_come_from_the_theme() {
        let banned = ["fill(crate::theme::APP_COLOR)", "0x58, 0x65, 0xF2", "0x47, 0x52, 0xC4", "0xFF, 0xF1, 0x76", "0xD1, 0x3B, 0x3B"];
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if !name.ends_with(".rs") || name == "theme.rs" || name == "icons.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for b in banned {
                assert!(!src.contains(b), "{name} hard-codes {b}; use theme::Tokens");
            }
        }
    }

    /// Symbols written as text in the interface code must exist in the interface fonts (Inter and
    /// egui's emoji fallbacks); a missing glyph draws as an empty box, as the panes' "✕" close
    /// button once did. Letters are the catalogs' business (see the i18n font tests).
    #[test]
    fn interface_symbols_have_glyphs() {
        let ctx = egui::Context::default();
        ctx.set_fonts(super::font_definitions(false, false));
        ctx.run_ui(egui::RawInput::default(), |_| {}).drop_without_applying_deltas();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut symbols = BTreeSet::new();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "rs") {
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap();
            // Characters inside string literals, line by line (good enough for this code base).
            for line in code.lines().filter(|l| !l.trim_start().starts_with("//")) {
                for (i, part) in line.split('"').enumerate() {
                    if i % 2 == 1 {
                        symbols.extend(
                            part.chars()
                                .filter(|c| !c.is_ascii() && !c.is_alphabetic() && !c.is_whitespace())
                                .map(|c| (c, path.file_name().unwrap().to_string_lossy().to_string())),
                        );
                    }
                }
            }
        }
        // Equation gallery templates are UnicodeMath input (`lim┬(n→∞)`, `≜`) that the math
        // renderer draws with document fonts, not interface text.
        // The ➢ bullet is a value for `para.bullets`; its menu tile draws the shape instead.
        let exempt = |c: char, file: &str| match file {
            "equation_tab.rs" => matches!(c, '≜' | '┬'),
            "ribbon.rs" => c == '➢',
            _ => false,
        };
        symbols.retain(|(c, file)| !exempt(*c, file));
        let font = super::regular(12.5);
        let missing: Vec<String> = ctx.fonts_mut(|f| {
            symbols.iter().filter(|(c, _)| !f.has_glyph(&font, *c)).map(|(c, file)| format!("{c} U+{:04X} in {file}", *c as u32)).collect()
        });
        assert!(missing.is_empty(), "symbols without a glyph: {missing:#?}");
    }
}
