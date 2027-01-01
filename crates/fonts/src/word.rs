//! Word-processor font resolution: map a requested family + bold/italic to an available face,
//! with metric-compatible substitutes for common proprietary document fonts, and Word-style line
//! metrics (Windows ascent/descent, which is what Word uses for single line spacing).

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use skrifa::raw::TableProvider;

use crate::{FaceRef, FontDb};

/// A requested font resolved to a face.
#[derive(Clone, Copy, Debug)]
pub struct Resolved {
    pub face: FaceRef,
    /// The face isn't bold but bold was asked for: embolden when drawing.
    pub synth_bold: bool,
    /// The face isn't italic but italic was asked for: slant when drawing.
    pub synth_italic: bool,
    /// The requested family wasn't available.
    pub substituted: bool,
}

/// [`resolve`] for a line drawn in one face, such as a watermark: when the family lacks one of
/// the letters of `text` (a Latin font asked to draw Thai), the first fallback face that has them
/// all takes its place.
pub fn resolve_for_text(family: &str, text: &str) -> Resolved {
    resolve_weight_for_text(family, text, false)
}

/// [`resolve_for_text`], in the family's bold face when `bold`.
pub fn resolve_weight_for_text(family: &str, text: &str, bold: bool) -> Resolved {
    let own = resolve(family, bold, false);
    let drawn = |c: &char| !c.is_whitespace() && !c.is_control();
    let Some(missing) = text.chars().take(200).filter(drawn).find(|c| !own.face.covers(*c)) else { return own };
    match FontDb::global().fallback_for(missing, own.face.id()) {
        Some(face) if text.chars().take(200).filter(drawn).all(|c| face.covers(c)) => Resolved { face: FaceRef::of(&face), substituted: true, ..own },
        _ => own,
    }
}

/// Families with symbols, in the order they stand in for a symbol font.
pub(crate) const SYMBOL: &[&str] = &["Noto Sans Symbols", "Noto Sans Symbols 2", "Source Sans 3", "Apple Symbols", "Segoe UI Symbol", "DejaVu Sans"];

/// Substitutes to try, in order, for a family that isn't installed. Bundled open fonts come before
/// proprietary system fonts, so the same document gets the same freely licensed face on Windows
/// and Linux. Intos ↔ Aptos, Carlito ↔ Calibri, Caladea ↔ Cambria, Arimo ↔ Arial, and Tinos ↔
/// Times New Roman preserve the common Office metrics.
fn substitutes(family: &str) -> &'static [&'static str] {
    // An unknown sans or serif family is set in the platform's own (Arial and Times New Roman on
    // Windows, Helvetica Neue on a Mac), as Word sets it (zenodo-114: Garamond in Times
    // New Roman). Narrow families have a separate condensed open substitute below.
    // Carlito and Caladea, bundled on the desktop
    // since 1.1.3, come after them, so they stand in only where neither is installed (Linux), as
    // before they were bundled.
    const SANS: &[&str] = &["Helvetica Neue", "Arial", "Carlito", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];
    const SERIF: &[&str] = &["Times New Roman", "Caladea", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    // Calibri and Cambria themselves: their metric-compatible stand-ins first, wherever.
    const CALIBRI: &[&str] = &["Carlito", "Helvetica Neue", "Arial", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];
    const CAMBRIA: &[&str] = &["Caladea", "Times New Roman", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    const MONO: &[&str] = &["Cousine", "JetBrains Mono", "Courier New", "Liberation Mono", "Menlo", "Consolas", "DejaVu Sans Mono"];
    // Arial itself first: Helvetica and Arial Nova asked for on Windows, where Arial is installed
    // and they aren't, are set in Arial (Arial was drawn to Helvetica's widths), as Word does;
    // without it they fell through to Source Sans 3, a wider face (corpus govuk-052, zenodo-068).
    const GOTHAM: &[&str] = &["Montserrat", "Arimo", "Liberation Sans", "Source Sans 3"];
    const NARROW: &[&str] = &["Roboto", "Arimo", "Liberation Sans", "Source Sans 3"];
    const ARIAL: &[&str] = &["Arimo", "Arial", "Liberation Sans", "Helvetica", "Helvetica Neue", "Source Sans 3"];
    // Times New Roman first for the same reason: "Times" (a Mac font) has its widths, and on
    // Windows fell through to Source Serif 4 (corpus govuk-006, govuk-020).
    const TIMES: &[&str] = &["Tinos", "Times New Roman", "Liberation Serif", "Times", "Source Serif 4"];
    const CJK_SANS: &[&str] = &["Noto Sans CJK SC", "BIZ UDPGothic", "NanumGothic", "Doc4MeHangul", "Source Sans 3"];
    const CJK_SERIF: &[&str] = &["Shippori Mincho", "BIZ UDMincho", "Noto Sans CJK SC", "Source Serif 4"];
    // Verdana: DejaVu Sans (Bitstream Vera's design) sets English text 1.2% narrower in regular
    // and 0.2% wider in bold, and breaks 60% / 74% of lines at the same word (measured against
    // Microsoft's core-fonts Verdana); Carlito, the old fallback, was 21% narrower and broke none.
    // Inter (bundled, for the web) is the next nearest, 6.8% narrower.
    const VERDANA: &[&str] = &["DejaVu Sans", "Bitstream Vera Sans", "Inter", "Source Sans 3"];
    // Georgia: Gelasio is made metric-compatible with it; the bundled Source Serif 4 sets English
    // text 0.1% wider and breaks 54% of lines at the same word (Caladea: 8.5% narrower, 1%).
    const SOURCE_SANS: &[&str] = &["Source Sans 3", "Arial", "Liberation Sans"];
    const GEORGIA: &[&str] = &["Gelasio", "Source Serif 4", "Caladea", "Liberation Serif", "Noto Serif"];
    // Persian / Arabic document fonts. Naskh (book) faces such as B Nazanin, B Lotus, B Zar and
    // Traditional Arabic, then the sans faces (B Yekan, B Titr, IRANSans) people use for
    // headings and screens. Open fonts with full Persian coverage first.
    const NASKH: &[&str] = &["Noto Naskh Arabic", "XB Zar", "XB Niloofar", "Amiri", "Vazirmatn", "Noto Sans Arabic", "DejaVu Sans", "Source Serif 4"];
    const ARABIC_SANS: &[&str] = &["Vazirmatn", "Sahel", "Shabnam", "Samim", "Noto Sans Arabic", "Noto Naskh Arabic", "DejaVu Sans", "Source Sans 3"];
    // Palatino Linotype / Book Antiqua: macOS ships the same design as "Palatino"; open
    // look-alikes with matching metrics (TeX Gyre Pagella, URW P052 / Palladio) on Linux.
    const PALATINO: &[&str] = &[
        "Caladea",
        "Source Serif 4",
        "Palatino Linotype",
        "Palatino",
        "Book Antiqua",
        "TeX Gyre Pagella",
        "P052",
        "URW Palladio L",
        "Palladio",
        "Times New Roman",
        "Liberation Serif",
        "Georgia",
        "Noto Serif",
        "DejaVu Serif",
        "Source Serif 4",
    ];
    // PSK is the closest substitute for TH Sarabun New; other Thai document fonts use Sarabun.
    const TH_SARABUN_NEW: &[&str] = &["TH SarabunPSK", "Sarabun"];
    const THAI: &[&str] = &["Sarabun"];
    // Overpass is available in variable weights in the pinned corpus font input; unknown platform
    // builds fall back to the closest bundled office sans fonts.
    // Aptos, Word's default font since 2023: Intos (bundled) has its advances, kerning and
    // vertical metrics, as Intos Display, Narrow and Serif have Aptos Display's, Narrow's and
    // Serif's (Display is bundled; Narrow and Serif are used when installed).
    const APTOS: &[&str] = &["Intos", "Carlito", "Helvetica Neue", "Arial", "Liberation Sans", "Noto Sans", "DejaVu Sans", "Source Sans 3"];
    const APTOS_DISPLAY: &[&str] = &["Intos Display", "Intos", "Carlito", "Arial", "Liberation Sans", "Source Sans 3"];
    // Aptos Narrow without Intos Narrow: Roboto's condensed width with Aptos Narrow's measured
    // advances (zenodo-154, -097), as for Arial Narrow; Intos' normal width ran 10% wide.
    const APTOS_NARROW: &[&str] = &["Intos Narrow", "Roboto", "Intos", "Carlito", "Arial", "Liberation Sans", "Source Sans 3"];
    const APTOS_SERIF: &[&str] =
        &["Intos Serif", "Caladea", "Times New Roman", "Liberation Serif", "Georgia", "Noto Serif", "DejaVu Serif", "Source Serif 4"];
    // Hebrew and Khmer document fonts: the platform's own faces first, then the open ones, so a
    // missing font keeps letters of its script (and Latin beside them) in one face.
    #[cfg(windows)]
    const HEBREW: &[&str] = &["Noto Sans Hebrew", "David", "Miriam", "Segoe UI", "Arial", "Tahoma", "DejaVu Sans", "Source Sans 3"];
    #[cfg(target_os = "macos")]
    const HEBREW: &[&str] = &["Helvetica", "Noto Sans Hebrew", "Arial", "Tahoma", "Geeza Pro", "DejaVu Sans", "Source Sans 3"];
    #[cfg(not(any(windows, target_os = "macos")))]
    const HEBREW: &[&str] = &["Noto Sans Hebrew", "Segoe UI", "Arial", "Tahoma", "DejaVu Sans", "Source Sans 3"];
    // The Khmer OS fonts are wider than the system's Khmer fonts, which Word draws a missing one
    // in; whatever Khmer font a document happens to load would wrap lines where Word doesn't.
    #[cfg(windows)]
    const KHMER: &[&str] = &["Leelawadee UI", "Khmer UI", "DaunPenh", "MoolBoran", "Noto Sans Khmer"];
    #[cfg(target_os = "macos")]
    const KHMER: &[&str] = &["Khmer Sangam MN", "Khmer MN", "Noto Sans Khmer"];
    #[cfg(not(any(windows, target_os = "macos")))]
    const KHMER: &[&str] = &["Noto Sans Khmer", "Noto Serif Khmer"];
    let f = family.to_ascii_lowercase();
    if is_hebrew(&f) {
        return HEBREW;
    }
    if is_khmer(&f) {
        return KHMER;
    }
    if f.chars().filter(|c| !c.is_whitespace()).eq("thsarabunnew".chars()) {
        return TH_SARABUN_NEW;
    }
    if is_thai_document_font(&f) {
        return THAI;
    }
    if is_persian_naskh(&f) {
        return NASKH;
    }
    if is_persian_sans(&f) {
        return ARABIC_SANS;
    }
    match f.as_str() {
        "aptos" | "aptos light" | "aptos semibold" | "aptos extrabold" | "aptos black" => APTOS,
        "aptos display" => APTOS_DISPLAY,
        "aptos narrow" => APTOS_NARROW,
        "aptos serif" => APTOS_SERIF,
        "palatino linotype" | "book antiqua" | "palatino" => PALATINO,
        "gotham" | "gotham book" | "gotham medium" | "gotham bold" => GOTHAM,
        "arial narrow" | "arial nova cond light" => NARROW,
        "arial"
        | "arialmt"
        | "arial-italicmt"
        | "helvetica"
        | "helvetica neue"
        | "arial nova"
        | "arial unicode ms"
        | "lucida grande"
        | "lucida sans unicode"
        | "frutiger w01"
        | "frutigerlt-lightitalic"
        | "myriad pro"
        | "univers"
        | "apercu"
        | "gill sans mt"
        | "segoe ui"
        | "tahoma"
        | "shruti"
        | "raavi"
        | "latha"
        | "kartika"
        | "mangal"
        | "anjalinewlipi" => ARIAL,
        "times new roman" | "times" | "tms rmn" | "timesnewromanpsmt" | "garamond" | "bell mt" | "minion pro" | "minion pro med" | "arno pro"
        | "bookman old style" | "sitka banner" | "sitka heading" | "sitka text" => TIMES,
        "courier new" | "courier" | "consolas" | "lucida console" | "cascadia code" | "cascadia mono" => MONO,
        "ms mincho" | "ms pmincho" => CJK_SERIF,
        "stzhongsong" | "simsun" | "batang" | "pmingliu" | "ms gothic" | "ms pgothic" | "malgun gothic semilight" => CJK_SANS,
        "symbol" | "symbol (pcl6)" | "wingdings" | "wingdings 2" | "wingdings 3" | "segoe ui symbol" | "segoe ui emoji" | "webdings" => SYMBOL,
        "verdana" => VERDANA,
        // Source Sans 3 is a fallback for the older family name when its original OFL faces are unavailable.
        "source sans pro" | "source sans pro light" | "source sans pro semibold" => SOURCE_SANS,
        "pt serif" | "eu albertina" | "amasis mt pro medium" | "newsgoth cn bt" | "nexus sans web pro" | "inherit" => CAMBRIA,
        "georgia" => GEORGIA,
        "calibri" | "calibri light" => CALIBRI,
        "cambria" | "cambria math" => CAMBRIA,
        "constantia" | "baskerville old face" | "century" | "century schoolbook" | "sitka" => SERIF,
        _ if f.contains("mono") || (f.contains("code") && !f.contains("unicode")) => MONO,
        _ if f.contains("serif") && !f.contains("sans") => SERIF,
        _ => SANS,
    }
}

/// Open family to use for a requested face when its original is proprietary or unavailable.
/// These aliases cover the proprietary fonts reported in the pagination corpus, plus fonts which
/// otherwise happen to be installed on the Windows measurement runner. Exact metric-compatible
/// open families are preferred; the remaining faces use the closest bundled open design.
fn open_substitute(family: &str) -> Option<&'static str> {
    let mut f = family.trim().trim_start_matches('*').to_ascii_lowercase();
    if f.ends_with("-bold-4304") {
        f.truncate(f.len().saturating_sub("-bold-4304".len()));
    }
    match f.as_str() {
        "arial"
        | "arialmt"
        | "arial-italicmt"
        | "arial nova"
        | "arial unicode ms"
        | "helvetica"
        | "helvetica neue"
        | "lucida grande"
        | "lucida sans unicode"
        | "frutiger w01"
        | "frutigerlt-lightitalic"
        | "myriad pro"
        | "univers"
        | "apercu"
        | "gill sans mt"
        | "tahoma"
        | "segoe ui"
        | "nexus sans web pro" => Some("Arimo"),
        "gotham" | "gotham book" | "gotham medium" | "gotham bold" => Some("Montserrat"),
        "arial narrow" | "arial nova cond light" | "roboto" => Some("Roboto"),
        "overpass" => Some("Overpass"),
        "overpass light" | "overpass extralight" | "overpass semibold" | "overpass extrabold" => Some("Overpass"),
        "calibri" | "calibri light" | "calibri semibold" | "calibri bold" => Some("Carlito"),
        // DengXian's Latin letters: Carlito with DengXian's widths (`metric_fit`), on every
        // platform. Without this, Windows set it in Arial (installed, first of the sans
        // stand-ins) and the measured widths never applied (zenodo-056 in the Windows run).
        "dengxian" | "等线" => Some("Carlito"),
        "cambria" | "cambria math" | "eu albertina" | "amasis mt pro medium" | "newsgoth cn bt" | "inherit" => Some("Caladea"),
        "aptos" | "aptos light" | "aptos semibold" | "aptos extrabold" | "aptos black" => Some("Intos"),
        "aptos display" => Some("Intos Display"),
        "aptos narrow" => Some("Roboto"),
        "times new roman"
        | "times"
        | "tms rmn"
        | "timesnewromanpsmt"
        | "garamond"
        | "bell mt"
        | "frutigerlt lightitalic"
        | "minion pro"
        | "minion pro med"
        | "arno pro"
        | "bookman old style"
        | "sitka banner"
        | "sitka heading"
        | "sitka text" => Some("Tinos"),
        "pt serif" => Some("Source Serif 4"),
        "verdana" => Some("Inter"),
        "courier new" | "courier" => Some("Cousine"),
        "wingdings" | "wingdings 2" | "wingdings 3" | "symbol" | "symbol (pcl6)" | "webdings" | "segoe ui symbol" | "segoe ui emoji" => {
            Some("Noto Sans Symbols")
        }
        "ms mincho" | "ms pmincho" => Some("Shippori Mincho"),
        "stzhongsong" | "simsun" | "pmingliu" => Some("Noto Sans CJK SC"),
        "ms gothic" | "ms pgothic" => Some("BIZ UDPGothic"),
        "batang" => Some("NanumGothic"),
        "malgun gothic semilight" => Some("NanumGothic"),
        "shruti" => Some("Noto Sans Gujarati"),
        "raavi" => Some("Noto Sans Gurmukhi"),
        "latha" => Some("Noto Sans Tamil"),
        "kartika" => Some("Noto Sans Malayalam"),
        "mangal" | "anjalinewlipi" => Some("Noto Sans Devanagari"),
        "nyala" => Some("Noto Sans Ethiopic"),
        "source sans pro" => Some("Source Sans Pro"),
        "source sans pro light" | "source sans pro semibold" => Some("Source Sans 3"),
        "source serif 4" => Some("Source Serif 4"),
        _ => None,
    }
}

/// Khmer document fonts: the Khmer OS family, Khmer Mool1 and the like, Windows' and the Mac's
/// own and Noto's. Matched by name only.
fn is_khmer(f: &str) -> bool {
    f.contains("khmer") || matches!(f, "daunpenh" | "moolboran" | "limon" | "battambang" | "bokor" | "dangrek" | "angkor")
}

/// Hebrew document fonts.
fn is_hebrew(f: &str) -> bool {
    matches!(f, "david" | "miriam") || f.contains("hebrew")
}

/// Whether `family` is a Thai document font, which a Thai font stands in for where it isn't
/// installed (Sarabun).
pub fn is_thai_family(family: &str) -> bool {
    is_thai_document_font(&family.trim().to_ascii_lowercase())
}

/// Thai document fonts that the bundled Sarabun stands in for when they aren't installed. `f` is
/// lowercase. The Thai national fonts are named "TH …" (TH Sarabun New, TH SarabunPSK,
/// TH Niramit AS …); the Windows Thai families end in "UPC" or "New".
fn is_thai_document_font(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "sarabun",
        "sarabun new",
        "thsarabunnew",
        "thsarabunpsk",
        "angsana new",
        "cordia new",
        "browallia new",
        "leelawadee",
        "leelawadee ui",
        "thonburi",
        "ayuthaya",
        "silom",
        "sathu",
        "krungthep",
        "kanit",
        "prompt",
        "mitr",
        "taviraj",
        "trirong",
        "pridi",
        "chonburi",
        "athiti",
        "maitree",
        "niramit",
        "k2d",
        "kodchasan",
        "bai jamjuree",
        "chakra petch",
        "charmonman",
        "fahkwang",
        "srisakdi",
        "thasadith",
    ];
    // A family's static weights often have names of their own ("Sarabun Light", "Kanit SemiBold
    // Italic"): match the family they belong to.
    const WEIGHTS: &[&str] = &[
        " thin",
        " extralight",
        " extra light",
        " light",
        " regular",
        " medium",
        " semibold",
        " semi bold",
        " bold",
        " extrabold",
        " extra bold",
        " black",
    ];
    let mut base = f.strip_suffix(" italic").unwrap_or(f);
    if let Some(b) = WEIGHTS.iter().find_map(|w| base.strip_suffix(w)) {
        base = b;
    }
    NAMES.contains(&f) || NAMES.contains(&base) || f.starts_with("th ") || f.ends_with("upc") || f.contains("thai")
}

/// Naskh-style Persian/Arabic document fonts (the "B …" family names come from the common
/// Persian font packs; matched by name only).
fn is_persian_naskh(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b nazanin",
        "b lotus",
        "b zar",
        "b mitra",
        "b badr",
        "b yagut",
        "b roya",
        "b compset",
        "b nazanin bold",
        "b lotus bold",
        "nazanin",
        "lotus",
        "zar",
        "mitra",
        "badr",
        "yagut",
        "roya",
        "ir nazanin",
        "ir lotus",
        "ir zar",
        "ir mitra",
        "ir badr",
        "irnazanin",
        "irlotus",
        "irzar",
        "irmitra",
        "irbadr",
        "traditional arabic",
        "simplified arabic",
        "arabic typesetting",
        "sakkal majalla",
        "adobe arabic",
        "andalus",
        "times new roman (arabic)",
    ];
    NAMES.contains(&f)
}

/// Sans Persian/Arabic fonts for headings and screens.
fn is_persian_sans(f: &str) -> bool {
    const NAMES: &[&str] = &[
        "b yekan",
        "b titr",
        "b homa",
        "b koodak",
        "b traffic",
        "b jadid",
        "b elham",
        "b kamran",
        "b davat",
        "b ferdosi",
        "yekan",
        "titr",
        "homa",
        "koodak",
        "traffic",
        "ir titr",
        "ir homa",
        "irtitr",
        "irhoma",
        "iransans",
        "iransansweb",
        "iran sans",
        "iranyekan",
        "iran yekan",
        "iranyekanweb",
        "dana",
        "estedad",
        "dubai",
        "aldhabi",
        "urdu typesetting",
        "arabic transparent",
    ];
    NAMES.contains(&f) || f.starts_with("iransans") || f.starts_with("iranyekan")
}

fn style_name(bold: bool, italic: bool) -> &'static str {
    match (bold, italic) {
        (false, false) => "Regular",
        (true, false) => "Bold",
        (false, true) => "Italic",
        (true, true) => "Bold Italic",
    }
}

fn style_name_for(family: &str, bold: bool, italic: bool) -> String {
    if family.eq_ignore_ascii_case("Overpass") {
        if italic {
            return if bold { "Bold Italic" } else { "Italic" }.to_string();
        }
        if bold {
            return "Bold".to_string();
        }
        return "Regular".to_string();
    }
    style_name(bold, italic).to_string()
}

fn overpass_weight(family: &str) -> Option<f32> {
    match family.trim().to_ascii_lowercase().as_str() {
        "overpass extralight" => Some(200.0),
        "overpass light" => Some(300.0),
        "overpass semibold" => Some(600.0),
        "overpass extrabold" => Some(800.0),
        _ => None,
    }
}

/// A face name used as a font name, as documents do ("Arial Bold", "Times New Roman Bold
/// Italic"): the family and the style it names, when `family` isn't itself an installed family.
/// Windows finds such faces by their full names, so Word draws "Arial Bold" with Arial's bold;
/// families whose names end in other words ("Calibri Light", "Arial Black") stay as they are.
/// PDF viewers and design programs name an installed font's face by its PostScript name
/// ("SourceSans3-Bold") in what they copy; that is the same face.
pub fn face_name(family: &str) -> Option<(Cow<'_, str>, bool, bool)> {
    if family.eq_ignore_ascii_case("*Tahoma-Bold-4304") {
        return Some(("Tahoma".into(), true, false));
    }
    const OVERPASS_STYLES: &[(&str, bool, bool); 4] =
        &[(" extralight", false, false), (" light", false, false), (" semibold", true, false), (" extrabold", true, false)];
    let lower = family.to_ascii_lowercase();
    if lower.starts_with("overpass")
        && let Some((suffix, bold, italic)) = OVERPASS_STYLES.iter().find(|(suffix, ..)| lower.ends_with(suffix))
    {
        let base = family.get(..family.len() - suffix.len())?.trim_end();
        return Some((base.into(), *bold, *italic));
    }
    const STYLES: [(&str, bool, bool); 7] = [
        (" bold italic", true, true),
        (" bold oblique", true, true),
        (" bolditalic", true, true),
        (" italic", false, true),
        (" oblique", false, true),
        (" bold", true, false),
        (" regular", false, false),
    ];
    let Some((suffix, bold, italic)) = STYLES.iter().find(|(s, ..)| lower.ends_with(s)) else {
        // (A PostScript name sets the style off with a hyphen and has no spaces.)
        let db = FontDb::global();
        let postscript = family.contains('-') && !family.contains(' ') && !db.has_family(family);
        if !postscript {
            return None;
        }
        return match db.by_postscript_name(family) {
            Some((base, bold, italic)) => Some((base.into(), bold, italic)),
            None => hyphened_style(family, &lower).filter(|(base, ..)| known(db, base)).map(|(base, bold, italic)| (base.into(), bold, italic)),
        };
    };
    let base = family.get(..family.len() - suffix.len())?.trim_end();
    if base.is_empty() || FontDb::global().has_family(family) {
        return None;
    }
    Some((base.into(), *bold, *italic))
}

/// Whether `family` is installed, or has an open stand-in made for it that is.
fn known(db: &FontDb, family: &str) -> bool {
    db.has_family(family) || open_substitute(family).is_some_and(|open| db.has_family(open))
}

/// The family and style of a PostScript-like name of a face that isn't installed itself, though
/// its family may be ("Inter-Bold", "Arial-BoldMT", "TimesNewRomanPS-ItalicMT").
fn hyphened_style<'a>(family: &'a str, lower: &str) -> Option<(&'a str, bool, bool)> {
    let (base, style) = (family.get(..lower.rfind('-')?)?, lower.rsplit('-').next()?);
    let (bold, italic) = match style.strip_suffix("mt").unwrap_or(style) {
        "bold" => (true, false),
        "bolditalic" | "boldoblique" | "boldit" => (true, true),
        "italic" | "oblique" | "it" => (false, true),
        "regular" => (false, false),
        _ => return None,
    };
    let base = match base.to_ascii_lowercase().as_str() {
        "timesnewromanps" | "timesnewroman" => "Times New Roman",
        "couriernewps" | "couriernew" => "Courier New",
        _ => base,
    };
    (!base.is_empty()).then_some((base, bold, italic))
}

/// The family `family` is drawn with when it isn't installed (Word's Font Substitution), or
/// `None` when it is.
pub fn substitute_for(family: &str) -> Option<String> {
    if let Some((base, ..)) = face_name(family) {
        return substitute_for(&base);
    }
    let db = FontDb::global();
    if let Some(open) = open_substitute(family).filter(|name| db.has_family(name))
        && !open.eq_ignore_ascii_case(family)
    {
        return Some(open.to_string());
    }
    if db.has_family(family) {
        return None;
    }
    Some(substitutes(family).iter().find(|s| db.has_family(s)).copied().unwrap_or(crate::FALLBACK_FAMILY).to_string())
}

type Memo = (u64, HashMap<(String, bool, bool), Resolved>);

fn resolve_cache() -> &'static Mutex<Memo> {
    static CACHE: OnceLock<Mutex<Memo>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new((0, HashMap::new())))
}

const FAMILY_CACHE_MAX: usize = 4096;
/// Family names longer than this (bytes) are resolved but never remembered.
const FAMILY_KEY_MAX: usize = 256;

/// Resolve `family` with bold/italic to a face (memoised until user fonts are added or removed,
/// [`FontDb::generation`]).
/// Whether `face` (a family name) sets text at the same widths as `requested`, the font a
/// document asks for: the font itself, or an open family made to its metrics (Tinos for Times
/// New Roman, Arimo for Arial, Cousine for Courier New, Carlito for Calibri, Caladea for
/// Cambria, Gelasio for Georgia, and their Liberation counterparts).
pub fn same_widths(requested: &str, face: &str) -> bool {
    let requested = &*face_name(requested).map_or(Cow::Borrowed(requested), |(base, ..)| base);
    let (r, f) = (requested.trim().to_ascii_lowercase(), face.trim().to_ascii_lowercase());
    if r == f {
        return true;
    }
    let stand_ins: &[&str] = match r.as_str() {
        "times new roman" | "times" => &["tinos", "liberation serif"],
        "arial" | "arialmt" | "helvetica" => &["arimo", "liberation sans"],
        "courier new" => &["cousine", "liberation mono"],
        "calibri" => &["carlito"],
        "cambria" => &["caladea"],
        "georgia" => &["gelasio"],
        _ => &[],
    };
    stand_ins.contains(&f.as_str())
}

/// The font named by a document and its substitute have the same advances, so line breaks stay
/// put. This includes documented metric twins used for font warnings.
pub fn metric_compatible(requested: &str, substitute: &str) -> bool {
    const GROUPS: &[&[&str]] = &[
        &["Arial", "Liberation Sans", "Helvetica", "Arimo"],
        &["Times New Roman", "Liberation Serif", "Tinos"],
        &["Courier New", "Liberation Mono", "Cousine"],
        &["Calibri", "Carlito"],
        &["Cambria", "Caladea"],
        &["Palatino Linotype", "Palatino", "Book Antiqua", "TeX Gyre Pagella", "P052", "URW Palladio L", "Palladio"],
        &["TH SarabunPSK", "TH Sarabun New"],
    ];
    let requested = charset_base_family(listed_family(requested.trim()));
    let (requested, substitute) = (requested.trim(), substitute.trim());
    requested.eq_ignore_ascii_case(substitute)
        || GROUPS.iter().any(|group| {
            group.iter().any(|name| name.eq_ignore_ascii_case(requested)) && group.iter().any(|name| name.eq_ignore_ascii_case(substitute))
        })
}

/// The (ascent, descent) in em of a line with a run in MS Gothic, the font of a check box's symbols
/// unless the document names another ([MS-DOCX] 2.6.3.28, 2.6.3.29): 1.3 em, the font's one em and
/// the room an automatic line leaves around it, as [`single_line`] has them for the font. It isn't
/// an open font. Without it a symbol face draws the box, and those faces' own lines differ (Apple
/// Symbols' is 1 em, Noto Sans Symbols 2's 1.7 em), so a form would lay out differently on each
/// computer.
pub fn check_box_font_line(family: &str, resolved: &Resolved) -> Option<(f64, f64)> {
    // The font's English and Japanese names. Japanese documents use the second. A charset name
    // (`MS Gothic Cyr`) stands for the font itself.
    const NAMES: [&str; 2] = ["MS Gothic", "ＭＳ ゴシック"];
    let family = family.trim();
    let base = charset_base_family(family);
    if !NAMES.iter().any(|name| base.eq_ignore_ascii_case(name)) {
        return None;
    }
    // Another face can have the run's name or either of these (the font table's alternate can map
    // one to the other), embedded in the document or installed: one that isn't one em tall keeps
    // its line.
    let face = &resolved.face;
    let named = face.named(family) || NAMES.iter().any(|name| face.named(name));
    (!named || one_em(line_metrics(face), face.upem)).then_some((258.0 / 256.0, 74.0 / 256.0))
}

/// Is a line's (ascent, descent) one `upem` em tall?
fn one_em((ascent, descent): (f64, f64), upem: f64) -> bool {
    upem > 0.0 && ((ascent + descent) / upem - 1.0).abs() < 0.005
}

/// Windows' legacy charset suffixes stand for the base family (`Arial CE`, `Times New Roman Cyr`).
pub(crate) fn charset_base_family(family: &str) -> &str {
    const SUFFIXES: &[&str] = &[" cyr", " ce", " greek", " tur", " baltic", " (arabic)", " (hebrew)", " (vietnamese)"];
    let lower = family.trim_end().to_ascii_lowercase();
    SUFFIXES
        .iter()
        .find(|suffix| lower.ends_with(*suffix) && lower.len() > suffix.len())
        .and_then(|suffix| family.trim_end().get(..lower.len() - suffix.len()))
        .map_or(family, str::trim_end)
}

/// Whether `family` is drawn by itself or by an open stand-in made to its metrics (Carlito for
/// Calibri), not by a generic substitute.
pub fn is_known_face(family: &str) -> bool {
    let db = FontDb::global();
    db.has_family(family) || open_substitute(family).is_some_and(|open| db.has_family(open))
}

/// The one family text asking for a list of fallbacks (`Liberation Serif;Times New Roman`, as other
/// word processors write a font's name) is set in: the first that is installed, else the first
/// with a substitute of its own, else the first. Any other name is itself.
pub fn listed_family(family: &str) -> &str {
    if !family.contains(';') {
        return family;
    }
    let names = || family.split(';').map(str::trim).filter(|f| !f.is_empty()).take(MAX_LISTED);
    let db = FontDb::global();
    names()
        .find(|f| db.has_family(f) || db.has_family(charset_base_family(f)))
        .or_else(|| names().find(|f| !is_unknown(f)))
        .or_else(|| names().next())
        .unwrap_or(family)
}

/// Does `asked`, a family or a list of fallbacks, name `family`?
pub fn names_family(asked: &str, family: &str) -> bool {
    asked.eq_ignore_ascii_case(family) || (asked.contains(';') && asked.split(';').any(|f| f.trim().eq_ignore_ascii_case(family.trim())))
}

/// Most names of a fallback list looked at.
const MAX_LISTED: usize = 32;

/// Whether `family` is a font neither installed nor known by name: only the list any unknown font
/// gets is left for it. A fallback list (`;`) is never one.
pub fn is_unknown(family: &str) -> bool {
    let f = family.trim();
    let db = FontDb::global();
    !f.is_empty()
        && !f.contains(';')
        && !db.has_family(f)
        && !db.has_family(charset_base_family(f))
        && open_substitute(f).is_none()
        && face_name(f).is_none()
        && requested_line(f).is_none()
        && substitutes(f) == substitutes("\u{1}")
}

fn choose_family(db: &FontDb, family: &str) -> (String, bool) {
    if let Some(open) = open_substitute(family).filter(|name| db.has_family(name)) {
        (open.to_string(), !open.eq_ignore_ascii_case(family))
    } else if db.has_family(family) {
        (family.to_string(), false)
    } else if family.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).eq("thsarabunnew".chars()) && db.has_family("TH Sarabun New")
    {
        ("TH Sarabun New".into(), false)
    } else {
        let s = substitutes(family).iter().find(|s| db.has_family(s)).copied().unwrap_or(crate::FALLBACK_FAMILY);
        (s.to_string(), true)
    }
}

pub fn resolve(family: &str, bold: bool, italic: bool) -> Resolved {
    let cache = resolve_cache();
    let db = FontDb::global();
    let generation = db.generation();
    let cacheable = family.len() <= FAMILY_KEY_MAX;
    let key = (if cacheable { family.to_string() } else { String::new() }, bold, italic);
    {
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.0 != generation {
            *c = (generation, HashMap::new());
        }
        if cacheable && let Some(r) = c.1.get(&key) {
            return *r;
        }
    }
    if family.contains(';') {
        let r = resolve(listed_family(family), bold, italic);
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if cacheable && c.0 == generation {
            c.1.insert(key, r);
        }
        return r;
    }
    if let Some((base, b, i)) = face_name(family) {
        let r = if let Some(weight) = overpass_weight(family) {
            let base = resolve(&base, false, false);
            let style = if i || italic { format!("Italic{{wght:{weight}}}") } else { format!("Regular{{wght:{weight}}}") };
            let face = db.face(&base.face.family, &style);
            Resolved { face: FaceRef::of(&face), substituted: base.substituted, synth_bold: false, synth_italic: false }
        } else {
            resolve(&base, bold || b, italic || i)
        };
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.0 == generation {
            c.1.insert(key, r);
        }
        return r;
    }
    let (fam, substituted) = choose_family(db, family);
    if let Some(weight) = overpass_weight(family) {
        let style = if italic { format!("Italic{{wght:{weight}}}") } else { format!("Regular{{wght:{weight}}}") };
        let face = db.face(&fam, &style);
        let r = Resolved { synth_bold: false, synth_italic: italic && !face.italic, substituted, face: FaceRef::of(&face) };
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if cacheable && c.0 == generation {
            c.1.insert(key, r);
        }
        return r;
    }
    let style = if fam == "Montserrat" && family.to_ascii_lowercase().starts_with("gotham") {
        let weight = if bold {
            700
        } else if family.eq_ignore_ascii_case("Gotham Medium") {
            500
        } else {
            400
        };
        format!("{}{{wght:{weight}}}", style_name(bold, italic))
    } else if fam == "Roboto"
        && (family.eq_ignore_ascii_case("Arial Narrow")
            || family.eq_ignore_ascii_case("Arial Nova Cond Light")
            || family.eq_ignore_ascii_case("Aptos Narrow"))
    {
        let weight = if bold {
            700
        } else if family.eq_ignore_ascii_case("Arial Nova Cond Light") {
            300
        } else {
            400
        };
        format!("{}{{wdth:75,wght:{weight}}}", style_name(bold, italic))
    } else {
        style_name_for(&fam, bold, italic)
    };
    let face = db.face(&fam, &style);
    let r = Resolved { synth_bold: bold && face.weight < 600.0, synth_italic: italic && !face.italic, substituted, face: FaceRef::of(&face) };
    let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
    if cacheable && c.0 == generation {
        if c.1.len() >= FAMILY_CACHE_MAX {
            c.1.clear();
        }
        c.1.insert(key, r);
    }
    r
}

/// The standard Unicode character for a Symbol or Wingdings character stored the way Word stores
/// it, as the private-use code U+F000 + the font's own code (U+F0B7 is the Symbol bullet). Used
/// when that font isn't installed: a substitute draws something else, or nothing, at the
/// private-use code. `None` for other fonts and for codes not in the table.
pub fn symbol_font_char(family: &str, c: char) -> Option<char> {
    let code = u32::from(c).checked_sub(0xF000)?;
    let u = match (family.to_ascii_lowercase().as_str(), code) {
        // Adobe Symbol encoding. 0x2D is the minus sign, a common dash bullet (govuk-038's
        // "Bullets (dashes)" list: Word's PDF draws and extracts it as U+2212).
        ("symbol", 0x2D) => '\u{2212}',
        // Its digits and the punctuation it shares with ASCII (zenodo-048's footer brackets).
        ("symbol", 0x20 | 0x21 | 0x23 | 0x25 | 0x26 | 0x28 | 0x29 | 0x2B | 0x2C | 0x2E..=0x3F | 0x5B | 0x5D | 0x5F | 0x7B..=0x7D) => {
            char::from_u32(code)?
        }
        ("symbol", 0xA7) => '\u{2663}',
        ("symbol", 0xA8) => '\u{2666}',
        ("symbol", 0xA9) => '\u{2665}',
        ("symbol", 0xAA) => '\u{2660}',
        ("symbol", 0xAE) => '\u{2192}',
        ("symbol", 0xB7) => '\u{2022}',
        ("symbol", 0xBE) => '\u{23AF}',
        ("symbol", 0xD7) => '\u{22C5}',
        ("symbol", 0xE0) => '\u{25CA}',
        // Wingdings characters common as list bullets.
        ("wingdings", 0x6C) => '\u{25CF}',
        ("wingdings", 0x6E) => '\u{25A0}',
        ("wingdings", 0x75) => '\u{29EB}',
        ("wingdings", 0x76) => '\u{2756}',
        ("wingdings", 0xA7) => '\u{25AA}',
        ("wingdings", 0xD8) => '\u{27A2}',
        ("wingdings", 0xFC) => '\u{2714}',
        _ => return None,
    };
    Some(u)
}

/// A line's (ascent, descent) from hhea values, both positive: the line gap goes above the ascent.
fn hhea_line(ascender: i16, descender: i16, line_gap: i16) -> (f64, f64) {
    (f64::from(ascender) + f64::from(line_gap.max(0)), f64::from(descender).abs())
}

/// A line's (ascent, descent) the way Word for Windows measures it (GDI text metrics): OS/2
/// usWinAscent and usWinDescent, plus the external leading, the part of the hhea line gap that
/// the win metrics don't already cover, above the ascent. Times New Roman (win 1825/443, hhea
/// 1825/-443, gap 87): 1912 + 443, like 13.8 pt at 12 pt. Sarabun (win 1286/567, hhea 1068/-232,
/// gap 0): 1286 + 567, 1.853 em, where Word for Mac's hhea gives 1.30 em.
fn win_line(win_ascent: u16, win_descent: u16, ascender: i16, descender: i16, line_gap: i16) -> (f64, f64) {
    let win = f64::from(win_ascent) + f64::from(win_descent);
    let hhea = f64::from(ascender) - f64::from(descender);
    let external = (f64::from(line_gap) - (win - hhea)).max(0.0);
    (f64::from(win_ascent) + external, f64::from(win_descent))
}

/// A line's (ascent, descent) in font units from a face's OS/2 win metrics and hhea values:
/// [`win_line`] when the win metrics are set and sane (not zero, at most four ems), else
/// [`hhea_line`] (at most two ems), else `None`. With `prefer_hhea` the hhea line comes first.
fn pick_line(win: Option<(u16, u16)>, hhea: Option<(i16, i16, i16)>, upem: f64, prefer_hhea: bool) -> Option<(f64, f64)> {
    let ok = |m: &(f64, f64), max_ems: f64| m.0 > 0.0 && m.0 + m.1 <= upem * max_ems;
    let (asc, desc, gap) = hhea.unwrap_or((0, 0, 0));
    let win = win.filter(|(a, d)| *a > 0 && u32::from(*a) + u32::from(*d) > 0).map(|(a, d)| win_line(a, d, asc, desc, gap)).filter(|m| ok(m, 4.0));
    let hhea = hhea.map(|(a, d, g)| hhea_line(a, d, g)).filter(|m| ok(m, 2.0));
    if prefer_hhea { hhea.or(win) } else { win.or(hhea) }
}

/// Line metrics for a face in font units: (ascent, descent), both positive, the way Word for
/// Windows measures single line spacing ([`win_line`]), so a page holds the same lines here, in
/// Word on Windows and in print on every platform. hhea values (the line gap above the ascent)
/// when the face has no OS/2 table or its win metrics are zero or absurd (over four ems).
pub fn line_metrics(face: &crate::FontFace) -> (f64, f64) {
    face_line(face, false)
}

/// How far above the bottom of its box, in ems, the baseline of text stretched one em high over
/// a box (a watermark) is: the font's descent, which puts the em's foot on the box's bottom.
/// Thai fonts leave far more room than an em for a line (Sarabun half an em below the baseline
/// alone), which put the letters out over the top of the box; text that would leave its box is
/// centred in it by what it draws.
pub fn stretched_baseline(face: &crate::FontFace, glyphs: &[crate::ShapedGlyph]) -> f64 {
    let upem = face.upem.max(1.0);
    let foot = (line_metrics(face).1 / upem).clamp(0.0, 1.0);
    let db = crate::FontDb::global();
    // Above the baseline is positive here; outlines are y-down.
    let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
    for g in glyphs {
        let outline = db.outline(face, g.gid);
        if outline.elements().is_empty() {
            continue;
        }
        let b = kurbo::Shape::bounding_box(&*outline);
        low = low.min((f64::from(g.y_offset) - b.y1) / upem);
        high = high.max((f64::from(g.y_offset) - b.y0) / upem);
    }
    if !(low.is_finite() && high.is_finite()) || (foot + low >= -0.05 && foot + high <= 1.05) {
        return foot;
    }
    (0.5 - (low + high) / 2.0).clamp(-1.0, 1.0)
}

/// The cached line of `face`: [`pick_line`] over its tables, or its ascent and descent.
fn face_line(face: &crate::FontFace, prefer_hhea: bool) -> (f64, f64) {
    type Cache = Mutex<HashMap<(u32, bool), (f64, f64)>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(v) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&(face.id(), prefer_hhea)) {
        return *v;
    }
    let mut v = (face.ascent.max(1.0), face.descent.abs());
    if let Some(f) = face.skrifa() {
        let hhea = f.hhea().ok().map(|h| (h.ascender().to_i16(), h.descender().to_i16(), h.line_gap().to_i16()));
        let win = f.os2().ok().map(|o| (o.us_win_ascent(), o.us_win_descent()));
        if let Some(m) = pick_line(win, hhea, face.upem, prefer_hhea) {
            v = m;
        }
    }
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert((face.id(), prefer_hhea), v);
    v
}

/// Word's single line of fonts whose open substitutes, or whose own win metrics, are spaced
/// differently, per em (ascent, descent): Cambria (drawn with Caladea, 1.30 em), Courier New (drawn
/// with JetBrains Mono where only the bundled fonts exist, 1.565 em), Verdana and Georgia (drawn
/// with DejaVu Sans and Source Serif 4) and Aptos, whose lines in Word's PDFs step 1.2207 em (its
/// hhea and typo metrics, 1923 + 577), not its win metrics' 1.2847.
/// The single line (ascent with the line gap above it, descent) of Cambria Math, the font Word sets
/// equations in, at `size` points: a line holding an equation is at least this tall in Word.
/// zenodo-044's display equations stand 11.44 pt below the descent and space after of the 12 pt
/// Times New Roman line above them in Word's PDF (Cambria Math's 1948/2048 em), not Times New
/// Roman's 11.2 pt, and zenodo-108's 10 pt lines with inline math step 0.2–0.3 pt more than the
/// plain ones.
pub fn math_line(size: f64) -> (f64, f64) {
    requested_line("cambria math").map_or((0.0, 0.0), |(a, d)| (a * size, d * size))
}

/// The line gap Word puts above an equation's own height, at `size` points: Cambria Math's hhea
/// line gap (353 of its 2048 units; its hhea ascent is 1595). A line whose equation reaches
/// higher than that ascent is the equation's height plus this gap: zenodo-044's display fraction
/// and ∑ with limits stand that much below the text above them in Word's PDF.
pub fn math_gap(size: f64) -> (f64, f64) {
    (1595.0 / 2048.0 * size, 353.0 / 2048.0 * size)
}

fn requested_line(family: &str) -> Option<(f64, f64)> {
    match family.trim().to_ascii_lowercase().as_str() {
        "cambria" | "cambria math" => Some((1946.0 / 2048.0, 455.0 / 2048.0)),
        // The classic Mac PostScript faces use their Windows Word counterparts' line pitch:
        // Times New Roman for Times, and Courier New for Courier (#3241).
        "times" => Some((1912.0 / 2048.0, 443.0 / 2048.0)),
        // Word for Windows draws Helvetica in Arial (win 1854 / 434, gap 67: 1.150 em), as its open
        // substitutes do; Apple's own Helvetica is one em tall and would set the pages closer.
        "helvetica" => Some((1921.0 / 2048.0, 434.0 / 2048.0)),
        "courier new" | "courier" => Some((1705.0 / 2048.0, 615.0 / 2048.0)),
        // OS/2 Win metrics observed in the original fonts embedded by Word in govuk-068
        // (Nyala) and zenodo-095 (Gotham Book/Medium); no outlines or font programs copied.
        "nyala" => Some((1660.0 / 2048.0, 480.0 / 2048.0)),
        "gotham book" | "gotham medium" => Some((0.96, 0.24)),
        // Verdana (win 2059 / 430: 1.215 em; DejaVu Sans is 1.164) and Georgia (win 1878 / 449:
        // 1.136 em; Source Serif 4 is 1.371), every style alike.
        "verdana" => Some((2059.0 / 2048.0, 430.0 / 2048.0)),
        // Tahoma (win 2049 / 423: 1.207 em, as govuk-067's Word PDF declares it, 1000 / 207 per
        // 1000; Arimo, which draws it, is 1.149), every style alike.
        "tahoma" => Some((2049.0 / 2048.0, 423.0 / 2048.0)),
        "georgia" => Some((1878.0 / 2048.0, 449.0 / 2048.0)),
        // Arial Black (win/hhea 2254 / 634): govuk-024's 24 pt "Rule 15.18" stands 26.4 pt below
        // its row's top in Word's PDF, 1.100 em; the face drawing it has a lower ascent.
        "arial black" => Some((2254.0 / 2048.0, 634.0 / 2048.0)),
        // Garamond, as Word's PDFs of zenodo-115 and zenodo-118 declare it (ascent 862, descent
        // 263 per 1000) and step it: 11 pt body lines at 283/240 spacing 14.59 pt apart on
        // average, 1.125 em of line. Tinos' own hhea line is 1.150 em.
        "garamond" => Some((0.862, 0.263)),
        // Kristen ITC, as zenodo-060's Word PDF declares it (ascent 1028, descent 332 per 1000)
        // and steps it: its 12 pt bold footer line stands 16.32 pt from the top border's band to
        // the inline picture below it, where Carlito's line made the footer 1.7 pt shorter and
        // left room for one more body line.
        "kristen itc" => Some((1.028, 0.332)),
        // Fonts Word's lists and check boxes draw with, as embedded in Word's own PDFs (OS/2 win
        // ascent / descent; their hhea values are the same and have no line gap). Symbol's bullet
        // is taller than Calibri's or Arial's ascent, so a bulleted line is taller in Word: 20.4 pt
        // against 19.65 for 14 pt Calibri at 1.15 lines (zenodo-052).
        "symbol" => Some((2059.0 / 2048.0, 450.0 / 2048.0)),
        "wingdings" => Some((1841.0 / 2048.0, 432.0 / 2048.0)),
        "wingdings 2" => Some((1727.0 / 2048.0, 432.0 / 2048.0)),
        "segoe ui" | "segoe ui symbol" | "segoe ui emoji" | "segoe ui semibold" | "segoe ui light" | "segoe ui semilight" | "segoe ui black" => {
            Some((2210.0 / 2048.0, 514.0 / 2048.0))
        }
        // MS Gothic (win/hhea 220 / 36 per 256, no line gap) with the external leading Word gives
        // East Asian fonts, 30% of the em (76 units), half above and half below: Word steps
        // zenodo-053's 11 pt check-box lines at 1.15 spacing 16.4 pt apart and govuk-016's 12 pt
        // ones at single spacing 15.54 pt, 1.297 em, where the font's own line is 1 em. (Its
        // Japanese names too, which a font table may give as the name to draw it by.)
        "ms gothic" | "ms pgothic" | "ＭＳ ゴシック" | "ＭＳ Ｐゴシック" => Some((258.0 / 256.0, 74.0 / 256.0)),
        // Every Aptos family (Display, Narrow, Serif, Mono, each weight): hhea 1923 / 577.
        f if is_aptos(f) => Some((1923.0 / 2048.0, 577.0 / 2048.0)),
        f if is_overpass(f) => Some((0.982, 0.284)),
        _ => None,
    }
}

/// Overpass and its weights. Word's PDFs embed the original static Overpass, whose line is
/// 1.266 em: zenodo-067 steps its 10.5 pt single-spaced Overpass paragraphs 13.294 pt on average
/// (Word places them 13.32 or 13.20 pt apart), with the 0.982 em ascent its embedded font
/// descriptor declares. The variable Overpass in the pinned open font input has win metrics of
/// (2316 + 756) / 2000 = 1.536 em, so its own line would be 21% taller.
fn is_overpass(family: &str) -> bool {
    let f = family.trim().to_ascii_lowercase();
    f == "overpass" || overpass_weight(&f).is_some()
}

/// Cambria Math, whose text lines Word steps like Cambria's (1946 + 455 per 2048 em), not by
/// its own much taller math metrics: zenodo-082's Word PDF embeds Cambria Math and steps its
/// 10.5 pt equation paragraphs (1.15 lines, 4 pt apart) 18.12 pt, 14.15 pt of line.
fn is_cambria_math(family: &str) -> bool {
    family.trim().eq_ignore_ascii_case("cambria math")
}

/// The single line, in points at `size`, of the font a document asks for when a fallback face
/// draws characters that font has but its stand-in lacks. Word draws them in the requested font,
/// so the line keeps that font's spacing instead of the fallback face's. Only these:
/// - Cambria and Cambria Math: Caladea has no Greek or Cyrillic and only some math symbols, and
///   Word's PDFs (zenodo-082) step their lines by Cambria's line whatever the letters.
/// - Symbol, Wingdings and Wingdings 2: their private-use bullets are drawn as standard
///   characters by whatever face has them, but Word draws them in the symbol font itself. Word
///   steps zenodo-156's Wingdings-bulleted 11 pt Calibri lines 13.44 pt, Calibri's line, where
///   Source Sans 3's line for the ▪ made them 14.59 pt.
///
/// Other families keep the fallback face's own line, because which letters their originals hold
/// isn't established here.
pub fn covered_fallback_line(family: &str, size: f64) -> Option<(f64, f64)> {
    let family = &*face_name(family).map_or(Cow::Borrowed(family), |(base, ..)| base);
    let f = family.trim().to_ascii_lowercase();
    if !matches!(
        f.as_str(),
        "cambria" | "cambria math" | "symbol" | "wingdings" | "wingdings 2" | "ms gothic" | "ms pgothic" | "ＭＳ ゴシック" | "ＭＳ Ｐゴシック"
    ) {
        return None;
    }
    requested_line(family).map(|(a, d)| (a * size, d * size))
}

/// Aptos, Aptos Display, Narrow, Serif, Mono and each weight.
fn is_aptos(family: &str) -> bool {
    let f = family.trim().to_ascii_lowercase();
    f == "aptos" || f.starts_with("aptos ")
}

/// Single line spacing for text a document sets in `family`, drawn with `face` ([`resolve`]),
/// at `size` points: (ascent, descent) in points. The face's own Word for Windows line
/// ([`line_metrics`]) when it is the font asked for, except Aptos ([`requested_line`]). A
/// substitute keeps the line of the font it stands in for where that is known
/// ([`requested_line`]), and otherwise its hhea line, which
/// metric-compatible substitutes share with their originals and which keeps a Thai font drawn
/// with Sarabun (Angsana New, Cordia New…) near its own small-letter spacing (1.30 em, not
/// Sarabun's 1.853 em).
pub fn single_line(family: &str, face: &crate::FontFace, substituted: bool, size: f64) -> (f64, f64) {
    // "Arial Bold" spaces lines as Arial does.
    let family = &*face_name(family).map_or(Cow::Borrowed(family), |(base, ..)| base);
    let classic_postscript = matches!(family.trim().to_ascii_lowercase().as_str(), "times" | "courier" | "helvetica");
    // Aptos's, Cambria Math's and the open variable Overpass's own win metrics aren't what Word
    // spaces them by, so their lines hold when they are installed. Times, Courier and Helvetica
    // take the same line pitch as their Windows counterparts on macOS too.
    if let Some((a, d)) =
        requested_line(family).filter(|_| substituted || is_aptos(family) || is_cambria_math(family) || is_overpass(family) || classic_postscript)
    {
        return (a * size, d * size);
    }
    if !substituted {
        let (a, d) = line_metrics(face);
        let k = size / face.upem.max(1.0);
        return (a * k, d * k);
    }
    let (a, d) = face_line(face, true);
    let k = size / face.upem.max(1.0);
    (a * k, d * k)
}

/// Measured adjustments for an open substitute. Selected Latin and Ethiopic fits use
/// PDF-declared advances and the line returned by `single_line`, with original line metrics
/// where known. They retain the open face's glyph height; their kerning is not established.
/// TH Sarabun New/PSK also use measured glyph scales, kerning and line metrics when drawn with
/// Sarabun, whose letters otherwise appear about 1.47 times as tall at the same point size.
#[derive(Clone, Copy)]
pub struct MetricFit {
    style: Option<&'static crate::thsarabun::ThSarabunStyle>,
    advances: &'static [(char, u16)],
    line: (f64, f64),
}

impl std::fmt::Debug for MetricFit {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MetricFit").field("line", &self.line).finish()
    }
}

impl PartialEq for MetricFit {
    fn eq(&self, other: &Self) -> bool {
        let same_style = match (self.style, other.style) {
            (Some(a), Some(b)) => std::ptr::eq(a, b),
            (None, None) => true,
            _ => false,
        };
        same_style && std::ptr::eq(self.advances, other.advances) && self.line == other.line
    }
}

impl MetricFit {
    /// Glyph scale for the substitute; non-Thai fits retain the selected open face's height.
    pub fn scale(&self, thai: bool) -> f32 {
        self.style.map_or(1.0, |s| if thai { s.thai_scale } else { s.latin_scale })
    }

    /// Original advance in ems, where measured; unmeasured characters retain fallback advances.
    pub fn advance(&self, c: char) -> Option<f32> {
        self.advances.binary_search_by_key(&c, |e| e.0).ok().and_then(|i| self.advances.get(i)).map(|e| f32::from(e.1) / 1000.0)
    }

    /// Measured kerning in ems; PDF advance tables do not establish kerning pairs.
    pub fn kern(&self, left: char, right: char) -> f32 {
        if self.style.is_none() {
            return 0.0;
        }
        let k = crate::thsarabun::KERN;
        k.binary_search_by(|e| (e.0, e.1).cmp(&(left, right))).ok().and_then(|i| k.get(i)).map_or(0.0, |e| f32::from(e.2) / 1000.0)
    }

    /// Normalized line metrics, from `single_line` or the complete Thai fit.
    pub fn line(&self) -> (f64, f64) {
        self.line
    }

    /// The substitute should be shaped with its tabular figures (`tnum`): Cambria's digits all
    /// take 554/1000 em (592 bold, 528 italic, 573 bold italic), and Caladea's tabular figures are
    /// exactly that wide, where its default proportional ones (362-517) would sit in gaps.
    pub fn tabular_digits(&self) -> bool {
        [
            crate::latin_metrics::CAMBRIA_REGULAR,
            crate::latin_metrics::CAMBRIA_ITALIC,
            crate::latin_metrics::CAMBRIA_BOLD,
            crate::latin_metrics::CAMBRIA_BOLD_ITALIC,
        ]
        .iter()
        .any(|t| std::ptr::eq(*t, self.advances))
    }
}

/// Measured advances for condensed Arial families drawn with Roboto, Gotham Book/Medium with
/// Montserrat, Nyala with Noto Sans Ethiopic, Garamond with Tinos or Times New Roman, Cambria
/// with Caladea, Verdana with Inter and Calibri Light with Carlito; active only with the expected substitute.
/// TH Sarabun New/PSK additionally use their full scale, kerning and line fit with Sarabun.
/// Other requested families keep the selected face's metrics.
pub fn metric_fit(family: &str, bold: bool, italic: bool) -> Option<MetricFit> {
    let (family, bold) = if family.eq_ignore_ascii_case("*Tahoma-Bold-4304") { ("Tahoma", true) } else { (family, bold) };
    let measured = if family.eq_ignore_ascii_case("Arial Nova Cond Light") && !bold {
        Some(if italic { crate::latin_metrics::NOVA_COND_LIGHT_ITALIC } else { crate::latin_metrics::NOVA_COND_LIGHT_REGULAR })
    } else if family.eq_ignore_ascii_case("Arial Narrow") && !italic {
        Some(if bold { crate::latin_metrics::ARIAL_NARROW_BOLD } else { crate::latin_metrics::ARIAL_NARROW_REGULAR })
    } else if (family == "等线" || family.eq_ignore_ascii_case("DengXian")) && !italic {
        // DengXian's Latin letters, drawn with Carlito (zenodo-056: its body text ran 7% narrow).
        Some(if bold { crate::latin_metrics::DENGXIAN_BOLD } else { crate::latin_metrics::DENGXIAN_REGULAR })
    } else if family.eq_ignore_ascii_case("Aptos Narrow") && !italic {
        Some(if bold { crate::latin_metrics::APTOS_NARROW_BOLD } else { crate::latin_metrics::APTOS_NARROW_REGULAR })
    } else if family.eq_ignore_ascii_case("Gotham Book") && !italic {
        // Bold too: Gotham Book is one weight, and Word emboldens it and keeps its widths
        // (zenodo-095's bold note is set with Gotham-Book in Word's PDF, as wide as regular text).
        Some(crate::latin_metrics::GOTHAM_BOOK)
    } else if family.eq_ignore_ascii_case("Gotham Medium") && !bold && !italic {
        Some(crate::latin_metrics::GOTHAM_MEDIUM)
    } else if family.eq_ignore_ascii_case("Nyala") {
        Some(crate::latin_metrics::NYALA)
    } else if family.eq_ignore_ascii_case("Garamond") && !(bold && italic) {
        Some(match (bold, italic) {
            (true, _) => crate::latin_metrics::GARAMOND_BOLD,
            (_, true) => crate::latin_metrics::GARAMOND_ITALIC,
            _ => crate::latin_metrics::GARAMOND_REGULAR,
        })
    } else if family.eq_ignore_ascii_case("Tahoma") && !italic {
        Some(if bold { crate::latin_metrics::TAHOMA_BOLD } else { crate::latin_metrics::TAHOMA_REGULAR })
    } else if family.eq_ignore_ascii_case("Calibri Light") {
        // Calibri Light has no bold: Word emboldens the light face and keeps its widths
        // (zenodo-049's bold italic runs are set with Calibri-LightItalic in Word's PDF).
        Some(if italic { crate::latin_metrics::CALIBRI_LIGHT_ITALIC } else { crate::latin_metrics::CALIBRI_LIGHT_REGULAR })
    } else if family.eq_ignore_ascii_case("Verdana") {
        Some(match (bold, italic) {
            (true, true) => crate::latin_metrics::VERDANA_BOLD_ITALIC,
            (true, false) => crate::latin_metrics::VERDANA_BOLD,
            (false, true) => crate::latin_metrics::VERDANA_ITALIC,
            (false, false) => crate::latin_metrics::VERDANA_REGULAR,
        })
    } else if family.eq_ignore_ascii_case("Cambria") {
        Some(match (bold, italic) {
            (true, true) => crate::latin_metrics::CAMBRIA_BOLD_ITALIC,
            (true, false) => crate::latin_metrics::CAMBRIA_BOLD,
            (false, true) => crate::latin_metrics::CAMBRIA_ITALIC,
            (false, false) => crate::latin_metrics::CAMBRIA_REGULAR,
        })
    } else {
        None
    };
    if let Some(advances) = measured {
        let r = resolve(family, bold, italic);
        let expected: &[&str] = if family.eq_ignore_ascii_case("Nyala") {
            &["Noto Sans Ethiopic"]
        } else if family.eq_ignore_ascii_case("Gotham Book") || family.eq_ignore_ascii_case("Gotham Medium") {
            &["Montserrat"]
        } else if family.eq_ignore_ascii_case("Cambria") {
            // Only its open stand-in: Windows draws Cambria itself.
            &["Caladea"]
        } else if family.eq_ignore_ascii_case("Calibri Light") || family == "等线" || family.eq_ignore_ascii_case("DengXian") {
            &["Carlito"]
        } else if family.eq_ignore_ascii_case("Verdana") {
            &["Inter"]
        } else if family.eq_ignore_ascii_case("Tahoma") {
            &["Arimo"]
        } else if family.eq_ignore_ascii_case("Garamond") {
            // Its serif stand-ins: Tinos where only open fonts exist, Times New Roman on Windows.
            &["Tinos", "Times New Roman"]
        } else {
            &["Roboto"]
        };
        if r.substituted && expected.contains(&r.face.family.as_str()) {
            return Some(MetricFit { style: None, advances, line: single_line(family, r.face.get(), true, 1.0) });
        }
    }
    // Layout asks for every shaped piece: rule most families out without allocating.
    if !family.trim_start().get(..2).is_some_and(|p| p.eq_ignore_ascii_case("th")) {
        return None;
    }
    let key: String = family.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
    if !matches!(key.as_str(), "thsarabunnew" | "thsarabunpsk") {
        return None;
    }
    let r = resolve(family, bold, italic);
    if !r.substituted || r.face.family != "Sarabun" {
        return None;
    }
    let style = match (bold, italic) {
        (false, false) => &crate::thsarabun::REGULAR,
        (true, false) => &crate::thsarabun::BOLD,
        (false, true) => &crate::thsarabun::ITALIC,
        (true, true) => &crate::thsarabun::BOLD_ITALIC,
    };
    let (a, d) = crate::thsarabun::LINE;
    Some(MetricFit { style: Some(style), advances: style.advances, line: (a / 1000.0, d / 1000.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn condensed_latin_widths_are_measured_and_do_not_change_fallback_lines() {
        for advances in [
            crate::latin_metrics::NOVA_COND_LIGHT_REGULAR,
            crate::latin_metrics::NOVA_COND_LIGHT_ITALIC,
            crate::latin_metrics::ARIAL_NARROW_REGULAR,
            crate::latin_metrics::ARIAL_NARROW_BOLD,
            crate::latin_metrics::GOTHAM_BOOK,
            crate::latin_metrics::GOTHAM_MEDIUM,
            crate::latin_metrics::CAMBRIA_REGULAR,
            crate::latin_metrics::CAMBRIA_ITALIC,
            crate::latin_metrics::CAMBRIA_BOLD,
            crate::latin_metrics::CAMBRIA_BOLD_ITALIC,
            crate::latin_metrics::VERDANA_REGULAR,
            crate::latin_metrics::VERDANA_ITALIC,
            crate::latin_metrics::VERDANA_BOLD,
            crate::latin_metrics::VERDANA_BOLD_ITALIC,
            crate::latin_metrics::CALIBRI_LIGHT_REGULAR,
            crate::latin_metrics::CALIBRI_LIGHT_ITALIC,
            crate::latin_metrics::APTOS_NARROW_REGULAR,
            crate::latin_metrics::APTOS_NARROW_BOLD,
            crate::latin_metrics::TAHOMA_BOLD,
            crate::latin_metrics::DENGXIAN_REGULAR,
            crate::latin_metrics::DENGXIAN_BOLD,
        ] {
            assert!(advances.windows(2).all(|p| p[0].0 < p[1].0));
            let fit = MetricFit { style: None, advances, line: (1.0, 0.25) };
            assert!(fit.advance(' ').is_some_and(|w| w > 0.0));
            assert_eq!(fit.advance('漢'), None);
            assert_eq!(fit.scale(false), 1.0);
            assert_eq!(fit.line(), (1.0, 0.25));
            assert_eq!(fit.kern('A', 'V'), 0.0);
        }
        assert!(metric_fit("Arial Nova Cond Light", true, false).is_none());
        assert!(metric_fit("Arial", false, false).is_none());
    }

    #[test]
    fn narrow_substitutes_use_condensed_open_outlines_with_measured_advances() {
        let db = FontDb::global();
        if std::env::var_os("CRAFT_FONTS_REQUIRED").is_some() {
            assert!(db.has_family("Roboto"), "prepared open-font input is required");
        }
        if !db.has_family("Roboto") {
            return;
        }
        for (family, bold, italic) in [
            ("Arial Nova Cond Light", false, false),
            ("Arial Nova Cond Light", false, true),
            ("Arial Narrow", false, false),
            ("Arial Narrow", true, false),
            ("Aptos Narrow", false, false),
            ("Aptos Narrow", true, false),
        ] {
            let r = resolve(family, bold, italic);
            assert_eq!(r.face.family, "Roboto");
            assert!(r.face.style.contains("wdth:75"), "{}", r.face.style);
            let fit = metric_fit(family, bold, italic).unwrap();
            assert!(fit.advance('e').is_some());
            assert_eq!(fit.line(), single_line(family, r.face.get(), true, 1.0));
        }
    }

    #[test]
    fn legacy_tahoma_bold_alias_preserves_weight_and_metric_style() {
        assert_eq!(face_name("*Tahoma-Bold-4304"), Some(("Tahoma".into(), true, false)));
        let a = resolve("*Tahoma-Bold-4304", false, false);
        let b = resolve("Tahoma", true, false);
        assert_eq!(a.face.style, b.face.style);
        assert_eq!(metric_fit("*Tahoma-Bold-4304", false, false), metric_fit("Tahoma", true, false));
    }

    #[test]
    fn gotham_substitutes_preserve_book_medium_and_bold_weights() {
        let db = FontDb::global();
        if std::env::var_os("CRAFT_FONTS_REQUIRED").is_some() {
            assert!(db.has_family("Montserrat"));
        }
        if !db.has_family("Montserrat") {
            return;
        }
        for (family, weight, fitted) in [("Gotham Book", 400.0, true), ("Gotham Medium", 500.0, true), ("Gotham Bold", 700.0, false)] {
            let r = resolve(family, false, false);
            assert_eq!(r.face.family, "Montserrat");
            assert_eq!(r.face.weight, weight);
            assert!(r.substituted);
            assert_eq!(metric_fit(family, false, false).is_some(), fitted);
        }
    }

    #[test]
    fn overpass_bold_means_weight_700_instead_of_extrabold_800() {
        assert_eq!(style_name_for("Overpass", true, false), "Bold");
        if FontDb::global().has_family("Overpass") {
            assert_eq!(resolve("Overpass", true, false).face.weight, 700.0);
        }
    }

    #[test]
    fn nyala_fitting_uses_word_metrics_instead_of_the_taller_open_fallback_line() {
        assert_eq!(requested_line("Nyala"), Some((1660.0 / 2048.0, 480.0 / 2048.0)));
        if FontDb::global().has_family("Noto Sans Ethiopic") {
            let fit = metric_fit("Nyala", false, false).unwrap();
            assert!(fit.advance('ሀ').is_some());
            assert_eq!(fit.line(), (1660.0 / 2048.0, 480.0 / 2048.0));
        }
    }

    #[test]
    fn the_line_gap_goes_above_the_ascent() {
        // Times New Roman (hhea 1825 / -443, gap 87), and a font with a large gap: Word puts the
        // first baseline the ascent plus the whole gap below the line top.
        assert_eq!(hhea_line(1825, -443, 87), (1912.0, 443.0));
        assert_eq!(hhea_line(1536, -512, 452), (1988.0, 512.0));
        // A negative gap adds nothing; the most negative descender doesn't overflow.
        assert_eq!(hhea_line(1000, -300, -50), (1000.0, 300.0));
        assert_eq!(hhea_line(1000, i16::MIN, 0), (1000.0, 32768.0));
    }

    #[test]
    fn single_spacing_uses_word_for_windows_metrics() {
        // Times New Roman and Arial: the win metrics equal hhea, so the whole gap is external
        // leading (13.8 pt at 12 pt). Calibri: the win metrics already cover hhea + gap (2500).
        assert_eq!(win_line(1825, 443, 1825, -443, 87), (1912.0, 443.0));
        assert_eq!(win_line(1854, 434, 1854, -434, 67), (1921.0, 434.0));
        assert_eq!(win_line(1950, 550, 1536, -512, 452), (1950.0, 550.0));
        // Sarabun: 1.853 em on Windows (hhea would give 1.30 em).
        assert_eq!(win_line(1286, 567, 1068, -232, 0), (1286.0, 567.0));
        // Extremes don't overflow; a negative gap adds nothing.
        assert_eq!(win_line(u16::MAX, u16::MAX, i16::MIN, i16::MAX, i16::MIN), (65535.0, 65535.0));
        assert_eq!(win_line(0, 0, 0, 0, 0), (0.0, 0.0));
        // The bundled Sarabun measures that way.
        let r = resolve("Sarabun", false, false);
        assert_eq!(r.face.family, "Sarabun");
        assert_eq!(line_metrics(&r.face), (1286.0, 567.0));
        // Zero win metrics fall back to hhea, as do absurd ones; hhea first when asked.
        assert_eq!(pick_line(Some((0, 0)), Some((800, -200, 0)), 1000.0, false), Some((800.0, 200.0)));
        assert_eq!(pick_line(Some((9000, 0)), Some((800, -200, 0)), 1000.0, false), Some((800.0, 200.0)));
        assert_eq!(pick_line(Some((1286, 567)), Some((1068, -232, 0)), 1000.0, true), Some((1068.0, 232.0)));
        assert_eq!(pick_line(None, None, 1000.0, false), None);
    }

    /// What a PDF viewer copies names a face by its PostScript name: the text keeps its weight and
    /// slant, and the family is the one the Font box lists.
    #[test]
    fn postscript_names_are_the_face_they_name() {
        for (name, family, bold, italic) in [
            ("SourceSans3-Bold", "Source Sans 3", true, false),
            ("sourcesans3-bold", "Source Sans 3", true, false),
            ("Carlito-BoldItalic", "Carlito", true, true),
            // No bold of its own among the bundled faces: the family's, made bold.
            ("Inter-Bold", "Inter", true, false),
            ("Arial-BoldMT", "Arial", true, false),
            ("TimesNewRomanPS-BoldItalicMT", "Times New Roman", true, true),
        ] {
            assert_eq!(face_name(name), Some((family.into(), bold, italic)), "{name}");
            assert_eq!(resolve(name, false, false).face.id(), resolve(family, bold, italic).face.id(), "{name}");
        }
        for other in ["No-Such", "NoSuchFont-Bold", "-Bold", "-", "Source Sans 3", "ก-Bold", "X-Boldé"] {
            assert_eq!(face_name(other), None, "{other}");
        }
    }

    /// A substitute keeps the spacing of the font it stands in for: Cambria 1.172 em and Courier
    /// New 1.133 em whatever draws them, a Thai font drawn with Sarabun near 1.30 em, and the
    /// font asked for its own Word for Windows line (Sarabun 1.853 em).
    #[test]
    fn face_names_resolve_to_their_family_and_style() {
        // govuk-029's headings ask for "Arial Bold": Word draws Arial's bold, not a fallback.
        let a = resolve("Arial Bold", false, false);
        let b = resolve("Arial", true, false);
        assert_eq!(a.face.id(), b.face.id());
        assert_eq!((a.synth_bold, a.substituted), (b.synth_bold, b.substituted));
        assert_eq!(resolve("Times New Roman Bold Italic", false, false).face.id(), resolve("Times New Roman", true, true).face.id());
        assert_eq!(resolve("arial italic", false, false).face.id(), resolve("Arial", false, true).face.id());
        let face = crate::FontDb::global().face(crate::FALLBACK_FAMILY, "Regular");
        assert_eq!(single_line("Arial Bold", &face, true, 12.0), single_line("Arial", &face, true, 12.0));
        assert_eq!(substitute_for("Arial Bold"), substitute_for("Arial"));
        // Other words are part of the family name.
        assert_eq!(face_name("Calibri Light"), None);
        assert_eq!(face_name("Arial Black"), None);
        assert_eq!(face_name("Bold"), None);
        assert_eq!(face_name("Bembo Regular"), Some(("Bembo".into(), false, false)));
    }

    /// Symbol and Wingdings keep Word's line when drawn with a substitute: a Symbol bullet makes
    /// a Calibri line taller, as in Word (win ascent 2059 / 2048 against Calibri's 1950).
    #[test]
    fn list_symbol_fonts_keep_their_line() {
        let face = crate::FontDb::global().face(crate::FALLBACK_FAMILY, "Regular");
        let em = |f: &str| {
            let (a, d) = single_line(f, &face, true, 1.0);
            ((a * 10000.0).round() / 10000.0, (d * 10000.0).round() / 10000.0)
        };
        assert_eq!(em("Symbol"), (1.0054, 0.2197));
        assert_eq!(em("Wingdings"), (0.8989, 0.2109));
        assert_eq!(em("Segoe UI Symbol"), (1.0791, 0.251));
        assert_eq!(em("MS Gothic"), (1.0078, 0.2891));
    }

    #[test]
    fn an_equation_taller_than_cambria_maths_ascent_takes_its_line_gap() {
        let (hhea, gap) = math_gap(12.0);
        assert!((hhea - 12.0 * 1595.0 / 2048.0).abs() < 1e-9 && (gap - 12.0 * 353.0 / 2048.0).abs() < 1e-9);
        // With the gap, the plain line is Cambria Math's single line (1948 of 2048 against the
        // 1946 its win metrics give: 0.01 pt at 12 pt).
        assert!((hhea + gap - math_line(12.0).0).abs() < 0.02);
    }

    #[test]
    fn equations_keep_cambria_maths_line() {
        let (a, d) = math_line(12.0);
        assert!((a - 12.0 * 1946.0 / 2048.0).abs() < 1e-9 && (d - 12.0 * 455.0 / 2048.0).abs() < 1e-9, "{a} {d}");
    }

    #[test]
    fn corpus_font_substitutions_prefer_bundled_open_stand_ins() {
        assert_eq!(substitutes("Univers").first(), Some(&"Arimo"));
        assert_eq!(substitutes("Arial Narrow").first(), Some(&"Roboto"));
        assert_eq!(substitutes("Gotham Book").first(), Some(&"Montserrat"));
        assert_eq!(substitutes("Garamond").first(), Some(&"Tinos"));
        assert_eq!(substitutes("Calibri").first(), Some(&"Carlito"));
        assert_eq!(substitutes("Calibri Light").first(), Some(&"Carlito"));
        assert_eq!(substitutes("Cambria").first(), Some(&"Caladea"));
        assert_eq!(substitutes("Cambria Math").first(), Some(&"Caladea"));
    }

    #[test]
    fn freely_licensed_source_sans_pro_uses_its_original_face() {
        assert_eq!(open_substitute("Source Sans Pro"), Some("Source Sans Pro"));
        let db = FontDb::global();
        if std::env::var_os("CRAFT_FONTS_REQUIRED").is_some() {
            assert!(db.has_family("Source Sans Pro"));
        }
        if db.has_family("Source Sans Pro") {
            for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
                let r = resolve("Source Sans Pro", bold, italic);
                assert_eq!(r.face.family, "Source Sans Pro");
                assert!(!r.substituted);
                assert_eq!(substitute_for("Source Sans Pro"), None);
                assert_eq!(r.face.italic, italic);
                assert_eq!(r.face.weight >= 600.0, bold);
            }
        }
    }

    /// DengXian (等线) is drawn with Carlito on every platform, so its measured Latin widths apply
    /// where Arial is installed too (zenodo-056 on Windows).
    #[test]
    fn dengxian_is_drawn_with_carlito_everywhere() {
        assert_eq!(open_substitute("等线"), Some("Carlito"));
        assert_eq!(open_substitute("DengXian"), Some("Carlito"));
    }

    #[test]
    fn open_original_roboto_is_not_replaced_with_arimo() {
        assert_eq!(open_substitute("Roboto"), Some("Roboto"));
        let db = crate::FontDb::global();
        if db.has_family("Roboto") {
            let resolved = resolve("Roboto", false, false);
            assert_eq!(resolved.face.family, "Roboto");
            assert!(!resolved.substituted);
            assert_eq!(substitute_for("Roboto"), None);
        }
    }

    #[test]
    fn pagination_corpus_font_aliases_resolve_to_open_faces_when_available() {
        let db = crate::FontDb::global();
        for (asked, expected) in [
            ("Arial", "Arimo"),
            ("Arial Narrow", "Roboto"),
            ("Arial Unicode MS", "Arimo"),
            ("Calibri", "Carlito"),
            ("Cambria", "Caladea"),
            ("Aptos", "Intos"),
            ("Garamond", "Tinos"),
            ("TimesNewRomanPSMT", "Tinos"),
            ("Courier", "Cousine"),
            ("PT Serif", "Source Serif 4"),
            ("Verdana", "Inter"),
            ("*Tahoma-Bold-4304", "Arimo"),
        ] {
            if db.has_family(expected) {
                assert_eq!(open_substitute(asked), Some(expected), "{asked}");
                let resolved = resolve(asked, false, false);
                assert_eq!(resolved.face.family, expected, "{asked}");
                assert!(resolved.substituted, "{asked}");
                assert_eq!(substitute_for(asked).as_deref(), Some(expected), "{asked}");
            }
        }
        for (asked, expected) in [
            ("Overpass", "Overpass"),
            ("MS Mincho", "Shippori Mincho"),
            ("SimSun", "Noto Sans CJK SC"),
            ("MS Gothic", "BIZ UDPGothic"),
            ("Batang", "NanumGothic"),
            ("Wingdings 3", "Noto Sans Symbols"),
            ("Shruti", "Noto Sans Gujarati"),
            ("Mangal", "Noto Sans Devanagari"),
            ("Nyala", "Noto Sans Ethiopic"),
        ] {
            if db.has_family(expected) {
                assert_eq!(open_substitute(asked), Some(expected), "{asked}");
                let resolved = resolve(asked, false, false);
                assert_eq!(resolved.face.family, expected, "{asked}");
                assert_eq!(resolved.substituted, !expected.eq_ignore_ascii_case(asked), "{asked}");
            }
        }
        for (asked, expected_weight) in
            [("Overpass ExtraLight", 200.0), ("Overpass Light", 300.0), ("Overpass SemiBold", 600.0), ("Overpass ExtraBold", 800.0)]
        {
            if db.has_family("Overpass") {
                let resolved = resolve(asked, false, false);
                assert_eq!(resolved.face.family, "Overpass", "{asked}");
                assert_eq!(resolved.face.weight, expected_weight, "{asked}");
                assert!(!resolved.substituted, "{asked}");
            }
        }
    }

    #[test]
    fn helvetica_and_times_use_the_open_metric_compatible_fonts_first() {
        for f in ["Helvetica", "helvetica", "Arial Nova"] {
            assert_eq!(substitutes(f).first(), Some(&"Arimo"), "{f}");
        }
        for f in ["Times", "times"] {
            assert_eq!(substitutes(f).first(), Some(&"Tinos"), "{f}");
        }
        assert_eq!(substitutes("Helvetica").get(1), Some(&"Arial"));
        assert_eq!(substitutes("Times").get(1), Some(&"Times New Roman"));
    }

    /// Helvetica's lines are Arial's, whichever face draws them: Apple's own one, an em tall, too.
    #[test]
    fn helvetica_lines_are_as_tall_as_arials() {
        let arimo = resolve("Arial", false, false).face;
        for substituted in [true, false] {
            let (a, d) = single_line("Helvetica", &arimo, substituted, 2048.0);
            assert_eq!((a, d), (1921.0, 434.0), "{substituted}");
        }
        let arial = single_line("Arial", &arimo, true, 2048.0);
        assert!((arial.0 + arial.1 - 2355.0).abs() < 1.0, "{arial:?}");
        assert_eq!(requested_line("Helvetica Neue"), None);
    }

    #[test]
    fn unicode_sans_names_do_not_select_a_monospace_substitute() {
        // Unicode contains "code", but says nothing about equal-width letters. In particular,
        // Arial Unicode MS's Latin text should use Arial's proportional stand-ins when absent.
        let mono = substitutes("Cascadia Code");
        for family in ["Arial Unicode MS", "Lucida Sans Unicode", "Missing Unicode Sans"] {
            assert_ne!(substitutes(family), mono, "{family}");
        }
        assert_eq!(substitutes("Missing Source Code"), mono);
        assert_eq!(substitutes("Missing Unicode Mono"), mono);
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let unicode = resolve("Arial Unicode MS", bold, italic);
            if !FontDb::global().has_family("Arial Unicode MS") {
                let arial = resolve("Arial", bold, italic);
                assert_eq!(unicode.face.id(), arial.face.id());
                assert_eq!((unicode.synth_bold, unicode.synth_italic), (arial.synth_bold, arial.synth_italic));
            }
            let width = |text| crate::shape(&unicode.face, text, &[], |c| c).iter().map(|g| i64::from(g.x_advance)).sum::<i64>();
            assert!(width("iiii") < width("WWWW"), "proportional Latin widths: {bold}/{italic}");
        }
    }

    #[test]
    fn verdana_drawn_with_inter_keeps_its_measured_widths_and_line() {
        for (bold, italic, space) in [(false, false, 0.352), (false, true, 0.352), (true, false, 0.342), (true, true, 0.342)] {
            let r = resolve("Verdana", bold, italic);
            let fit = metric_fit("Verdana", bold, italic);
            if r.substituted && r.face.family == "Inter" {
                let fit = fit.expect("measured Verdana advances with Inter only");
                assert_eq!(fit.advance(' '), Some(space));
                assert_eq!(fit.advance('漢'), None);
                assert!(((fit.line().0 + fit.line().1) * 1000.0 - 1215.33203125).abs() < 0.01);
            } else {
                assert!(fit.is_none(), "other faces keep their own advances");
            }
        }
        assert!(metric_fit("Inter", false, false).is_none());
    }

    #[test]
    fn metric_stand_ins_set_the_same_widths() {
        assert!(same_widths("Times New Roman", "Tinos"));
        assert!(same_widths("Arial Bold", "Arimo"));
        assert!(same_widths("Calibri", "Carlito"));
        assert!(!same_widths("Verdana", "DejaVu Sans"));
        assert!(!same_widths("Tahoma", "Arimo"));
    }

    #[test]
    fn known_faces_are_installed_fonts_or_their_open_stand_ins() {
        // A name nothing draws but a generic substitute (as "ＭＳ ゴシック", MS Gothic's
        // Japanese name, on a machine without it) isn't one.
        assert!(!is_known_face("No Such Font Doc4Me"));
        assert!(is_known_face(crate::FALLBACK_FAMILY));
        // Calibri is, wherever Calibri or Carlito is installed.
        let db = FontDb::global();
        assert_eq!(is_known_face("Calibri"), db.has_family("Calibri") || db.has_family("Carlito"));
    }

    #[test]
    fn substitutes_keep_the_requested_fonts_line() {
        let r = resolve("Sarabun", false, false);
        let em = |(a, d): (f64, f64)| ((a + d) * 1000.0).round() / 1000.0;
        assert_eq!(em(single_line("Sarabun", &r.face, false, 1.0)), 1.853);
        assert_eq!(em(single_line("Cordia New", &r.face, true, 1.0)), 1.3);
        assert_eq!(em(single_line("Cambria", &r.face, true, 1.0)), 1.172);
        assert_eq!(em(single_line("Courier New", &r.face, true, 1.0)), 1.133);
        // Kristen ITC's line is 1.36 em, bold too (zenodo-060's 12 pt footer: 16.32 pt).
        assert_eq!(em(single_line("Kristen ITC", &r.face, true, 12.0)), 16.32);
        // Arial Black's ascent is 1.100 em (govuk-024's 24 pt heading in Word's PDF).
        let (a, d) = single_line("Arial Black", &r.face, true, 24.0);
        assert!((a - 26.414).abs() < 0.01 && (d - 7.43).abs() < 0.01, "{a} {d}");
        // Points scale with the size.
        assert_eq!(em(single_line("Cambria", &r.face, true, 12.0)), 14.068);
        // Cambria Math is spaced like Cambria even when the face drawing it is its own (installed).
        assert_eq!(em(single_line("Cambria Math", &r.face, false, 1.0)), 1.172);
        assert_eq!(em(single_line("cambria math", &r.face, true, 10.5)), 12.31);
        // Letters a stand-in lacks keep Cambria's line in Cambria and Cambria Math runs only.
        assert_eq!(covered_fallback_line("Cambria Math", 10.5).map(em), Some(12.31));
        assert_eq!(covered_fallback_line("Cambria Bold", 1.0).map(em), Some(1.172));
        assert_eq!(covered_fallback_line(" cambria ", 1.0).map(em), Some(1.172));
        // Tahoma's widths apply with Arimo (its space is 0.313 em, Arimo's 0.278; bold 0.293);
        // italic keeps Arimo's.
        if resolve("Tahoma", false, false).face.family == "Arimo" {
            assert_eq!(metric_fit("Tahoma", false, false).and_then(|f| f.advance(' ')), Some(0.313));
            assert_eq!(metric_fit("Tahoma", true, false).and_then(|f| f.advance(' ')), Some(0.293));
            assert!(metric_fit("Tahoma", false, true).is_none());
        }
        // Tahoma keeps its own 1.207 em line whatever face draws it (13.277 pt at 11 pt).
        assert_eq!(em(single_line("Tahoma", &r.face, true, 1.0)), 1.207);
        assert_eq!(em(single_line("Tahoma", &r.face, true, 11.0)), 13.277);
        // Garamond keeps Word's 1.125 em line when another face stands in for it, and its measured
        // widths apply with Tinos or Times New Roman, not with other faces.
        assert_eq!(em(single_line("Garamond", &r.face, true, 1.0)), 1.125);
        assert_eq!(metric_fit("Garamond", true, true).map(|f| f.advance(' ')), None, "no bold italic widths were measured");
        if resolve("Garamond", false, false).face.family == "Tinos" {
            let fit = metric_fit("Garamond", false, false).expect("Garamond drawn with Tinos takes its widths");
            assert_eq!(fit.advance(' '), Some(0.25));
            assert_eq!(fit.advance('\u{10FFFF}'), None);
            assert_eq!(em(fit.line()), 1.125);
            assert!(metric_fit("Garamond", false, true).is_some() && metric_fit("Garamond", true, false).is_some());
        }
        // Cambria's measured widths (and tabular figures) apply with Caladea only.
        if resolve("Cambria", false, false).face.family == "Caladea" {
            for (bold, italic, digit) in [(false, false, 0.554), (true, false, 0.592), (false, true, 0.528), (true, true, 0.573)] {
                let fit = metric_fit("Cambria", bold, italic).expect("Cambria drawn with Caladea takes its widths");
                assert_eq!(fit.advance('0'), Some(digit));
                assert!(fit.tabular_digits());
                assert_eq!(em(fit.line()), 1.172);
            }
            assert_eq!(metric_fit("Cambria", false, false).and_then(|f| f.advance('e')), Some(0.488));
        }
        assert!(metric_fit("Garamond", false, false).is_none_or(|f| !f.tabular_digits()));
        // Calibri Light's narrower widths apply with Carlito, also to (synthetic) bold.
        if resolve("Calibri Light", false, false).face.family == "Carlito" {
            assert_eq!(metric_fit("Calibri Light", false, false).and_then(|f| f.advance('A')), Some(0.563));
            assert!(metric_fit("Calibri Light", false, true).is_some());
            assert_eq!(metric_fit("Calibri Light", true, true).and_then(|f| f.advance('A')), Some(0.563));
            assert!(metric_fit("Calibri", false, false).is_none());
        }
        // Gotham Book's widths apply with Montserrat to (synthetic) bold as well.
        if resolve("Gotham Book", false, false).face.family == "Montserrat" {
            let regular = metric_fit("Gotham Book", false, false).and_then(|f| f.advance('e'));
            assert!(regular.is_some());
            assert_eq!(metric_fit("Gotham Book", true, false).and_then(|f| f.advance('e')), regular);
        }
        // So do Symbol and Wingdings bullets drawn as standard characters by another face.
        // Overpass, every weight, steps 1.266 em whatever face draws it (13.293 pt at 10.5 pt).
        for name in ["Overpass", "Overpass Light", "overpass extrabold"] {
            assert_eq!(em(single_line(name, &r.face, false, 1.0)), 1.266, "{name}");
        }
        assert_eq!(em(single_line("Overpass", &r.face, true, 10.5)), 13.293);
        assert_eq!(covered_fallback_line("Wingdings", 11.0).map(em), Some(12.208));
        assert_eq!(covered_fallback_line("Symbol", 1.0).map(em), Some(1.225));
        assert_eq!(covered_fallback_line("wingdings 2", 1.0).map(em), Some(1.054));
        for other in ["Courier New", "Calibri", "Cambria Mathematics", "Sarabun", "Wingdings 3", "Webdings", ""] {
            assert_eq!(covered_fallback_line(other, 1.0), None, "{other}");
        }
    }

    #[test]
    fn th_sarabun_fonts_fit_sarabun_to_their_metrics() {
        for name in ["TH Sarabun New", "TH SarabunPSK", "th sarabun new", "THSarabunNew", "TH Sarabun PSK"] {
            if resolve(name, false, false).face.family != "Sarabun" {
                assert!(metric_fit(name, false, false).is_none(), "{name}: the selected face needs no Sarabun scaling");
                continue;
            }
            let f = metric_fit(name, false, false).unwrap_or_else(|| panic!("{name}"));
            assert_eq!(f.advance('ก'), Some(0.386), "{name}");
            assert_eq!(f.advance('\u{0E48}'), Some(0.0), "{name}: tone marks take no width");
            assert_eq!(f.advance('😀'), None);
            assert!((f.scale(true) - 400.0 / 586.0).abs() < 1e-5 && (f.scale(false) - 0.68).abs() < 1e-5);
            assert_eq!(f.kern('A', 'V'), -0.05);
            assert_eq!(f.kern('ก', 'ข'), 0.0);
            assert_eq!(f.line(), (0.874, 0.457));
        }
        // Bold has its own widths and Thai scale (ก 407 high against Sarabun Bold's 586).
        if let Some(b) = metric_fit("TH Sarabun New", true, false) {
            assert!((b.scale(true) - 407.0 / 586.0).abs() < 1e-5);
            assert_ne!(b.advance('ก'), Some(0.386));
        }
        // Other families, and fonts that are themselves available, are drawn as they are; TH
        // SarabunIT๙ has no metrics here and is drawn with Sarabun at its own size.
        for name in ["Sarabun", "Arial", "TH Niramit AS", "TH SarabunIT๙", "TH SarabunIT9", "", "T", "THX", "ทดสอบ"] {
            assert!(metric_fit(name, false, false).is_none(), "{name}");
        }
    }

    /// Aptos isn't installed here: the bundled Intos (metric-compatible) draws it, Intos Display
    /// draws Aptos Display, and lines keep the spacing Word gives Aptos (1923 + 577 of 2048).
    #[test]
    fn aptos_is_drawn_with_the_bundled_intos() {
        for (asked, family) in [("Aptos", "Intos"), ("aptos", "Intos"), ("Aptos Display", "Intos Display"), ("Aptos SemiBold", "Intos")] {
            let r = resolve(asked, false, false);
            assert!(r.substituted, "{asked}");
            assert_eq!(r.face.family, family, "{asked}");
            let em = |(a, d): (f64, f64)| ((a + d) * 10000.0).round() / 10000.0;
            assert_eq!(em(single_line(asked, &r.face, true, 1.0)), 1.2207, "{asked}");
            // The same when Aptos itself is installed.
            assert_eq!(em(single_line(asked, &r.face, false, 1.0)), 1.2207, "{asked}");
        }
        for (bold, italic, style) in [(true, false, "Bold"), (false, true, "Italic"), (true, true, "Bold Italic")] {
            let r = resolve("Aptos", bold, italic);
            assert_eq!((r.face.family.as_str(), r.face.style.as_str()), ("Intos", style));
            assert!(!r.synth_bold && !r.synth_italic);
        }
        // Narrow and Serif are not bundled: their own look-alikes when installed, else the
        // next substitutes; Aptos Mono stays with the monospaced ones.
        assert_eq!(substitutes("Aptos Narrow").first(), Some(&"Intos Narrow"));
        assert_eq!(substitutes("Aptos Serif").first(), Some(&"Intos Serif"));
        assert_eq!(substitutes("Aptos Mono").first(), Some(&"Cousine"));
        assert_eq!(requested_line("Aptos Mono"), Some((1923.0 / 2048.0, 577.0 / 2048.0)));
        assert_eq!(requested_line("Aptosx"), None);
    }

    #[test]
    fn thai_families_named_by_weight_are_thai_document_fonts() {
        for f in ["Sarabun Light", "Sarabun ExtraBold", "Kanit Light", "Prompt SemiBold", "Mitr Medium Italic", "Sarabun Thin Italic"] {
            assert!(is_thai_document_font(&f.to_ascii_lowercase()), "{f}");
        }
        for f in ["Inter Light", "Arial Black", "Segoe UI Semibold", "Light"] {
            assert!(!is_thai_document_font(&f.to_ascii_lowercase()), "{f}");
        }
    }

    #[test]
    fn family_cache_stays_bounded() {
        for i in 0..(FAMILY_CACHE_MAX + 50) {
            let _ = resolve(&format!("Zz Missing Family {i}"), false, false);
        }
        assert!(resolve_cache().lock().unwrap_or_else(|e| e.into_inner()).1.len() <= FAMILY_CACHE_MAX);
        let long = "L".repeat(10_000);
        let _ = resolve(&long, false, false);
        assert!(!resolve_cache().lock().unwrap_or_else(|e| e.into_inner()).1.keys().any(|k| k.0.len() > 1000));
    }

    #[test]
    fn unknown_family_substitutes() {
        let r = resolve("Definitely Not A Font 123", false, false);
        assert!(r.substituted);
        let b = resolve("Source Serif 4", true, false);
        assert!(!b.substituted);
        assert!(!b.synth_bold);
        let (a, d) = line_metrics(&b.face);
        assert!(a > 0.0 && d >= 0.0);
    }

    #[test]
    fn palatino_family_prefers_palatino_look_alikes_over_generic_serif() {
        for name in ["Palatino Linotype", "Book Antiqua", "palatino"] {
            let list = substitutes(name);
            let pos = |n: &str| list.iter().position(|x| *x == n);
            assert!(pos("Palatino").is_some() && pos("TeX Gyre Pagella").is_some() && pos("P052").is_some(), "{name}");
            // Free bundled serif faces come before the proprietary platform fonts.
            assert!(pos("Caladea") < pos("Palatino") && pos("Source Serif 4") < pos("Times New Roman"), "{name}");
        }
        assert_eq!(substitutes("Garamond").first(), Some(&"Tinos"));
    }

    /// Verdana and Georgia go to the open fonts nearest their widths (DejaVu Sans, Source Serif
    /// 4) and keep Word's own line spacing for them.
    #[test]
    fn verdana_and_georgia_keep_their_widths_and_lines() {
        assert_eq!(substitutes("Verdana").first(), Some(&"DejaVu Sans"));
        assert!(substitutes("Georgia").iter().position(|x| *x == "Source Serif 4") < substitutes("Georgia").iter().position(|x| *x == "Caladea"));
        let r = resolve("Georgia", false, false);
        let em = |(a, d): (f64, f64)| ((a + d) * 1000.0).round() / 1000.0;
        assert_eq!(em(single_line("Georgia", &r.face, true, 1.0)), 1.136);
        assert_eq!(em(single_line("Verdana", &r.face, true, 1.0)), 1.215);
    }

    #[test]
    fn thai_document_fonts_are_drawn_with_the_bundled_sarabun() {
        for name in ["TH SarabunPSK", "TH SarabunIT๙", "TH Niramit AS", "Angsana New", "AngsanaUPC", "Cordia New", "Noto Sans Thai"] {
            assert_eq!(substitutes(name), &["Sarabun"], "{name}");
        }
        for name in ["TH Sarabun New", "THSarabunNew", "th sarabun new"] {
            assert_eq!(substitutes(name), &["TH SarabunPSK", "Sarabun"], "{name}");
        }
        // Other families keep their substitutes ("Thai" only in a name like "Noto Sans Thai").
        assert_eq!(substitutes("Garamond").first(), Some(&"Tinos"));
        assert_ne!(substitutes("Tahoma"), &["Sarabun"]);
        assert_ne!(substitutes("Theinhardt"), &["Sarabun"]);
        // Not installed here, so the request resolves to Sarabun itself (bundled).
        let r = resolve("TH Sarabun New Doc4Me Test", false, false);
        assert!(r.substituted);
        assert_eq!(r.face.family, "Sarabun");
        let b = resolve("Sarabun", true, false);
        assert!(!b.substituted && !b.synth_bold);
        assert_eq!(b.face.style, "Bold");
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn sarabun_new_is_bundled_and_preferred_when_requested() {
        let db = FontDb::with_font_dirs(vec![]);
        assert_eq!(choose_family(&db, "TH Sarabun New"), ("TH Sarabun New".into(), false));
        assert_eq!(choose_family(&db, "THSarabunNew"), ("TH Sarabun New".into(), false));
        for (style, bytes) in [
            ("Regular", include_bytes!("../../../assets/fonts/thai/THSarabunNew.ttf").as_slice()),
            ("Bold", include_bytes!("../../../assets/fonts/thai/THSarabunNew Bold.ttf").as_slice()),
            ("Italic", include_bytes!("../../../assets/fonts/thai/THSarabunNew Italic.ttf").as_slice()),
            ("Bold Italic", include_bytes!("../../../assets/fonts/thai/THSarabunNew BoldItalic.ttf").as_slice()),
        ] {
            assert_eq!(db.face(&choose_family(&db, "TH Sarabun New").0, style).data(), bytes);
        }
    }

    #[test]
    fn symbol_font_chars_map_to_unicode() {
        assert_eq!(symbol_font_char("Symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("symbol", '\u{F0B7}'), Some('\u{2022}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0A7}'), Some('\u{25AA}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F0D8}'), Some('\u{27A2}'));
        assert_eq!(symbol_font_char("Symbol", '\u{F02D}'), Some('\u{2212}'));
        assert_eq!(symbol_font_char("Wingdings", '\u{F075}'), Some('\u{29EB}'));
        // Same code, other font; unknown codes; ordinary characters.
        assert_eq!(symbol_font_char("Arial", '\u{F0B7}'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{F041}'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{F05B}'), Some('['));
        assert_eq!(symbol_font_char("Symbol", '\u{F031}'), Some('1'));
        assert_eq!(symbol_font_char("Symbol", '\u{F05C}'), None);
        assert_eq!(symbol_font_char("Symbol", 'a'), None);
        assert_eq!(symbol_font_char("Symbol", '\u{10FFFF}'), None);
    }

    #[test]
    fn resolves_weights_named_as_their_own_family() {
        // Word stores a Medium face as the family "Inter Medium" (#219).
        let r = resolve("Inter Medium", false, false);
        assert!(!r.substituted && !r.synth_bold && !r.synth_italic);
        assert_eq!((r.face.family.as_str(), r.face.style.as_str()), ("Inter", "Medium"));
        // Bold and italic within it are drawn from the Medium face.
        let b = resolve("Inter Medium", true, true);
        assert_eq!(b.face.style, "Medium");
        assert!(!b.substituted && b.synth_bold && b.synth_italic);
    }

    #[test]
    fn synthesizes_missing_styles() {
        // JetBrains Mono ships only Regular here.
        let r = resolve("JetBrains Mono", true, true);
        assert!(r.synth_bold && r.synth_italic);
    }

    #[test]
    fn hebrew_and_khmer_fonts_substitute_faces_of_their_script() {
        for f in ["David", "Miriam", "Arial Hebrew", "Calibri Hebrew", "Noto Sans Hebrew", "SomeFont Hebrew"] {
            assert!(substitutes(f).contains(&"Noto Sans Hebrew"), "{f}");
        }
        for f in ["Khmer OS Bokor", "Khmer OS Battambang", "Khmer Mool1", "Khmer OS Muol Light", "DaunPenh"] {
            assert!(substitutes(f).iter().any(|s| s.contains("Khmer")), "{f}: {:?}", substitutes(f));
        }
    }
}
