//! `w:rPr`, `w:pPr`, table/row/cell and section property readers.

use std::collections::HashMap;

use doc4me_doc::para::cap_alt;
use doc4me_doc::props::{
    Align, Border, BorderStyle, Borders, CellProps, CharProps, HeightRule, Highlight, LineSpacing, NumRef, ParaProps, Rgb, RowProps, TabAlign,
    TabLeader, TabStop, TableFloat, TableLook, TableProps, TextAlignment, TextColor, TextDirection, ThemeFont, Underline, VAlign, VMerge, VertAlign,
};
use doc4me_doc::section::{
    ChapterSep, Columns, DocGrid, DocGridType, LineNumberRestart, LineNumbering, MAX_CHAR_SPACE, MAX_GRID_PITCH, NotePos, NoteProps, NoteRestart,
    NumFormat, SectionProps, SectionStart,
};

use super::drawing_color::adjust_lum;
use crate::units::{int, measure, on_off, tw, tw_i16, tw_u16, u32_of};
use crate::xml::El;

/// Context for property reading: theme fonts and colours, and style id aliases.
#[derive(Default)]
pub struct PropCtx {
    pub major_font: String,
    pub minor_font: String,
    /// The theme's fonts for complex-script (`majorBidi`, `minorBidi`) and East Asian
    /// (`majorEastAsia`, `minorEastAsia`) text: its `a:cs` / `a:ea` typeface, else its font for the
    /// script of the document's theme language (`w:themeFontLang`); empty when neither is given.
    pub major_bidi: String,
    pub minor_bidi: String,
    pub major_ea: String,
    pub minor_ea: String,
    /// The theme's major and minor font sets as read, until the theme language picks from them.
    pub theme_sets: [ThemeFontSet; 2],
    /// The theme's colour scheme (dk1, lt1, dk2, lt2, accent1..6, hlink, folHlink); empty when the
    /// package has none, and then `w:themeColor` falls back to the fixed colour.
    pub theme_colors: Vec<Rgb>,
    /// `w:clrSchemeMapping`: the scheme slot each of text1, background1, text2, background2,
    /// accent1..6, hyperlink and followedHyperlink uses. `None` = the default (same order).
    pub color_map: Option<[usize; 12]>,
    /// Style id renames (e.g. a localized default paragraph style id → `Normal`).
    pub alias: HashMap<String, String>,
    /// The theme's colours (for WordArt effects in theme colours).
    pub theme: Vec<Rgb>,
}

/// A `w:numPr` that gives a level (`w:ilvl`) and no list (`w:numId`): the list is the one the
/// paragraph's style chain uses (ECMA-376 §17.3.1.19). A placeholder while reading, never left in
/// a document (`resolve_list_levels`).
pub(crate) const LEVEL_ONLY: u32 = u32::MAX;

/// The list a level-only `numPr` refers to: the nearest numbering in style `style`'s based-on chain
/// (its own included) that names a list. `None` when no style in the chain has one.
pub(crate) fn chain_list(sheet: &doc4me_doc::styles::StyleSheet, style: &str) -> Option<u32> {
    sheet.chain(style).iter().rev().filter_map(|s| s.para.numbering).map(|n| n.num).find(|n| *n != LEVEL_ONLY)
}

/// Resolve level-only numbering in `p` against its style chain (`style` when it has none).
pub(crate) fn resolve_level_only(sheet: &doc4me_doc::styles::StyleSheet, p: &mut ParaProps, style: &str) {
    if let Some(n) = p.numbering.as_mut().filter(|n| n.num == LEVEL_ONLY) {
        match chain_list(sheet, p.style.as_deref().unwrap_or(style)) {
            Some(num) => n.num = num,
            None => p.numbering = None,
        }
    }
}

/// A `w:rFonts` value as the document keeps it: `None` when it names no family, else its leading
/// families up to [`MAX_FONT_NAME`] bytes, cut at a `;` so no name is split. A LibreOffice file
/// names its Latin font as a semicolon-separated fallback list, and a real list names a few
/// families; a longer value is corrupt or hostile, and every piece of text drawn in it would pay
/// for its whole length as the list is classified and resolved. Keeping the leading families keeps
/// the family such a list picks, and the rest of the value is dropped like `w:cs`/`w:eastAsia`
/// drop an over-long name.
fn bounded_font_list(v: &str) -> Option<String> {
    if v.len() <= MAX_FONT_NAME {
        return (!v.is_empty()).then(|| v.to_string());
    }
    let mut end = 0usize;
    for part in v.split_inclusive(';') {
        let next = end + part.len();
        if next > MAX_FONT_NAME {
            break;
        }
        end = next;
    }
    let kept = v.get(..end)?.trim_end_matches(';');
    (!kept.is_empty()).then(|| kept.to_string())
}

/// Longest font name (or list of them) kept, bytes.
const MAX_FONT_NAME: usize = 256;

/// A theme font set (`a:majorFont` or `a:minorFont`): its complex-script and East Asian
/// typefaces and its per-script fonts (`a:font script="Arab" typeface="Times New Roman"`).
#[derive(Default, Clone, Debug)]
pub struct ThemeFontSet {
    pub cs: String,
    pub ea: String,
    pub scripts: Vec<(String, String)>,
}

impl ThemeFontSet {
    /// These fonts as [`crate::package::THEME_FONTS`] keeps them, `key` being `major` or `minor`.
    pub fn lines(&self, key: &str) -> String {
        let clean = |v: &str| !v.is_empty() && !v.contains(['\t', '\n', '\r']);
        let faces = [("face", "ea", self.ea.as_str()), ("face", "cs", self.cs.as_str())];
        let scripts = self.scripts.iter().map(|(s, f)| ("script", s.as_str(), f.as_str()));
        let kept = faces.into_iter().chain(scripts).filter(|(_, which, face)| clean(which) && clean(face));
        kept.map(|(kind, which, face)| format!("{key}\t{kind}\t{which}\t{face}\n")).collect()
    }

    /// `direct` when the theme gives one, else the font for `script`, else nothing.
    fn pick(&self, direct: &str, script: Option<&str>) -> String {
        if !direct.is_empty() {
            return direct.to_string();
        }
        script.and_then(|s| self.scripts.iter().find(|(k, _)| k == s)).map(|(_, f)| f.clone()).unwrap_or_default()
    }
}

/// The script a language tag is written in, as a theme's `a:font script` names it (ISO 15924, and
/// Office's own `Uigh` for Uyghur and `Viet` for Vietnamese): an explicit script subtag
/// (`ku-Arab`), else the language's usual script. Languages not listed are taken as Latin.
fn lang_script(tag: &str) -> &'static str {
    const SCRIPTS: &[&str] = &[
        "Arab", "Armn", "Beng", "Cans", "Cher", "Cyrl", "Deva", "Ethi", "Geor", "Grek", "Gujr", "Guru", "Hang", "Hans", "Hant", "Hebr", "Jpan",
        "Khmr", "Knda", "Laoo", "Latn", "Mlym", "Mong", "Mymr", "Orya", "Sinh", "Syrc", "Taml", "Telu", "Tfng", "Thaa", "Thai", "Tibt", "Uigh",
        "Viet", "Yiii",
    ];
    let mut parts = tag.trim().split(['-', '_']).filter(|p| !p.is_empty());
    let lang = parts.next().unwrap_or_default().to_ascii_lowercase();
    let rest: Vec<&str> = parts.take(8).collect();
    if let Some(s) = rest.iter().find_map(|p| SCRIPTS.iter().find(|s| s.eq_ignore_ascii_case(p))) {
        return s;
    }
    match lang.as_str() {
        "ar" | "fa" | "ur" | "ps" | "sd" | "ckb" | "prs" => "Arab",
        "ug" => "Uigh",
        "vi" => "Viet",
        "he" | "yi" => "Hebr",
        "syr" => "Syrc",
        "dv" => "Thaa",
        "th" => "Thai",
        "hi" | "mr" | "ne" | "sa" | "kok" => "Deva",
        "bn" | "as" => "Beng",
        // Measured in Word: Punjabi takes the Arabic-script font in Pakistan, Gurmukhi elsewhere.
        "pa" if rest.iter().any(|p| p.eq_ignore_ascii_case("pk")) => "Arab",
        "pa" => "Guru",
        "gu" => "Gujr",
        "or" => "Orya",
        "ta" => "Taml",
        "te" => "Telu",
        "kn" => "Knda",
        "ml" => "Mlym",
        "si" => "Sinh",
        "lo" => "Laoo",
        "km" => "Khmr",
        "bo" => "Tibt",
        "my" => "Mymr",
        "am" | "ti" => "Ethi",
        "chr" => "Cher",
        "iu" => "Cans",
        "ii" => "Yiii",
        "ka" => "Geor",
        "hy" => "Armn",
        "el" => "Grek",
        "ja" => "Jpan",
        "ko" => "Hang",
        "zh" if rest.iter().any(|p| ["tw", "hk", "mo"].iter().any(|r| r.eq_ignore_ascii_case(p))) => "Hant",
        "zh" => "Hans",
        _ => "Latn",
    }
}

/// [`lang_script`], `None` for Latin.
fn script_for_language(lang: &str) -> Option<&'static str> {
    Some(lang_script(lang)).filter(|s| *s != "Latn")
}

impl PropCtx {
    pub fn style_id(&self, id: &str) -> String {
        self.alias.get(id).cloned().unwrap_or_else(|| id.to_string())
    }

    /// The font a theme font name stands for (ECMA-376 §17.18.96 ST_Theme): `majorAscii` and
    /// `majorHAnsi` the theme's major Latin font, `majorBidi` its complex-script font and
    /// `majorEastAsia` its East Asian font (minor likewise). A complex-script or East Asian theme
    /// font the theme doesn't give falls back: East Asian on the Latin one, complex-script on Times
    /// New Roman, as Word does.
    fn theme_font(&self, t: &str) -> Option<String> {
        let major = t.starts_with("major");
        let latin = if major { &self.major_font } else { &self.minor_font };
        let script = match t {
            "majorBidi" => &self.major_bidi,
            "minorBidi" => &self.minor_bidi,
            "majorEastAsia" => &self.major_ea,
            "minorEastAsia" => &self.minor_ea,
            _ => latin,
        };
        if script.is_empty() && t.ends_with("Bidi") {
            return Some(doc4me_doc::props::BIDI_THEME_FALLBACK_FONT.to_string());
        }
        let f = if script.is_empty() { latin } else { script };
        (!f.is_empty()).then(|| f.clone())
    }

    /// Pick the complex-script and East Asian theme fonts for the theme languages `bidi` and
    /// `east_asia` (`w:themeFontLang`'s `w:bidi` and `w:eastAsia`, BCP 47).
    pub fn apply_theme_languages(&mut self, bidi: Option<&str>, east_asia: Option<&str>) {
        let [major, minor] = &self.theme_sets;
        // Measured in Word: with no bidi language the slot is Times New Roman whatever the theme
        // says; else the theme's font for the language's script (its Latin font for a Latin one),
        // else its `a:cs`.
        let of = |set: &ThemeFontSet, latin: &str| {
            let Some(lang) = bidi else { return String::new() };
            let named = match script_for_language(lang) {
                Some(s) => set.scripts.iter().find(|(k, _)| k == s).map(|(_, f)| f.clone()).unwrap_or_default(),
                None => latin.to_string(),
            };
            if named.is_empty() { set.cs.clone() } else { named }
        };
        self.major_bidi = of(major, &self.major_font);
        self.minor_bidi = of(minor, &self.minor_font);
        self.major_ea = major.pick(&major.ea, east_asia.and_then(script_for_language));
        self.minor_ea = minor.pick(&minor.ea, east_asia.and_then(script_for_language));
    }

    /// The fonts `majorEastAsia`, `minorEastAsia`, `majorBidi` and `minorBidi` stand for.
    pub fn script_fonts(&self) -> doc4me_doc::props::ThemeScriptFonts {
        doc4me_doc::props::ThemeScriptFonts {
            major_ea: self.major_ea.clone(),
            minor_ea: self.minor_ea.clone(),
            major_cs: self.major_bidi.clone(),
            minor_cs: self.minor_bidi.clone(),
        }
    }

    /// The font and slot of a complex-script or East Asian theme font attribute of `w:rFonts`. An
    /// East Asian slot the theme gives no font for has none: Word then takes one for the text's
    /// language.
    fn script_theme_font(&self, v: Option<&str>) -> Option<(Option<String>, ThemeFont)> {
        let slot = ThemeFont::from_ooxml(v?)?;
        let font = match slot {
            ThemeFont::MajorEastAsia => Some(self.major_ea.clone()),
            ThemeFont::MinorEastAsia => Some(self.minor_ea.clone()),
            _ => self.theme_font(slot.ooxml()),
        };
        Some((font.filter(|f| !f.is_empty()), slot))
    }

    /// The theme colour `e` names in `attr` (`w:themeColor`, `w:themeFill`), through the colour
    /// scheme mapping, with its `tint` or else its `shade` (hex bytes) applied to the HSL
    /// luminance as Word does: given both, Word applies the tint alone (MS-OI29500 17.3.2.6 b,
    /// 17.4.32 a). When given it supersedes the fixed colour; `None` leaves the fixed one.
    fn theme_color(&self, e: &El, attr: &str, tint: &str, shade: &str) -> Option<Rgb> {
        let logical = |i: usize| self.color_map.and_then(|m| m.get(i).copied()).unwrap_or(i);
        let slot = match e.attr(attr)? {
            "dark1" => 0,
            "light1" => 1,
            "dark2" => 2,
            "light2" => 3,
            "text1" => logical(0),
            "background1" => logical(1),
            "text2" => logical(2),
            "background2" => logical(3),
            "accent1" => logical(4),
            "accent2" => logical(5),
            "accent3" => logical(6),
            "accent4" => logical(7),
            "accent5" => logical(8),
            "accent6" => logical(9),
            "hyperlink" => logical(10),
            "followedHyperlink" => logical(11),
            _ => return None,
        };
        let mut c = *self.theme_colors.get(slot)?;
        let byte = |a: &str| e.attr(a).and_then(|v| u8::from_str_radix(v.trim(), 16).ok()).map(|v| f64::from(v) / 255.0);
        if let Some(t) = byte(tint) {
            c = adjust_lum(c, |l| l * t + (1.0 - t));
        } else if let Some(s) = byte(shade) {
            c = adjust_lum(c, |l| l * s);
        }
        Some(c)
    }

    /// `w:shd`: its fill colour (a theme fill first), or a solid pattern's colour.
    pub fn shd_fill(&self, e: &El) -> Option<Rgb> {
        // `nil` counts as no shading, whatever fill it carries (MS-OI29500 17.18.78).
        if e.attr("w:val") == Some("nil") {
            return None;
        }
        if let Some(c) = self.theme_color(e, "w:themeFill", "w:themeFillTint", "w:themeFillShade") {
            return Some(c);
        }
        // A solid pattern without a fill is painted in its pattern colour, a theme one first.
        if e.attr("w:val") == Some("solid")
            && e.attr("w:fill").and_then(Rgb::parse).is_none()
            && let Some(c) = self.theme_color(e, "w:themeColor", "w:themeTint", "w:themeShade")
        {
            return Some(c);
        }
        shd_fill(e)
    }

    pub fn rpr(&self, e: &El) -> CharProps {
        let mut c = CharProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:rStyle" => c.style = k.attr("w:val").filter(|v| !v.is_empty()).map(|v| self.style_id(v)),
                "w:rFonts" => {
                    // A theme font supersedes the fixed font beside it (`w:asciiTheme` over
                    // `w:ascii`, `w:hAnsiTheme` over `w:hAnsi`).
                    let named = |a: &str| k.attr(a).and_then(bounded_font_list);
                    let themed = |a: &str| k.attr(a).and_then(|t| self.theme_font(t));
                    c.font =
                        themed("w:asciiTheme").or_else(|| named("w:ascii")).or_else(|| themed("w:hAnsiTheme")).or_else(|| named("w:hAnsi")).or_else(
                            || {
                                // `w:cs` names the font for complex scripts; it stands in for the Latin font
                                // only when the run is hinted as that script. Otherwise the Latin font is
                                // inherited (a Normal style with only `w:eastAsia`/`w:cs` keeps the
                                // `docDefaults` font, as in Word). An East Asian hint doesn't change the
                                // Latin font: Word sets only the characters both fonts hold in the East
                                // Asian one (`hint_ea` below): zenodo-108's "exactly zero, the ±0.0000",
                                // hinted East Asian with 宋体, is Times New Roman but for the ±.
                                match k.attr("w:hint") {
                                    Some("cs") => k.attr("w:cs"),
                                    _ => None,
                                }
                                .and_then(bounded_font_list)
                            },
                        );
                    // The Latin slots are kept while `font` came from them, for the save.
                    if c.font.is_some() {
                        let slot = |a: &str| k.attr(a).and_then(ThemeFont::from_ooxml);
                        (c.font_ascii_theme, c.font_hansi_theme) = (slot("w:asciiTheme"), slot("w:hAnsiTheme"));
                    }
                    // The complex-script font (Thai, Persian, Arabic, Hebrew text) and the East Asian
                    // one (Chinese, Japanese, Korean text): a theme font over the named one, as for
                    // the Latin font.
                    let plain = |a: &str| k.attr(a).filter(|f| !f.is_empty() && f.len() < 256).map(str::to_string);
                    c.font_cs = plain("w:cs");
                    if let Some((Some(f), slot)) = self.script_theme_font(k.attr("w:cstheme")) {
                        (c.font_cs, c.font_cs_theme) = (Some(f), Some(slot));
                    }
                    c.font_ea = plain("w:eastAsia");
                    if let Some((f, slot)) = self.script_theme_font(k.attr("w:eastAsiaTheme")) {
                        (c.font_ea, c.font_ea_theme) = (f, Some(slot));
                    }
                    if let Some(h) = k.attr("w:hint") {
                        c.hint_ea = Some(h == "eastAsia");
                    }
                }
                "w:b" => c.bold = Some(on_off(k)),
                "w:bCs" => c.bold_cs = Some(on_off(k)),
                "w:i" => c.italic = Some(on_off(k)),
                "w:iCs" => c.italic_cs = Some(on_off(k)),
                "w:cs" => c.cs = Some(on_off(k)),
                "w:caps" => c.caps = Some(on_off(k)),
                "w:smallCaps" => c.small_caps = Some(on_off(k)),
                "w:strike" => c.strike = Some(on_off(k)),
                "w:dstrike" => c.double_strike = Some(on_off(k)),
                "w:outline" => c.outline = Some(on_off(k)),
                "w:shadow" => c.shadow = Some(on_off(k)),
                "w:emboss" => c.emboss = Some(on_off(k)),
                "w:em" => c.emphasis = k.attr("w:val").map(doc4me_doc::props::EmphasisMark::from_ooxml),
                "w:imprint" => c.engrave = Some(on_off(k)),
                "w:noProof" => c.no_proof = Some(on_off(k)),
                "w:vanish" => c.hidden = Some(on_off(k)),
                "w:webHidden" => c.web_hidden = Some(on_off(k)),
                "w:snapToGrid" => c.snap_to_grid = Some(on_off(k)),
                "w:rtl" => c.rtl = Some(on_off(k)),
                "w:color" => {
                    c.color = match (self.theme_color(k, "w:themeColor", "w:themeTint", "w:themeShade"), k.attr("w:val")) {
                        (Some(t), _) => Some(TextColor::Rgb(t)),
                        (None, Some(v)) if v.eq_ignore_ascii_case("auto") => Some(TextColor::Auto),
                        (None, Some(v)) => Rgb::parse(v).map(TextColor::Rgb),
                        (None, None) => None,
                    }
                }
                "w:spacing" => c.spacing = tw(k, "w:val").map(|v| v.clamp(-1584.0, 1584.0)),
                "w:w" => c.scale = k.attr("w:val").and_then(|v| measure(v.trim_end_matches('%'), 1.0)).map(|v| v.clamp(1.0, 600.0)),
                "w:kern" => c.kern = k.attr("w:val").and_then(|v| measure(v, 2.0)).map(|v| v.clamp(0.0, 1638.0)),
                "w:position" => c.position = k.attr("w:val").and_then(|v| measure(v, 2.0)).map(|v| v.clamp(-1584.0, 1584.0)),
                "w:sz" => c.size = k.attr("w:val").and_then(|v| measure(v, 2.0)).filter(|v| *v > 0.0).map(|v| v.clamp(1.0, 1638.0)),
                "w:szCs" => c.size_cs = k.attr("w:val").and_then(|v| measure(v, 2.0)).filter(|v| *v > 0.0).map(|v| v.clamp(1.0, 1638.0)),
                "w:highlight" => c.highlight = k.attr("w:val").map(Highlight::from_ooxml),
                "w:u" => {
                    // w:val has no default in the schema: without it Word draws no underline
                    c.underline = k.attr("w:val").map(Underline::from_ooxml);
                    c.underline_color =
                        self.theme_color(k, "w:themeColor", "w:themeTint", "w:themeShade").or_else(|| k.attr("w:color").and_then(Rgb::parse));
                }
                "w:bdr" => c.border = Some(self.border(k)),
                "w:shd" => c.shading = self.shd_fill(k),
                "w:fitText" => {
                    let id = k.attr("w:id").and_then(|v| v.trim().parse::<u32>().ok());
                    c.fit_text = tw(k, "w:val").and_then(|width| doc4me_doc::props::FitText { width, id }.sanitized());
                }
                "w:eastAsianLayout" => {
                    let on = |a: &str| k.attr(a).is_some_and(|v| matches!(v, "1" | "true" | "on"));
                    let l = doc4me_doc::props::EastAsianLayout {
                        id: k.attr("w:id").and_then(|v| v.trim().parse::<u32>().ok()),
                        combine: on("w:combine"),
                        brackets: k.attr("w:combineBrackets").map_or_else(Default::default, doc4me_doc::props::CombineBrackets::from_ooxml),
                        vert: on("w:vert"),
                        vert_compress: on("w:vertCompress"),
                    };
                    c.east_asian = Some(l);
                }
                "w:vertAlign" => {
                    c.vert_align = k.attr("w:val").map(|v| match v {
                        "superscript" => VertAlign::Superscript,
                        "subscript" => VertAlign::Subscript,
                        _ => VertAlign::Baseline,
                    })
                }
                "w:lang" => {
                    let tag = |a: &str| k.attr(a).map(str::trim).filter(|v| !v.is_empty() && v.len() < 64).map(str::to_string);
                    (c.lang, c.lang_ea, c.lang_bidi) = (tag("w:val"), tag("w:eastAsia"), tag("w:bidi"));
                }
                "w14:ligatures" => c.ligatures = k.attr("w14:val").and_then(doc4me_doc::props::ligatures_value).map(str::to_string),
                n if n.starts_with("w14:") => {
                    let fx = c.text_effects.get_or_insert_with(Default::default);
                    super::wordart::read(k, &self.theme, fx);
                    if fx.is_empty() {
                        c.text_effects = None;
                    }
                }
                _ => {}
            }
        }
        c
    }

    /// `w:pPr` (without `w:sectPr`; `w:rPr` is the paragraph mark, returned separately).
    pub fn ppr(&self, e: &El) -> (ParaProps, CharProps) {
        let mut p = ParaProps::default();
        let mut mark = CharProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:pStyle" => p.style = k.attr("w:val").filter(|v| !v.is_empty()).map(|v| self.style_id(v)),
                "w:keepNext" => p.keep_next = Some(on_off(k)),
                "w:keepLines" => p.keep_lines = Some(on_off(k)),
                "w:pageBreakBefore" => p.page_break_before = Some(on_off(k)),
                "w:widowControl" => p.widow_control = Some(on_off(k)),
                "w:contextualSpacing" => p.contextual_spacing = Some(on_off(k)),
                "w:mirrorIndents" => p.mirror_indents = Some(on_off(k)),
                "w:adjustRightInd" => p.adjust_right_indent = Some(on_off(k)),
                "w:suppressAutoHyphens" => p.suppress_hyphens = Some(on_off(k)),
                "w:suppressLineNumbers" => p.suppress_line_numbers = Some(on_off(k)),
                "w:bidi" => p.bidi = Some(on_off(k)),
                "w:kinsoku" => p.kinsoku = Some(on_off(k)),
                "w:wordWrap" => p.word_wrap = Some(on_off(k)),
                "w:overflowPunct" => p.overflow_punct = Some(on_off(k)),
                "w:topLinePunct" => p.top_line_punct = Some(on_off(k)),
                "w:autoSpaceDE" => p.auto_space_de = Some(on_off(k)),
                "w:autoSpaceDN" => p.auto_space_dn = Some(on_off(k)),
                "w:snapToGrid" => p.snap_to_grid = Some(on_off(k)),
                "w:framePr" => {
                    if matches!(k.attr("w:dropCap"), Some("drop") | Some("margin")) {
                        p.drop_cap = Some(k.attr("w:lines").and_then(u32_of).unwrap_or(3).clamp(1, 10) as u8);
                        p.drop_cap_margin = (k.attr("w:dropCap") == Some("margin")).then_some(true);
                        p.drop_cap_distance = k.attr("w:hSpace").and_then(u32_of).map(|t| doc4me_geom::twips(i64::from(t.min(31_680))));
                    } else {
                        p.frame = Some(frame(k));
                    }
                }
                "w:numPr" => {
                    let num = k.child_val("w:numId").and_then(u32_of);
                    let level = k.child_val("w:ilvl").and_then(u32_of);
                    let at = level.unwrap_or(0).min(8) as u8;
                    match (num, level) {
                        (Some(num), _) => p.numbering = Some(NumRef { num, level: at }),
                        // A level and no list: the style's list, at that level.
                        (None, Some(_)) => p.numbering = Some(NumRef { num: LEVEL_ONLY, level: at }),
                        (None, None) => {}
                    }
                }
                "w:pBdr" => p.borders = Some(self.borders(k)),
                "w:shd" => p.shading = self.shd_fill(k),
                "w:tabs" => {
                    let tabs: Vec<TabStop> = k.children("w:tab").take(64).filter_map(tab_stop).collect();
                    p.tabs = Some(tabs);
                }
                "w:spacing" => {
                    if let Some(v) = tw_u16(k, "w:before") {
                        p.space_before = Some(v.max(0.0));
                    }
                    if let Some(v) = tw_u16(k, "w:after") {
                        p.space_after = Some(v.max(0.0));
                    }
                    // Hundredths of a line; 0 cancels an inherited value.
                    let lines = |a: &str| {
                        k.attr(a).and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite()).map(|v| (v / 100.0).clamp(0.0, 132.0))
                    };
                    p.space_before_lines = lines("w:beforeLines").or(p.space_before_lines);
                    p.space_after_lines = lines("w:afterLines").or(p.space_after_lines);
                    // ST_OnOff attributes: on unless 0 / false / off.
                    let auto = |a: &str| k.attr(a).map(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"));
                    if let Some(on) = auto("w:beforeAutospacing") {
                        p.space_before_auto = Some(on);
                    }
                    if let Some(on) = auto("w:afterAutospacing") {
                        p.space_after_auto = Some(on);
                    }
                    if let Some(line) = k.attr("w:line") {
                        // Word reads the rule case-insensitively (`atleast` is seen in the wild).
                        let rule = k.attr("w:lineRule").unwrap_or("auto").to_ascii_lowercase();
                        p.line_spacing = match rule.as_str() {
                            "exact" => measure(line, 20.0).map(|v| LineSpacing::Exactly(v.abs())),
                            "atleast" => measure(line, 20.0).map(|v| LineSpacing::AtLeast(v.abs())),
                            // 240ths of a line; Strict OOXML writes them as a length too ("13.90pt"
                            // is 278 twips, 1.16 lines).
                            _ => if line.trim_end().ends_with(|c: char| c.is_ascii_alphabetic()) {
                                measure(line, 20.0).map(|pt| pt * 20.0 / 240.0)
                            } else {
                                measure(line, 240.0)
                            }
                            .map(|v| LineSpacing::Multiple(v.abs().clamp(0.06, 132.0))),
                        };
                    }
                }
                "w:ind" => {
                    if let Some(v) = tw_i16(k, "w:left").or_else(|| tw_i16(k, "w:start")) {
                        p.indent_left = Some(v);
                    }
                    if let Some(v) = tw_i16(k, "w:right").or_else(|| tw_i16(k, "w:end")) {
                        p.indent_right = Some(v);
                    }
                    if let Some(v) = tw_i16(k, "w:hanging") {
                        p.indent_first = Some(-v);
                    } else if let Some(v) = tw_i16(k, "w:firstLine") {
                        p.indent_first = Some(v);
                    }
                    // Character units (hundredths of a character), which win when non-zero.
                    let chars = |a: &str| k.attr(a).and_then(int).map(|v| v.clamp(-158_400, 158_400) as f32 / 100.0);
                    if let Some(v) = chars("w:leftChars").or_else(|| chars("w:startChars")) {
                        p.indent_left_chars = Some(v);
                    }
                    if let Some(v) = chars("w:rightChars").or_else(|| chars("w:endChars")) {
                        p.indent_right_chars = Some(v);
                    }
                    match (chars("w:hangingChars"), chars("w:firstLineChars")) {
                        (Some(h), f) if h != 0.0 || f.is_none() => p.indent_first_chars = Some(-h),
                        (_, Some(f)) => p.indent_first_chars = Some(f),
                        _ => {}
                    }
                }
                "w:jc" => p.align = k.attr("w:val").map(align),
                "w:textDirection" => p.text_direction = k.attr("w:val").and_then(doc4me_doc::props::ParagraphTextDirection::from_ooxml),
                "w:textAlignment" => p.text_alignment = k.attr("w:val").and_then(TextAlignment::from_ooxml),
                "w:outlineLvl" => p.outline_level = k.attr("w:val").and_then(u32_of).map(|v| v.min(9) as u8),
                "w:rPr" => mark = self.rpr(k),
                _ => {}
            }
        }
        (p, mark)
    }
}

pub fn align(v: &str) -> Align {
    match v {
        "center" => Align::Center,
        "right" | "end" => Align::Right,
        "both" | "justify" | "lowKashida" | "mediumKashida" | "highKashida" => Align::Justify,
        "distribute" => Align::Distribute,
        "thaiDistribute" => Align::ThaiDistribute,
        _ => Align::Left,
    }
}

fn tab_stop(t: &El) -> Option<TabStop> {
    let pos = tw(t, "w:pos")?;
    let align = match t.attr("w:val").unwrap_or("left") {
        "center" => TabAlign::Center,
        "right" | "end" => TabAlign::Right,
        "decimal" => TabAlign::Decimal,
        "bar" => TabAlign::Bar,
        "clear" => TabAlign::Clear,
        _ => TabAlign::Left,
    };
    Some(TabStop { pos, align, leader: tab_leader(t) })
}

/// `w:leader` of a tab stop or positional tab.
pub(super) fn tab_leader(t: &El) -> TabLeader {
    match t.attr("w:leader").unwrap_or("none") {
        "dot" => TabLeader::Dot,
        "hyphen" => TabLeader::Hyphen,
        "underscore" | "heavy" => TabLeader::Underscore,
        "middleDot" => TabLeader::MiddleDot,
        _ => TabLeader::None,
    }
}

/// `w:shd/@w:fill` (a solid fill colour; `auto` = none), ignoring theme fills ([`PropCtx::shd_fill`]).
fn shd_fill(e: &El) -> Option<Rgb> {
    let fill = e.attr("w:fill").and_then(Rgb::parse);
    if fill.is_some() {
        return fill;
    }
    // A solid pattern uses the pattern colour.
    if e.attr("w:val") == Some("solid") {
        return e.attr("w:color").and_then(Rgb::parse);
    }
    None
}

impl PropCtx {
    pub fn border(&self, e: &El) -> Border {
        let style = BorderStyle::from_ooxml(e.attr("w:val").unwrap_or("single"));
        let width = e.attr("w:sz").and_then(|v| measure(v, 8.0)).unwrap_or(0.5).clamp(0.0, 12.0);
        // A theme colour supersedes the fixed one, as for text.
        let color = self.theme_color(e, "w:themeColor", "w:themeTint", "w:themeShade").or_else(|| e.attr("w:color").and_then(Rgb::parse));
        let space = e.attr("w:space").and_then(|v| measure(v, 1.0)).unwrap_or(0.0).clamp(0.0, 31.0);
        Border { style, width, color, space }
    }

    /// `w:pBdr`, `w:tblBorders`, `w:tcBorders`, `w:pgBorders`.
    pub fn borders(&self, e: &El) -> Borders {
        let mut b = Borders::default();
        for k in e.els() {
            match k.local() {
                "top" => b.top = Some(self.border(k)),
                "left" | "start" => b.left = Some(self.border(k)),
                "bottom" => b.bottom = Some(self.border(k)),
                "right" | "end" => b.right = Some(self.border(k)),
                "between" | "insideH" => b.between = Some(self.border(k)),
                "insideV" => b.inside_v = Some(self.border(k)),
                _ => {}
            }
        }
        b
    }
}

/// Margins element (`w:tblCellMar`, `w:tcMar`) → [top, left, bottom, right].
pub fn margins(e: &El) -> [f32; 4] {
    margins_over(e, [0.0; 4])
}

/// Margins element → [top, left, bottom, right], the sides it leaves out taken from `base`.
pub fn margins_over(e: &El, base: [f32; 4]) -> [f32; 4] {
    let mut m = base;
    for (to, side) in m.iter_mut().zip(margin_sides(e)) {
        *to = side.unwrap_or(*to);
    }
    m
}

/// The sides a margins element sets: top, left, bottom, right.
fn margin_sides(e: &El) -> [Option<f32>; 4] {
    let get = |names: &[&str]| names.iter().find_map(|n| e.child(n)).and_then(|c| tw(c, "w:w")).map(|v| v.clamp(0.0, 1584.0));
    [get(&["w:top"]), get(&["w:left", "w:start"]), get(&["w:bottom"]), get(&["w:right", "w:end"])]
}

impl PropCtx {
    pub fn tblpr(&self, e: &El) -> TableProps {
        let mut t = TableProps::default();
        for k in e.els() {
            match k.name.as_str() {
                "w:tblStyle" => t.style = k.attr("w:val").filter(|v| !v.is_empty()).map(|v| self.style_id(v)),
                "w:tblW" => {
                    let ty = k.attr("w:type").unwrap_or("dxa");
                    let w = k.attr("w:w").unwrap_or("0");
                    match ty {
                        "pct" => {
                            t.width_pct = if let Some(p) = w.strip_suffix('%') { measure(p, 1.0) } else { measure(w, 50.0) }
                                .map(|v| v.clamp(0.0, 1000.0))
                                .filter(|v| *v > 0.0)
                        }
                        "auto" | "nil" => {}
                        _ => t.width = measure(w, 20.0).filter(|v| *v > 0.0),
                    }
                }
                "w:jc" => t.align = k.attr("w:val").map(align),
                "w:tblInd" => t.indent = tw(k, "w:w"),
                // Only a width in twips means anything here (Word writes `dxa`); 31 680 twips
                // (22 in) is Word's own upper limit.
                "w:tblCellSpacing" => {
                    t.cell_spacing = if matches!(k.attr("w:type"), None | Some("dxa")) {
                        tw(k, "w:w").map(|v| v.clamp(0.0, 1584.0)).filter(|v| *v > 0.0)
                    } else {
                        None
                    }
                }
                "w:tblBorders" => t.borders = Some(self.borders(k)),
                "w:shd" => t.shading = self.shd_fill(k),
                "w:tblLayout" => t.fixed = k.attr("w:type") == Some("fixed"),
                "w:bidiVisual" => t.bidi_visual = on_off(k),
                "w:tblCellMar" => t.cell_margins = Some(margins(k)),
                "w:tblLook" => t.look = look(k),
                "w:tblpPr" => t.float = Some(table_float(k)),
                "w:tblOverlap" => {
                    if let Some(f) = t.float.as_mut() {
                        f.overlap = k.attr("w:val") != Some("never");
                    }
                }
                "w:tblCaption" => t.caption = k.attr("w:val").map(cap_alt),
                "w:tblDescription" => t.description = k.attr("w:val").map(cap_alt),
                _ => {}
            }
        }
        t
    }
}

/// `w:tblLook` in either the attribute form or the legacy hex bitmask form.
pub fn look(e: &El) -> TableLook {
    let mut l = TableLook::default();
    if let Some(v) = e.attr("w:val") {
        let bits = u32::from_str_radix(v.trim(), 16).unwrap_or(0x04A0);
        l.header_row = bits & 0x0020 != 0;
        l.total_row = bits & 0x0040 != 0;
        l.first_column = bits & 0x0080 != 0;
        l.last_column = bits & 0x0100 != 0;
        l.banded_rows = bits & 0x0200 == 0;
        l.banded_columns = bits & 0x0400 == 0;
    }
    let b = |name: &str| e.attr(name).map(|v| !matches!(v, "0" | "false" | "off"));
    if let Some(v) = b("w:firstRow") {
        l.header_row = v;
    }
    if let Some(v) = b("w:lastRow") {
        l.total_row = v;
    }
    if let Some(v) = b("w:firstColumn") {
        l.first_column = v;
    }
    if let Some(v) = b("w:lastColumn") {
        l.last_column = v;
    }
    if let Some(v) = b("w:noHBand") {
        l.banded_rows = !v;
    }
    if let Some(v) = b("w:noVBand") {
        l.banded_columns = !v;
    }
    l
}

pub fn trpr(e: &El) -> RowProps {
    let mut r = RowProps::default();
    for k in e.els() {
        match k.name.as_str() {
            "w:trHeight" => {
                r.height = tw(k, "w:val").map(|v| v.abs());
                r.height_rule = match k.attr("w:hRule").map(str::to_ascii_lowercase).as_deref() {
                    Some("exact") => HeightRule::Exact,
                    Some("auto") => HeightRule::Auto,
                    _ => HeightRule::AtLeast,
                };
            }
            "w:tblHeader" => r.header = on_off(k),
            "w:cantSplit" => r.cant_split = on_off(k),
            "w:hidden" => r.hidden = on_off(k),
            "w:gridBefore" => {
                r.grid_before = k.attr("w:val").and_then(int).map(|v| v.clamp(0, doc4me_doc::table::MAX_COLS as i64) as u32).unwrap_or(0)
            }
            "w:gridAfter" => r.grid_after = k.attr("w:val").and_then(int).map(|v| v.clamp(0, doc4me_doc::table::MAX_COLS as i64) as u32).unwrap_or(0),
            "w:wBefore" => r.w_before = omitted_width(k),
            "w:wAfter" => r.w_after = omitted_width(k),
            _ => {}
        }
    }
    r
}

/// `w:wBefore` / `w:wAfter`: points, for a width in twips (a percentage or `auto` leaves the
/// omitted columns to the grid).
fn omitted_width(k: &El) -> Option<f32> {
    match k.attr("w:type") {
        None | Some("dxa") => tw(k, "w:w").filter(|v| v.is_finite() && *v >= 0.0).map(|v| v.min(1584.0)),
        _ => None,
    }
}

/// A cell's `w:vAlign`.
pub fn cell_valign(e: &El) -> Option<VAlign> {
    Some(match e.attr("w:val") {
        Some("center") => VAlign::Center,
        Some("both") => VAlign::Justify,
        Some("bottom") => VAlign::Bottom,
        _ => VAlign::Top,
    })
}

/// `w:tcPr`; returns the props and whether the cell is a legacy `hMerge` continuation.
pub fn tcpr(pc: &PropCtx, e: &El) -> (CellProps, bool) {
    let mut c = CellProps { span: 1, ..Default::default() };
    let mut hcont = false;
    for k in e.els() {
        match k.name.as_str() {
            "w:tcW" => match k.attr("w:type") {
                None | Some("dxa") => c.width = tw(k, "w:w").filter(|v| *v > 0.0),
                Some("pct") => {
                    let w = k.attr("w:w").unwrap_or("0");
                    c.width_pct = if let Some(p) = w.strip_suffix('%') { measure(p, 1.0) } else { measure(w, 50.0) }
                        .map(|v| v.clamp(0.0, 100.0))
                        .filter(|v| *v > 0.0);
                }
                _ => {}
            },
            "w:gridSpan" => c.span = k.attr("w:val").and_then(u32_of).unwrap_or(1).clamp(1, 63),
            "w:hMerge" => hcont = k.attr("w:val") != Some("restart"),
            "w:vMerge" => c.vmerge = if k.attr("w:val") == Some("restart") { VMerge::Restart } else { VMerge::Continue },
            "w:tcBorders" => {
                c.borders = Some(pc.borders(k));
                c.diag_down = k.child("w:tl2br").map(|d| pc.border(d));
                c.diag_up = k.child("w:tr2bl").map(|d| pc.border(d));
            }
            "w:shd" => c.shading = pc.shd_fill(k),
            "w:noWrap" => c.no_wrap = on_off(k),
            "w:hideMark" => c.hide_mark = on_off(k),
            "w:tcMar" => {
                // The sides it leaves out follow the table's margins (govuk-020: `w:tcMar` with only
                // a left margin keeps the 5.4 pt right one in Word's PDF).
                let sides = margin_sides(k);
                c.margins = match sides {
                    [Some(t), Some(l), Some(b), Some(r)] => Some([t, l, b, r]),
                    _ => None,
                };
                c.partial_margins = (c.margins.is_none() && sides.iter().any(Option::is_some)).then_some(sides);
            }
            "w:textDirection" => {
                c.text_direction = TextDirection::from_ooxml(k.attr("w:val").unwrap_or(""));
                c.text_direction_set = k.attr("w:val") == Some("lrTb");
            }
            "w:vAlign" => {
                c.valign = cell_valign(k);
            }
            _ => {}
        }
    }
    (c, hcont)
}

/// A header/footer reference found in a `w:sectPr`: (is_footer, type, relationship id).
pub struct HfRef {
    pub footer: bool,
    pub kind: String,
    pub rid: String,
}

/// `w:sectPr` (header/footer references are returned for the caller to resolve).
pub fn sectpr(pc: &PropCtx, e: &El) -> (SectionProps, Vec<HfRef>) {
    let mut s = SectionProps::default();
    let mut refs = Vec::new();
    for k in e.els() {
        match k.name.as_str() {
            "w:headerReference" | "w:footerReference" => {
                if let Some(rid) = k.attr("r:id") {
                    refs.push(HfRef {
                        footer: k.name == "w:footerReference",
                        kind: k.attr("w:type").unwrap_or("default").to_string(),
                        rid: rid.to_string(),
                    });
                }
            }
            "w:type" => {
                s.start = match k.attr("w:val") {
                    Some("continuous") => SectionStart::Continuous,
                    Some("evenPage") => SectionStart::EvenPage,
                    Some("oddPage") => SectionStart::OddPage,
                    Some("nextColumn") => SectionStart::NextColumn,
                    _ => SectionStart::NextPage,
                }
            }
            "w:pgSz" => {
                if let Some(w) = tw(k, "w:w").filter(|v| *v >= 36.0) {
                    s.page_w = w;
                }
                if let Some(h) = tw(k, "w:h").filter(|v| *v >= 36.0) {
                    s.page_h = h;
                }
                s.landscape = match k.attr("w:orient") {
                    Some("landscape") => true,
                    Some(_) => false,
                    None => s.page_w > s.page_h,
                };
            }
            "w:pgMar" => {
                let m = |n: &str, d: f32| tw(k, n).map(f32::abs).unwrap_or(d).min(s.page_w.max(s.page_h));
                s.margin_top = m("w:top", s.margin_top);
                s.margin_bottom = m("w:bottom", s.margin_bottom);
                s.margin_left = m("w:left", s.margin_left);
                s.margin_right = m("w:right", s.margin_right);
                s.header = m("w:header", s.header);
                s.footer = m("w:footer", s.footer);
                s.gutter = m("w:gutter", s.gutter);
            }
            "w:paperSrc" => {
                let tray = |name| {
                    let value = k.attr(name)?.trim();
                    let digits = value.strip_prefix('+').unwrap_or(value);
                    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                        return None;
                    }
                    u32_of(digits).filter(|v| *v <= u16::MAX as u32).map(|v| v as u16)
                };
                s.paper_src_first = tray("w:first");
                s.paper_src_other = tray("w:other");
            }
            "w:cols" => {
                let mut c = Columns { count: k.attr("w:num").and_then(u32_of).unwrap_or(1).clamp(1, 45), ..Columns::default() };
                if let Some(sp) = tw(k, "w:space") {
                    c.space = sp.max(0.0);
                }
                c.separator = k.attr("w:sep").is_some_and(|v| !matches!(v, "0" | "false" | "off"));
                let equal = k.attr("w:equalWidth").is_none_or(|v| !matches!(v, "0" | "false" | "off"));
                if !equal {
                    c.widths = k
                        .children("w:col")
                        .take(45)
                        .map(|col| (tw(col, "w:w").unwrap_or(0.0).max(0.0), tw(col, "w:space").unwrap_or(0.0).max(0.0)))
                        .collect();
                    if !c.widths.is_empty() {
                        c.count = c.widths.len() as u32;
                    }
                }
                s.columns = c;
            }
            "w:footnotePr" => s.footnote_pr = note_pr(k, true),
            "w:endnotePr" => s.endnote_pr = note_pr(k, true),
            "w:titlePg" => s.title_page = on_off(k),
            "w:formProt" => {
                let protected = on_off(k);
                s.form_prot = Some(protected);
                s.form_unprotected = !protected;
            }
            "w:bidi" => s.rtl = on_off(k),
            "w:textDirection" => {
                s.text_direction = doc4me_doc::props::TextDirection::from_ooxml(k.attr("w:val").unwrap_or(""));
                s.text_direction_set = k.attr("w:val") == Some("lrTb");
            }
            "w:pgNumType" => {
                s.page_num_type_present = true;
                s.page_num_start = k.attr("w:start").and_then(u32_of);
                if let Some(f) = k.attr("w:fmt") {
                    s.page_num_format = NumFormat::from_ooxml(f);
                }
                s.chapter_style = k.attr("w:chapStyle").and_then(u32_of).filter(|v| *v <= u8::MAX as u32).map(|v| v as u8);
                s.chapter_sep = k.attr("w:chapSep").and_then(ChapterSep::from_ooxml);
            }
            "w:lnNumType" => {
                // Word leaves line numbering off unless `w:countBy` gives an interval above 0,
                // whatever `w:start`, `w:distance` and `w:restart` say.
                let Some(count_by) = k.attr("w:countBy").and_then(u32_of).filter(|v| *v > 0) else { continue };
                let mut l = LineNumbering { count_by: count_by.min(100), ..LineNumbering::default() };
                if let Some(v) = k.attr("w:start").and_then(int) {
                    l.start = (v.clamp(0, 32_767) + 1) as u32;
                }
                l.distance = tw(k, "w:distance").unwrap_or(0.0).max(0.0);
                l.restart = match k.attr("w:restart") {
                    Some("newSection") => LineNumberRestart::Section,
                    Some("continuous") => LineNumberRestart::Continuous,
                    _ => LineNumberRestart::Page,
                };
                s.line_numbers = Some(l);
            }
            "w:vAlign" => {
                s.valign = match k.attr("w:val") {
                    Some("center") => VAlign::Center,
                    Some("both") => VAlign::Justify,
                    Some("bottom") => VAlign::Bottom,
                    _ => VAlign::Top,
                }
            }
            "w:noEndnote" => s.no_endnote = Some(on_off(k)),
            "w15:footnoteColumns" => s.footnote_columns = k.attr("w:val").and_then(u32_of).filter(|v| (1..=45).contains(v)),
            "w:pgBorders" => s.page_borders = Some(pc.borders(k)),
            "w:docGrid" => {
                let mut g = DocGrid::default();
                if let Some(t) = k.attr("w:type").and_then(DocGridType::from_ooxml) {
                    g.kind = t;
                }
                if let Some(p) = tw(k, "w:linePitch").filter(|v| v.is_finite() && *v > 0.0) {
                    g.line_pitch = p.min(MAX_GRID_PITCH);
                }
                if let Some(c) = k.attr("w:charSpace").and_then(int) {
                    g.char_space = c.clamp(-(MAX_CHAR_SPACE as i64), MAX_CHAR_SPACE as i64) as i32;
                }
                s.doc_grid = Some(g);
            }
            _ => {}
        }
    }
    (s, refs)
}

/// `w:footnotePr` / `w:endnotePr` (ECMA-376 §17.11): placement, number format (only kept when
/// `fmt`: the document's goes to its own setting), start and restart. A start out of range is
/// clamped; unknown values are left unset.
pub fn note_pr(e: &El, fmt: bool) -> NoteProps {
    NoteProps {
        pos: e.child_val("w:pos").and_then(NotePos::from_ooxml),
        num_fmt: if fmt { e.child_val("w:numFmt").map(NumFormat::from_ooxml) } else { None },
        num_start: e.child_val("w:numStart").and_then(int).map(|v| v.clamp(1, doc4me_doc::section::MAX_NOTE_START as i64) as u32),
        num_restart: e.child_val("w:numRestart").and_then(NoteRestart::from_ooxml),
    }
}

/// `w:framePr` (not a drop cap): a text frame. Omitted anchors are Word's: the column
/// horizontally and the margin vertically (the standard says the page for both, which Word's
/// own Envelope Address style, centred on the page near its bottom margin, shows it doesn't use).
fn frame(e: &El) -> doc4me_doc::props::FrameProps {
    use doc4me_doc::para::{Anchor, FloatAlign};
    use doc4me_doc::props::{FrameProps, FrameWrap, HeightRule};
    let pt = |n: &str| e.attr(n).and_then(|v| measure(v, 20.0)).filter(|v| v.is_finite());
    let size = |n: &str| pt(n).filter(|v| *v > 0.0).map(|v| v.clamp(1.0, 1584.0));
    let h = size("w:h");
    let h_rule = match e.attr("w:hRule") {
        Some("exact") => HeightRule::Exact,
        Some("atLeast") => HeightRule::AtLeast,
        Some("auto") => HeightRule::Auto,
        // A height without a rule is a minimum.
        _ if h.is_some() => HeightRule::AtLeast,
        _ => HeightRule::Auto,
    };
    let y_align = e.attr("w:yAlign");
    // A frame of no width and no height cancels the one a style gives, as Word reads it.
    if pt("w:w") == Some(0.0) && pt("w:h") == Some(0.0) {
        return FrameProps { w: Some(0.0), h: Some(0.0), off: true, ..FrameProps::default() };
    }
    let v_rel = match e.attr("w:vAnchor") {
        Some("page") => Anchor::Page,
        Some("text") => Anchor::Paragraph,
        _ => Anchor::Margin,
    };
    let y = pt("w:y").unwrap_or(0.0).clamp(-1584.0, 1584.0);
    let v_align = y_align.and_then(FloatAlign::from_ooxml);
    // No vertical position, or 0, is where the text is, as in Word, which saves a frame at the
    // page's or margin's very top as 1 twip (see `frame` in the writer).
    let no_place = v_rel != Anchor::Paragraph && v_align.is_none() && y.abs() < 0.01;
    FrameProps {
        w: size("w:w"),
        h,
        h_rule,
        wrap: e.attr("w:wrap").and_then(FrameWrap::from_ooxml).unwrap_or(FrameWrap::Auto),
        h_rel: match e.attr("w:hAnchor") {
            Some("page") => Anchor::Page,
            Some("margin") => Anchor::Margin,
            _ => Anchor::Column,
        },
        v_rel,
        x: pt("w:x").unwrap_or(0.0).clamp(-1584.0, 1584.0),
        y,
        h_align: e.attr("w:xAlign").and_then(FloatAlign::from_ooxml),
        v_align,
        v_inline: y_align == Some("inline") || no_place,
        h_space: pt("w:hSpace").unwrap_or(0.0).clamp(0.0, 1584.0),
        v_space: pt("w:vSpace").unwrap_or(0.0).clamp(0.0, 1584.0),
        anchor_lock: e.attr("w:anchorLock").is_some_and(|v| !matches!(v, "0" | "false" | "off")),
        off: false,
    }
}

/// `w:tblpPr`: a floating table's anchors, offsets or alignments and distances from text.
fn table_float(e: &El) -> TableFloat {
    use doc4me_doc::para::{Anchor, FloatAlign};
    let pt = |n: &str| e.attr(n).and_then(|v| measure(v, 20.0)).map(|v| v.clamp(-31_680.0, 31_680.0)).unwrap_or(0.0);
    let dist = |n: &str| pt(n).clamp(0.0, 1584.0);
    let rel = |n: &str, text: Anchor, default: Anchor| match e.attr(n) {
        Some("page") => Anchor::Page,
        Some("margin") => Anchor::Margin,
        Some("text") => text,
        _ => default,
    };
    let align = |n: &str| e.attr(n).and_then(FloatAlign::from_ooxml);
    TableFloat {
        // Word's defaults are text horizontally and margin vertically (MS-OE376 §2.1.163).
        // An explicit vertical "text" anchor remains relative to the paragraph.
        h_rel: rel("w:horzAnchor", Anchor::Column, Anchor::Column),
        v_rel: rel("w:vertAnchor", Anchor::Paragraph, Anchor::Margin),
        x: pt("w:tblpX"),
        y: pt("w:tblpY"),
        h_align: align("w:tblpXSpec"),
        v_align: align("w:tblpYSpec"),
        dist: [dist("w:leftFromText"), dist("w:topFromText"), dist("w:rightFromText"), dist("w:bottomFromText")],
        overlap: true,
    }
}
