//! Font database: bundled OFL fonts, user fonts, the installed system fonts (cataloged the first
//! time a lookup needs them, native only), outline cache.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use kurbo::BezPath;
use skrifa::instance::{Location, LocationRef, Size};
use skrifa::outline::{DrawSettings, Engine, GlyphStyles, HintingInstance, HintingOptions, OutlineGlyphFormat, OutlinePen, SmoothMode, Target};
use skrifa::raw::FileRef;
use skrifa::string::StringId;
use skrifa::{GlyphId, MetadataProvider};

pub(crate) mod user;
pub use user::{
    DocumentFont, FONT_FILE_EXTS, FontFormat, Installed, MAX_FONT_FILE_BYTES, UserFont, UserFontError, decode_font_file, is_font_file_name, sniff,
};

/// The family used when a requested family is unknown: Sarabun, Doc4Me's main font (Thai and
/// Latin), bundled so it is there on every platform.
pub const FALLBACK_FAMILY: &str = "Sarabun";

/// Sarabun Regular, the face [`last_resort_face`] falls back to.
static SARABUN_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Sarabun-Regular.ttf");

/// The bundled fonts (OFL), as font file bytes. Japanese fonts are not bundled: they come from
/// the optional craft-fonts build input ([`crate::japanese_document_fonts`]).
pub fn bundled() -> &'static [&'static [u8]] {
    BUNDLED
}

static BUNDLED: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/SourceSans3-Regular.ttf"),
    include_bytes!("../../../assets/fonts/SourceSans3-Semibold.ttf"),
    include_bytes!("../../../assets/fonts/SourceSans3-Bold.ttf"),
    include_bytes!("../../../assets/fonts/SourceSans3-It.ttf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-Regular.ttf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-It.ttf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-Semibold.ttf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-Bold.ttf"),
    include_bytes!("../../../assets/fonts/SourceSerif4-BoldIt.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/JetBrainsMono-Regular.ttf"),
    // Sarabun (OFL, Cadson Demak): Doc4Me's default document and interface font, Thai and Latin.
    SARABUN_REGULAR,
    include_bytes!("../../../assets/fonts/Sarabun-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Sarabun-Medium.ttf"),
    include_bytes!("../../../assets/fonts/Sarabun-SemiBold.ttf"),
    include_bytes!("../../../assets/fonts/Sarabun-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Sarabun-BoldItalic.ttf"),
    // Intos and Intos Display (OFL, github.com/muglug/intos): metric-compatible with Aptos and
    // Aptos Display, Word's default body and heading fonts, so documents in them keep Word's line
    // and page breaks where Aptos isn't installed.
    include_bytes!("../../../assets/fonts/Intos-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Intos-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Intos-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Intos-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/IntosDisplay-Regular.ttf"),
    include_bytes!("../../../assets/fonts/IntosDisplay-Bold.ttf"),
    include_bytes!("../../../assets/fonts/IntosDisplay-Italic.ttf"),
    include_bytes!("../../../assets/fonts/IntosDisplay-BoldItalic.ttf"),
];

/// More bundled fonts on the desktop only (the web build keeps to its size budget):
/// TH SarabunPSK (OFL), TH Sarabun New (GPL-2.0 with font exception), and metric-compatible
/// stand-ins for Word's core fonts: Carlito (Calibri),
/// Caladea (Cambria), Arimo (Arial), Tinos (Times New Roman) and Cousine (Courier New).
/// Corpus alternatives are supplied through the pinned optional craft-fonts checkout.
#[cfg(not(target_arch = "wasm32"))]
static DESKTOP_BUNDLED: &[&[u8]] = &[
    include_bytes!("../../../assets/fonts/thai/THSarabun.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabun Bold.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabun Italic.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabun Bold Italic.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabunNew.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabunNew Bold.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabunNew Italic.ttf"),
    include_bytes!("../../../assets/fonts/thai/THSarabunNew BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Carlito-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Carlito-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Carlito-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Carlito-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Caladea-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Caladea-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Caladea-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Caladea-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Arimo-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Arimo-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Arimo-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Arimo-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Tinos-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Tinos-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Tinos-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Tinos-BoldItalic.ttf"),
    include_bytes!("../../../assets/fonts/Cousine-Regular.ttf"),
    include_bytes!("../../../assets/fonts/Cousine-Bold.ttf"),
    include_bytes!("../../../assets/fonts/Cousine-Italic.ttf"),
    include_bytes!("../../../assets/fonts/Cousine-BoldItalic.ttf"),
];
#[cfg(target_arch = "wasm32")]
static DESKTOP_BUNDLED: &[&[u8]] = &[];

// Thai typefaces shipped by the web app. build.rs generates this list from
// assets/fonts/thai for wasm32 targets and leaves it empty on native targets.
include!(concat!(env!("OUT_DIR"), "/web_fonts.rs"));

#[derive(Clone)]
enum FontBytes {
    Static(&'static [u8]),
    Owned(Arc<Vec<u8>>),
}

/// One loaded font face.
pub struct FontFace {
    id: u32,
    /// Typographic family name (e.g. "Source Sans 3").
    pub family: String,
    /// Typographic style name (e.g. "Semibold", "Italic").
    pub style: String,
    /// The family name Word lists and stores for the face (name ID 1 style, e.g. "Source Sans 3
    /// Semibold"): the typographic family for Regular, Bold and Italic faces, the family plus the
    /// other style words for the rest. See [`legacy_family`].
    pub legacy_family: String,
    /// The family's names in other languages (宋体 for SimSun), from the `name` table. Lookups by
    /// family name accept them; the font list shows them in a matching interface language.
    pub local_names: Vec<LocalName>,
    /// The face's PostScript name ("SourceSans3-Bold"), when the font holds one face.
    postscript: Option<String>,
    /// usWeightClass-style weight (400 = regular).
    pub weight: f32,
    pub italic: bool,
    bytes: FontBytes,
    index: u32,
    pub upem: f64,
    /// Average character width in font units (`OS/2.xAvgCharWidth`; half the em for East Asian fonts).
    pub avg_char_width: f64,
    /// Ascender in font units (positive = up).
    pub ascent: f64,
    /// Descender in font units (positive = down).
    pub descent: f64,
    /// Cap height and x height in font units (estimated from the ascent when the font has no OS/2
    /// values).
    pub cap_height: f64,
    pub x_height: f64,
    pub shaper: harfrust::ShaperData,
    /// Variable fonts: the named instance's axis settings (user units; empty = default instance),
    /// the normalised location and the shaper's view of it.
    pub coords: Vec<([u8; 4], f32)>,
    location: Location,
    pub instance: Option<harfrust::ShaperInstance>,
    /// The autohinter's analysis of the font for screen hinting, made once for every size.
    glyph_styles: std::sync::OnceLock<GlyphStyles>,
    /// Basic Multilingual Plane coverage bitset, built on first use.
    bmp: std::sync::OnceLock<Box<[u64]>>,
}

/// A cheap `Copy` handle to a face. Faces are never unloaded, so the handle lives for the rest of
/// the process; unlike cloning an `Arc`, copying it touches no shared reference count (which made
/// parallel composition scale negatively).
#[derive(Clone, Copy)]
pub struct FaceRef(&'static FontFace);

impl FaceRef {
    /// The handle for a loaded face (memoised per face).
    pub fn of(face: &Arc<FontFace>) -> FaceRef {
        static LEAKED: RwLock<Vec<Option<&'static FontFace>>> = RwLock::new(Vec::new());
        let id = face.id as usize;
        if let Some(Some(f)) = LEAKED.read().unwrap_or_else(|e| e.into_inner()).get(id) {
            return FaceRef(f);
        }
        let mut w = LEAKED.write().unwrap_or_else(|e| e.into_inner());
        if w.len() <= id {
            w.resize(id + 1, None);
        }
        let f: &'static FontFace = w[id].unwrap_or_else(|| {
            let keep: &'static Arc<FontFace> = Box::leak(Box::new(face.clone()));
            keep
        });
        w[id] = Some(f);
        FaceRef(f)
    }
    pub fn get(self) -> &'static FontFace {
        self.0
    }
}

impl std::ops::Deref for FaceRef {
    type Target = FontFace;
    fn deref(&self) -> &FontFace {
        self.0
    }
}

impl std::fmt::Debug for FaceRef {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl PartialEq for FaceRef {
    fn eq(&self, o: &FaceRef) -> bool {
        self.0.id == o.0.id
    }
}

impl std::fmt::Debug for FontFace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FontFace({} {})", self.family, self.style)
    }
}

impl FontFace {
    pub fn data(&self) -> &[u8] {
        match &self.bytes {
            FontBytes::Static(b) => b,
            FontBytes::Owned(v) => v.as_slice(),
        }
    }
    pub fn skrifa(&self) -> Option<skrifa::FontRef<'_>> {
        skrifa::FontRef::from_index(self.data(), self.index).ok()
    }
    pub fn hb(&self) -> Option<harfrust::FontRef<'_>> {
        harfrust::FontRef::from_index(self.data(), self.index).ok()
    }
    /// Where in the design space glyphs, metrics and outlines come from.
    pub fn location(&self) -> LocationRef<'_> {
        (&self.location).into()
    }
    /// Is this a named instance of a variable font?
    pub fn is_variable(&self) -> bool {
        !self.coords.is_empty()
    }
    /// Face index within the font file (collections); 0 for plain fonts.
    pub fn index(&self) -> u32 {
        self.index
    }
    /// Unique id of this face within the process.
    pub fn id(&self) -> u32 {
        self.id
    }
    /// Glyph `gid`'s outline in font units, y-down (flipped), uncached: for faces the database
    /// doesn't keep (font list previews); others go through [`FontDb::outline`]'s cache.
    pub fn glyph_outline(&self, gid: u32) -> BezPath {
        self.draw_outline(gid, usize::MAX).path
    }
    /// [`Self::glyph_outline`], or `None` when it takes more than `max_elements` path elements: a
    /// colour glyph's clip shapes, which a hostile font could repeat without end.
    pub fn glyph_outline_capped(&self, gid: u32, max_elements: usize) -> Option<BezPath> {
        let pen = self.draw_outline(gid, max_elements);
        (!pen.over).then_some(pen.path)
    }
    fn draw_outline(&self, gid: u32, max_elements: usize) -> FlipPen {
        let mut pen = FlipPen { path: BezPath::new(), room: max_elements, over: false };
        if let Some(f) = self.skrifa()
            && let Some(g) = f.outline_glyphs().get(GlyphId::new(gid))
        {
            let _ = g.draw(DrawSettings::unhinted(Size::unscaled(), self.location()), &mut pen);
        }
        pen
    }
    /// Glyph `gid`'s outline hinted for screen text by `hinter`, in device pixels, y-down
    /// (flipped). `None` when the glyph can't be hinted.
    fn hinted_glyph_outline(&self, gid: u32, hinter: &HintingInstance) -> Option<BezPath> {
        let f = self.skrifa()?;
        let g = f.outline_glyphs().get(GlyphId::new(gid))?;
        let mut pen = FlipPen { path: BezPath::new(), room: MAX_HINTED_ELEMENTS, over: false };
        g.draw(DrawSettings::hinted(hinter, false), &mut pen).ok()?;
        (!pen.over).then_some(pen.path)
    }

    /// A light hinting instance for `ppem` device pixels per em, as FreeType's `hintslight`:
    /// horizontal edges (baseline, x-height, cap height) move onto whole pixels, nothing moves
    /// sideways. The autohinter for TrueType outlines (their own instructions are ignored), the
    /// font's own hints for PostScript (CFF) ones. Fonts that need their instructions to assemble
    /// glyphs at all aren't hinted: a hostile one could run for seconds. Ported from WordCraft
    /// (MIT OR Apache-2.0).
    fn screen_hinter(&self, ppem: f32) -> Option<HintingInstance> {
        let f = self.skrifa()?;
        let outlines = f.outline_glyphs();
        if outlines.require_interpreter() {
            return None;
        }
        let target = Target::Smooth { mode: SmoothMode::Light, symmetric_rendering: true, preserve_linear_metrics: true };
        let engine = if outlines.format() == Some(OutlineGlyphFormat::Glyf) {
            Engine::Auto(Some(self.glyph_styles.get_or_init(|| GlyphStyles::new(&outlines)).clone()))
        } else {
            Engine::Interpreter
        };
        HintingInstance::new(&outlines, Size::new(ppem), self.location(), HintingOptions { engine, target }).ok()
    }
    /// Is `family` this face's typographic or legacy family name?
    pub fn named(&self, family: &str) -> bool {
        self.family.eq_ignore_ascii_case(family) || self.legacy_family.eq_ignore_ascii_case(family)
    }
    /// Does the face map `c` to a glyph?
    pub fn covers(&self, c: char) -> bool {
        let cp = c as u32;
        if cp < 0x1_0000 {
            let bits = self.bmp.get_or_init(|| {
                let mut b = vec![0u64; 1024].into_boxed_slice();
                if let Some(f) = self.skrifa() {
                    for (cp, _) in f.charmap().mappings() {
                        if cp < 0x1_0000 {
                            b[(cp / 64) as usize] |= 1 << (cp % 64);
                        }
                    }
                }
                b
            });
            return bits[(cp / 64) as usize] & (1 << (cp % 64)) != 0;
        }
        self.skrifa().is_some_and(|f| f.charmap().map(c).is_some())
    }
    /// Does the face carry OpenType glyph substitution (GSUB)? Complex scripts (Myanmar, Khmer,
    /// Indic…) need it to reorder and stack; fonts with only Apple's AAT tables draw them unshaped.
    pub fn has_layout_tables(&self) -> bool {
        use skrifa::raw::TableProvider;
        self.skrifa().is_some_and(|f| f.gsub().is_ok())
    }
    /// Units per em.
    pub fn units_per_em(&self) -> f64 {
        self.upem
    }
    /// (ascent, descent) in font units, both positive.
    pub fn vertical_metrics(&self) -> (f64, f64) {
        (self.ascent, self.descent)
    }
    /// Every mapped character and its glyph id, sorted by code point (the Glyphs panel).
    pub fn chars(&self) -> Vec<(char, u32)> {
        let Some(f) = self.skrifa() else { return vec![] };
        let mut v: Vec<(char, u32)> = f.charmap().mappings().filter_map(|(cp, g)| char::from_u32(cp).map(|c| (c, g.to_u32()))).collect();
        v.sort_unstable_by_key(|x| x.0);
        v.dedup_by_key(|x| x.0);
        v
    }
    /// Advance width of glyph `gid` in font units.
    pub fn advance(&self, gid: u32) -> f64 {
        self.skrifa()
            .and_then(|f| f.glyph_metrics(Size::unscaled(), self.location()).advance_width(GlyphId::new(gid)))
            .map(|a| a as f64)
            .unwrap_or(self.upem * 0.5)
    }
    /// The glyphs' advances in font units, read many at a time ([`Self::advance`] opens the font
    /// for each).
    pub fn unscaled_metrics(&self) -> UnscaledMetrics<'_> {
        UnscaledMetrics { metrics: self.skrifa().map(|f| f.glyph_metrics(Size::unscaled(), self.location())), missing: self.upem * 0.5 }
    }
    /// Glyph id for `c` (0 = .notdef).
    pub fn glyph_for(&self, c: char) -> u32 {
        self.skrifa().and_then(|f| f.charmap().map(c)).map(|g| g.to_u32()).unwrap_or(0)
    }
    /// Is this an East Asian (Chinese, Japanese or Korean) font? Its OS/2 code pages say so
    /// (Shift-JIS, GB2312, Wansung, Big5, Johab), or, without them, it maps common ideographs.
    /// Word applies such a font to East Asian text too (`w:eastAsia`).
    pub fn is_east_asian(&self) -> bool {
        self.skrifa().is_some_and(|f| east_asian_font(&f))
    }
}

/// A face's glyph advances ([`FontFace::unscaled_metrics`]).
pub struct UnscaledMetrics<'a> {
    metrics: Option<skrifa::metrics::GlyphMetrics<'a>>,
    missing: f64,
}

impl UnscaledMetrics<'_> {
    /// Advance width of glyph `gid` in font units, as [`FontFace::advance`] gives it.
    pub fn advance(&self, gid: u32) -> f64 {
        self.metrics.as_ref().and_then(|m| m.advance_width(GlyphId::new(gid))).map_or(self.missing, f64::from)
    }
}

/// Is `f` an East Asian (Chinese, Japanese or Korean) font: do its OS/2 code pages say so
/// (Shift-JIS, GB2312, Wansung, Big5, Johab), or, without them, does it map common ideographs?
fn east_asian_font(f: &skrifa::FontRef<'_>) -> bool {
    use skrifa::raw::TableProvider;
    const CJK_CODE_PAGES: u32 = 0b1_1111 << 17;
    match f.os2().ok().and_then(|t| t.ul_code_page_range_1()) {
        Some(pages) if pages != 0 => pages & CJK_CODE_PAGES != 0,
        _ => ['中', '国', '日'].iter().all(|c| f.charmap().map(*c).is_some()),
    }
}

/// A family name in another language, from a font's `name` table.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalName {
    /// BCP 47 language tag, lowercase (`zh-hans`, `zh-tw`, `ja-jp`).
    pub lang: String,
    /// The name in that language (宋体).
    pub name: String,
    /// The English family name it stands for (SimSun): the face's typographic or legacy family.
    pub english: String,
}

/// Does a `name` table language tag (`zh-Hans`, `zh-TW`, `ja-JP`) suit the interface language
/// `ui` (`zh-hans`, `zh-hant`, `ja`)? Chinese matches by script: Simplified for mainland China and
/// Singapore, Traditional for Taiwan, Hong Kong and Macao.
pub fn name_language_matches(ui: &str, tag: &str) -> bool {
    let parts = |s: &str| s.split(['-', '_']).map(str::to_ascii_lowercase).collect::<Vec<_>>();
    let (u, t) = (parts(ui), parts(tag));
    let (Some(up), Some(tp)) = (u.first(), t.first()) else { return false };
    if up.is_empty() || up != tp {
        return false;
    }
    if up != "zh" {
        return true;
    }
    let traditional = |p: &[String]| p.iter().any(|x| matches!(x.as_str(), "hant" | "tw" | "hk" | "mo"));
    let simplified = |p: &[String]| p.iter().any(|x| matches!(x.as_str(), "hans" | "cn" | "sg"));
    // Plain `zh` is Simplified Chinese, as in the interface languages.
    if traditional(&u) { traditional(&t) } else { simplified(&t) }
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Clone, Debug)]
struct CatalogEntry {
    family: String,
    style: String,
    legacy: String,
    /// The face's PostScript name ([`postscript_name`]).
    postscript: Option<String>,
    local: Vec<LocalName>,
    /// A Chinese, Japanese or Korean font ([`FontFace::is_east_asian`]).
    east_asian: bool,
    path: std::path::PathBuf,
}

/// Process-wide font database.
pub struct FontDb {
    faces: RwLock<Vec<Arc<FontFace>>>,
    outlines: Mutex<HashMap<(u32, u32), Arc<BezPath>>>,
    /// Outlines hinted for the screen, by (face, glyph, size bits); `None` for one that can't be.
    hinted: Mutex<HashMap<(u32, u32, u32), Option<Arc<BezPath>>>>,
    hinters: Mutex<HashMap<(u32, u32), Option<Arc<HintingInstance>>>>,
    /// Fallback faces found per (character, excluded face), valid while the face count is the
    /// one stored (faces are only ever added). Layout asks once per uncovered character, and the
    /// search sorts every loaded face, so without this text in a script the requested font lacks
    /// (Thai, #59) got slower with every font loaded.
    fallbacks: RwLock<FallbackCache>,
    ea_fallbacks: RwLock<EaFallbackCache>,
    #[cfg(not(target_arch = "wasm32"))]
    catalog: RwLock<Vec<CatalogEntry>>,
    /// Fonts the user added at run time, and the folder they are stored in (#582).
    user: RwLock<user::UserFonts>,
    /// Bumped whenever user fonts are added or removed ([`FontDb::generation`]).
    generation: AtomicU64,
    /// The folders the system font scan reads (the platform's font folders for [`FontDb::global`]).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    font_dirs: Vec<std::path::PathBuf>,
    /// Set once the font folders have been scanned. Lookups by family name wait for the first
    /// scan, so what they find doesn't depend on what ran before them.
    #[cfg(not(target_arch = "wasm32"))]
    cataloged: std::sync::OnceLock<()>,
    /// Held while an installed family's files load, so two lookups don't load it twice.
    #[cfg(not(target_arch = "wasm32"))]
    loading: Mutex<()>,
    /// System fallback state: enabled, and characters no system font covers.
    #[cfg(not(target_arch = "wasm32"))]
    sys: Mutex<SysFallback>,
    /// Held through a system fallback search, so searches run one at a time. Without it a search
    /// racing another that was still loading a preferred family ("Padauk" for Myanmar) skipped
    /// that family as already tried and loaded whatever the coverage index found first (only
    /// Padauk Bold), so which face a character fell back to depended on thread timing.
    #[cfg(not(target_arch = "wasm32"))]
    searching: Mutex<()>,
    /// The characters each installed font file maps, read the first time a fallback search
    /// needs that file. Held through a search, so two searches never read a file twice.
    #[cfg(not(target_arch = "wasm32"))]
    coverage: Mutex<CoverageIndex>,
    /// Counts the font folder scans, so the coverage index notices a rescan.
    #[cfg(not(target_arch = "wasm32"))]
    catalog_gen: AtomicU32,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct SysFallback {
    enabled: bool,
    misses: std::collections::HashSet<char>,
    /// Preferred fallback families already loaded (or tried) by a fallback search.
    tried: std::collections::HashSet<&'static str>,
}

/// Characters remembered as covered by no installed font (a cap on memory: once full the set
/// starts over, and the coverage index answers again quickly).
#[cfg(not(target_arch = "wasm32"))]
const SYS_MISSES_MAX: usize = 65_536;

/// Installed font files larger than this are not loaded for a fallback character the coverage
/// index finds in them (a preferred fallback family loads whatever its size).
#[cfg(not(target_arch = "wasm32"))]
const SYS_FALLBACK_MAX_FILE: u64 = 40 << 20;

/// Which characters each cataloged font file maps (#605). Before it, every distinct character no
/// loaded font covered read and parsed every installed font file again: 500 distinct Tangut
/// characters froze the app for most of a minute. Now each file's character maps are read once,
/// when a search first gets to it, and later searches answer from its ranges, loading only a file
/// that matches. The system fallback asks it too before loading a preferred family.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct CoverageIndex {
    /// The catalog scan the file list was taken from (`None` until the first search).
    generation: Option<u32>,
    /// The cataloged font files, sorted.
    files: Vec<IndexedFile>,
    /// Font files whose character maps fallback searches read (each once, and again only when
    /// a rescan finds it replaced).
    reads: usize,
    /// Files loaded by family name ([`FontDb::load_cataloged`]), whether or not they are indexed
    /// yet: a search never loads them a second time.
    loaded: std::collections::HashSet<std::path::PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
impl CoverageIndex {
    /// Does the cataloged file at `path` map `cp`? Its character maps are read the first time.
    fn file_holds(&mut self, path: &std::path::Path, cp: u32) -> bool {
        let Ok(i) = self.files.binary_search_by(|f| f.path.as_path().cmp(path)) else { return false };
        let Some(file) = self.files.get_mut(i) else { return false };
        ranges_hold(file.ranges(&mut self.reads), cp)
    }
}

#[cfg(not(target_arch = "wasm32"))]
struct IndexedFile {
    path: std::path::PathBuf,
    /// The code points the file's faces map, as sorted, disjoint inclusive ranges (`None` until
    /// its character maps are read; empty when they can't be).
    ranges: Option<Box<[(u32, u32)]>>,
    /// The file's size and modification time when its character maps were read: a rescan
    /// drops the ranges of a file replaced since.
    stamp: Option<(u64, std::time::SystemTime)>,
    /// Loaded for a character it covers: its faces are searched as loaded fonts from then on.
    used: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl IndexedFile {
    /// The code points the file maps. Its character maps are read the first time (counted in
    /// `reads`), and its stamp kept with them, so a rescan keeps them unless the file is replaced.
    fn ranges(&mut self, reads: &mut usize) -> &[(u32, u32)] {
        let (path, stamp) = (&self.path, &mut self.stamp);
        self.ranges.get_or_insert_with(|| {
            *reads += 1;
            *stamp = file_stamp(path);
            file_coverage(path)
        })
    }
}

/// The size and modification time of the file at `path` (`None` when it can't be read).
#[cfg(not(target_arch = "wasm32"))]
fn file_stamp(path: &std::path::Path) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// Does `ranges` (sorted, disjoint, inclusive) hold `cp`?
#[cfg(not(target_arch = "wasm32"))]
fn ranges_hold(ranges: &[(u32, u32)], cp: u32) -> bool {
    let i = ranges.partition_point(|r| r.1 < cp);
    ranges.get(i).is_some_and(|r| r.0 <= cp)
}

/// The code points a font file's faces map, gathered face by face into sorted, disjoint,
/// inclusive ranges. Bounded however damaged the file: a budget of mappings read across its
/// faces, and a cap on the ranges kept.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Default)]
struct Coverage {
    ranges: Vec<(u32, u32)>,
    mappings: usize,
}

#[cfg(not(target_arch = "wasm32"))]
impl Coverage {
    const MAX_MAPPINGS: usize = 4 * 0x11_0000;
    const MAX_RANGES: usize = 1 << 17;

    /// Add the code points `f` maps. False once a bound is reached: later faces are left out.
    fn add(&mut self, f: &skrifa::FontRef<'_>) -> bool {
        f.charmap().mappings().all(|(cp, _)| self.push(cp))
    }

    /// Add one mapped code point. False once a bound is reached.
    fn push(&mut self, cp: u32) -> bool {
        if self.mappings >= Self::MAX_MAPPINGS {
            return false;
        }
        self.mappings += 1;
        match self.ranges.last_mut() {
            Some(last) if last.1.checked_add(1) == Some(cp) => last.1 = cp,
            Some(last) if last.0 <= cp && cp <= last.1 => {}
            _ => {
                if self.ranges.len() >= Self::MAX_RANGES {
                    self.compact();
                    // A compaction must free a quarter of the cap, or a crafted file could make
                    // every later mapping sort all the ranges again.
                    if self.ranges.len() > Self::MAX_RANGES / 4 * 3 {
                        return false;
                    }
                }
                self.ranges.push((cp, cp));
            }
        }
        true
    }

    fn compact(&mut self) {
        self.ranges.sort_unstable();
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(self.ranges.len());
        for &(s, e) in self.ranges.iter() {
            match out.last_mut() {
                Some(last) if s <= last.1.saturating_add(1) => last.1 = last.1.max(e),
                _ => out.push((s, e)),
            }
        }
        self.ranges = out;
    }

    fn finish(mut self) -> Box<[(u32, u32)]> {
        self.compact();
        self.ranges.into_boxed_slice()
    }
}

/// The code points the faces of the font file at `path` map, as sorted, disjoint, inclusive
/// ranges, read from their character maps (`cmap`) alone: Apple Color Emoji's 180 MB cost a few
/// kilobytes. Empty when the file can't be read.
#[cfg(not(target_arch = "wasm32"))]
fn file_coverage(path: &std::path::Path) -> Box<[(u32, u32)]> {
    /// The longest character map read (a format 12 map of every code point is 13 MB).
    const MAX_CMAP: u32 = 16 << 20;
    let mut coverage = Coverage::default();
    let Some(mut file) = TableReader::open(path) else { return coverage.finish() };
    // The faces of a collection often share one map: each is read once.
    let mut read: Vec<(u32, u32)> = Vec::new();
    for face in 0..file.faces.len() {
        let Some(at) = file.locate(face, b"cmap") else { continue };
        if read.contains(&at) {
            continue;
        }
        read.push(at);
        let Some(cmap) = file.read(at, MAX_CMAP) else { continue };
        // A font holding just the map, to read it as the font itself would.
        let font = mini_font(&[(*b"cmap", cmap)]);
        let Ok(f) = skrifa::FontRef::new(&font) else { continue };
        if !coverage.add(&f) {
            break;
        }
    }
    coverage.finish()
}

/// An installed font file's bytes, `None` when it can't be read or is larger than
/// [`SYS_FALLBACK_MAX_FILE`] (also when it grew past that since it was cataloged).
#[cfg(not(target_arch = "wasm32"))]
fn read_fallback_file(path: &std::path::Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > SYS_FALLBACK_MAX_FILE {
        return None;
    }
    let mut data = Vec::new();
    file.take(SYS_FALLBACK_MAX_FILE + 1).read_to_end(&mut data).ok()?;
    (data.len() as u64 <= SYS_FALLBACK_MAX_FILE).then_some(data)
}

/// Families preferred for right-to-left scripts (Persian, Arabic, Urdu, Hebrew) when the
/// document's font lacks them: open fonts with full Persian coverage first (the Persian-only
/// letters پ چ ژ گ, the Persian digits), then the platforms' own.
pub const RTL_FALLBACKS: &[&str] = &[
    "Vazirmatn",
    "Noto Naskh Arabic",
    "Noto Sans Arabic",
    "Noto Sans Arabic UI",
    "Sahel",
    "Shabnam",
    "Samim",
    "Noto Sans Hebrew",
    "Segoe UI",
    "Tahoma",
    "Geeza Pro",
    "SF Arabic",
    "Arial",
    "DejaVu Sans",
];

/// Families tried (when installed) for characters the loaded fonts lack: CJK, symbols, emoji.
#[cfg(not(target_arch = "wasm32"))]
const SYSTEM_FALLBACKS: &[&str] = &[
    "Helvetica Neue",
    "Arial",
    "Segoe UI",
    "Noto Sans",
    "DejaVu Sans",
    "PingFang SC",
    "Hiragino Sans",
    "Hiragino Kaku Gothic ProN",
    "Apple SD Gothic Neo",
    "Heiti SC",
    "STHeiti",
    "Microsoft YaHei",
    "Yu Gothic",
    "Malgun Gothic",
    "Noto Sans CJK SC",
    "Noto Sans CJK JP",
    "Arial Unicode MS",
    "Apple Symbols",
    "Segoe UI Symbol",
    "Noto Sans Symbols",
    "Noto Sans Symbols2",
    "Noto Emoji",
    "Segoe UI Emoji",
    "Apple Color Emoji",
    "Noto Color Emoji",
];

/// Arabic-script marks and digits (bidi classes NSM / AN): they belong with the Arabic letters
/// around them when choosing a fallback font.
fn arabic_block(c: char) -> bool {
    matches!(u32::from(c), 0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF | 0xFE70..=0xFEFF)
}

#[derive(Default)]
struct FallbackCache {
    faces: usize,
    map: HashMap<(char, u32), Option<Arc<FontFace>>>,
}

/// [`FontDb::fallback_for_run`] results: (sorted, deduplicated chars, excluded face, bold,
/// italic) → face, valid while the loaded face count is `faces`.
#[derive(Default)]
struct EaFallbackCache {
    faces: usize,
    /// Chars held in the keys (bounds memory: hostile runs can be long).
    chars: usize,
    #[allow(clippy::type_complexity)]
    map: HashMap<(Vec<char>, u32, bool, bool), Option<Arc<FontFace>>>,
}

/// Most cached run-level East Asian fallbacks, and most chars in their keys, before the cache is
/// reset.
const EA_FALLBACK_CACHE_MAX: usize = 4096;
const EA_FALLBACK_CACHE_CHARS: usize = 1 << 20;

/// Loaded faces other than `exclude`, in fallback order: for right-to-left text the fonts made
/// for the script first (so a word isn't split across fonts, which breaks Arabic joining), for a
/// `complex` script's letter the fonts with layout tables and that script's families, then the
/// fallback family, upright, nearest to regular weight.
fn fallback_order(faces: &[Arc<FontFace>], exclude: u32, rtl: bool, complex: Option<char>) -> Vec<&Arc<FontFace>> {
    let mut order: Vec<&Arc<FontFace>> = faces.iter().filter(|f| f.id != exclude).collect();
    let rank =
        |f: &FontFace| if rtl { RTL_FALLBACKS.iter().position(|n| f.family.eq_ignore_ascii_case(n)).unwrap_or(RTL_FALLBACKS.len()) } else { 0 };
    let shaping = |f: &FontFace| complex.map_or((false, 0), |c| (!f.has_layout_tables(), crate::fallback_rank(c, &f.family)));
    order.sort_by_key(|f| (rank(f), shaping(f), !f.family.eq_ignore_ascii_case(FALLBACK_FAMILY), f.italic, (f.weight - 400.0).abs() as i32));
    order
}

const FALLBACK_CACHE_MAX: usize = 20_000;

/// The ballot boxes ☐ ☑ ☒: a check box's unchecked symbol and its two usual checked ones.
const BALLOT_BOXES: [char; 3] = ['\u{2610}', '\u{2611}', '\u{2612}'];

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
const OUTLINE_CACHE_MAX: usize = 50_000;
/// Hinted outlines and hinting instances kept (one instance per face and text size on screen).
const HINTED_CACHE_MAX: usize = 8_192;
const HINTER_CACHE_MAX: usize = 128;
/// Most path elements a hinted glyph has.
const MAX_HINTED_ELEMENTS: usize = 100_000;
/// Sizes hinted, in device pixels per em: smaller text is too small to read, and in larger text the
/// grey edge rows are too thin a part of the letters to matter.
const HINT_PPEM: std::ops::RangeInclusive<f32> = 4.0..=96.0;

/// The font's average character width in font units: `OS/2.xAvgCharWidth`, or half the em when the
/// table is missing or says nothing. An East Asian font gets half the em whatever its table says,
/// as the width of its half-width cell.
fn avg_char_width(f: &skrifa::FontRef<'_>, upem: f64) -> f64 {
    use skrifa::raw::TableProvider;
    let half = upem / 2.0;
    if east_asian_font(f) {
        return half;
    }
    f.os2().ok().map(|t| f64::from(t.x_avg_char_width())).filter(|v| v.is_finite() && *v > 0.0).unwrap_or(half).min(upem)
}

fn name(font: &skrifa::FontRef<'_>, ids: &[StringId]) -> Option<String> {
    ids.iter().find_map(|id| font.localized_strings(*id).english_or_first().map(|s| s.to_string()).filter(|s| !s.is_empty()))
}

/// The family's names in other languages: localized typographic family names (name ID 16) stand
/// for `family`, localized legacy family names (name ID 1) for `id1` (or for `family` when the
/// font has no typographic names). Bounded: a damaged font can list any number of records.
fn local_names(f: &skrifa::FontRef<'_>, family: &str, id1: Option<&str>) -> Vec<LocalName> {
    const MAX_NAMES: usize = 64;
    const MAX_CHARS: usize = 128;
    let typographic = f.localized_strings(StringId::TYPOGRAPHIC_FAMILY_NAME).next().is_some();
    let legacy = if typographic { id1 } else { Some(family) };
    let mut out: Vec<LocalName> = Vec::new();
    for (id, english) in [(StringId::TYPOGRAPHIC_FAMILY_NAME, Some(family)), (StringId::FAMILY_NAME, legacy)] {
        let Some(english) = english else { continue };
        for s in f.localized_strings(id) {
            let Some(lang) = s.language().map(str::to_ascii_lowercase) else { continue };
            if lang == "en" || lang.starts_with("en-") {
                continue;
            }
            let name: String = s.chars().take(MAX_CHARS).collect::<String>().trim().to_string();
            if name.is_empty() || name.eq_ignore_ascii_case(english) || out.iter().any(|n| n.lang == lang && n.name == name) {
                continue;
            }
            if out.len() >= MAX_NAMES {
                return out;
            }
            out.push(LocalName { lang, name, english: english.to_string() });
        }
    }
    out
}

/// The face's PostScript name (name ID 6), as PDF viewers and design programs name fonts on the
/// clipboard. The specification allows 63 characters; a damaged font's longer one is no name.
fn postscript_name(f: &skrifa::FontRef<'_>) -> Option<String> {
    name(f, &[StringId::POSTSCRIPT_NAME]).filter(|n| n.len() <= 127)
}

/// A face's family and style names (the default instance's style for a variable font), and its
/// legacy family name (name ID 1) when it has one.
pub(crate) fn face_names(f: &skrifa::FontRef<'_>) -> Option<(String, String, Option<String>)> {
    let family = name(f, &[StringId::TYPOGRAPHIC_FAMILY_NAME, StringId::FAMILY_NAME])?;
    let style = name(f, &[StringId::TYPOGRAPHIC_SUBFAMILY_NAME, StringId::SUBFAMILY_NAME]).unwrap_or_else(|| "Regular".into());
    Some((family, style, name(f, &[StringId::FAMILY_NAME])))
}

/// The family name Word uses for a face that has no legacy name (name ID 1) of its own, such as a
/// variable font's named instance: the family plus the style's words other than Regular, Bold and
/// Italic, which stay styles within it (OpenType `name` table, IDs 1/2 vs 16/17). "Roboto" +
/// "Light Italic" → "Roboto Light"; "Roboto" + "Bold Italic" → "Roboto".
pub(crate) fn legacy_family(family: &str, style: &str) -> String {
    const RIBBI: &[&str] = &["regular", "normal", "bold", "italic", "oblique"];
    let extra: Vec<&str> = base_style(style).split_whitespace().filter(|w| !RIBBI.iter().any(|r| w.eq_ignore_ascii_case(r))).collect();
    if extra.is_empty() { family.to_string() } else { format!("{family} {}", extra.join(" ")) }
}

/// The color bitmap tables the renderer draws glyphs from (sbix and CBDT).
#[cfg(not(target_arch = "wasm32"))]
const COLOR_BITMAP_TABLES: [&[u8; 4]; 2] = [b"sbix", b"CBDT"];

/// The names of every face in the font file at `path`, reading only its table directories and
/// `name` and `fvar` tables: a scan opens hundreds of font files, many of them megabytes long
/// (CJK collections run to 20 MB and more). A variable font yields one entry per named instance,
/// as it does loaded. Faces with none of the [`OUTLINE_TABLES`](crate::ui_fallback::OUTLINE_TABLES)
/// and [`COLOR_BITMAP_TABLES`] are left out.
#[cfg(not(target_arch = "wasm32"))]
fn file_face_names(path: &std::path::Path) -> Vec<Found> {
    use crate::ui_fallback::OUTLINE_TABLES;
    /// The longest `name`, `OS/2` or `fvar` table read.
    const MAX_TABLE: u32 = 1 << 20;
    let Some(mut file) = TableReader::open(path) else { return vec![] };
    (0..file.faces.len())
        .filter_map(|face| {
            if !OUTLINE_TABLES.iter().chain(&COLOR_BITMAP_TABLES).any(|t| file.locate(face, t).is_some()) {
                return None;
            }
            let mut table = |tag: &[u8; 4]| file.locate(face, tag).and_then(|at| file.read(at, MAX_TABLE));
            let name = table(b"name")?;
            // Variable fonts: the named instances; OS/2: the code pages (East Asian fonts).
            let mut tables: Vec<([u8; 4], Vec<u8>)> = table(b"OS/2").map(|t| (*b"OS/2", t)).into_iter().collect();
            tables.extend(table(b"fvar").map(|t| (*b"fvar", t)));
            tables.push((*b"name", name));
            // A font holding just those tables, to read them as the font itself would.
            let font = mini_font(&tables);
            Some(font_faces(&skrifa::FontRef::new(&font).ok()?, 0))
        })
        .flatten()
        .collect()
}

/// A font file (or collection) read table by table instead of whole: the font folder scan and
/// the fallback coverage index open hundreds of files, many of them megabytes long (CJK
/// collections run to 20 MB and more, Apple Color Emoji to 180 MB).
#[cfg(not(target_arch = "wasm32"))]
struct TableReader {
    file: std::fs::File,
    /// Each face's table records (tag, checksum, offset, length), for the faces whose table
    /// directory could be read.
    faces: Vec<Vec<[u8; 16]>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl TableReader {
    /// Most faces read from a (possibly damaged) collection.
    const MAX_FACES: u32 = 256;

    /// Open the font file at `path` and read its table directories; `None` when it can't be read.
    fn open(path: &std::path::Path) -> Option<TableReader> {
        let file = std::fs::File::open(path).ok()?;
        let mut reader = TableReader { file, faces: Vec::new() };
        let head = reader.read_at(0, 12)?;
        // A collection lists where each face's table directory starts.
        let starts: Vec<u32> = if head.starts_with(b"ttcf") {
            let n = be32(&head, 8).unwrap_or(0).min(Self::MAX_FACES) as usize;
            reader.read_at(12, n * 4).map(|b| b.as_chunks::<4>().0.iter().map(|c| u32::from_be_bytes(*c)).collect()).unwrap_or_default()
        } else {
            vec![0]
        };
        for start in starts {
            if let Some(records) = reader.directory(start) {
                reader.faces.push(records);
            }
        }
        Some(reader)
    }

    /// The table records of the face whose table directory starts at `start`.
    fn directory(&mut self, start: u32) -> Option<Vec<[u8; 16]>> {
        let dir = self.read_at(start.into(), 12)?;
        let tables = u16::from_be_bytes(dir.get(4..6)?.try_into().ok()?) as usize;
        let records = self.read_at(u64::from(start) + 12, tables * 16)?;
        Some(records.as_chunks::<16>().0.to_vec())
    }

    /// Where face `face`'s table `tag` is: (offset, length).
    fn locate(&self, face: usize, tag: &[u8; 4]) -> Option<(u32, u32)> {
        let rec = self.faces.get(face)?.iter().find(|r| r.starts_with(tag))?;
        Some((be32(rec, 8)?, be32(rec, 12)?))
    }

    /// The table at `(offset, length)`; `None` when it is longer than `max_len` or can't be read.
    fn read(&mut self, (offset, len): (u32, u32), max_len: u32) -> Option<Vec<u8>> {
        if len > max_len {
            return None;
        }
        self.read_at(offset.into(), len as usize)
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Option<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let mut buf = vec![0; len];
        self.file.seek(SeekFrom::Start(offset)).ok()?;
        self.file.read_exact(&mut buf).ok()?;
        Some(buf)
    }
}

/// The big-endian `u32` at `at` in `b`.
#[cfg(not(target_arch = "wasm32"))]
fn be32(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at.checked_add(4)?).and_then(|s| s.try_into().ok()).map(u32::from_be_bytes)
}

/// A font file holding just `tables` (sorted by tag), each padded to four bytes.
#[cfg(not(target_arch = "wasm32"))]
fn mini_font(tables: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut font = Vec::new();
    font.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
    // numTables, then searchRange, entrySelector and rangeShift (which readers don't need).
    font.extend_from_slice(&u16::try_from(tables.len()).unwrap_or(0).to_be_bytes());
    font.extend_from_slice(&[0; 6]);
    let mut offset = 12 + 16 * tables.len();
    for (tag, data) in tables {
        font.extend_from_slice(tag);
        font.extend_from_slice(&[0; 4]);
        for v in [offset, data.len()] {
            font.extend_from_slice(&u32::try_from(v).unwrap_or(0).to_be_bytes());
        }
        offset += data.len().next_multiple_of(4);
    }
    for (_, data) in tables {
        font.extend_from_slice(data);
        font.resize(font.len().next_multiple_of(4), 0);
    }
    font
}

/// The platform's font folders (the system's and the user's), scanned by [`FontDb::global`].
/// Empty on wasm.
pub fn system_font_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if cfg!(target_arch = "wasm32") {
        return dirs;
    }
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if cfg!(target_os = "macos") {
        dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(Into::into));
        if let Some(h) = &home {
            dirs.push(h.join("Library/Fonts"));
        }
        // Fonts macOS ships as assets (PingFang, Yu Mincho, …): com_apple_MobileAsset_Font<N>
        // (`Assets` before macOS 11, `AssetsV2` since).
        for parent in ["/System/Library/AssetsV2", "/System/Library/AssetsV2/PreinstalledAssetsV2/InstallWithOs", "/System/Library/Assets"] {
            let Ok(entries) = std::fs::read_dir(parent) else { continue };
            for e in entries.flatten() {
                if e.file_name().to_string_lossy().starts_with("com_apple_MobileAsset_Font") {
                    dirs.push(e.path());
                }
            }
        }
    } else if cfg!(windows) {
        let root = std::env::var_os("WINDIR").map(std::path::PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
        dirs.push(root.join("Fonts"));
        if let Some(l) = std::env::var_os("LOCALAPPDATA") {
            dirs.push(std::path::PathBuf::from(l).join("Microsoft\\Windows\\Fonts"));
        }
    } else {
        dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(Into::into));
        if let Some(h) = &home {
            dirs.push(h.join(".fonts"));
            dirs.push(h.join(".local/share/fonts"));
        }
        // Flatpak: the folders above are the runtime's, and the host's system, local and
        // user fonts are mounted here instead (no filesystem permission needed). Flatpak after
        // 1.19.2 also mounts ~/.fonts, at user-fonts-legacy when the XDG user font folder exists too.
        dirs.extend(["/run/host/fonts", "/run/host/local-fonts", "/run/host/user-fonts", "/run/host/user-fonts-legacy"].map(Into::into));
    }
    dirs
}

/// One face found in a font file.
struct Found {
    /// Face index within the file.
    index: u32,
    family: String,
    style: String,
    /// The legacy family name ([`FontFace::legacy_family`]).
    legacy: String,
    /// The face's PostScript name ([`postscript_name`]); the scan's catalog keeps it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    postscript: Option<String>,
    /// The family's names in other languages ([`FontFace::local_names`]).
    local: Vec<LocalName>,
    /// A Chinese, Japanese or Korean font ([`FontFace::is_east_asian`]); the scan's catalog keeps it.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    east_asian: bool,
    /// Variable fonts: the named instance's axis settings.
    coords: Vec<([u8; 4], f32)>,
}

/// The faces of `f` (face `index` of its file): one per named instance of a variable font
/// (InDesign lists them as styles), otherwise the font itself.
fn font_faces(f: &skrifa::FontRef<'_>, index: u32) -> Vec<Found> {
    let Some((family, style, id1)) = face_names(f) else { return vec![] };
    let local = local_names(f, &family, id1.as_deref());
    let east_asian = east_asian_font(f);
    let axes = f.axes();
    let mut named: Vec<Found> = Vec::new();
    // At most one more than a file may add, so a caller can tell there are more (#3716).
    for ni in f.named_instances().iter().take(MAX_FILE_FACES + 1) {
        let Some(style) = name(f, &[ni.subfamily_name_id()]) else { continue };
        if named.iter().any(|n| n.style.eq_ignore_ascii_case(&style)) {
            continue;
        }
        let coords: Vec<([u8; 4], f32)> = axes.iter().zip(ni.user_coords()).map(|(a, v)| (a.tag().to_be_bytes(), v)).collect();
        // Name ID 1 names the default instance only.
        let legacy = legacy_family(&family, &style);
        // Name ID 1 names the default instance only: keep the names of the whole family.
        let local = local.iter().filter(|n| n.english.eq_ignore_ascii_case(&family)).cloned().collect();
        named.push(Found { index, family: family.clone(), style, legacy, postscript: None, local, east_asian, coords });
    }
    if !named.is_empty() {
        return named;
    }
    let legacy = id1.filter(|n| !n.eq_ignore_ascii_case(&family)).unwrap_or_else(|| legacy_family(&family, &style));
    vec![Found { index, family, style, legacy, postscript: postscript_name(f), local, east_asian, coords: Vec::new() }]
}

/// Most faces one font file adds (collection members, variable fonts' named instances).
const MAX_FILE_FACES: usize = 256;

/// Parse the faces in `data` (a font file or collection), at most `limit` of them; a variable
/// font yields one face per named instance. A face with the family and style of an earlier one
/// is left out (a collection can list one font many times, #3716).
fn enumerate_faces(data: &[u8], limit: usize) -> Vec<Found> {
    let count = match FileRef::new(data) {
        Ok(FileRef::Font(_)) => 1,
        Ok(FileRef::Collection(c)) => c.len().min(u32::try_from(limit).unwrap_or(u32::MAX)),
        Err(_) => 0,
    };
    let mut seen = std::collections::HashSet::new();
    (0..count)
        .filter_map(|i| skrifa::FontRef::from_index(data, i).ok().map(|f| font_faces(&f, i)))
        .flatten()
        .filter(|f| seen.insert((f.family.to_ascii_lowercase(), f.style.to_ascii_lowercase())))
        .take(limit)
        .collect()
}

/// The compiled-in Sarabun Regular, for a database that somehow has no faces at all.
pub(crate) fn last_resort_face() -> Arc<FontFace> {
    static FACE: std::sync::OnceLock<Arc<FontFace>> = std::sync::OnceLock::new();
    FACE.get_or_init(|| {
        // The font is compiled in (`include_bytes!`), so parsing it can't depend on input; the
        // `last_resort_face_parses` test proves it on every run.
        #[allow(clippy::expect_used)]
        let face = make_face(FontBytes::Static(SARABUN_REGULAR), 0, FALLBACK_FAMILY.into(), "Regular".into(), FALLBACK_FAMILY.into(), Vec::new())
            .expect("the compiled-in Sarabun Regular parses");
        Arc::new(face)
    })
    .clone()
}

fn make_face(bytes: FontBytes, index: u32, family: String, style: String, legacy_family: String, coords: Vec<([u8; 4], f32)>) -> Option<FontFace> {
    let data: &[u8] = match &bytes {
        FontBytes::Static(b) => b,
        FontBytes::Owned(v) => v.as_slice(),
    };
    let f = skrifa::FontRef::from_index(data, index).ok()?;
    let settings: Vec<(skrifa::Tag, f32)> = coords.iter().map(|(t, v)| (skrifa::Tag::new(t), *v)).collect();
    let location = if coords.is_empty() { Location::default() } else { f.axes().location(settings.iter().copied()) };
    let m = f.metrics(Size::unscaled(), &location);
    let a = f.attributes();
    let hb = harfrust::FontRef::from_index(data, index).ok()?;
    let shaper = harfrust::ShaperData::new(&hb);
    let instance = (!coords.is_empty())
        .then(|| harfrust::ShaperInstance::from_variations(&hb, settings.iter().map(|(t, v)| harfrust::Variation { tag: *t, value: *v })));
    let axis = |tag: &[u8; 4]| coords.iter().find(|(t, _)| t == tag).map(|(_, v)| *v);
    let weight = axis(b"wght").unwrap_or(if coords.is_empty() { static_weight(a.weight.value(), &legacy_family) } else { style_weight(&style) });
    let italic = axis(b"ital")
        .map(|v| v >= 0.5)
        .or(axis(b"slnt").map(|v| v.abs() > 0.1))
        .unwrap_or(!matches!(a.style, skrifa::attribute::Style::Normal) || style_italic(&style));
    Some(FontFace {
        id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
        family,
        style,
        legacy_family,
        local_names: Vec::new(),
        postscript: if coords.is_empty() { postscript_name(&f) } else { None },
        weight,
        italic,
        upem: m.units_per_em.max(1) as f64,
        avg_char_width: avg_char_width(&f, m.units_per_em.max(1) as f64),
        ascent: m.ascent as f64,
        descent: -(m.descent as f64),
        cap_height: m.cap_height.map(|v| v as f64).filter(|v| *v > 0.0).unwrap_or(m.ascent as f64 * 0.72),
        x_height: m.x_height.map(|v| v as f64).filter(|v| *v > 0.0).unwrap_or(m.ascent as f64 * 0.5),
        shaper,
        coords,
        location,
        instance,
        bytes,
        index,
        bmp: std::sync::OnceLock::new(),
        glyph_styles: std::sync::OnceLock::new(),
    })
}

/// The named style part of a style with axis settings (`Bold {wght:650}` → `Bold`).
pub fn base_style(style: &str) -> &str {
    style.split('{').next().unwrap_or(style).trim()
}

fn norm(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// Weight implied by a style name.
fn style_weight(style: &str) -> f32 {
    let s = norm(style);
    const TABLE: &[(&str, f32)] = &[
        ("extralight", 200.0),
        ("ultralight", 200.0),
        ("semibold", 600.0),
        ("demibold", 600.0),
        ("extrabold", 800.0),
        ("ultrabold", 800.0),
        ("hairline", 100.0),
        ("thin", 100.0),
        ("light", 300.0),
        ("medium", 500.0),
        ("bold", 700.0),
        ("black", 900.0),
        ("heavy", 900.0),
    ];
    TABLE.iter().find(|(k, _)| s.contains(k)).map(|(_, w)| *w).unwrap_or(400.0)
}

/// A static face's weight: the file's, or the weight the last word of its family name stands
/// for (`Arial Black`, `Franklin Gothic Heavy`) when the file says less than semibold.
fn static_weight(file: f32, family: &str) -> f32 {
    if file >= 600.0 {
        return file;
    }
    match family.split_whitespace().next_back().unwrap_or("").to_ascii_lowercase().as_str() {
        "black" | "heavy" => 900.0,
        "extrabold" | "ultrabold" => 800.0,
        _ => file,
    }
}

fn style_italic(style: &str) -> bool {
    let s = norm(style);
    s.contains("italic") || s.contains("oblique") || s == "it"
}

/// How far a style name is from an upright regular of normal width: weight first, a width
/// (Condensed, Expanded…) and a slant further.
#[cfg(not(target_arch = "wasm32"))]
fn distance_from_regular(style: &str) -> f32 {
    let s = norm(style);
    let width = ["condensed", "narrow", "compressed", "expanded", "extended", "wide"].iter().any(|w| s.contains(w));
    (style_weight(style) - 400.0).abs() + if width { 1000.0 } else { 0.0 } + if style_italic(style) { 2000.0 } else { 0.0 }
}

impl FontDb {
    fn load_open_corpus_family(&self, family: &str) {
        let wanted = crate::CRAFT_FONTS.iter().filter(|f| f.family.eq_ignore_ascii_case(family));
        let mut files: Vec<Vec<u8>> = Vec::new();
        for font in wanted {
            if !files.iter().any(|bytes| std::ptr::eq(bytes.as_slice(), font.bytes)) {
                files.push(font.bytes.to_vec());
            }
        }
        if !files.is_empty() {
            self.add_fonts(files);
        }
    }

    /// A database holding the bundled fonts, then the craft-fonts Japanese faces (Mincho first,
    /// so they are the fallback for Japanese text after the requested and bundled fonts), then the
    /// craft-fonts Simplified Chinese faces, for the ideographs the Japanese fonts lack (both empty
    /// without `CRAFT_FONTS_DIR`), whose system font scan reads `font_dirs`.
    pub fn with_font_dirs(font_dirs: Vec<std::path::PathBuf>) -> Self {
        let mut faces = Vec::new();
        let craft = crate::japanese_document_fonts().into_iter().chain(crate::chinese_fonts()).map(|f| f.bytes);
        for data in BUNDLED.iter().chain(DESKTOP_BUNDLED).chain(WEB_BUNDLED).copied().chain(craft) {
            for f in enumerate_faces(data, MAX_FILE_FACES) {
                if let Some(mut face) = make_face(FontBytes::Static(data), f.index, f.family, f.style, f.legacy, f.coords) {
                    face.local_names = f.local;
                    faces.push(Arc::new(face));
                }
            }
        }
        Self {
            faces: RwLock::new(faces),
            outlines: Mutex::new(HashMap::new()),
            hinted: Mutex::new(HashMap::new()),
            hinters: Mutex::new(HashMap::new()),
            fallbacks: RwLock::new(FallbackCache::default()),
            ea_fallbacks: RwLock::new(EaFallbackCache::default()),
            #[cfg(not(target_arch = "wasm32"))]
            catalog: RwLock::new(Vec::new()),
            user: RwLock::new(user::UserFonts::default()),
            generation: AtomicU64::new(0),
            font_dirs,
            #[cfg(not(target_arch = "wasm32"))]
            cataloged: std::sync::OnceLock::new(),
            #[cfg(not(target_arch = "wasm32"))]
            loading: Mutex::new(()),
            #[cfg(not(target_arch = "wasm32"))]
            sys: Mutex::new(SysFallback { enabled: true, ..Default::default() }),
            #[cfg(not(target_arch = "wasm32"))]
            searching: Mutex::new(()),
            #[cfg(not(target_arch = "wasm32"))]
            coverage: Mutex::new(CoverageIndex::default()),
            #[cfg(not(target_arch = "wasm32"))]
            catalog_gen: AtomicU32::new(0),
        }
    }

    /// Enable or disable the lazy system-font fallback for characters the loaded fonts lack
    /// (native only; on by default).
    pub fn set_system_fallback(&self, on: bool) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.sys.lock().unwrap_or_else(|e| e.into_inner()).enabled = on;
        }
        // Misses remembered while it was off may be found now.
        self.fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        *self.ea_fallbacks.write().unwrap_or_else(|e| e.into_inner()) = EaFallbackCache::default();
        #[cfg(target_arch = "wasm32")]
        let _ = on;
    }

    /// Process-wide database: the bundled fonts, then the installed system fonts, cataloged the
    /// first time a lookup by family name needs them (or ahead of time by
    /// [`FontDb::scan_in_background`]).
    pub fn global() -> &'static FontDb {
        static DB: std::sync::OnceLock<FontDb> = std::sync::OnceLock::new();
        DB.get_or_init(|| FontDb::with_font_dirs(system_font_dirs()))
    }

    fn read_faces(&self) -> std::sync::RwLockReadGuard<'_, Vec<Arc<FontFace>>> {
        self.faces.read().unwrap_or_else(|e| e.into_inner())
    }

    /// The system font catalog, scanned first if it hasn't been yet.
    #[cfg(not(target_arch = "wasm32"))]
    fn read_catalog(&self) -> std::sync::RwLockReadGuard<'_, Vec<CatalogEntry>> {
        self.ensure_catalog();
        self.catalog.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Family names available (loaded plus cataloged system fonts), sorted and deduplicated. Like
    /// Word's font list, this holds each face's legacy family name too ("Roboto Light", "Inter
    /// SemiBold"), which [`FontDb::face`] resolves to that face.
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<String> = self.read_faces().iter().flat_map(|f| [f.family.clone(), f.legacy_family.clone()]).collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(self.read_catalog().iter().flat_map(|c| [c.family.clone(), c.legacy.clone()]));
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The installed Chinese, Japanese and Korean families (English names), for the Font dialog's
    /// Asian text font list.
    pub fn east_asian_families(&self) -> Vec<String> {
        let mut v: Vec<String> = self.read_faces().iter().filter(|f| f.is_east_asian()).map(|f| f.family.clone()).collect();
        #[cfg(not(target_arch = "wasm32"))]
        v.extend(self.read_catalog().iter().filter(|c| c.east_asian).map(|c| c.family.clone()));
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// Every family's name in the interface language `lang` (`zh-hans`, `zh-hant`, `ja`…), as
    /// (English name, localized name) pairs: SimSun is 宋体 in Simplified Chinese. Families without
    /// a name in that language are left out.
    pub fn localized_names(&self, lang: &str) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = Vec::new();
        let mut add = |names: &[LocalName]| {
            for n in names.iter().filter(|n| name_language_matches(lang, &n.lang)) {
                if !v.iter().any(|(e, _)| e.eq_ignore_ascii_case(&n.english)) {
                    v.push((n.english.clone(), n.name.clone()));
                }
            }
        };
        for f in self.read_faces().iter() {
            add(&f.local_names);
        }
        #[cfg(not(target_arch = "wasm32"))]
        for c in self.read_catalog().iter() {
            add(&c.local);
        }
        v
    }

    /// [`FontDb::families`] as the font list shows them in the interface language `lang`: each
    /// family that has a name in that language by that name (宋体, 微软雅黑 in Simplified Chinese),
    /// the others by their English names. Lookups accept either name.
    pub fn families_in(&self, lang: &str) -> Vec<String> {
        let local: HashMap<String, String> = self.localized_names(lang).into_iter().map(|(e, l)| (e.to_lowercase(), l)).collect();
        let mut v: Vec<String> = self.families().into_iter().map(|f| local.get(&f.to_lowercase()).cloned().unwrap_or(f)).collect();
        v.sort_by_key(|a| a.to_lowercase());
        v.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
        v
    }

    /// The English family a localized family name stands for (宋体 → SimSun), when no face has
    /// `family` as its English name. `None` for names no font has.
    pub fn english_family(&self, family: &str) -> Option<String> {
        let hit = |names: &[LocalName]| names.iter().find(|n| n.name.eq_ignore_ascii_case(family)).map(|n| n.english.clone());
        if let Some(e) = self.read_faces().iter().find_map(|f| hit(&f.local_names)) {
            return Some(e);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(e) = self.read_catalog().iter().find_map(|c| hit(&c.local)) {
            return Some(e);
        }
        None
    }

    /// The face whose PostScript name is `name` ("SourceSans3-BoldIt"): the family name Word lists
    /// it under and whether it is that family's bold and italic. `None` when no font has it.
    pub fn by_postscript_name(&self, name: &str) -> Option<(String, bool, bool)> {
        let is = |p: &Option<String>| p.as_ref().is_some_and(|p| p.eq_ignore_ascii_case(name));
        let ribbi = |legacy: &str, style: &str| {
            let bold = base_style(style).split_whitespace().any(|w| w.eq_ignore_ascii_case("bold"));
            (legacy.to_string(), bold, style_italic(style))
        };
        if let Some(f) = self.read_faces().iter().find(|f| is(&f.postscript)) {
            return Some(ribbi(&f.legacy_family, &f.style));
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(c) = self.read_catalog().iter().find(|c| is(&c.postscript)) {
            return Some(ribbi(&c.legacy, &c.style));
        }
        None
    }

    /// Style names available for `family` (Regular first, then by weight). For a legacy family
    /// name ("Roboto Light"), the styles of the faces it names ("Light", "Light Italic"); for a
    /// localized name (宋体), those of the family it names.
    pub fn styles(&self, family: &str) -> Vec<String> {
        let v = self.styles_named(family);
        match self.english_family(family) {
            Some(en) if v.is_empty() => self.styles_named(&en),
            _ => v,
        }
    }

    fn styles_named(&self, family: &str) -> Vec<String> {
        let mut v: Vec<(bool, f32, String)> = Vec::new();
        for legacy in [false, true] {
            let named = |typographic: &str, legacy_name: &str| (if legacy { legacy_name } else { typographic }).eq_ignore_ascii_case(family);
            v.extend(
                self.read_faces()
                    .iter()
                    .filter(|f| named(&f.family, &f.legacy_family) && !f.style.contains('{'))
                    .map(|f| (f.italic, f.weight, f.style.clone())),
            );
            #[cfg(not(target_arch = "wasm32"))]
            for c in self.read_catalog().iter() {
                if named(&c.family, &c.legacy) && !v.iter().any(|(_, _, s)| s.eq_ignore_ascii_case(&c.style)) {
                    v.push((style_italic(&c.style), style_weight(&c.style), c.style.clone()));
                }
            }
            if !v.is_empty() {
                break;
            }
        }
        v.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
        v.dedup_by(|a, b| a.2 == b.2);
        v.into_iter().map(|t| t.2).collect()
    }

    /// Add a user font (TTF/OTF/TTC bytes). Returns the number of faces added (0 if unparseable or
    /// every face was already present).
    pub fn add_font(&self, bytes: Vec<u8>) -> usize {
        self.add_fonts(vec![bytes])
    }

    /// Add the faces of several font files at once: lookups see all of them or none, never a
    /// family with only some of its styles (which would resolve, and be cached as, the wrong
    /// face). Faces already present (same family and style) are skipped. Returns how many were
    /// added.
    fn add_fonts(&self, files: Vec<Vec<u8>>) -> usize {
        let mut new = Vec::new();
        for bytes in files {
            let data = Arc::new(bytes);
            for f in enumerate_faces(&data, MAX_FILE_FACES) {
                if let Some(mut face) = make_face(FontBytes::Owned(data.clone()), f.index, f.family, f.style, f.legacy, f.coords) {
                    face.local_names = f.local;
                    new.push(Arc::new(face));
                }
            }
        }
        let mut faces = self.faces.write().unwrap_or_else(std::sync::PoisonError::into_inner);
        // Indexed: a document's fonts may add hundreds of faces to thousands (#3716).
        let key = |f: &FontFace| (f.family.to_ascii_lowercase(), f.style.to_ascii_lowercase());
        let mut present: std::collections::HashSet<_> = faces.iter().map(|g| key(g)).collect();
        let mut added = 0;
        for f in new {
            if present.insert(key(&f)) {
                faces.push(f);
                added += 1;
            }
        }
        added
    }

    /// Catalog the installed fonts unless that has been done: the first caller scans the font
    /// folders, any other waits for that scan to finish.
    #[cfg(not(target_arch = "wasm32"))]
    fn ensure_catalog(&self) {
        self.cataloged.get_or_init(|| {
            self.scan_font_dirs();
        });
    }

    /// Catalog the installed fonts on a background thread, so the first lookup by family name
    /// (opening a file, the font menus) doesn't wait for the scan. A no-op once they are
    /// cataloged, and on wasm.
    pub fn scan_in_background(&'static self) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.cataloged.get().is_none() {
            // A failed spawn leaves the scan to the first lookup that needs it.
            let _ = std::thread::Builder::new().name("font-scan".into()).spawn(move || self.ensure_catalog());
        }
    }

    /// Scan the font folders again (fonts installed or removed since), cataloging the faces
    /// found (native only). Font data is loaded when a cataloged family is first resolved.
    /// Returns the number of faces cataloged.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn load_system_fonts(&self) -> usize {
        // The first scan, or a rescan once it is done (never both at once).
        let mut first = None;
        self.cataloged.get_or_init(|| first = Some(self.scan_font_dirs()));
        first.unwrap_or_else(|| self.scan_font_dirs())
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn scan_font_dirs(&self) -> usize {
        let mut found = Vec::new();
        let mut stack = self.font_dirs.clone();
        // Each folder once, however links lead back to it.
        let mut visited = std::collections::HashSet::new();
        while let Some(d) = stack.pop() {
            if !visited.insert(std::fs::canonicalize(&d).unwrap_or_else(|_| d.clone())) {
                continue;
            }
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let ext = p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase());
                if !matches!(ext.as_deref(), Some("ttf" | "otf" | "ttc" | "otc")) {
                    continue;
                }
                for f in file_face_names(&p) {
                    found.push(CatalogEntry {
                        family: f.family,
                        style: f.style,
                        legacy: f.legacy,
                        postscript: f.postscript,
                        local: f.local,
                        east_asian: f.east_asian,
                        path: p.clone(),
                    });
                }
            }
        }
        let n = found.len();
        log::debug!("cataloged {n} system font faces");
        *self.catalog.write().unwrap_or_else(|e| e.into_inner()) = found;
        // What earlier searches gave up on may be installed now.
        {
            let mut sys = self.sys.lock().unwrap_or_else(|e| e.into_inner());
            sys.tried.clear();
            sys.misses.clear();
        }
        self.catalog_gen.fetch_add(1, Ordering::AcqRel);
        self.fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        self.ea_fallbacks.write().unwrap_or_else(|e| e.into_inner()).map.clear();
        // (Not on the first scan, which every lookup by name waits for.)
        if self.cataloged.get().is_some() {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        n
    }

    /// Load the files of the installed `family`: the whole typographic family, also when asked for
    /// by a legacy name ("Roboto Light" loads Roboto), so a family never loads with only some of
    /// its styles. Returns whether any face was added.
    #[cfg(not(target_arch = "wasm32"))]
    fn load_cataloged(&self, family: &str) -> bool {
        let _loading = self.loading.lock().unwrap_or_else(|e| e.into_inner());
        // Another lookup may have loaded it while this one waited.
        if self.is_loaded(family) {
            return true;
        }
        let paths = self.family_paths(family);
        let files = paths.iter().filter_map(|p| std::fs::read(p).ok()).collect();
        let added = self.add_fonts(files) > 0;
        // The fallback searches' index: these files are loaded fonts now.
        let mut index = self.coverage.lock().unwrap_or_else(|e| e.into_inner());
        for file in index.files.iter_mut().filter(|f| paths.contains(&f.path)) {
            file.used = true;
        }
        index.loaded.extend(paths);
        added
    }

    /// The cataloged files holding `family`'s faces (by typographic or legacy name), sorted.
    #[cfg(not(target_arch = "wasm32"))]
    fn family_paths(&self, family: &str) -> Vec<std::path::PathBuf> {
        let cat = self.read_catalog();
        let families: Vec<&str> = cat
            .iter()
            .filter(|c| c.family.eq_ignore_ascii_case(family) || c.legacy.eq_ignore_ascii_case(family))
            .map(|c| c.family.as_str())
            .collect();
        let mut p: Vec<_> = cat.iter().filter(|c| families.iter().any(|f| c.family.eq_ignore_ascii_case(f))).map(|c| c.path.clone()).collect();
        p.sort();
        p.dedup();
        p
    }

    /// Resolve a family + style to a face, falling back to the closest style of the family, then to
    /// [`FALLBACK_FAMILY`] (Sarabun) Regular. `family` is a typographic family ("Roboto") or a face's legacy family
    /// name ("Roboto Light", whose styles are Light and Light Italic). Installed system fonts are
    /// found by name whatever ran before.
    pub fn face(&self, family: &str, style: &str) -> Arc<FontFace> {
        if let Some(f) = self.find(family, style) {
            return f;
        }
        self.load_open_corpus_family(family);
        if let Some(f) = self.find(family, style) {
            return f;
        }
        // Look again even when this load added nothing: another thread may have just loaded it.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.load_cataloged(family);
            if let Some(f) = self.find(family, style) {
                return f;
            }
        }
        // A localized family name (宋体 → SimSun).
        if let Some(en) = self.english_family(family).filter(|en| !en.eq_ignore_ascii_case(family)) {
            if let Some(f) = self.find(&en, style) {
                return f;
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.load_cataloged(&en);
                if let Some(f) = self.find(&en, style) {
                    return f;
                }
            }
        }
        self.find(FALLBACK_FAMILY, style)
            .or_else(|| self.find(FALLBACK_FAMILY, "Regular"))
            .or_else(|| self.read_faces().first().cloned())
            .unwrap_or_else(last_resort_face)
    }

    /// The face a font list entry draws `family`'s name in: its Regular face (or the closest
    /// style), without loading the family (#848). A loaded family's face is shared; an installed
    /// one is read into a face of its own that the database doesn't keep, so its data is freed when
    /// the caller drops it. Browsing the font list (hundreds of families) then costs no lasting
    /// memory; only fonts actually used load for good. `None` when no font has that name, or its
    /// file is too large to read just for a preview.
    pub fn preview_face(&self, family: &str) -> Option<Arc<FontFace>> {
        if let Some(f) = self.find(family, "Regular") {
            return Some(f);
        }
        let english = self.english_family(family).filter(|en| !en.eq_ignore_ascii_case(family));
        if let Some(f) = english.as_deref().and_then(|en| self.find(en, "Regular")) {
            return Some(f);
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(f) = self.unshared_face(family).or_else(|| english.as_deref().and_then(|en| self.unshared_face(en))) {
            return Some(f);
        }
        None
    }

    /// The installed `family`'s face closest to Regular, read from its file into a face the
    /// database doesn't keep (see [`FontDb::preview_face`]).
    #[cfg(not(target_arch = "wasm32"))]
    fn unshared_face(&self, family: &str) -> Option<Arc<FontFace>> {
        let (path, fam, style) = {
            let cat = self.read_catalog();
            let mut cands: Vec<&CatalogEntry> = cat.iter().filter(|c| c.family.eq_ignore_ascii_case(family)).collect();
            if cands.is_empty() {
                cands = cat.iter().filter(|c| c.legacy.eq_ignore_ascii_case(family)).collect();
            }
            let score = |c: &CatalogEntry| {
                if matches!(norm(&c.style).as_str(), "regular" | "normal" | "book" | "roman") {
                    -1.0
                } else {
                    (style_weight(&c.style) - 400.0).abs() + if style_italic(&c.style) { 1000.0 } else { 0.0 }
                }
            };
            let best = cands.into_iter().min_by(|a, b| score(a).total_cmp(&score(b)))?;
            (best.path.clone(), best.family.clone(), best.style.clone())
        };
        let data = Arc::new(read_fallback_file(&path)?);
        let found = enumerate_faces(&data, MAX_FILE_FACES)
            .into_iter()
            .find(|f| f.family.eq_ignore_ascii_case(&fam) && f.style.eq_ignore_ascii_case(&style))?;
        let mut face = make_face(FontBytes::Owned(data), found.index, found.family, found.style, found.legacy, found.coords)?;
        face.local_names = found.local;
        Some(Arc::new(face))
    }

    /// Bytes of font data held by loaded faces (each file once; compiled-in fonts not counted).
    /// It grows as families load for use; font list previews leave it as is (#848).
    pub fn loaded_font_bytes(&self) -> usize {
        let mut seen: Vec<*const Vec<u8>> = Vec::new();
        let mut total = 0usize;
        for f in self.read_faces().iter() {
            if let FontBytes::Owned(d) = &f.bytes {
                let p = Arc::as_ptr(d);
                if !seen.contains(&p) {
                    seen.push(p);
                    total = total.saturating_add(d.len());
                }
            }
        }
        total
    }

    /// Is `family` available (loaded, or installed on the system)? English and localized family
    /// names both count.
    pub fn has_family(&self, family: &str) -> bool {
        if self.is_loaded(family) {
            return true;
        }
        if crate::CRAFT_FONTS.iter().any(|f| f.family.eq_ignore_ascii_case(family)) {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if self.read_catalog().iter().any(|c| c.family.eq_ignore_ascii_case(family) || c.legacy.eq_ignore_ascii_case(family)) {
            return true;
        }
        self.english_family(family).is_some()
    }

    /// Is a face named `family` (its typographic or legacy family) loaded?
    pub fn is_loaded(&self, family: &str) -> bool {
        self.read_faces().iter().any(|f| f.named(family))
    }

    /// A variable font's axes: (tag, name, min, default, max), empty for static fonts.
    pub fn axes(&self, family: &str, style: &str) -> Vec<(String, String, f32, f32, f32)> {
        let face = self.face(family, base_style(style));
        let Some(f) = face.skrifa() else { return vec![] };
        f.axes()
            .iter()
            .map(|a| {
                let tag = String::from_utf8_lossy(&a.tag().to_be_bytes()).to_string();
                let name = f.localized_strings(a.name_id()).english_or_first().map(|s| s.to_string()).unwrap_or_else(|| tag.clone());
                (tag, name, a.min_value(), a.default_value(), a.max_value())
            })
            .collect()
    }

    /// `Style {wght:650,wdth:90}`: the named style's font at those axis values, made on first use.
    fn instance(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        let open = style.find('{')?;
        let base = self.find(family, style[..open].trim())?;
        if base.skrifa().is_none_or(|f| f.axes().is_empty()) {
            return Some(base);
        }
        let mut coords = base.coords.clone();
        for kv in style[open + 1..].trim_end_matches('}').split(',') {
            let (k, v) = kv.split_once(':')?;
            let k = k.trim().as_bytes();
            let v: f32 = v.trim().parse().ok()?;
            if k.len() != 4 {
                return None;
            }
            let tag = [k[0], k[1], k[2], k[3]];
            match coords.iter_mut().find(|(t, _)| *t == tag) {
                Some(c) => c.1 = v,
                None => coords.push((tag, v)),
            }
        }
        let mut f = make_face(base.bytes.clone(), base.index, base.family.clone(), style.to_string(), base.legacy_family.clone(), coords)?;
        f.local_names = base.local_names.clone();
        let f = Arc::new(f);
        self.faces.write().unwrap_or_else(|e| e.into_inner()).push(f.clone());
        Some(f)
    }

    fn find(&self, family: &str, style: &str) -> Option<Arc<FontFace>> {
        if style.contains('{') {
            {
                let faces = self.read_faces();
                if let Some(f) = faces.iter().find(|f| f.named(family) && f.style == style) {
                    return Some(f.clone());
                }
            }
            return self.instance(family, style);
        }
        let faces = self.read_faces();
        let mut cands: Vec<&Arc<FontFace>> = faces.iter().filter(|f| f.family.eq_ignore_ascii_case(family)).collect();
        if cands.is_empty() {
            // A legacy family name: choose among the faces it names (bold and italic as usual).
            cands = faces.iter().filter(|f| f.legacy_family.eq_ignore_ascii_case(family)).collect();
        }
        if cands.is_empty() {
            return None;
        }
        let ns = norm(style);
        if let Some(f) = cands.iter().find(|f| norm(&f.style) == ns) {
            return Some((*f).clone());
        }
        let (tw, ti) = (style_weight(style), style_italic(style));
        cands
            .iter()
            .min_by(|a, b| {
                let sa = (a.weight - tw).abs() + if a.italic != ti { 1000.0 } else { 0.0 };
                let sb = (b.weight - tw).abs() + if b.italic != ti { 1000.0 } else { 0.0 };
                sa.total_cmp(&sb)
            })
            .map(|f| (*f).clone())
    }

    /// First face (fallback family first, then load order) that covers `c`; on native, system
    /// fonts are cataloged and loaded lazily the first time no loaded face covers a character.
    pub fn fallback_for(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        self.fallback_styled(c, exclude, false, false)
    }

    /// [`Self::fallback_for`], preferring a bold and/or italic face of the chosen family (so
    /// bold Persian text in a font without Persian letters stays bold).
    pub fn fallback_styled(&self, c: char, exclude: u32, bold: bool, italic: bool) -> Option<Arc<FontFace>> {
        let base = self.cached_fallback(c, exclude)?;
        if !bold && !italic {
            return Some(base);
        }
        let style = match (bold, italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            _ => "Italic",
        };
        let styled = self.face(&base.family, style);
        // A bold face with only some of the ballot boxes would change the box's look when ticked.
        let boxes = |f: &FontFace| !BALLOT_BOXES.contains(&c) || BALLOT_BOXES.iter().all(|b| f.covers(*b));
        Some(if styled.family.eq_ignore_ascii_case(&base.family) && styled.covers(c) && styled.id != exclude && boxes(&styled) {
            styled
        } else {
            base
        })
    }

    /// The fallback search, cached per (character, excluded face) until more faces load.
    fn cached_fallback(&self, c: char, exclude: u32) -> Option<Arc<FontFace>> {
        let n = self.read_faces().len();
        {
            let cache = self.fallbacks.read().unwrap_or_else(|e| e.into_inner());
            if cache.faces == n
                && let Some(hit) = cache.map.get(&(c, exclude))
            {
                return hit.clone();
            }
        }
        let (found, n) = self.search_fallback(c, exclude);
        // Keyed by the face count the answer was chosen from (a system fallback may have loaded
        // fonts, and another thread may have loaded more since: an answer from before that load
        // is returned but not cached under the new count).
        if n != self.read_faces().len() {
            return found;
        }
        let mut cache = self.fallbacks.write().unwrap_or_else(|e| e.into_inner());
        if cache.faces != n || cache.map.len() >= FALLBACK_CACHE_MAX {
            cache.map.clear();
            cache.faces = n;
        }
        cache.map.insert((c, exclude), found.clone());
        found
    }

    /// The fallback face for `c`, and the number of loaded faces it was chosen from.
    fn search_fallback(&self, c: char, exclude: u32) -> (Option<Arc<FontFace>>, usize) {
        if let Some((face, n)) = self.ballot_box_fallback(c, exclude) {
            return (Some(face), n);
        }
        let (found, n) = self.loaded_fallback(c, exclude);
        if found.is_some() {
            return (found, n);
        }
        self.system_search(c, exclude)
    }

    /// For a ballot box (☐ ☑ ☒), the first of the symbol faces ([`crate::word::SYMBOL`], in that
    /// order) that has all three, so a check box looks the same ticked and unticked: one face with
    /// only two of them would leave the third to another. `None` when no listed face has them all.
    /// With the face, the number of loaded faces before the search.
    fn ballot_box_fallback(&self, c: char, exclude: u32) -> Option<(Arc<FontFace>, usize)> {
        if !BALLOT_BOXES.contains(&c) {
            return None;
        }
        let n = self.read_faces().len();
        let all = |f: &Arc<FontFace>| f.id != exclude && BALLOT_BOXES.iter().all(|b| f.covers(*b));
        if let Some(face) = crate::word::SYMBOL.iter().find_map(|family| self.find(family, "Regular").filter(all)) {
            return Some((face, n));
        }
        // An installed one, when system fonts may be used.
        #[cfg(not(target_arch = "wasm32"))]
        if self.sys.lock().unwrap_or_else(|e| e.into_inner()).enabled {
            for family in crate::word::SYMBOL {
                // (Only a family with all three is worth loading for them.)
                if !self.is_loaded(family)
                    && BALLOT_BOXES.iter().all(|b| self.family_maps(family, *b))
                    && self.load_cataloged(family)
                    && let Some(face) = self.find(family, "Regular").filter(all)
                {
                    return Some((face, self.read_faces().len()));
                }
            }
        }
        None
    }

    /// [`Self::search_fallback`] when no loaded face covers `c`: load a system font that does,
    /// one search at a time.
    #[cfg(not(target_arch = "wasm32"))]
    fn system_search(&self, c: char, exclude: u32) -> (Option<Arc<FontFace>>, usize) {
        let _searching = self.searching.lock().unwrap_or_else(|e| e.into_inner());
        // A search that held the lock first may have loaded a font covering `c`: choose among the
        // loaded faces again before loading more.
        let (found, n) = self.loaded_fallback(c, exclude);
        if found.is_none() && self.system_fallback(c) {
            return self.loaded_fallback(c, exclude);
        }
        (found, n)
    }

    #[cfg(target_arch = "wasm32")]
    fn system_search(&self, _c: char, _exclude: u32) -> (Option<Arc<FontFace>>, usize) {
        (None, self.read_faces().len())
    }

    /// The best loaded face covering `c`, and the number of loaded faces it was chosen from.
    fn loaded_fallback(&self, c: char, exclude: u32) -> (Option<Arc<FontFace>>, usize) {
        let faces = self.read_faces();
        let mut order: Vec<&Arc<FontFace>> = faces.iter().filter(|f| f.id != exclude).collect();
        // Right-to-left letters prefer a font made for the script, so a word isn't split across
        // fonts (that breaks Arabic joining).
        let rank = |f: &FontFace| {
            if crate::is_rtl(c) || arabic_block(c) {
                RTL_FALLBACKS.iter().position(|n| f.family.eq_ignore_ascii_case(n)).unwrap_or(RTL_FALLBACKS.len())
            } else {
                0
            }
        };
        // Complex scripts (Myanmar, Khmer, Indic…): a font with OpenType layout tables, preferring
        // the script's own families, so syllables reorder and stack (#604).
        let complex = crate::needs_layout_tables(c);
        let shaping = |f: &FontFace| if complex { (!f.has_layout_tables(), crate::fallback_rank(c, &f.family)) } else { (false, 0) };
        order.sort_by_key(|f| (rank(f), shaping(f), !f.family.eq_ignore_ascii_case(FALLBACK_FAMILY), f.italic, (f.weight - 400.0).abs() as i32));
        (order.into_iter().find(|f| f.covers(c)).cloned(), faces.len())
    }

    /// One fallback face for characters of a run: the first face in the fallback order that covers
    /// **every** given character, so a run's East Asian text draws in a single CJK face instead of
    /// mixing faces character by character (a bundled Japanese Mincho for JIS-covered ideographs
    /// beside a Simplified-Chinese sans for the rest), and a letter in one face with its marks.
    /// Complex-script characters prefer the script's own families, as [`Self::fallback_for`]
    /// does. Like it, a system font is loaded lazily the first time no loaded face covers a
    /// character; when each has one but none has them all, an installed font that does is looked
    /// for. `None` when no single face covers them all, and the caller keeps the per-character
    /// fallback.
    ///
    /// Cached per (character set, excluded face, bold, italic) and dropped when the loaded faces
    /// change, like [`Self::fallback_for`], so relayout doesn't repeat the search.
    pub fn fallback_for_run(&self, chars: &[char], exclude: u32, bold: bool, italic: bool) -> Option<Arc<FontFace>> {
        if chars.is_empty() {
            return None;
        }
        let mut set: Vec<char> = chars.to_vec();
        set.sort_unstable();
        set.dedup();
        let key = (set, exclude, bold, italic);
        let n = self.read_faces().len();
        {
            let cache = self.ea_fallbacks.read().unwrap_or_else(|e| e.into_inner());
            if cache.faces == n
                && let Some(hit) = cache.map.get(&key)
            {
                return hit.clone();
            }
        }
        let (found, n) = self.search_run(&key.0, exclude, bold, italic);
        // Keyed by the face count the answer was chosen from: another thread may have loaded more
        // since, and an answer from before that load is returned but not cached.
        if n != self.read_faces().len() {
            return found;
        }
        let mut cache = self.ea_fallbacks.write().unwrap_or_else(|e| e.into_inner());
        if cache.faces != n || cache.map.len() >= EA_FALLBACK_CACHE_MAX || cache.chars.saturating_add(key.0.len()) > EA_FALLBACK_CACHE_CHARS {
            cache.map.clear();
            cache.faces = n;
            cache.chars = 0;
        }
        cache.chars = cache.chars.saturating_add(key.0.len());
        cache.map.insert(key, found.clone());
        found
    }

    /// The face for a run, and the number of loaded faces the search last chose from.
    fn search_run(&self, chars: &[char], exclude: u32, bold: bool, italic: bool) -> (Option<Arc<FontFace>>, usize) {
        // Only desktop builds load system fonts into it below.
        #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
        let (mut base, mut checked) = self.loaded_covering(chars, exclude);
        #[cfg(not(target_arch = "wasm32"))]
        if base.is_none() {
            // A character no loaded face covers: load a system font for it, then retry (the run's
            // other characters may already be covered by loaded faces).
            for c in chars {
                if self.read_faces().iter().any(|f| f.id != exclude && f.covers(*c)) {
                    continue;
                }
                if self.system_fallback(*c) {
                    (base, checked) = self.loaded_covering(chars, exclude);
                    if base.is_some() {
                        break;
                    }
                }
            }
            // Each character has a face now, but none has them all: look for one installed font
            // that maps the whole run.
            if base.is_none() && self.indexed_run_fallback(chars, exclude) {
                (base, checked) = self.loaded_covering(chars, exclude);
            }
        }
        let Some(base) = base else { return (None, checked) };
        if !bold && !italic {
            return (Some(base), checked);
        }
        let style = match (bold, italic) {
            (true, true) => "Bold Italic",
            (true, false) => "Bold",
            _ => "Italic",
        };
        let styled = self.face(&base.family, style);
        let styles_it = styled.family.eq_ignore_ascii_case(&base.family) && chars.iter().all(|c| styled.covers(*c)) && styled.id != exclude;
        (Some(if styles_it { styled } else { base }), checked)
    }

    /// The first face in the fallback order that covers every char, and the number of loaded
    /// faces it was chosen from.
    fn loaded_covering(&self, chars: &[char], exclude: u32) -> (Option<Arc<FontFace>>, usize) {
        let faces = self.read_faces();
        let rtl = chars.iter().any(|c| crate::is_rtl(*c) || arabic_block(*c));
        // A complex-script character picks the families its script prefers.
        let complex = chars.iter().copied().find(|c| crate::needs_layout_tables(*c));
        let found = fallback_order(&faces, exclude, rtl, complex).into_iter().find(|f| chars.iter().all(|c| f.covers(*c))).cloned();
        (found, faces.len())
    }

    /// Load a system font covering `c` (preferred fallback families first, then any cataloged
    /// file under 40 MB, found through the coverage index). Returns true if one was loaded.
    /// Misses are remembered.
    #[cfg(not(target_arch = "wasm32"))]
    fn system_fallback(&self, c: char) -> bool {
        if c.is_control() || c.is_whitespace() {
            return false;
        }
        {
            let sys = self.sys.lock().unwrap_or_else(|e| e.into_inner());
            if !sys.enabled || sys.misses.contains(&c) {
                return false;
            }
        }
        let covered = |db: &FontDb| db.read_faces().iter().any(|f| f.covers(c));
        let cataloged: Vec<String> = self.read_catalog().iter().map(|e| e.family.clone()).collect();
        let rtl = crate::is_rtl(c) || arabic_block(c);
        let preferred = RTL_FALLBACKS.iter().filter(|_| rtl);
        for fam in crate::script_fallbacks(c).iter().chain(preferred).chain(SYSTEM_FALLBACKS.iter()) {
            // Each family is tried once: one that fails to load isn't read again per character.
            if self.is_loaded(fam) || !cataloged.iter().any(|f| f.eq_ignore_ascii_case(fam)) {
                continue;
            }
            // A family none of whose files maps `c` is not loaded for it: it would stay loaded
            // and help nothing (an emoji loaded every CJK family a Mac has first, 500 MB).
            if !self.family_maps(fam, c) {
                continue;
            }
            if !self.sys.lock().unwrap_or_else(|e| e.into_inner()).tried.insert(fam) {
                continue;
            }
            self.load_cataloged(fam);
            if covered(self) {
                return true;
            }
        }
        if self.indexed_fallback(c) {
            return true;
        }
        let mut sys = self.sys.lock().unwrap_or_else(|e| e.into_inner());
        if sys.misses.len() >= SYS_MISSES_MAX {
            sys.misses.clear();
        }
        sys.misses.insert(c);
        false
    }

    /// Does a file of the installed `family` map `c`? Answered by the coverage index, which reads
    /// a file's character maps the first time it is asked about it.
    #[cfg(not(target_arch = "wasm32"))]
    fn family_maps(&self, family: &str, c: char) -> bool {
        let paths = self.family_paths(family);
        let mut index = self.coverage_index();
        paths.iter().any(|p| index.file_holds(p, u32::from(c)))
    }

    /// The coverage index, its file list brought up to date with the catalog.
    #[cfg(not(target_arch = "wasm32"))]
    fn coverage_index(&self) -> std::sync::MutexGuard<'_, CoverageIndex> {
        let mut index = self.coverage.lock().unwrap_or_else(|e| e.into_inner());
        let generation = self.catalog_gen.load(Ordering::Acquire);
        if index.generation != Some(generation) {
            // A new scan (or the first search): keep what is known of files still installed,
            // unless a file was replaced since its character maps were read.
            let mut known: HashMap<std::path::PathBuf, IndexedFile> =
                std::mem::take(&mut index.files).into_iter().map(|f| (f.path.clone(), f)).collect();
            let mut paths: Vec<std::path::PathBuf> = self.catalog.read().unwrap_or_else(|e| e.into_inner()).iter().map(|e| e.path.clone()).collect();
            paths.sort();
            paths.dedup();
            let files = paths.into_iter().map(|path| match known.remove(&path) {
                Some(mut file) => {
                    if file.ranges.is_some() && file.stamp != file_stamp(&file.path) {
                        file.ranges = None;
                    }
                    file
                }
                None => IndexedFile { used: index.loaded.contains(&path), path, ranges: None, stamp: None },
            });
            index.files = files.collect();
            index.generation = Some(generation);
        }
        index
    }

    /// Load the family of the first cataloged font file (in path order) that maps every char of a
    /// run no loaded face covers whole: all its styles, as path order may reach the Bold file
    /// before the Regular. Returns whether a loaded face other than `exclude` now covers them all.
    #[cfg(not(target_arch = "wasm32"))]
    fn indexed_run_fallback(&self, chars: &[char], exclude: u32) -> bool {
        if chars.iter().any(|c| c.is_control()) || !self.sys.lock().unwrap_or_else(|e| e.into_inner()).enabled {
            return false;
        }
        let maps_all = |ranges: &[(u32, u32)]| chars.iter().all(|c| ranges_hold(ranges, u32::from(*c)));
        let mut index = self.coverage_index();
        let CoverageIndex { files, reads, .. } = &mut *index;
        for i in 0..files.len() {
            let Some(file) = files.get_mut(i).filter(|f| !f.used) else { continue };
            if !maps_all(file.ranges(reads)) {
                continue;
            }
            // The file maps them: load it with the rest of its family (once; their faces are
            // loaded fonts from now on).
            file.used = true;
            let this = file.path.clone();
            let name = self.read_catalog().iter().find(|e| e.path == this).map(|e| e.family.clone());
            let family = name.map(|n| self.family_paths(&n)).unwrap_or_default();
            let mut fonts = vec![this];
            for f in files.iter_mut().filter(|f| !f.used && family.contains(&f.path)) {
                f.used = true;
                fonts.push(f.path.clone());
            }
            let added = self.add_fonts(fonts.iter().filter_map(|p| read_fallback_file(p)).collect());
            if added > 0 && self.read_faces().iter().any(|f| f.id != exclude && chars.iter().all(|c| f.covers(*c))) {
                return true;
            }
        }
        false
    }

    /// Load a cataloged font file that maps `c`: of the first (in path order), its family's most
    /// regular style that maps it too, not the file path order reaches first
    /// (`NotoSansSinhala-Black.ttf` sorts before `NotoSansSinhala-Regular.ttf`). The character maps
    /// of each file not yet indexed are read as the search reaches it. Returns whether a loaded
    /// face now covers `c`.
    #[cfg(not(target_arch = "wasm32"))]
    fn indexed_fallback(&self, c: char) -> bool {
        let cp = u32::from(c);
        let maps = |ranges: &[(u32, u32)]| ranges_hold(ranges, cp);
        let mut index = self.coverage_index();
        let CoverageIndex { files, reads, .. } = &mut *index;
        for i in 0..files.len() {
            let Some(file) = files.get_mut(i).filter(|f| !f.used) else { continue };
            if !maps(file.ranges(reads)) {
                continue;
            }
            let i = self.most_regular_sibling(files, reads, i, &maps);
            let Some(file) = files.get_mut(i) else { continue };
            // The file maps `c`: load it (once; its faces are loaded fonts from now on).
            file.used = true;
            if let Some(data) = read_fallback_file(&file.path)
                && self.add_font(data) > 0
                && self.read_faces().iter().any(|f| f.covers(c))
            {
                return true;
            }
        }
        false
    }

    /// The index of the not yet loaded file of `files[i]`'s family that maps the characters
    /// (`maps_all`) in the style nearest an upright regular of normal width; `i` when none is
    /// nearer. Only the family's files' character maps are read.
    #[cfg(not(target_arch = "wasm32"))]
    fn most_regular_sibling(&self, files: &mut [IndexedFile], reads: &mut usize, i: usize, maps_all: &dyn Fn(&[(u32, u32)]) -> bool) -> usize {
        let Some(path) = files.get(i).map(|f| f.path.clone()) else { return i };
        // The family's files and their distance from Regular, read before any character map.
        let styles: HashMap<std::path::PathBuf, f32> = {
            let catalog = self.read_catalog();
            let Some(family) = catalog.iter().find(|e| e.path == path).map(|e| e.family.clone()) else { return i };
            catalog.iter().filter(|e| e.family.eq_ignore_ascii_case(&family)).map(|e| (e.path.clone(), distance_from_regular(&e.style))).collect()
        };
        let Some(&first) = styles.get(&path) else { return i };
        let mut best = (i, first);
        for (j, f) in files.iter_mut().enumerate() {
            let Some(&d) = styles.get(&f.path).filter(|d| **d < best.1) else { continue };
            if j != i && !f.used && maps_all(f.ranges(reads)) {
                best = (j, d);
            }
        }
        best.0
    }

    /// Glyph outline in font units, y-down (flipped), cached per (face, glyph).
    pub fn outline(&self, face: &FontFace, gid: u32) -> Arc<BezPath> {
        let key = (face.id, gid);
        if let Some(p) = self.outlines.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return p.clone();
        }
        let p = Arc::new(face.glyph_outline(gid));
        let mut cache = self.outlines.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= OUTLINE_CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, p.clone());
        p
    }

    /// Glyph outline hinted for the screen at `ppem` device pixels per em ([`HINT_PPEM`]), in
    /// device pixels, y-down, for drawing at a baseline on a whole pixel; cached per (face, glyph,
    /// size). `None` for sizes out of range and faces that can't be hinted: draw [`Self::outline`].
    pub fn hinted_outline(&self, face: &FontFace, gid: u32, ppem: f32) -> Option<Arc<BezPath>> {
        if !HINT_PPEM.contains(&ppem) {
            return None;
        }
        let key = (face.id, gid, ppem.to_bits());
        if let Some(p) = self.hinted.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return p.clone();
        }
        let hkey = (face.id, ppem.to_bits());
        let known = self.hinters.lock().unwrap_or_else(|e| e.into_inner()).get(&hkey).cloned();
        let hinter = known.unwrap_or_else(|| {
            // Built outside the lock: analysing a font takes a while.
            let h = face.screen_hinter(ppem).map(Arc::new);
            let mut cache = self.hinters.lock().unwrap_or_else(|e| e.into_inner());
            if cache.len() >= HINTER_CACHE_MAX {
                cache.clear();
            }
            cache.insert(hkey, h.clone());
            h
        });
        let p = hinter.and_then(|h| face.hinted_glyph_outline(gid, &h)).map(Arc::new);
        let mut cache = self.hinted.lock().unwrap_or_else(|e| e.into_inner());
        if cache.len() >= HINTED_CACHE_MAX {
            cache.clear();
        }
        cache.insert(key, p.clone());
        p
    }
}

/// Collects an outline with y pointing down, up to `room` elements; `over` once it had to stop.
struct FlipPen {
    path: BezPath,
    room: usize,
    over: bool,
}

impl FlipPen {
    fn push(&mut self, el: kurbo::PathEl) {
        if self.path.elements().len() < self.room {
            self.path.push(el);
        } else {
            self.over = true;
        }
    }
}

/// A font point with y pointing down.
fn flip(x: f32, y: f32) -> kurbo::Point {
    kurbo::Point::new(x as f64, -y as f64)
}

impl OutlinePen for FlipPen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.push(kurbo::PathEl::MoveTo(flip(x, y)));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(kurbo::PathEl::LineTo(flip(x, y)));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.push(kurbo::PathEl::QuadTo(flip(cx0, cy0), flip(x, y)));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.push(kurbo::PathEl::CurveTo(flip(cx0, cy0), flip(cx1, cy1), flip(x, y)));
    }
    fn close(&mut self) {
        self.push(kurbo::PathEl::ClosePath);
    }
}

#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
#[path = "tests_sysfonts.rs"]
mod tests_sysfonts;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_hinting_puts_horizontal_edges_on_whole_pixels_and_moves_nothing_sideways() {
        let db = FontDb::global();
        let face = db.face("Source Sans 3", "Regular");
        let x = face.glyph_for('x');
        // 11 pt at 100 % zoom on a 145 % desktop: a fractional size, as on most screens.
        let ppem = 11.0 * 96.0 / 72.0 * 1.45;
        let hinted = db.hinted_outline(&face, x, ppem).expect("Source Sans 3 can be hinted");
        let plain = db.outline(&face, x);
        let k = f64::from(ppem) / face.upem;
        let (h, u) = (kurbo::Shape::bounding_box(&*hinted), kurbo::Shape::bounding_box(&*plain));
        // The x-height (the top, y-down) and the baseline sit on the pixel grid…
        assert!((h.y0 - h.y0.round()).abs() < 0.02, "x-height at {}", h.y0);
        assert!((h.y1 - h.y1.round()).abs() < 0.02, "baseline at {}", h.y1);
        assert!((u.y0 * k - (u.y0 * k).round()).abs() > 0.02, "the unhinted x-height is off the grid: {}", u.y0 * k);
        // …and the sides stay where the font puts them, so advances and line breaks don't change.
        assert!((h.x0 - u.x0 * k).abs() < 0.01 && (h.x1 - u.x1 * k).abs() < 0.01, "{h:?} vs {:?}", u.scale_from_origin(k));
        // Cached per size.
        assert!(Arc::ptr_eq(&hinted, &db.hinted_outline(&face, x, ppem).expect("cached")));
    }

    #[test]
    fn screen_hinting_refuses_hostile_sizes() {
        let db = FontDb::global();
        let face = db.face("Source Sans 3", "Regular");
        let x = face.glyph_for('x');
        for ppem in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -12.0, 0.0, 1.0, 3.99, 96.01, 1e9] {
            assert!(db.hinted_outline(&face, x, ppem).is_none(), "{ppem}");
        }
        // A glyph id past the font's glyphs has no outline to hint.
        assert!(db.hinted_outline(&face, u32::MAX, 20.0).is_none_or(|o| o.elements().is_empty()));
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn desktop_bundles_the_metric_compatible_stand_ins() {
        // Every family, with its four RIBBI faces where the files are static, loads from the
        // bundled bytes: no system font is needed for any of them.
        let db = FontDb::with_font_dirs(Vec::new());
        for family in ["Carlito", "Caladea", "Arimo", "Tinos", "Cousine"] {
            assert!(db.is_loaded(family), "{family} is bundled");
        }
        for family in ["Carlito", "Caladea", "Arimo", "Tinos", "Cousine"] {
            for style in ["Regular", "Bold", "Italic", "Bold Italic"] {
                let f = db.face(family, style);
                assert_eq!((f.family.as_str(), f.style.as_str()), (family, style), "{family} {style}");
            }
        }
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos"), not(target_arch = "wasm32")))]
    fn system_font_dirs_include_the_flatpak_host_folders() {
        // Inside a Flatpak, /usr/share/fonts is the runtime's: the host's fonts are under /run/host (#1937).
        let dirs = system_font_dirs();
        for d in ["/usr/share/fonts", "/run/host/fonts", "/run/host/local-fonts", "/run/host/user-fonts", "/run/host/user-fonts-legacy"] {
            assert!(dirs.contains(&std::path::PathBuf::from(d)), "{d} missing from {dirs:?}");
        }
    }

    #[test]
    fn east_asian_run_fallback_is_cached_per_char_set() {
        let db = FontDb::with_font_dirs(Vec::new());
        db.set_system_fallback(false);
        let latin = db.face(FALLBACK_FAMILY, "Regular");
        let a = db.fallback_for_run(&['分', '类', '分'], latin.id(), false, false).map(|f| f.id());
        // The same set in another order (and without the repeat) is the same entry.
        assert_eq!(db.fallback_for_run(&['类', '分'], latin.id(), false, false).map(|f| f.id()), a);
        {
            let cache = db.ea_fallbacks.read().unwrap();
            assert_eq!(cache.faces, db.read_faces().len());
            assert_eq!(cache.map.len(), 1);
            assert!(cache.map.contains_key(&(vec!['分', '类'], latin.id(), false, false)));
        }
        // Long hostile runs keep the cache bounded.
        let many: Vec<char> = (0x4E00u32..0x4E00 + 50_000).filter_map(char::from_u32).collect();
        for i in 0..30 {
            let _ = db.fallback_for_run(many.get(i..).unwrap_or(&[]), latin.id(), false, false);
        }
        let cache = db.ea_fallbacks.read().unwrap();
        assert!(cache.chars <= EA_FALLBACK_CACHE_CHARS, "{}", cache.chars);
        // Turning the system fallback on or off forgets remembered misses.
        drop(cache);
        db.set_system_fallback(false);
        assert!(db.ea_fallbacks.read().unwrap().map.is_empty());
    }

    #[test]
    fn legacy_family_keeps_the_style_words_that_are_not_regular_bold_or_italic() {
        for (family, style, legacy) in [
            ("Roboto", "Regular", "Roboto"),
            ("Roboto", "Bold Italic", "Roboto"),
            ("Roboto", "italic", "Roboto"),
            ("Roboto", "Light", "Roboto Light"),
            ("Roboto", "Light Italic", "Roboto Light"),
            ("Roboto", "Condensed Bold", "Roboto Condensed"),
            ("Inter", "SemiBold", "Inter SemiBold"),
            ("Inter", "ExtraBold  Italic", "Inter ExtraBold"),
            ("Inter", "Medium {wght:520}", "Inter Medium"),
            ("Inter", "", "Inter"),
        ] {
            assert_eq!(legacy_family(family, style), legacy, "{family} {style}");
        }
    }

    #[test]
    fn faces_are_found_by_their_legacy_family_name() {
        // Bundled static fonts whose name ID 1 differs from the typographic family (#219).
        let db = FontDb::with_font_dirs(vec![]);
        let families = db.families();
        for name in ["Inter", "Inter Medium", "Inter SemiBold", "Source Sans 3 Semibold", "Source Serif 4 Semibold"] {
            assert!(families.iter().any(|f| f == name), "{name} in {families:?}");
            assert!(db.has_family(name));
        }
        let semibold = db.face("Source Serif 4 Semibold", "Regular");
        assert_eq!((semibold.family.as_str(), semibold.style.as_str()), ("Source Serif 4", "Semibold"));
        assert_eq!(db.face("inter medium", "Regular").style, "Medium");
        assert_eq!(db.face("Inter SemiBold", "Regular").style, "SemiBold");
        // Bold and italic choose within the faces the legacy name covers; the family's own Bold
        // isn't one of them.
        assert_eq!(db.face("Source Serif 4 Semibold", "Bold").style, "Semibold");
        assert_eq!(db.face("Source Serif 4 Semibold", "Italic").style, "Semibold");
        assert_eq!(db.styles("Source Sans 3 Semibold"), ["Semibold"]);
        // The typographic family is unchanged.
        assert_eq!(db.face("Source Serif 4", "Bold").style, "Bold");
        assert_eq!(db.face("Source Serif 4", "Regular").style, "Regular");
        assert_eq!(db.face("Source Serif 4", "Regular").legacy_family, "Source Serif 4");
        // Not a name any face has.
        assert!(!db.has_family("Source Serif 4 Light"));
        assert_eq!(db.face("Source Serif 4 Light", "Regular").family, FALLBACK_FAMILY);
    }

    #[test]
    fn a_legacy_named_instance_with_axis_settings_is_made_once() {
        let db = FontDb::with_font_dirs(vec![]);
        let a = db.face("Inter Medium", "Medium {wght:520}");
        let b = db.face("Inter Medium", "Medium {wght:520}");
        assert_eq!(a.id(), b.id());
        assert_eq!(a.legacy_family, "Inter Medium");
    }

    /// A variable font holding just `name` and `fvar` tables: family "Var Test", one `wght` axis
    /// and `instances` named instances, each with its own style name.
    fn variable_font(instances: u16) -> Vec<u8> {
        let mut names: Vec<(u16, String)> = vec![(1, "Var Test".into()), (2, "Regular".into())];
        names.extend((0..instances).map(|i| (256 + i, format!("Style {i}"))));
        let mut name = vec![0, 0];
        name.extend_from_slice(&(names.len() as u16).to_be_bytes());
        name.extend_from_slice(&(6 + 12 * names.len() as u16).to_be_bytes());
        let mut strings = Vec::new();
        for (id, text) in &names {
            let utf16: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
            for v in [3, 1, 0x409, *id, utf16.len() as u16, strings.len() as u16] {
                name.extend_from_slice(&v.to_be_bytes());
            }
            strings.extend(utf16);
        }
        name.extend(strings);
        let mut fvar = Vec::new();
        for v in [1u16, 0, 16, 2, 1, 20, instances, 8] {
            fvar.extend_from_slice(&v.to_be_bytes());
        }
        fvar.extend_from_slice(b"wght");
        for v in [100u32 << 16, 400 << 16, 900 << 16] {
            fvar.extend_from_slice(&v.to_be_bytes());
        }
        fvar.extend_from_slice(&[0, 0, 0, 2]); // flags, axisNameId
        for i in 0..instances {
            fvar.extend_from_slice(&(256 + i).to_be_bytes());
            fvar.extend_from_slice(&[0, 0]);
            fvar.extend_from_slice(&(400u32 << 16).to_be_bytes());
        }
        mini_font(&[(*b"fvar", fvar), (*b"name", name)])
    }

    /// A collection listing `font` `members` times.
    fn collection_of(font: &[u8], members: u32) -> Vec<u8> {
        let start = 12 + 4 * members;
        let mut out = b"ttcf\0\x01\0\0".to_vec();
        out.extend_from_slice(&members.to_be_bytes());
        for _ in 0..members {
            out.extend_from_slice(&start.to_be_bytes());
        }
        let mut font = font.to_vec();
        let tables = u16::from_be_bytes([font[4], font[5]]) as usize;
        for i in 0..tables {
            let at = 12 + 16 * i + 8;
            let offset = u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) + start;
            font[at..at + 4].copy_from_slice(&offset.to_be_bytes());
        }
        out.extend(font);
        out
    }

    #[test]
    fn named_instances_and_collection_members_are_capped() {
        // #3716: a file's faces are capped before they are built, however the file multiplies them.
        let font = variable_font(300);
        let faces = font_faces(&skrifa::FontRef::new(&font).unwrap(), 0);
        assert_eq!(faces.len(), MAX_FILE_FACES + 1, "one more than the cap, so a caller can tell");
        assert_eq!(faces[0].style, "Style 0");
        assert_eq!(enumerate_faces(&font, MAX_FILE_FACES).len(), MAX_FILE_FACES);
        // A million members, all the same font: read once, and no more than the cap.
        let started = std::time::Instant::now();
        let ttc = collection_of(BUNDLED[0], 1_000_000);
        let found = enumerate_faces(&ttc, MAX_FILE_FACES);
        let one = enumerate_faces(BUNDLED[0], MAX_FILE_FACES);
        let names = |v: &[Found]| v.iter().map(|f| (f.family.clone(), f.style.clone())).collect::<Vec<_>>();
        assert_eq!(names(&found), names(&one));
        let db = FontDb::with_font_dirs(vec![]);
        assert_eq!(db.add_font(collection_of(&font, 1_000_000)), MAX_FILE_FACES);
        // A font the user adds is refused instead.
        assert!(matches!(db.install_font("v.ttf", &variable_font(300)), Err(user::UserFontError::Unusable(e)) if e.contains("more than 256")));
        assert!(started.elapsed() < std::time::Duration::from_secs(2), "{:?}", started.elapsed());
    }
}
