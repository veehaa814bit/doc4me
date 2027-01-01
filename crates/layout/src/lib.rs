//! Doc4Me layout: turns a [`Document`] into pages.
//!
//! - [`para`]: one paragraph → lines (shaping, first-fit line breaking, tabs, list labels,
//!   alignment). Results are memoised per paragraph revision in a [`LayoutCache`].
//! - [`layout`]: sections → pages and columns; tables; keep/widow rules; page breaks; headers
//!   and footers; page-number fields.
//! - [`display`]: a page → draw items (glyph runs, rules, fills, images) for the renderers.
//! - [`hit`]: point ↔ position, caret geometry, line navigation, selection rectangles.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod balloons;
mod beside;
mod continued;
mod contour;
pub mod display;
pub mod fields;
pub mod hit;
pub mod kinsoku;
pub mod math;
mod metafile;
pub mod outline;
mod pagerefs;
pub mod paint;
pub mod para;
pub mod styleref;
mod substituted;
mod table;
mod textbox;
mod used;
mod vertical;
pub mod wordart;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use doc4me_doc::numbering::{Counters, Level};
use doc4me_doc::para::{Anchor, Float, FloatAlign, InlineObject, Wrap, WrapText};
use doc4me_doc::props::{Border, CharProps, FrameProps, FrameWrap, HeightRule, Rgb, TableFloat, TextDirection};
use doc4me_doc::section::{HeaderSet, SectionProps, SectionStart};
use doc4me_doc::{Block, Blocks, Document, Paragraph, Path, Pos, StoryRef};
use doc4me_geom::{Point, Rect, Spin};

pub use fields::FieldCtx;
pub use hit::VisualStep;
pub use metafile::{
    MAX_METAFILE_DASHES, MetafileTextLayout, MetafileTextRun, MetafileTextSpan, crop_sides, crop_window, has_emf_plus, layout_metafile_text,
    metafile_average_color, metafile_dashes, metafile_missing_chars, metafile_miter_limit, metafile_text_run,
};
pub use para::{LineEnd, ParaLayout, drawn_family, east_asian_drawn_family};
pub use table::{CellBorders, CellLook, autofit_widths, cell_margins, cell_valign, measure_table_columns};
pub use used::{MAX_USED_FACES, UsedFace};

/// How the document is viewed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ViewMode {
    #[default]
    Print,
    /// One page as wide as the window, no page breaks.
    Web,
    /// Draft: like web, page breaks shown as rules.
    Draft,
    /// Reading: reflow into viewport-height narrow pages, navigated horizontally.
    Read,
    /// Outline: like draft, the body as an outline of its headings ([`outline`]).
    Outline,
}

/// How digits look on screen (Word › File › Options › Advanced › Numeral).
///
/// Display only: the document text keeps the typed codepoints, so find, spelling, copying and
/// the saved file all see the original digits. Only ASCII digits are substituted: Arabic-Indic
/// (U+0660–U+0669) and Extended Arabic-Indic digits (U+06F0–U+06F9, Persian/Urdu ۰۱۲۳…) always
/// show as typed, so fonts that ligate them (e.g. the end-of-ayah mark U+06DD) keep working.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NumeralMode {
    /// Western digits everywhere (`0123456789`); the default, today's behaviour.
    #[default]
    Arabic,
    /// Eastern Arabic-Indic digits everywhere (`٠١٢٣٤٥٦٧٨٩`).
    Hindi,
    /// Hindi digits in and around right-to-left text, Western digits elsewhere (numbers take
    /// an even bidi level, so the surrounding text decides).
    Context,
    /// Hindi digits when the system locale is an Arabic-script language, else Western digits.
    /// Call [`NumeralMode::resolve`] before laying out.
    System,
}

impl NumeralMode {
    /// Short UI label (Word's option names).
    pub fn label(self) -> &'static str {
        match self {
            NumeralMode::Arabic => "Arabic",
            NumeralMode::Hindi => "Hindi",
            NumeralMode::Context => "Context",
            NumeralMode::System => "System",
        }
    }

    /// Parse a command value (`"arabic" | "hindi" | "context" | "system"`, any case).
    pub fn parse(s: &str) -> Option<NumeralMode> {
        match s.to_lowercase().as_str() {
            "arabic" => Some(NumeralMode::Arabic),
            "hindi" => Some(NumeralMode::Hindi),
            "context" => Some(NumeralMode::Context),
            "system" => Some(NumeralMode::System),
            _ => None,
        }
    }

    /// Resolve `System` against the system locale (a BCP 47 or POSIX tag such as `ar-EG` or
    /// `fa_IR.UTF-8`, found by the shell: layout never reads the environment). Hindi digits for
    /// Arabic-script languages, else Western; unknown locale = Western. Other modes pass through.
    pub fn resolve(self, system_locale: Option<&str>) -> NumeralMode {
        if self != NumeralMode::System {
            return self;
        }
        if system_locale.is_some_and(hindi_locale) { NumeralMode::Hindi } else { NumeralMode::Arabic }
    }

    /// The displayed form of `c` in a run shaped with direction `rtl`.
    ///
    /// One character maps to exactly one character, so shaped text stays codepoint-aligned
    /// with the document text (only byte offsets shift). A `System` mode that was not
    /// resolved falls back to Western digits.
    pub fn map(self, c: char, rtl: bool) -> char {
        let hindi = match self {
            NumeralMode::Arabic => false,
            NumeralMode::Hindi => true,
            NumeralMode::Context => rtl,
            NumeralMode::System => false,
        };
        if hindi { if c.is_ascii_digit() { char::from_u32(0x660 + (c as u32 - '0' as u32)).unwrap_or(c) } else { c } } else { c }
    }
}

/// Does locale `tag` use Hindi digits (Arabic, Persian, Urdu, Pashto, Sindhi, Kurdish)?
fn hindi_locale(tag: &str) -> bool {
    let lang = tag.split(['_', '-', '.', '@']).next().unwrap_or_default().to_ascii_lowercase();
    matches!(lang.as_str(), "ar" | "fa" | "ur" | "ps" | "sd" | "ku" | "ckb")
}

#[derive(Clone, Debug, Default)]
pub struct LayoutOptions {
    pub view: ViewMode,
    /// Width of the window in Web/Draft views, points.
    pub web_width: f32,
    /// Page height in Reading Mode (document points).
    pub read_height: f32,
    /// Transient read-only line-spacing override; ignored by print/export views.
    pub read_line_spacing: Option<f32>,
    pub show_hidden: bool,
    /// Final text ("No Markup"): tracked deletions take no space and draw nothing.
    pub hide_deleted: bool,
    /// Without `hide_deleted`, the deletions whose Track Changes mark is Hidden.
    pub hide_marked: HideDeleted,
    /// Show revisions in balloons: tracked deletions in the body take no space and draw nothing
    /// (the editor shows them in balloons beside the page). Headers, footers, notes and text
    /// boxes get no balloons, so their deletions stay inline.
    pub deletions_in_balloons: bool,
    /// Check spelling as you type (squiggles).
    pub proofing: bool,
    /// How digits look on screen (display only; the text is untouched). Callers resolve
    /// `System` ([`NumeralMode::resolve`]); an unresolved `System` shows Western digits.
    pub numeral: NumeralMode,
    /// Print Markup (PDF, print, page images): widen each page by [`balloons::MARKUP_AREA`]
    /// and show the comments there in balloons joined to their anchors, as Word prints them.
    /// The editor draws its own interactive balloons and leaves this off.
    pub comment_balloons: bool,
    /// Show field codes (`{ PAGE }`, shaded) instead of field results (View › Field Codes, Alt+F9).
    /// A field whose own `code` flag is set shows the other one.
    pub field_codes: bool,
    /// Grey shading behind legacy form fields (Developer › Legacy Tools › Form Field Shading):
    /// on screen only, as Word (prints and PDFs leave it off).
    pub form_shading: bool,
    /// Outline view: what's collapsed and shown (used when `view` is [`ViewMode::Outline`]).
    pub outline: Option<outline::OutlineView>,
    /// What the spelling check skips, and whether grammar is marked too (File › Options › Proofing).
    pub proof: ProofOptions,
    /// The word being typed, which gets no spelling squiggle until the caret leaves it.
    pub typing_word: Option<TypingWord>,
    /// The document's file name and full path, for FILENAME fields without a result.
    pub file_names: Option<(Arc<str>, Arc<str>)>,
}

/// The word being typed ([`LayoutOptions::typing_word`]): the paragraph by its revision
/// ([`Paragraph::rev`]) and the word's byte range in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TypingWord {
    pub rev: u64,
    pub start: usize,
    pub end: usize,
}

/// File › Options › Proofing choices that change the squiggles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ProofOptions {
    /// Mark grammar errors as you type.
    pub grammar: bool,
    pub spelling: doc4me_proof::Options,
}

impl Default for ProofOptions {
    fn default() -> Self {
        ProofOptions { grammar: true, spelling: doc4me_proof::Options::default() }
    }
}

impl LayoutOptions {
    /// Which tracked deletions in `story` take no space and draw nothing.
    pub fn hides_deleted(&self, story: StoryRef) -> HideDeleted {
        if self.hide_deleted || (self.deletions_in_balloons && story == StoryRef::Body) { HideDeleted::ALL } else { self.hide_marked }
    }
}

/// Which tracked deletions are left out of the layout: ordinary ones, and the text a tracked
/// move took away (the source of a move, `w:moveFrom`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct HideDeleted {
    pub plain: bool,
    pub moved_from: bool,
}

impl HideDeleted {
    pub const ALL: HideDeleted = HideDeleted { plain: true, moved_from: true };
    /// Whether any deletion is left out.
    pub fn any(self) -> bool {
        self.plain || self.moved_from
    }
    /// Whether text deleted by revision `del` (`None`: not deleted) is left out.
    pub fn hides(self, doc: &Document, del: Option<u32>) -> bool {
        del.is_some() && if doc.move_name(del).is_some() { self.moved_from } else { self.plain }
    }
}

/// Something placed on a page (page coordinates, points, y down).
#[derive(Clone, Debug)]
pub enum Placed {
    /// Lines `l0..l1` of a paragraph; `y` is the top of line `l0`; `x` the column's left edge.
    /// Turned lines (a table cell's text direction) run as `turn` says from the page point
    /// (`x`, `y`): see [`turn_point`].
    Lines {
        story: StoryRef,
        path: Path,
        para: Arc<ParaLayout>,
        l0: usize,
        l1: usize,
        x: f32,
        y: f32,
        turn: TextDirection,
    },
    Fill {
        rect: Rect,
        color: Rgb,
    },
    Rule {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        border: Border,
    },
    /// A picture in `rect`, turned about the rect's centre by `spin` (as are shapes and charts).
    Image {
        rect: Rect,
        media: String,
        crop: [f32; 4],
        story: StoryRef,
        path: Path,
        off: usize,
        spin: Spin,
    },
    Shape {
        rect: Rect,
        kind: doc4me_doc::para::ShapeKind,
        fill: Option<Rgb>,
        stroke: Option<Rgb>,
        stroke_width: f32,
        /// A freeform's paths (ink strokes among them).
        freeform: Option<Arc<doc4me_doc::freeform::Freeform>>,
        effects: doc4me_doc::effects::ShapeEffects,
        spin: Spin,
        /// Arrowheads and text warp (see [`doc4me_doc::connector::ShapeExtra`]).
        extra: doc4me_doc::connector::ShapeExtra,
    },
    /// A floating chart or diagram, drawn from its items inside `rect`. The object is the U+FFFC at
    /// byte `off` of paragraph `path` (its alt text).
    Graphic {
        rect: Rect,
        graphic: Arc<doc4me_doc::graphic::Graphic>,
        story: StoryRef,
        path: Path,
        off: usize,
        spin: Spin,
    },
    /// `items` clipped to `rect`: a floating Drawing Canvas's members, kept inside its frame.
    /// `rect` is the unturned frame and `items` sit in it; `spin` turns the clipped whole about
    /// the frame's centre.
    Clip {
        rect: Rect,
        spin: Spin,
        items: Vec<Placed>,
    },
    /// A table cell's area (for hit testing and cell selection). A vertically merged cell is
    /// one `Cell` as tall as all its rows; its continuation rows get a `covered` `Cell` (their
    /// own row's height) so the rows keep a box each, but it isn't a cell of its own on screen.
    Cell {
        rect: Rect,
        covered: bool,
        table: Path,
        row: usize,
        cell: usize,
        story: StoryRef,
    },
    /// The area of a picture, shape or text box, for hit testing, selection handles and dragging
    /// (drawn by `Image`/`Shape`/`Lines`). The object is the U+FFFC at byte `off` of paragraph
    /// `path` in `story`. `rect` is its unrotated frame; `spin` turns it about the centre.
    Object {
        rect: Rect,
        spin: Spin,
        story: StoryRef,
        path: Path,
        off: usize,
        /// The text box story it shows (`Document::parts` id).
        text_box: Option<u32>,
        wrap: Wrap,
        /// Its paragraph's column left and top: where offsets relative to the column and the
        /// paragraph (`Anchor::Column` / `Anchor::Paragraph`) start.
        origin: doc4me_geom::Point,
        /// A group's text boxes: each one's upright frame relative to `rect`'s top-left (so it
        /// moves and turns with the group) and the story it shows. Empty for anything else.
        group_boxes: Vec<(Rect, u32)>,
    },
}

impl Placed {
    fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Placed::Lines { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Placed::Fill { rect, .. }
            | Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Cell { rect, .. } => {
                rect.x += dx;
                rect.y += dy;
            }
            Placed::Object { rect, origin, .. } => {
                rect.x += dx;
                rect.y += dy;
                origin.x += dx;
                origin.y += dy;
            }
            Placed::Clip { rect, items, .. } => {
                rect.x += dx;
                rect.y += dy;
                for it in items {
                    it.translate(dx, dy);
                }
            }
            Placed::Rule { x0, y0, x1, y1, .. } => {
                *x0 += dx;
                *x1 += dx;
                *y0 += dy;
                *y1 += dy;
            }
        }
    }

    /// Where the text or object ends below its frame's top (`None` for fills, cell areas and
    /// rules).
    fn content_bottom(&self) -> Option<f32> {
        match self {
            Placed::Lines { para, l0, l1, y, .. } => {
                let base = para.lines.get(*l0)?.top;
                let last = para.lines.get(l1.checked_sub(1)?)?;
                Some(y + last.top - base + last.height)
            }
            Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Object { rect, .. } => Some(rect.bottom()),
            _ => None,
        }
    }

    /// The page area of turned lines (`None` for anything else).
    pub fn turned_bounds(&self) -> Option<Rect> {
        let Placed::Lines { para, l0, l1, x, y, turn, .. } = self else { return None };
        if !turn.is_turned() {
            return None;
        }
        let first = para.lines.get(*l0)?;
        let last = para.lines.get(l1.checked_sub(1)?)?;
        let len = para.lines.get(*l0..*l1).unwrap_or(&[]).iter().map(|l| l.right).fold(0.0f32, f32::max);
        Some(turn_rect(*turn, *x, *y, Rect::new(0.0, 0.0, len, last.top + last.height - first.top)))
    }

    /// The item's top and bottom on the page. Items side by side report overlapping extents.
    pub fn vertical_span(&self) -> (f32, f32) {
        if let Some(r) = self.turned_bounds() {
            return (r.y, r.y + r.h);
        }
        match self {
            Placed::Lines { para, l0, l1, y, .. } => (*y, item_bottom(*y, para, *l0, *l1).unwrap_or(*y)),
            Placed::Fill { rect, .. }
            | Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Cell { rect, .. }
            | Placed::Object { rect, .. } => (rect.y, rect.y + rect.h),
            Placed::Rule { y0, y1, .. } => (y0.min(*y1), y0.max(*y1)),
        }
    }

    /// Move an item laid out in a turned frame (a table cell's text running `turn`) onto the
    /// page, the frame's origin landing on page point (`x`, `y`).
    fn turn(&mut self, turn: TextDirection, x: f32, y: f32) {
        if !turn.is_turned() {
            self.translate(x, y);
            return;
        }
        match self {
            Placed::Lines { x: lx, y: ly, turn: t, .. } => {
                (*lx, *ly) = turn_point(turn, x, y, *lx, *ly);
                // Turned text inside turned text keeps its own direction (no 180° text).
                if !t.is_turned() {
                    *t = turn;
                }
            }
            Placed::Fill { rect, .. }
            | Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Cell { rect, .. } => {
                *rect = turn_rect(turn, x, y, *rect);
            }
            Placed::Object { rect, origin, group_boxes, .. } => {
                let old = *rect;
                *rect = turn_rect(turn, x, y, old);
                (origin.x, origin.y) = turn_point(turn, x, y, origin.x, origin.y);
                // A group's text boxes turn with it, kept relative to its new frame.
                for (r, _) in group_boxes.iter_mut() {
                    let t = turn_rect(turn, x, y, Rect::new(old.x + r.x, old.y + r.y, r.w, r.h));
                    *r = Rect::new(t.x - rect.x, t.y - rect.y, t.w, t.h);
                }
            }
            Placed::Clip { rect, items, .. } => {
                *rect = turn_rect(turn, x, y, *rect);
                for it in items {
                    it.turn(turn, x, y);
                }
            }
            Placed::Rule { x0, y0, x1, y1, .. } => {
                (*x0, *y0) = turn_point(turn, x, y, *x0, *y0);
                (*x1, *y1) = turn_point(turn, x, y, *x1, *y1);
            }
        }
    }
}

/// Where point (`u`, `v`) of a frame turned `turn` lands on the page, the frame's origin being
/// page point (`x`, `y`): `u` runs along the lines, `v` across them (down for horizontal text).
pub fn turn_point(turn: TextDirection, x: f32, y: f32, u: f32, v: f32) -> (f32, f32) {
    match turn {
        TextDirection::Horizontal => (x + u, y + v),
        TextDirection::Down => (x - v, y + u),
        TextDirection::Up => (x + v, y - u),
    }
}

/// The inverse of [`turn_point`]: the frame point at page point (`px`, `py`).
pub fn unturn_point(turn: TextDirection, x: f32, y: f32, px: f32, py: f32) -> (f32, f32) {
    match turn {
        TextDirection::Horizontal => (px - x, py - y),
        TextDirection::Down => (py - y, x - px),
        TextDirection::Up => (y - py, px - x),
    }
}

/// The page rectangle a frame rectangle covers (see [`turn_point`]).
pub fn turn_rect(turn: TextDirection, x: f32, y: f32, r: Rect) -> Rect {
    match turn {
        TextDirection::Horizontal => Rect::new(x + r.x, y + r.y, r.w, r.h),
        TextDirection::Down => Rect::new(x - r.y - r.h, y + r.x, r.h, r.w),
        TextDirection::Up => Rect::new(x + r.y, y - r.x - r.w, r.h, r.w),
    }
}

/// Which header/footer slot a page uses, including when that slot is empty.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HfSlot {
    #[default]
    Default,
    First,
    Even,
}

/// One laid-out page.
#[derive(Clone, Debug, Default)]
pub struct Page {
    pub w: f32,
    pub h: f32,
    /// Index into `Document::sections()`.
    pub section: usize,
    /// Page number as displayed (after section restarts).
    pub number: u32,
    /// A generated parity page has no document content or header/footer stories.
    pub parity_filler: bool,
    pub items: Vec<Placed>,
    /// Header / footer items (drawn dimmed while editing the body).
    pub header: Vec<Placed>,
    pub footer: Vec<Placed>,
    /// The body text area (margins).
    pub body: Rect,
    pub header_story: Option<u32>,
    pub footer_story: Option<u32>,
    pub hf_slot: HfSlot,
    /// The body tables that float on this page (placed whole, not run across pages).
    pub float_tables: Vec<Path>,
    /// Top-level body block index at the start of the page.
    pub first_block: usize,
    /// Width of the markup area on the right of `w` that holds comment balloons (Print Markup,
    /// [`LayoutOptions::comment_balloons`]); 0 without one. The document page is `w - markup` wide.
    pub markup: f32,
    /// Header and footer are laid out on the portrait sheet and turned onto this landscape page.
    pub hf_turned: bool,
}

pub const TURN_HF_PROP: &str = "Doc4Me.TurnHeadersOnLandscapePages";

pub fn turns_landscape_headers(doc: &Document) -> bool {
    doc.custom_prop(TURN_HF_PROP).is_none_or(|v| !v.trim().eq_ignore_ascii_case("off"))
}

pub fn turned_sheet<'a>(doc: &Document, sections: &[(usize, &'a SectionProps)], i: usize) -> Option<&'a SectionProps> {
    let (_, sect) = sections.get(i)?;
    let landscape = |s: &SectionProps| s.page_w > s.page_h + 1.0;
    let portrait = |s: &SectionProps| s.page_h > s.page_w + 1.0;
    if !landscape(sect) || !turns_landscape_headers(doc) {
        return None;
    }
    sections
        .get(..i)
        .unwrap_or(&[])
        .iter()
        .rev()
        .map(|(_, s)| *s)
        .find(|s| portrait(s))
        .or_else(|| sections.get(i + 1..).unwrap_or(&[]).iter().map(|(_, s)| *s).find(|s| portrait(s)))
}

/// The whole layout.
#[derive(Clone, Debug, Default)]
pub struct DocLayout {
    pub pages: Vec<Page>,
    /// Index: (story, paragraph path) → (page, item index) of each placed piece, in order.
    pub index: foldhash::HashMap<(StoryRef, Path), Vec<(usize, usize)>>,
    /// Body paragraphs left out with their tracked deletion or move, and where the caret shows
    /// for a place in one: the start of the paragraph after it, else the end of the one before.
    pub stand_ins: foldhash::HashMap<Path, Pos>,
    /// Layout time, milliseconds.
    pub ms: f64,
    /// Text box stories laid out (each time a box's text was).
    pub text_boxes: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct Key {
    rev: u64,
    width: u32,
    label: Option<String>,
    page: Option<(u32, u32, u32, u32)>,
    page_format: Option<doc4me_doc::section::NumFormat>,
    table: u64,
    notes: u64,
    excl: u64,
    eq: u32,
    read_spacing: Option<u32>,
    grid: (u32, u32, u32, bool),
    fit: bool,
    /// The heights of its inline text boxes that resize to fit their text.
    fitted: u64,
    hide_deleted: HideDeleted,
    /// STYLEREF results in headers and footers ([`FieldCtx::styleref_key`]).
    sref: u64,
    /// PAGEREF results there ([`FieldCtx::pageref_key`]).
    pref: u64,
    /// The later pages its fields are on ([`FieldCtx::page_from`]).
    page_from: Vec<(usize, u32)>,
    /// The word being typed in it ([`LayoutOptions::typing_word`]).
    typing: Option<(usize, usize)>,
    /// A copy of the paragraph going on from the line of the one before: its space before, and
    /// whether it shares that line (see [`Joining`]).
    joined: Option<(u32, bool)>,
    /// An empty paragraph ending a section (it shows no shading or borders).
    closes: bool,
}

/// Pictures' outlines by media key, bytes (address and length) and crop: see
/// [`LayoutCache`]'s `outlines`.
type Outlines = HashMap<(String, usize, usize, [u32; 4]), (std::sync::Weak<Vec<u8>>, Option<Arc<Vec<(f32, f32)>>>)>;

/// The outline of picture `bytes` within `crop`, kept in `outlines` under `key`. A picture
/// refused for this layout's decoding budget wraps as its rectangle, but isn't remembered as
/// having no outline: a later layout has a budget of its own.
fn cached_outline(
    outlines: &mut Outlines,
    alphas: &mut contour::Alphas,
    key: (String, usize, usize, [u32; 4]),
    bytes: &Arc<Vec<u8>>,
    crop: [f32; 4],
) -> Option<Arc<Vec<(f32, f32)>>> {
    if let Some((_, o)) = outlines.get(&key) {
        return o.clone();
    }
    let outline = alphas.outline(bytes, crop).ok()?.map(Arc::new);
    if outlines.len() >= 256 {
        outlines.clear();
    }
    outlines.insert(key, (Arc::downgrade(bytes), outline.clone()));
    outline
}

/// Memoised paragraph layouts.
#[derive(Default)]
pub struct LayoutCache {
    paras: foldhash::HashMap<Key, Arc<ParaLayout>>,
    /// Paragraphs' resolved formatting, by revision ([`Ctx::resolved`]).
    resolved: foldhash::HashMap<u64, Arc<doc4me_doc::resolve::ResolvedPara>>,
    /// Outlines of pictures' opaque pixels (Tight and Through wrapping), by media key, the
    /// media's bytes (address and length) and crop. The cache outlives the documents its
    /// outlines were made for, so each entry holds a weak reference to the bytes: their
    /// allocation can't be freed, and the address reused by another picture of the same length,
    /// while the entry is kept.
    outlines: Outlines,
    env: u64,
    used: foldhash::HashSet<Key>,
    /// The STYLEREF style index of the last pass and what it was built from: the body blocks
    /// (shared, so an edited block is a different pointer) and `env` (styles and numbering). Kept
    /// while both are unchanged, so headers using STYLEREF don't rebuild it on every pass.
    styleref: Option<(Vec<Arc<Block>>, u64, Arc<styleref::StyleIndex>)>,
    pub hits: u64,
    pub misses: u64,
}

impl LayoutCache {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.paras.len()
    }
    pub fn is_empty(&self) -> bool {
        self.paras.is_empty()
    }
    pub fn clear(&mut self) {
        self.paras.clear();
        self.resolved.clear();
        self.outlines.clear();
        self.styleref = None;
    }

    /// The STYLEREF style index for `doc`, rebuilt only when the body or the styles changed.
    fn style_index(&mut self, doc: &Document) -> Arc<styleref::StyleIndex> {
        if let Some((body, env, ix)) = &self.styleref
            && *env == self.env
            && body.len() == doc.body.len()
            && body.iter().zip(doc.body.iter()).all(|(a, b)| Arc::ptr_eq(a, b))
        {
            return ix.clone();
        }
        let ix = Arc::new(styleref::StyleIndex::build(doc));
        self.styleref = Some((doc.body.to_vec(), self.env, ix.clone()));
        ix
    }
}

fn hash_of<T: Hash>(t: &T) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn env_hash(doc: &Document, opts: &LayoutOptions) -> u64 {
    let s = serde_json::to_string(&(
        &doc.styles,
        &doc.numbering,
        &(&doc.font_aliases, &doc.settings.roman_fonts, &doc.settings.modern_fonts),
        doc.settings.default_tab,
        &doc.settings.footnote_format,
    ))
    .unwrap_or_default();
    // Outline view lays paragraphs out changed (no indents; plain without text formatting).
    let outline = (opts.view == ViewMode::Outline).then(|| opts.outline.as_ref().is_some_and(|o| o.plain));
    hash_of(&(
        s,
        opts.show_hidden,
        (opts.hide_deleted, opts.hide_marked),
        opts.deletions_in_balloons,
        opts.proofing,
        opts.numeral,
        opts.field_codes,
        (opts.form_shading, &opts.file_names),
        opts.proof,
        doc4me_proof::dictionary_generation(),
        // With File › Options › Typography: punctuation compression and the kinsoku lists.
        (hyphenation_key(doc), doc.settings.char_spacing, &doc.settings.kinsoku),
        (
            (doc.settings.app_version, outline),
            (
                doc.settings.compat_mode,
                doc.settings.do_not_expand_shift_return,
                doc.settings.allow_space_of_same_style_in_table,
                doc.settings.do_not_suppress_indentation,
                // An ODF document's drawing heights, padding and default tab stops differ.
                doc.settings.odf.map(|o| o.tabs_from_indent),
            ),
            (doc.settings.hide_spelling_errors, doc.settings.hide_grammar_errors),
        ),
    ))
}

/// The hyphenation settings, hashable (the zone as its bits).
fn hyphenation_key(doc: &Document) -> (bool, u32, bool, u32) {
    let s = &doc.settings;
    (s.auto_hyphenation, s.hyphenation_zone.to_bits(), s.hyphenate_caps, s.consecutive_hyphen_limit)
}

fn has_page_fields(p: &Paragraph) -> bool {
    p.objects.iter().any(|o| match o {
        InlineObject::Field { instr, .. } => {
            matches!(fields::field_name(instr).as_str(), "PAGE" | "NUMPAGES" | "SECTIONPAGES" | "SECTION")
        }
        _ => false,
    })
}

/// Does `p` show a page total, which depends on how many pages the document has?
fn has_total_fields(p: &Paragraph) -> bool {
    p.objects.iter().any(|o| match o {
        InlineObject::Field { instr, .. } => matches!(fields::field_name(instr).as_str(), "NUMPAGES" | "SECTIONPAGES"),
        _ => false,
    })
}

/// Page totals: of the document, and of each section (by index).
#[derive(Clone, Debug, PartialEq)]
struct Totals {
    pages: u32,
    sections: Vec<u32>,
}

impl Totals {
    /// What a first pass assumes: one page.
    fn first_guess(sections: usize) -> Totals {
        Totals { pages: 1, sections: vec![1; sections] }
    }
    /// The totals of laid-out `pages`. A section counts every page its text is on, the one it
    /// shares with the section before it too; one without text counts one.
    fn of(pages: &[Page], sections: &[(usize, &SectionProps)]) -> Totals {
        let mut per = vec![0u32; sections.len()];
        for page in pages {
            let mut present = std::collections::BTreeSet::from([page.section]);
            for item in &page.items {
                let path = match item {
                    Placed::Lines { story: StoryRef::Body, path, .. }
                    | Placed::Object { story: StoryRef::Body, path, .. }
                    | Placed::Cell { story: StoryRef::Body, table: path, .. } => path,
                    _ => continue,
                };
                let Some(&block) = path.0.first() else { continue };
                present.insert(sections.partition_point(|(end, _)| *end < block as usize));
            }
            for section in present {
                if let Some(n) = per.get_mut(section) {
                    *n = n.saturating_add(1);
                }
            }
        }
        for n in &mut per {
            *n = (*n).max(1);
        }
        Totals { pages: u32::try_from(pages.len()).unwrap_or(u32::MAX).max(1), sections: per }
    }
    fn section(&self, si: usize) -> u32 {
        self.sections.get(si).copied().unwrap_or(1)
    }
}

/// The most extra layout passes for page totals in the body: a total that changes the page
/// count (its digits pushing text to another page) is tried again, this many times at most.
const MAX_TOTAL_PASSES: usize = 3;

/// A layout pass: finished, or to be done again with the page totals it found.
enum Pass {
    /// Lay out again with these floats known from their pages' start.
    Rewrap(EarlyFloats),
    Done(DocLayout),
    Again(Totals),
}

/// The character style Word formats line numbers with: `w:styleId="LineNumber"` in English
/// Word; other languages localise the id (German `Zeilennummer`) but keep the built-in name.
const LINE_NUMBER_STYLE: &str = "LineNumber";
const LINE_NUMBER_STYLE_NAME: &str = "line number";

/// Walk state while paginating.
struct Ctx<'a> {
    doc: &'a Document,
    /// The paragraph being laid out that goes on from the line of the one before it.
    joined: Option<Joining>,
    cache: &'a mut LayoutCache,
    opts: &'a LayoutOptions,
    counters: Counters,
    /// Items of repeated table header rows placed so far, in every table ([`MAX_HEADER_ITEMS`]).
    header_repeats: usize,
    fields: FieldCtx,
    notes_hash: u64,
    numbers: HashMap<u32, Arc<ParaLayout>>,
    /// Automatic equation numbers so far.
    eq_count: u32,
    /// Bounds laying out text boxes inside text boxes, for the whole layout.
    boxes: doc4me_doc::BoxBudget,
    /// Linked text boxes (Create Link).
    chains: textbox::Chains,
    /// Pictures' transparency decoded in this layout pass, within its budget.
    alphas: contour::Alphas,
    pub(crate) cell_pages: Arc<CellPages>,
    /// The current section's document grid (body text only: none for headers and footers).
    grid: para::Grid,
    /// While a table cell's text is laid out: the cell's end (right) margin, which floating
    /// objects in the cell may reach into ([`float_rect`]).
    cell_end: Option<f32>,
    /// Floating objects in a table row moved down from where their paragraph places them: (the
    /// paragraph's path, the object's byte offset, the move in points). Set by [`place_table`]
    /// while it lays a row out again with a picture that goes on to the next page with the
    /// part of its paragraph there.
    float_drops: Vec<(Vec<u32>, usize, f32)>,
    /// By block and object index, the floats of the body placed above their paragraphs beside
    /// text laid out before them: the page and the wrap area.
    floats_above: HashMap<(usize, usize), Option<(usize, WrapArea)>>,
    /// While a table cell's text is laid out: the styles of the paragraphs just before and just
    /// after the cell's text in its row (the previous cell's last paragraph, the next cell's
    /// first), which contextual spacing compares with across the cell's edges. Taken by the
    /// cell's box, so boxes inside it don't see it.
    cell_neighbours: Option<(Option<String>, Option<String>)>,
    /// The left and right edges of the cell about to be laid out, from its text column's left.
    cell_edges: Option<(f32, f32)>,
    /// While a header or footer with tables is laid out: the objects in its cells that are placed
    /// on the page ([`Pin`]).
    pin: Option<Pin>,
    /// Whether tracked deletions are left out in the story being laid out
    /// ([`LayoutOptions::hides_deleted`]): the body's, or the story of the [`layout_box`] at work.
    hide_deleted: HideDeleted,
    /// Whether body text (or its notes) laid out so far shows a page total (`NUMPAGES`,
    /// `SECTIONPAGES`), which is only known once the whole body is paginated.
    uses_totals: bool,
    /// Whether to note `uses_totals` now (off while laying out headers and footers).
    track_totals: bool,
    /// Section/header selection and header wrap areas, shared by all body paragraphs on a page.
    sections: Vec<(usize, &'a SectionProps)>,
    heads: Vec<HeaderSet>,
    /// Where each section's headers and footers come from (see [`named_by`]).
    named: [Vec<[usize; 3]>; 2],
    /// The width a top-level table's percentage is of, when not the room it is in: that of the
    /// section an inherited header or footer comes from (see [`with_named`]).
    pub(crate) pct_base: Option<f32>,
    /// Each section's last block, and whether the section starts on a new page.
    section_starts: Vec<(usize, bool)>,
    feet: Vec<HeaderSet>,
    page_wraps: HashMap<(usize, u32, bool), Arc<PageWraps>>,
}

impl Ctx<'_> {
    /// The outline Tight and Through wrapping follow around `o` (see [`contour::wrap_outline`]);
    /// pictures' are worked out once per picture and crop.
    fn wrap_outline(&mut self, o: &InlineObject) -> Option<Arc<Vec<(f32, f32)>>> {
        let (doc, cache, alphas) = (self.doc, &mut *self.cache, &mut self.alphas);
        contour::wrap_outline(o, |media, crop| {
            let bytes = doc.media.get(media)?;
            let key = (media.to_string(), Arc::as_ptr(bytes) as usize, bytes.len(), crop.map(f32::to_bits));
            cached_outline(&mut cache.outlines, alphas, key, bytes, crop)
        })
    }

    /// A laid-out line number (cached).
    fn number_para(&mut self, n: u32) -> Arc<ParaLayout> {
        if let Some(p) = self.numbers.get(&n) {
            return p.clone();
        }
        // Word formats line numbers with the "Line Number" character style over the document's
        // defaults, not in a fixed small grey.
        let styles = &self.doc.styles;
        let style = styles
            .get(LINE_NUMBER_STYLE)
            .or_else(|| styles.find(LINE_NUMBER_STYLE_NAME).filter(|s| s.kind == doc4me_doc::StyleKind::Character))
            .map(|s| s.id.clone());
        let mut p = Paragraph::with_text(&n.to_string(), CharProps { style, ..Default::default() });
        p.props.space_after = Some(0.0);
        p.props.space_before = Some(0.0);
        (p.props.space_before_lines, p.props.space_after_lines) = (Some(0.0), Some(0.0));
        let env = para::ParaEnv {
            joined: false,
            doc: self.doc,
            width: 60.0,
            label: None,
            fields: &self.fields,
            show_hidden: false,
            field_codes: false,
            form_shading: false,
            hide_deleted: HideDeleted::default(),
            table: None,
            proofing: None,
            typing_word: None,
            numeral: self.opts.numeral,
            exclusions: &[],
            eq_number: 0,
            read_line_spacing: None,
            grid: para::Grid::default(),
            fit_objects: false,
            fitted: &[],
        };
        let pl = Arc::new(para::layout_para(&p, &env));
        self.numbers.insert(n, pl.clone());
        pl
    }

    /// `p`'s formatting with its styles resolved, memoised by the paragraph's revision (an edit
    /// gives it a new one) until the styles change (the cache's environment). Pagination asks for
    /// it for every paragraph on every pass, so typing doesn't resolve them all again.
    fn resolved(&mut self, p: &Paragraph) -> Arc<doc4me_doc::resolve::ResolvedPara> {
        if let Some(r) = self.cache.resolved.get(&p.rev) {
            return r.clone();
        }
        let r = Arc::new(self.doc.styles.resolve_para(&p.props));
        self.cache.resolved.insert(p.rev, r.clone());
        r
    }

    /// [`Ctx::resolved`] with the spacing given in lines turned into points as layout places it: a
    /// line is the section's line pitch when it has a line grid, else 12 pt.
    fn resolved_spaced(&mut self, p: &Paragraph) -> Arc<doc4me_doc::resolve::ResolvedPara> {
        let mut r = self.resolved(p);
        if let Some(line) = self.grid.line.filter(|_| r.space_lines.iter().any(|l| *l != 0.0)) {
            Arc::make_mut(&mut r).set_line_unit(line);
        }
        r
    }

    /// The text frame that paragraph `p` of a box stands in, out of the box's text flow. In a
    /// table cell (`table`: its formatting, which can give the frame) only one placed from the
    /// text: Word keeps the text of a frame placed from the page or its margins in the cell.
    fn frame_apart(&mut self, p: &Paragraph, table: Option<&para::CellText>) -> Option<FrameProps> {
        let f = match table {
            Some(t) if t.para.frame.is_some() => self.doc.styles.resolve_para_in(&p.props, Some(&t.para)).frame,
            _ => self.resolved(p).frame,
        }?;
        (!is_flow_frame(&f) && (table.is_none() || f.v_rel == Anchor::Paragraph)).then_some(f)
    }

    /// The list label of `p`, advancing the list counters: call it once per paragraph, in
    /// document order (only for paragraphs that will show).
    fn next_label(&mut self, p: &Paragraph) -> Option<(String, Level)> {
        let n = p.props.numbering.or_else(|| self.resolved(p).numbering).filter(|n| n.num != 0);
        let label = n.and_then(|n| self.counters.next_label(&self.doc.numbering, n.num, n.level));
        // Where the paragraph ends a section, the lists that start over after a section break do.
        if p.section.is_some() {
            self.counters.section_break(&self.doc.numbering);
        }
        label
    }

    /// Lay out `p` with its already counted `label`, so laying a paragraph out again (around
    /// floating objects, or after it moved) doesn't advance the list counters twice.
    fn para_labelled(
        &mut self,
        p: &Paragraph,
        width: f32,
        table: Option<&para::CellText>,
        exclusions: &[para::Exclusion],
        label: Option<(String, Level)>,
    ) -> Arc<ParaLayout> {
        let page = if has_page_fields(p) { Some(self.fields.page_key()) } else { None };
        if self.track_totals && !self.uses_totals && has_total_fields(p) {
            self.uses_totals = true;
        }
        // Automatic equation numbers count through the document.
        let eq_here: u32 = p
            .objects
            .iter()
            .map(|o| match o {
                InlineObject::Equation { math, display, .. } => math::auto_numbers(math, *display),
                _ => 0,
            })
            .sum();
        let eq_number = self.eq_count;
        self.eq_count = self.eq_count.saturating_add(eq_here);
        let typing = self.opts.typing_word.filter(|t| t.rev == p.rev).map(|t| (t.start, t.end));
        let fitted = self.fitted_boxes(p);
        let key = Key {
            rev: p.rev,
            width: width.to_bits(),
            label: label.as_ref().map(|(t, l)| format!("{t}|{}|{}|{:?}|{:?}|{:?}|{:?}", l.indent, l.hanging, l.suffix, l.align, l.tab, l.chr)),
            page,
            page_format: has_page_fields(p).then_some(self.fields.page_format),
            table: table.map(|t| hash_of(&format!("{t:?}"))).unwrap_or(0),
            notes: if p.objects.iter().any(|o| matches!(o, InlineObject::NoteRef { .. })) { self.notes_hash } else { 0 },
            excl: if exclusions.is_empty() { 0 } else { hash_of(&format!("{exclusions:?}")) },
            eq: if eq_here > 0 { eq_number } else { 0 },
            read_spacing: if self.opts.view == ViewMode::Read { self.opts.read_line_spacing.map(f32::to_bits) } else { None },
            grid: self.grid.key(),
            fit: self.fit_inline_objects(),
            fitted: if fitted.is_empty() { 0 } else { hash_of(&format!("{fitted:?}")) },
            hide_deleted: self.hide_deleted,
            sref: self.fields.styleref_key(p),
            pref: self.fields.pageref_key(p),
            page_from: if page.is_some() { self.fields.page_from.clone() } else { Vec::new() },
            closes: p.text.is_empty() && p.section.is_some(),
            joined: self.joined.filter(|j| j.rev == p.rev).map(|j| (j.before.to_bits(), j.shares)),
            typing,
        };
        self.cache.used.insert(key.clone());
        if let Some(pl) = self.cache.paras.get(&key) {
            self.cache.hits += 1;
            return pl.clone();
        }
        self.cache.misses += 1;
        let env = para::ParaEnv {
            joined: self.joined.is_some_and(|j| j.rev == p.rev && j.shares),
            doc: self.doc,
            width,
            label,
            fields: &self.fields,
            show_hidden: self.opts.show_hidden,
            field_codes: self.opts.field_codes,
            form_shading: self.opts.form_shading,
            hide_deleted: self.hide_deleted,
            table,
            proofing: self.opts.proofing.then_some(self.opts.proof),
            typing_word: typing,
            numeral: self.opts.numeral,
            exclusions,
            eq_number,
            read_line_spacing: if self.opts.view == ViewMode::Read { self.opts.read_line_spacing } else { None },
            grid: self.grid,
            fit_objects: self.fit_inline_objects(),
            fitted: &fitted,
        };
        let pl = Arc::new(para::layout_para(p, &env));
        self.cache.paras.insert(key, pl.clone());
        pl
    }

    /// Whether inline drawings wider than their line shrink to it: in text boxes and in the
    /// reading view.
    fn fit_inline_objects(&self) -> bool {
        self.boxes.inside() || self.opts.view == ViewMode::Read
    }

    /// The heights of `p`'s inline text boxes that resize to fit their text, by object index
    /// ([`para::ParaEnv::fitted`]).
    fn fitted_boxes(&mut self, p: &Paragraph) -> Vec<(usize, f32)> {
        let mut out = Vec::new();
        for (k, o) in p.objects.iter().enumerate() {
            let InlineObject::Shape { story: Some(_), w, h, float, .. } = o else { continue };
            if float.wrap == Wrap::Inline
                && float.rot == 0.0
                && let (_, fit) = textbox::auto_size(self, o, *w, *h, 0)
                && fit != *h
            {
                out.push((k, fit));
            }
        }
        out
    }

    /// Whether `p`'s mark is hidden and not shown (`table_chr`: a table's character formatting
    /// under the paragraph's).
    fn mark_hidden(&self, p: &Paragraph, table_chr: Option<&CharProps>) -> bool {
        !self.opts.show_hidden && p.section.is_none() && self.doc.styles.resolve_char_in(p.props.style.as_deref(), table_chr, &p.mark).hidden
    }

    /// Whether `p` shows none of its text (it has none, or all of it is hidden and not shown).
    fn text_hidden(&self, p: &Paragraph, table_chr: Option<&CharProps>) -> bool {
        let style = p.props.style.as_deref();
        p.text.is_empty()
            || (!self.opts.show_hidden && p.runs.iter().all(|r| r.len == 0 || self.doc.styles.resolve_char_in(style, table_chr, &r.props).hidden))
    }

    /// Body paragraph `p`, laid out as `pl`, with its lines from `from` on broken again for the
    /// column or page it goes on in (see [`para::continue_para`]).
    fn continue_para(&self, pl: &ParaLayout, width: f32, exclusions: &[para::Exclusion], from: usize) -> Option<Arc<ParaLayout>> {
        let read = self.opts.view == ViewMode::Read;
        let env = para::ParaEnv {
            joined: false,
            doc: self.doc,
            width,
            label: None,
            fields: &self.fields,
            show_hidden: self.opts.show_hidden,
            field_codes: self.opts.field_codes,
            form_shading: self.opts.form_shading,
            hide_deleted: self.hide_deleted,
            table: None,
            proofing: None,
            typing_word: None,
            numeral: self.opts.numeral,
            exclusions,
            eq_number: self.eq_count,
            read_line_spacing: if read { self.opts.read_line_spacing } else { None },
            grid: self.grid,
            fit_objects: self.fit_inline_objects(),
            fitted: &[],
        };
        para::continue_para(pl, &env, from).map(Arc::new)
    }
}

/// Which of `p`'s objects (by index) the layout leaves out ([`para::left_out`]): anchored in hidden
/// text unless `show_hidden`, or in a tracked deletion with `hide_deleted`. `table_chr` is the
/// cell's table-style character formatting ([`para::CellText::chr`]), resolved as the paragraph is
/// laid out with (`StyleSheet::resolve_char_in`).
fn left_out_objects(
    doc: &Document,
    p: &Paragraph,
    table_chr: Option<&CharProps>,
    show_hidden: bool,
    hide_deleted: HideDeleted,
) -> impl Fn(usize) -> bool {
    let mut left = Vec::new();
    // Nothing can be left out with hidden text shown and markup on.
    if (hide_deleted.any() || !show_hidden) && !p.objects.is_empty() {
        let style = p.props.style.as_deref();
        let is_left = |c: &CharProps| {
            let rc = doc.styles.resolve_char_in(style, table_chr, c);
            para::left_out(doc, &rc, show_hidden, hide_deleted)
        };
        // Runs and objects are both in order: one walk finds each object's run (past the last run,
        // the paragraph mark, as `props_of_char` gives), resolving a run's formatting only once.
        let mut runs = p.run_ranges().peekable();
        let mut last: Option<(usize, bool)> = None;
        for off in p.object_offsets() {
            while runs.next_if(|(r, _)| r.end <= off).is_some() {}
            let l = match runs.peek() {
                Some((r, c)) => match last {
                    Some((end, l)) if end == r.end => l,
                    _ => {
                        let l = is_left(c);
                        last = Some((r.end, l));
                        l
                    }
                },
                None => is_left(&p.mark),
            };
            left.push(l);
        }
    }
    // A hidden drawing is left out whatever is shown (Word shows it in no view).
    move |k| left.get(k).copied().unwrap_or(false) || p.objects.get(k).is_some_and(InlineObject::is_hidden)
}

/// Footnote and endnote numbers (each kind counted separately), in document order, as each
/// section's options say: starting at its "start at", numbered on, or starting again in each
/// section or (footnotes) on each page. `pages` gives the page each footnote was placed on by an
/// earlier pass (empty: numbered on). With `hide_deleted`, notes whose reference mark is a
/// tracked deletion are left out, as in the final text.
fn note_info(doc: &Document, hide_deleted: HideDeleted, pages: &HashMap<u32, usize>) -> HashMap<u32, fields::NoteNum> {
    use doc4me_doc::section::NoteRestart;
    let sections = doc.sections();
    let opts: Vec<[doc4me_doc::section::NoteOptions; 2]> =
        sections.iter().map(|(_, s)| [doc.note_options(s, false), doc.note_options(s, true)]).collect();
    let mut m = HashMap::new();
    // Per kind (footnotes, endnotes): the last number, and the section and page of the last note.
    let mut last: [Option<(u32, usize, Option<usize>)>; 2] = [None, None];
    let mut order = [0u32; 2];
    let mut si = 0usize;
    // Reading order, text boxes included where they are. A hidden reference mark still takes
    // its number, as in Word; a deleted one (or one in a deleted text box) does not.
    let mut cur: Option<(usize, Vec<bool>)> = None;
    doc.objects_in_reading_order_by_block(&mut |block, p, k| {
        let key = p as *const Paragraph as usize;
        if cur.as_ref().is_none_or(|(at, _)| *at != key) {
            let deleted = left_out_objects(doc, p, None, true, hide_deleted);
            cur = Some((key, (0..p.objects.len()).map(deleted).collect()));
        }
        if cur.as_ref().is_some_and(|(_, deleted)| deleted.get(k).copied().unwrap_or(false)) {
            return false;
        }
        if let Some(InlineObject::NoteRef { kind, id, .. }) = p.objects.get(k) {
            while sections.get(si).is_some_and(|(end, _)| block > *end) && si + 1 < sections.len() {
                si += 1;
            }
            let ki = usize::from(*kind == doc4me_doc::para::NoteKind::Endnote);
            let Some(o) = opts.get(si).and_then(|o| o.get(ki)) else { return true };
            let page = if ki == 0 { pages.get(id).copied() } else { None };
            let Some(slot) = last.get_mut(ki) else { return true };
            let n = match *slot {
                None => o.num_start,
                Some((prev, psect, ppage)) => {
                    let again = match o.num_restart {
                        NoteRestart::Continuous => false,
                        NoteRestart::EachSect => psect != si,
                        NoteRestart::EachPage => page.is_some() && page != ppage,
                    };
                    if again { o.num_start } else { prev.saturating_add(1) }
                }
            };
            *slot = Some((n, si, page));
            let ord = order.get_mut(ki).map(|c| {
                *c = c.saturating_add(1);
                *c
            });
            m.insert(*id, fields::NoteNum { n, fmt: o.num_fmt, section: si, order: ord.unwrap_or(0) });
        }
        true
    });
    m
}

/// Note part ids → numbers, numbered on (see [`note_info`]).
#[cfg(test)]
fn note_numbers(doc: &Document, hide_deleted: HideDeleted) -> HashMap<u32, u32> {
    note_info(doc, hide_deleted, &HashMap::new()).into_iter().map(|(id, n)| (id, n.n)).collect()
}

/// The page each footnote's text starts on.
fn footnote_pages(doc: &Document, pages: &[Page]) -> HashMap<u32, usize> {
    let mut m = HashMap::new();
    for (pi, p) in pages.iter().enumerate() {
        for it in &p.items {
            if let Placed::Lines { story: StoryRef::Part(id), .. } | Placed::Cell { story: StoryRef::Part(id), .. } = it
                && doc.parts.get(id).is_some_and(|part| part.kind == doc4me_doc::PartKind::Footnote)
            {
                m.entry(*id).or_insert(pi);
            }
        }
    }
    m
}

/// Whether text frames stand out of the flow of a box's text: in a header, footer or note, and in
/// a table cell (see [`Ctx::frame_apart`]). A text box has none in Word: their paragraphs stay in
/// its text.
fn frames_apart(ctx: &Ctx, story: StoryRef, in_cell: bool, depth: usize) -> bool {
    let text_box = |id: &u32| ctx.doc.parts.get(id).is_some_and(|p| p.kind == doc4me_doc::PartKind::TextBox);
    (in_cell || depth == 0) && !matches!(&story, StoryRef::Part(id) if text_box(id))
}

/// Lay out a block list into a free-standing box of `width` (no page breaks): table cells,
/// headers, footers, notes, text boxes. Returns items relative to (0, 0) and the height. `frame`
/// says where the box sits on its page, for floating objects positioned relative to the page or
/// its margins; without it (cells, notes, text boxes) they're positioned in the box.
#[allow(clippy::too_many_arguments)]
fn layout_box(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    width: f32,
    table: Option<&para::CellText>,
    depth: usize,
    frame: Option<PageFrame>,
) -> BoxLayout {
    let frames = frames_apart(ctx, story, table.is_some(), depth);
    let pins = frames && table.is_none() && is_header_or_footer(ctx, story) && blocks.iter().any(|b| matches!(**b, Block::Table(_)));
    if !pins {
        return layout_blocks(ctx, story, blocks, prefix, 0..blocks.len(), width, table, depth, frame, frames);
    }
    let outer = ctx.pin.replace(Pin::new(story, frame));
    let mut laid = layout_blocks(ctx, story, blocks, prefix, 0..blocks.len(), width, table, depth, frame, frames);
    let pin = std::mem::replace(&mut ctx.pin, outer);
    laid.items = stack_objects(laid.items, pin.map(|p| p.layers).unwrap_or_default());
    laid
}

/// A header or footer being laid out, for objects anchored in its table cells but placed on the
/// page (Layout in table cell off: [`Float::outside_cell`]), as Word's picture watermark in a
/// header that starts with a table. They take no room in their cell and are drawn from the
/// header's own box, once each (`seen`: a cell may be laid out more than once).
struct Pin {
    story: StoryRef,
    /// Where the header's box sits; `None` while its height is worked out.
    frame: Option<PinFrame>,
    layers: Vec<ObjectLayer>,
    seen: std::collections::HashSet<(Vec<u32>, usize)>,
}

/// A [`PageFrame`] of its own.
struct PinFrame {
    sect: Arc<SectionProps>,
    margin_area: Option<(f32, f32)>,
    origin: (f32, f32),
    number: u32,
    mirror: bool,
}

impl Pin {
    fn new(story: StoryRef, frame: Option<PageFrame>) -> Self {
        let frame = frame.map(|f| PinFrame {
            sect: Arc::new(f.sect.clone()),
            margin_area: f.margin_area,
            origin: f.origin,
            number: f.number,
            mirror: f.mirror,
        });
        Pin { story, frame, layers: Vec::new(), seen: std::collections::HashSet::new() }
    }

    /// Whether `float`, in a table cell of `story`, is placed on the page from here: only when
    /// both its positions are measured from the page or its margins.
    fn takes(&self, story: StoryRef, float: &Float) -> bool {
        use Anchor::*;
        self.story == story
            && float.outside_cell
            && matches!(float.h_rel, Page | Margin | LeftMargin | RightMargin | InsideMargin | OutsideMargin)
            && matches!(float.v_rel, Page | Margin | TopMargin | BottomMargin | InsideMargin | OutsideMargin)
    }
}

fn is_header_or_footer(ctx: &Ctx, story: StoryRef) -> bool {
    use doc4me_doc::PartKind::{Footer, Header};
    matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, Header | Footer)))
}

/// Whether `story` is a header in a document of Word 2010's layout or older (compatibility mode
/// below 15), whose text keeps its place beside the header's own floating objects.
fn is_legacy_header(ctx: &Ctx, story: StoryRef) -> bool {
    ctx.doc.settings.compat_mode < doc4me_doc::COMPAT_MODE_CURRENT
        && matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == doc4me_doc::PartKind::Header))
}

fn is_footer(ctx: &Ctx, story: StoryRef) -> bool {
    matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|p| p.kind == doc4me_doc::PartKind::Footer))
}

/// Whether `story` is a footer in a document of Word 2007 to Word 2010's layout (compatibility
/// modes 12 to 14), whose text keeps its place beside the footer's own floating objects.
/// Word 2003's layout (mode 11) places them otherwise, not modelled here.
fn is_legacy_footer(ctx: &Ctx, story: StoryRef) -> bool {
    matches!(ctx.doc.settings.compat_mode, 12..=14) && is_footer(ctx, story)
}

/// How far a top and bottom object at `r` in such a footer, with its distance above, reaches
/// above the footer's text (whose top is 0); zero for one starting lower, which takes no room.
fn legacy_footer_reach_of(float: &doc4me_doc::para::Float, r: Rect) -> f32 {
    let above = if float.dist_top.is_finite() { float.dist_top.clamp(0.0, 1584.0) } else { 0.0 };
    let top = r.y;
    if float.wrap == Wrap::TopAndBottom && top < 0.0 { (above - top).max(0.0) } else { 0.0 }
}

/// Whether an object wrapped `wrap` leaves a legacy header's or footer's own text in place:
/// Square and Top and Bottom ones in every legacy mode (`legacy`), Tight and Through ones in the
/// mode measured for them (`contours`, mode 14).
fn keeps_legacy_text(legacy: bool, contours: bool, wrap: Wrap) -> bool {
    (legacy && matches!(wrap, Wrap::TopAndBottom | Wrap::Square)) || (contours && matches!(wrap, Wrap::Tight | Wrap::Through))
}

/// Place an object of a legacy footer set at `r`: placed on the page (`frame`), one reaching past
/// its bottom edge is moved up to end there (the box ends the footer distance above it). Returns
/// how far it reaches above the footer's text, measured where it was set.
fn place_legacy_footer_object(frame: Option<PageFrame>, float: &doc4me_doc::para::Float, r: &mut Rect) -> f32 {
    let reach = legacy_footer_reach_of(float, *r);
    if let Some(frame) = frame {
        let page_bottom = frame.sect.page_h - frame.origin.1;
        if r.bottom() > page_bottom {
            r.y = page_bottom - r.h;
        }
    }
    reach
}

/// Where a top and bottom object at `r` starts and ends for such a header.
/// The distance below it counts (Word: 14.4 pt more for 14.4 pt); the one above neither moves it
/// nor makes the header taller.
fn legacy_reach_of(float: &doc4me_doc::para::Float, r: Rect) -> Option<(f32, f32)> {
    let below = if float.dist_bottom.is_finite() { float.dist_bottom.clamp(0.0, 1584.0) } else { 0.0 };
    let bounds = r;
    (float.wrap == Wrap::TopAndBottom).then_some((bounds.y, bounds.bottom() + below))
}

/// The bottom of the lowest top and bottom object (`reach`) that starts above `text_bottom`, the
/// end of the header's text with the space after its last paragraph (Word counts an object
/// starting in it). Word also counts one starting a little further down (about 25 pt below one
/// line of text), not modelled here. Zero when there is none.
fn legacy_header_reach(text_bottom: f32, reach: &[(f32, f32)]) -> f32 {
    reach.iter().filter(|(top, _)| *top < text_bottom).map(|(_, bottom)| *bottom).fold(0.0, f32::max)
}

/// [`layout_box`] for `blocks[range]` (paths still count from the start of `blocks`); `frames`:
/// paragraphs in a text frame stand at the frame's position, out of the flow.
#[allow(clippy::too_many_arguments)]
fn layout_blocks(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    range: std::ops::Range<usize>,
    width: f32,
    table: Option<&para::CellText>,
    depth: usize,
    frame: Option<PageFrame>,
    frames: bool,
) -> BoxLayout {
    let (mut laid, layers) = layout_blocks_apart(ctx, story, blocks, prefix, range, width, table, depth, frame, frames);
    laid.items = stack_objects(laid.items, layers);
    laid
}

/// [`layout_blocks`] with the box's floating objects left out of its items, for a box that is
/// only a part of the text they are stacked with (a text frame).
#[allow(clippy::too_many_arguments)]
fn layout_blocks_apart(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    range: std::ops::Range<usize>,
    width: f32,
    table: Option<&para::CellText>,
    depth: usize,
    frame: Option<PageFrame>,
    frames: bool,
) -> (BoxLayout, Vec<ObjectLayer>) {
    // Deletions in balloons leave the body's text only: a header, note or text box keeps its own
    // inline (restored for the story around this box when it's done).
    let outer_hide = std::mem::replace(&mut ctx.hide_deleted, ctx.opts.hides_deleted(story));
    let mut items = Vec::new();
    let mut layers = Vec::new();
    // Wrap areas of the box's floating objects.
    let mut excl: Vec<WrapArea> = Vec::new();
    // Areas of the box's floating tables, which other floating tables may have to avoid.
    let mut float_tables: Vec<Rect> = Vec::new();
    let mut page_tables: Vec<Rect> = Vec::new();
    // Where the box's floating objects that text wraps around end (in a table cell).
    let mut objects_bottom = 0.0f32;
    // A header or footer of Word 2010's layout or older: its text keeps its place beside its own
    // floating objects. In a header only a top and bottom object reaching down from the text
    // takes room below; in a footer only one starting above the text takes room above. Contour
    // wraps were measured in mode 14; earlier modes keep the rule they had.
    let mode_14 = ctx.doc.settings.compat_mode == 14;
    let (legacy_header, legacy_footer) =
        if table.is_none() && depth == 0 { (is_legacy_header(ctx, story), is_legacy_footer(ctx, story)) } else { (false, false) };
    let mut legacy_reach: Vec<(f32, f32)> = Vec::new();
    let mut reach_above = 0.0f32;
    // Areas that don't move the box's own text but still keep the body's text clear.
    let mut own_wraps: Vec<WrapArea> = Vec::new();
    let mut y = 0.0f32;
    let mut prev_after = 0.0f32;
    // And its shading, if it has no borders.
    let mut prev_band: Option<Band> = None;
    // Where the last paragraph, whose mark is hidden, ended: the next one goes on from there.
    let mut joint: Option<Joint> = None;
    let outer_joined = ctx.joined;
    // Where the last paragraph's lines ended, for the gap a border box runs through.
    let mut prev_end = 0.0f32;
    let mut prev_style: Option<(String, bool)> = None;
    let mut prev_list = PrevList { is_list: false, after_auto: false };
    // In a table cell: the styles of the paragraphs before and after its text (other cells').
    let cell_edges = ctx.cell_edges.take().filter(|_| table.is_some());
    let (cell_prev, cell_next) = if table.is_some() { ctx.cell_neighbours.take().unwrap_or_default() } else { (None, None) };
    // The paragraphs of a frame placed with its first one are skipped up to here.
    let mut skip_to = range.start;
    let first = range.start;
    for (i, b) in blocks.iter().enumerate().take(range.end).skip(range.start) {
        if i < skip_to {
            continue;
        }
        let mut path = prefix.to_vec();
        path.push(i as u32);
        match &**b {
            Block::Para(p) => {
                if wholly_deleted(ctx.doc, p, ctx.hide_deleted) {
                    continue;
                }
                if frames && let Some(f) = ctx.frame_apart(p, table) {
                    let last = frame_group_end(ctx, blocks, i, &f, table).min(range.end.saturating_sub(1)).max(i);
                    let at = FrameAt { page: frame, col: (0.0, width), y0: y };
                    let (fb, r) = laid_frame(ctx, story, blocks, prefix, (i, last), &f, table, depth, at);
                    // A cell grows to hold it, as it does a floating table.
                    if table.is_some() {
                        float_tables.push(r);
                    }
                    items.extend(moved_items(fb.items, (r.x, r.y)));
                    layers.extend(moved_layers(fb.layers, (r.x, r.y)));
                    excl.extend(frame_wrap_area(r, &f));
                    excl.extend(moved_areas(fb.wraps, (r.x, r.y)));
                    prev_band = None;
                    skip_to = last + 1;
                    continue;
                }
                // A cell's fields show the pages the pass before found for its lines.
                let cell_path = (table.is_some() && story == StoryRef::Body).then_some(path.as_slice());
                // A paragraph after one whose mark is hidden goes on from that one's last line (see
                // `Joint`); one that shows nothing passes the place on.
                let chr = table.map(|t| &t.chr);
                let mark_hidden = ctx.mark_hidden(p, chr);
                let shows_nothing = mark_hidden && ctx.text_hidden(p, chr);
                let came = joint.take().filter(|j| j.next == i);
                joint = came.filter(|_| shows_nothing).map(|j| Joint { next: i + 1, ..j });
                let taken = came.filter(|_| !shows_nothing).and_then(|j| {
                    let rp = ctx.resolved(p);
                    if rp.page_break_before || rp.bidi || (frames && ctx.frame_apart(p, table).is_some()) {
                        return None;
                    }
                    let mut para = p.clone();
                    para.props.space_before = Some(0.0);
                    para.props.space_before_lines = Some(0.0);
                    para.props.space_before_auto = Some(false);
                    ctx.joined = Some(Joining { rev: para.rev, before: 0.0, shares: true });
                    let fit = with_cell_pages(ctx, cell_path, |ctx| j.fit(ctx, &para, width, table));
                    let Some((gap, areas)) = fit else {
                        ctx.joined = outer_joined;
                        return None;
                    };
                    Some(TakenUp { joint: j, para, gap, areas })
                });
                let p = taken.as_ref().map_or(p, |t| &t.para);
                let label = ctx.next_label(p);
                // Each time the paragraph is laid out here its equations count from the same number.
                let eq0 = ctx.eq_count;
                let mut pl = with_cell_pages(ctx, cell_path, |ctx| ctx.para_labelled(p, width, table, &[], label.clone()));
                // It takes no room, not even its spacing: what follows stands as if it weren't
                // there. (A box's last paragraph keeps its line.)
                if shows_nothing && i + 1 < blocks.len() && pl.lines.len() == 1 && ctx.resolved(p).frame.is_none() {
                    collapse_line(&mut pl);
                    push_para(&mut items, story, &path, &pl, (0, 1), (0.0, prev_end), width, BorderBox::default());
                    continue;
                }
                // Word keeps the space between same-style paragraphs in a cell with this
                // compatibility option, except in mode 15.
                let keep_space =
                    table.is_some() && ctx.doc.settings.allow_space_of_same_style_in_table && matches!(ctx.doc.settings.compat_mode, 11 | 12 | 14);
                let ctxl = pl.rp.contextual_spacing && !keep_space;
                // Contextual spacing looks past the cell's edges to the cells beside it in Word:
                // govuk-044's table rows of one "Table text" paragraph per cell (3 pt before and
                // after) are 16.8 pt tall in Word's PDF, not 19.8; each row's first cell keeps its
                // space before (its text is 3 pt lower than the other cells'), the rest don't.
                let across_before = ctxl && i == 0 && cell_prev.as_deref() == Some(pl.rp.style.as_str());
                let mut before = if across_before { 0.0 } else { pl.rp.space_before };
                if matches!(story, StoryRef::Part(id) if ctx.doc.parts.get(&id).is_some_and(|part| part.kind == doc4me_doc::PartKind::Footer))
                    && p.text.trim().is_empty()
                    && i > range.start
                    && matches!(blocks.get(i - 1).map(|b| &**b), Some(Block::Para(previous)) if ctx.resolved(previous).frame.is_some())
                {
                    before *= 0.5;
                }

                // Automatic (HTML) spacing isn't put above a table cell's first paragraph nor below
                // its last, as in a web page's cells: zenodo-021's cells of single 12 pt lines with
                // automatic spacing are rows 33 pt apart in Word's PDF, not 61.
                // (The cell's own first and last blocks: a cell whose hidden end mark is laid out
                // apart, govuk-068, keeps the space after the paragraph before that mark.)
                if table.is_some() && i == 0 && pl.rp.space_before_auto {
                    before = 0.0;
                }
                // Automatic (HTML) spacing isn't put between the items of a list, as in the body.
                let is_item = is_list(&pl.rp);
                if is_item && prev_list.is_list {
                    if prev_list.after_auto {
                        y -= prev_after;
                        prev_after = 0.0;
                    }
                    if pl.rp.space_before_auto {
                        before = 0.0;
                    }
                }
                // Contextual spacing drops each paragraph's own space on the side of a neighbour of
                // its style, as in the body (`place_para`).
                if let Some((style, prev_ctxl)) = &prev_style
                    && *style == pl.rp.style
                {
                    if *prev_ctxl {
                        y -= prev_after;
                        if !ctx.doc.settings.add_para_spacing {
                            before = (before - prev_after.max(0.0)).max(before.min(0.0));
                        }
                        prev_after = 0.0;
                    }
                    if ctxl {
                        before = 0.0;
                    }
                }
                if prev_style.is_some() && !ctx.doc.settings.add_para_spacing {
                    // As in the body (`place_para`): the larger of the space after and the space
                    // before separates two paragraphs, unless the document asks for both (Don't
                    // use HTML paragraph auto spacing). zenodo-091's table cells step two 11 pt
                    // Arial paragraphs with 3 pt before and after 15.72 pt apart in Word's PDF.
                    before = (before - prev_after.max(0.0)).max(before.min(0.0));
                }
                let gap_before = if i == first { before } else { before.max(0.0) };
                y += gap_before;
                if let Some(t) = &taken {
                    y = t.joint.top + t.gap;
                    excl.extend(t.areas.iter().cloned());
                }
                let para_top = taken.as_ref().map_or(y - gap_before.max(0.0), |t| t.joint.top);
                // (A frame's paragraphs are a box of their own: the range's ends close it.)
                let mut bx = block_border_box_in(ctx, blocks, i, &range);
                // Shading goes on over the space between two paragraphs with the same one.
                let band = Band::of(&pl, 0.0, width, cell_edges);
                if let (Some(above), Some(band)) = (prev_band, band)
                    && above.joins(band)
                {
                    bx.joined_prev = true;
                }
                if taken.is_some() {
                    bx.top = 0.0;
                    bx.bottom = 0.0;
                }
                // Floating objects anchored here: place them, then wrap the text around them.
                // One left out of the layout (hidden, or deleted in the final text) takes no room.
                let mut floats = HashMap::new();
                // Of these, the ones placed on the page from a header's or footer's cell.
                let mut pinned: Vec<usize> = Vec::new();
                let left_out = left_out_objects(ctx.doc, p, table.map(|t| &t.chr), ctx.opts.show_hidden, ctx.hide_deleted);
                for (oi, (off, o)) in p.objects_with_offsets().enumerate() {
                    let Some((w, h, float)) = floating(o) else { continue };
                    if left_out(oi) {
                        continue;
                    }
                    if let Some(pin) = ctx.pin.as_ref().filter(|pin| table.is_some() && pin.takes(story, float)) {
                        // No room taken in the cell, whether or not the page is known yet.
                        let page = pin.frame.as_ref().map(|f| (f.sect.clone(), f.margin_area, f.origin, f.number, f.mirror));
                        pinned.push(oi);
                        let page = page.as_ref().map(|(sect, margin_area, origin, number, mirror)| PageFrame {
                            sect,
                            margin_area: *margin_area,
                            origin: *origin,
                            number: *number,
                            mirror: *mirror,
                        });
                        let (w, h) = drawn_size(ctx, page, o, w, h, float, depth);
                        floats.insert(oi, (float_rect(page, (0.0, width), para_top, w, h, float, None), None));
                        continue;
                    }
                    let drop = ctx.float_drops.iter().find(|(dp, doff, _)| *doff == off && *dp == path).map_or(0.0, |(_, _, d)| *d);
                    let (w, h) = drawn_size(ctx, frame, o, w, h, float, depth);
                    // Offsets from the paragraph count from above its space before: zenodo-157's
                    // picture 23.25 pt below a cell's first paragraph (10 pt before) stands 23.25 pt
                    // below the row's top in Word's PDF.
                    let mut r =
                        float_rect(frame, (0.0, width), para_top, w, h, float, ctx.cell_end.filter(|_| table.is_some() && !float.outside_cell));
                    r.y += drop;
                    // One anchored left of its cell moves in to the cell's left edge, as one past
                    // the right edge does (`float_rect`): a letterhead's logo.
                    if let Some((left, _)) = cell_edges.filter(|(l, _)| l.is_finite())
                        && !float.outside_cell
                        && float.h_align.is_none()
                        && matches!(float.h_rel, Anchor::Column | Anchor::Margin)
                        && matches!(float.wrap, Wrap::Square | Wrap::Tight | Wrap::Through | Wrap::TopAndBottom)
                    {
                        r.x = r.x.max(left);
                    }
                    let outline = ctx.wrap_outline(o);
                    let area = drawing_wrap_area(ctx.doc, r, float, outline.as_deref().map(|v| v.as_slice()));
                    // A table cell grows to hold a picture its text wraps around: zenodo-053's
                    // next row starts below such a picture in Word's PDF, not under it.
                    // (Only one placed from the cell's text: one measured from the page or margin
                    // isn't the cell's to hold.)
                    // (One measured from the margin that lands inside the cell grows it too:
                    // govuk-021's logo, Square-wrapped 3.7 pt below the margin in the first row's
                    // cell, makes that row 75 pt tall in Word's PDF.)
                    let in_cell_from_margin = float.v_rel == Anchor::Margin && r.y >= -0.01;
                    if table.is_some() && area.is_some() && (matches!(float.v_rel, Anchor::Paragraph | Anchor::Line) || in_cell_from_margin) {
                        // (Turned, as far down as it is drawn.)
                        objects_bottom = objects_bottom.max(float.spin().bounds(r).bottom());
                    }
                    if keeps_legacy_text(legacy_header, legacy_header && mode_14, float.wrap) {
                        legacy_reach.extend(legacy_reach_of(float, r));
                        own_wraps.extend(area);
                    } else if keeps_legacy_text(legacy_footer, legacy_footer && mode_14, float.wrap) {
                        reach_above = reach_above.max(place_legacy_footer_object(frame, float, &mut r));
                    } else {
                        excl.extend(area);
                    }
                    floats.insert(oi, (r, None));
                }
                let mut rel = rel_exclusions(&excl, 0.0, y + bx.top);
                rel.extend(space_band(&excl, (0.0, y + bx.top), width, y - para_top, pl.row_est));
                if !rel.is_empty() {
                    ctx.eq_count = eq0;
                    pl = with_cell_pages(ctx, cell_path, |ctx| ctx.para_labelled(p, width, table, &rel, label));
                }
                if let Some(t) = &taken {
                    Joint::unfit(&t.areas, &mut excl);
                    if !pl.shares_line() || pl.lines.len() > 1 {
                        bx.bottom = block_border_box_in(ctx, blocks, i, &range).bottom;
                    }
                }
                let lead = pl.lines.first().map_or(0.0, |l| l.top.max(0.0)) + bx.top;
                let pushed = items.len();
                if bx.joined_prev && taken.is_none() {
                    bx.gap = (y + lead - bx.top - prev_end).max(0.0);
                }
                push_para(&mut items, story, &path, &pl, (0, pl.lines.len()), (0.0, y + lead), width, bx);
                shade_to_cell_edges(items.get_mut(pushed..).unwrap_or_default(), &pl, width, cell_edges);
                if mark_hidden && !shows_nothing {
                    joint = Joint::after(&pl, (0, pl.lines.len()), i, (0.0, y + lead), bx.bottom)
                        .map(|j| j.with_previous(taken.as_ref().map(|t| t.joint)));
                }
                // Pictures, shapes and text boxes: drawn, their areas and text boxes' text.
                if !p.objects.is_empty() {
                    let at = ObjFrame { page: frame, col: (0.0, width), para_y: y, table_chr: table.map(|t| &t.chr), body_page: None };
                    let (inline, floating) =
                        place_objects(ctx, story, &path, p, &pl, (0, pl.lines.len()), (0.0, y + lead), &at, (&floats, None), depth);
                    items.extend(inline);
                    for layer in floating {
                        let off = layer.anchor.filter(|(oi, _)| pinned.contains(oi)).map(|(_, off)| off);
                        match (off, ctx.pin.as_mut()) {
                            (Some(off), Some(pin)) => {
                                if pin.frame.is_some() && pin.seen.insert((path.clone(), off)) {
                                    pin.layers.push(layer);
                                }
                            }
                            _ => layers.push(layer),
                        }
                    }
                }
                y += bx.top + pl.height;
                if let Some(t) = &taken {
                    y = y.max(t.joint.bottom);
                    ctx.joined = outer_joined;
                }
                if shows_fill(&pl, items.get(pushed..).unwrap_or_default()) {
                    (prev_end, prev_band) = (y, Band::of(&pl, 0.0, width, cell_edges));
                }
                // (A list item keeps it: zenodo-021's rows ending in one bulleted question are 14 pt
                // taller in Word's PDF than those ending in plain text.)
                let across_after = ctxl && i + 1 == range.end && cell_next.as_deref() == Some(pl.rp.style.as_str());
                // Nor contextual spacing below a cell's last paragraph in the default style (or an
                // undefined one, formatted as Normal): the end-of-cell mark is a Normal paragraph.
                let above_mark =
                    table.is_some() && i + 1 == blocks.len() && ctxl && (pl.rp.style == "Normal" || ctx.doc.styles.get(&pl.rp.style).is_none());
                let auto_end = table.is_some() && i + 1 == blocks.len() && pl.rp.space_after_auto && !is_list(&pl.rp);
                let after = if auto_end || across_after || above_mark { 0.0 } else { pl.rp.space_after };
                y += bx.bottom + after;
                // Keep the actual trailing space: the next paragraph may suppress it when
                // contextual spacing applies. `same` describes this paragraph and its previous
                // sibling, not the paragraph that follows it.
                prev_after = after;
                prev_style = Some((pl.rp.style.clone(), ctxl));
                prev_list = PrevList { is_list: is_item, after_auto: pl.rp.space_after_auto };
            }
            Block::Table(t) => {
                if depth > 8 {
                    continue;
                }
                prev_band = None;
                if t.props.float.is_none()
                    && let Some((style, true)) = &prev_style
                    && table_starts_with_style(ctx, t, style)
                {
                    y -= prev_after;
                }
                let tl = table::layout_table(ctx, story, t, &path, width, depth + 1);
                let (tx, ty) = match t.props.float {
                    // A floating table stands at its own position and takes no room; the text
                    // after it wraps around it.
                    Some(f) => {
                        let legacy = table::float_offset_shift(ctx, t);
                        let (r, area) = box_float_table_rect(frame, width, y, &tl, &f, (legacy, ctx.doc.settings.compat_mode >= 15), &float_tables);
                        // A footer measured for its height has no page yet, so a table placed from
                        // the page isn't beside its text: it makes the footer no taller.
                        let from_page = matches!(f.v_rel, Anchor::Page | Anchor::Margin);
                        if frame.is_some() || !from_page || table.is_some() || !is_footer(ctx, story) {
                            excl.push((area, false, None, WrapText::BothSides, AreaKind::Table));
                            float_tables.push(area);
                        }
                        if frame.is_some() && from_page {
                            page_tables.push(area);
                        }
                        (r.x, r.y)
                    }
                    // A table in the text flow starts below the floating objects in its way,
                    // those that would cover any of its rows too: zenodo-053's route sketch (top
                    // and bottom wrapping), anchored 146.6 pt below the paragraph before the
                    // table, puts the table under it in Word's PDF, not across it.
                    None => {
                        let h: f32 = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
                        (tl.x, below_span(&excl, y, h, tl.x, tl.x + tl.width))
                    }
                };
                let mut row_y = ty;
                for row in &tl.rows {
                    for it in &row.items {
                        let mut it = it.clone();
                        it.translate(tx, row_y);
                        items.push(it);
                    }
                    row_y += row.height;
                }
                if t.props.float.is_none() {
                    y = row_y;
                    prev_after = 0.0;
                    prev_style = None;
                }
            }
        }
    }
    y = y.max(legacy_header_reach(y, &legacy_reach));
    excl.extend(own_wraps);
    let floats_bottom = float_tables.iter().map(|r| r.bottom()).fold(objects_bottom, f32::max);
    ctx.hide_deleted = outer_hide;
    (BoxLayout { items, height: y.max(0.0), reach_above, floats_bottom, wraps: excl, page_tables }, layers)
}

/// A laid-out box: items relative to its top-left, the height of its text flow, and where its
/// floating tables end (a table cell grows to hold them).
struct BoxLayout {
    items: Vec<Placed>,
    height: f32,
    /// How far a legacy footer's top and bottom object set above its text reaches over the box's
    /// top and takes room there. The text stays where `height` puts it.
    reach_above: f32,
    floats_bottom: f32,
    wraps: Vec<WrapArea>,
    /// The areas of its floating tables placed from the page or its margins.
    page_tables: Vec<Rect>,
}

/// What a page's header and footer keep clear of the body's text, in page coordinates.
#[derive(Default)]
struct PageWraps {
    areas: Vec<WrapArea>,
    /// The floating tables among them, which a body table that may not overlap keeps clear of.
    tables: Vec<Rect>,
}

/// Where floating table `tl` goes in a box `width` wide whose next paragraph starts at `y`, and
/// the area text keeps clear of. Positions relative to the page or its margins need the box's
/// `frame`; without one (a table cell) they're relative to the box.
fn box_float_table_rect(
    frame: Option<PageFrame>,
    width: f32,
    y: f32,
    tl: &table::TableLayout,
    f: &TableFloat,
    (legacy, modern): (f32, bool),
    float_tables: &[Rect],
) -> (Rect, Rect) {
    let h = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    // Across, as laid out before an even page is mirrored (see `float_rect`).
    let page_x = |fr: &PageFrame| {
        let (left, _, shift) = fr.sides();
        match f.h_rel {
            Anchor::Page => Some((-shift, fr.sect.page_w)),
            Anchor::Margin => Some((left - shift, fr.sect.text_width())),
            _ => None,
        }
    };
    let page_y = |fr: &PageFrame| match f.v_rel {
        Anchor::Page => Some((0.0, fr.sect.page_h)),
        Anchor::Margin => Some(margin_y(fr)),
        _ => None,
    };
    let h_area = frame.and_then(|fr| page_x(&fr).map(|(a, e)| (a - fr.origin.0, e))).unwrap_or((0.0, width));
    // In a cell an offset from the page or margin has nothing to measure from: the table stands
    // where the text is.
    let (v_area, y_off) = match frame.and_then(|fr| page_y(&fr).map(|(a, e)| (a - fr.origin.1, e))) {
        Some(area) => (area, f.y),
        None if matches!(f.v_rel, Anchor::Page | Anchor::Margin) => ((y, 0.0), 0.0),
        None => ((y, 0.0), f.y),
    };
    // Nor is there an area to align in: the table starts where the text is.
    let v_align = if frame.is_none() && matches!(f.v_rel, Anchor::Page | Anchor::Margin) { None } else { f.v_align };
    let x = align_in(h_area, f.x, w, PageFrame::h_align(frame.as_ref(), f.h_align)) - if f.h_align.is_none() { legacy } else { 0.0 };
    let r = clear_of_float_tables(Rect::new(x, align_in(v_area, y_off, h, v_align), w, h), f, modern, h_area.0 - legacy, float_tables);
    let [dl, dt, dr, db] = f.dist_from_text();
    (r, r.inset(-dl, -dt, -dr, -db))
}

/// The last paragraph of the text frame that paragraph `i` of `blocks` (in frame `f`) starts:
/// Word puts the paragraphs next to each other with the same frame in one, up to a section break.
fn frame_group_end(ctx: &mut Ctx, blocks: &Blocks, i: usize, f: &FrameProps, table: Option<&para::CellText>) -> usize {
    let mut last = i;
    while let Some(Block::Para(p)) = blocks.get(last).map(|b| &**b)
        && p.section.is_none()
        && let Some(Block::Para(q)) = blocks.get(last + 1).map(|b| &**b)
        && ctx.frame_apart(q, table).as_ref() == Some(f)
    {
        last += 1;
    }
    last
}

/// Word emits this zero-size frame marker on ordinary paragraphs in some documents; laying a
/// long run as one floating frame clips everything after its anchor page instead of paginating.
///
/// Nor does a frame with neither a size nor a position (`<w:framePr w:wrap="around"/>`) leave the
/// text: paragraphs in one go on one below the other, with the text after them (WordCraft #10287).
fn is_flow_frame(f: &FrameProps) -> bool {
    if f.v_inline && f.v_rel != Anchor::Paragraph {
        return f.w.is_none() && f.h.is_none() && f.x.abs() < 0.01 && f.h_align.is_none();
    }
    *f == FrameProps { h_rel: Anchor::Column, v_rel: Anchor::Margin, wrap: FrameWrap::Auto, ..FrameProps::default() }
}

/// A text frame's paragraphs laid out from (0, 0), and the frame's width and height.
struct FrameBox {
    items: Vec<Placed>,
    /// Its floating objects, to stack with those of the text around it.
    layers: Vec<ObjectLayer>,
    /// What the text around the frame keeps clear of besides the frame: its floating objects.
    wraps: Vec<WrapArea>,
    w: f32,
    h: f32,
}

/// Where a text frame goes: its box on the page (see [`frame_rect`]), the column's left edge and
/// width and where the paragraph after it starts.
#[derive(Clone, Copy)]
struct FrameAt<'a> {
    page: Option<PageFrame<'a>>,
    col: (f32, f32),
    y0: f32,
}

/// Most times a text frame is laid out again for its own floating objects: one placed from its
/// height (at the bottom of the page, say) moves each time its text does.
const MAX_FRAME_RELAYOUTS: usize = 4;

/// Paragraphs `first..=last` of `blocks`, in text frame `f`, laid out and placed. The frame's own
/// text goes around its floating objects where they stand on the page, so a frame with some is
/// laid out again once its place is known.
#[allow(clippy::too_many_arguments)]
fn laid_frame(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    (first, last): (usize, usize),
    f: &FrameProps,
    table: Option<&para::CellText>,
    depth: usize,
    at: FrameAt,
) -> (FrameBox, Rect) {
    // However often it is laid out, its list items and equations count once.
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let mut fb = frame_box(ctx, story, blocks, prefix, (first, last), f, (at.col.1, false), table, depth, None);
    let place = |fb: &FrameBox| frame_rect(at.page, at.col, at.y0, (fb.w, fb.h), f);
    let mut r = place(&fb);
    let floats =
        (first..=last).any(|i| matches!(blocks.get(i).map(|b| &**b), Some(Block::Para(p)) if p.objects.iter().any(|o| floating(o).is_some())));
    let Some(page) = at.page.filter(|_| floats) else { return (fb, r) };
    let w = fb.w;
    let again = |ctx: &mut Ctx, r: Rect| {
        ctx.counters.clone_from(&counters);
        ctx.eq_count = eq_count;
        let page = PageFrame { origin: (page.origin.0 + r.x, page.origin.1 + r.y), ..page };
        frame_box(ctx, story, blocks, prefix, (first, last), f, (w, true), table, depth, Some(page))
    };
    for _ in 0..MAX_FRAME_RELAYOUTS {
        fb = again(ctx, r);
        let moved = place(&fb);
        let settled = (moved.x - r.x).abs() < 0.01 && (moved.y - r.y).abs() < 0.01;
        r = moved;
        if settled {
            return (fb, r);
        }
    }
    // Still moving, its text going back and forth around a float: it stays where it ended up, as
    // tall as its text is there.
    fb = again(ctx, r);
    r.h = fb.h;
    (fb, r)
}

fn moved_items(items: Vec<Placed>, (dx, dy): (f32, f32)) -> impl Iterator<Item = Placed> {
    items.into_iter().map(move |mut it| {
        it.translate(dx, dy);
        it
    })
}

fn moved_layers(layers: Vec<ObjectLayer>, by: (f32, f32)) -> impl Iterator<Item = ObjectLayer> {
    layers.into_iter().map(move |layer| ObjectLayer { items: moved_items(layer.items, by).collect(), ..layer })
}

fn moved_areas(areas: Vec<WrapArea>, (dx, dy): (f32, f32)) -> impl Iterator<Item = WrapArea> {
    areas.into_iter().map(move |mut a| {
        (a.0.x, a.0.y) = (a.0.x + dx, a.0.y + dy);
        a
    })
}

/// Paragraphs `first..=last` of `blocks`, in text frame `f`, laid out at the frame's width: its
/// own, or (an automatic one) as wide as their widest line, up to `avail` (or `avail` itself:
/// `true`). An exact height keeps the lines that fit. `page` is where the frame stands, once known.
#[allow(clippy::too_many_arguments)]
fn frame_box(
    ctx: &mut Ctx,
    story: StoryRef,
    blocks: &Blocks,
    prefix: &[u32],
    (first, last): (usize, usize),
    f: &FrameProps,
    (avail, exactly): (f32, bool),
    table: Option<&para::CellText>,
    depth: usize,
    page: Option<PageFrame>,
) -> FrameBox {
    let range = first..last + 1;
    let width = f.w.filter(|_| !exactly).unwrap_or(avail).clamp(1.0, 4000.0);
    // Laid out twice for an automatic width: the list numbers count once.
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let (mut b, mut layers) = layout_blocks_apart(ctx, story, blocks, prefix, range.clone(), width, table, depth, page, false);
    let mut w = width;
    if f.w.is_none() && !exactly {
        let need = natural_width(&b.items, width);
        if need + 0.05 < width {
            w = (need + 0.05).max(1.0);
            (ctx.counters, ctx.eq_count) = (counters, eq_count);
            (b, layers) = layout_blocks_apart(ctx, story, blocks, prefix, range, w, table, depth, page, false);
        }
    }
    let exact = f.h.is_some() && f.h_rule == doc4me_doc::props::HeightRule::Exact;
    let h = match f.h {
        Some(h) if exact => h,
        Some(h) => b.height.max(h),
        None => b.height,
    }
    .clamp(1.0, 100_000.0);
    let items = if exact { fit_box(b.items, h) } else { b.items };
    FrameBox { items, layers, wraps: b.wraps, w, h }
}

/// The width the lines in `items` (laid out `width` wide) need: their text and the paragraphs'
/// indents.
fn natural_width(items: &[Placed], width: f32) -> f32 {
    let mut need = 0.0f32;
    for it in items {
        let Placed::Lines { para, l0, l1, .. } = it else { continue };
        let label = para.label.as_ref().map(|lab| (para.label_line(), lab.text_x));
        for (li, l) in para.lines.iter().enumerate().take(*l1).skip(*l0) {
            let (a, b) = if l.vis.is_empty() {
                (l.xs.first().copied().unwrap_or(l.left), l.xs.last().copied().unwrap_or(l.left))
            } else {
                (l.vis.iter().map(|v| v.x).fold(f32::MAX, f32::min), l.vis.iter().map(|v| v.x + v.w).fold(f32::MIN, f32::max))
            };
            let text = if b.is_finite() && a.is_finite() { (b - a).max(0.0) } else { 0.0 };
            // The label's line needs the room up to its text, past the left indent. (After an opening
            // page break the text starts at the left indent, not past the label.)
            let room = label.filter(|(at, _)| *at == li).map_or(0.0, |(_, x)| x);
            let (left, right) = (l.left.max(0.0), (width - l.right).max(0.0));
            let (before, after) = if para.rp.bidi { (right, left) } else { (left, right) };
            let line = if li == 0 { room.max(before) + text } else { (before + text).max(room) };
            need = need.max(line + after);
        }
    }
    need.min(width)
}

/// Where a text frame of `size` goes, in the coordinates of the box `page` places on its page
/// (origin (0, 0) for the body). `col` is the column's left edge and width and `y0` where the
/// paragraph after the frame starts, which a frame placed from the text is measured from. Without
/// `page` (a box measured before it is placed) positions on the page fall back to the text.
fn frame_rect(page: Option<PageFrame>, col: (f32, f32), y0: f32, (w, h): (f32, f32), f: &FrameProps) -> Rect {
    let h_area = match (page, f.h_rel) {
        (Some(p), Anchor::Page) => (-p.origin.0, p.sect.page_w),
        (Some(p), Anchor::Margin) => (p.sect.margin_left + p.sect.gutter - p.origin.0, p.sect.text_width()),
        _ => col,
    };
    let from_text = y0 + if f.v_align.is_none() { f.y } else { 0.0 };
    let y = match (page, f.v_rel) {
        _ if f.v_inline => y0,
        (Some(p), Anchor::Page) => align_in((-p.origin.1, p.sect.page_h), f.y, h, f.v_align),
        (Some(p), Anchor::Margin) => align_in((margin_y(&p).0 - p.origin.1, margin_y(&p).1), f.y, h, f.v_align),
        _ => from_text,
    };
    Rect::new(align_in(h_area, f.x, w, f.h_align), y, w, h)
}

/// What the text around text frame `r` keeps clear of: the frame and its distances from text,
/// beside it (Around) or only above and below it (Not beside); `None`: the text runs under it.
fn frame_wrap_area(r: Rect, f: &FrameProps) -> Option<WrapArea> {
    let area = Rect::new(r.x - f.h_space, r.y - f.v_space, r.w + 2.0 * f.h_space, r.h + 2.0 * f.v_space);
    match f.wrap {
        doc4me_doc::props::FrameWrap::None => None,
        doc4me_doc::props::FrameWrap::NotBeside => Some((area, true, None, WrapText::BothSides, AreaKind::Object)),
        _ => Some((area, false, None, WrapText::BothSides, AreaKind::Object)),
    }
}

/// Text frame paragraphs `first..=last` of the body: laid out at the frame's width and placed at
/// its position, out of the text flow (one placed from the text that would run off the page goes
/// to the next one, with the paragraph after it); the text after it wraps around it, stays above
/// and below it, or runs under it.
fn place_frame(ctx: &mut Ctx, pb: &mut PageBuilder, (first, last): (usize, usize), f: &FrameProps, body_top: f32) {
    let doc = ctx.doc;
    let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
    let laid = |ctx: &mut Ctx, pb: &PageBuilder| {
        let at = FrameAt { page: Some(page_frame(pb, doc.settings.mirror_margins)), col: (pb.col_x(), pb.col_w()), y0: pb.y };
        laid_frame(ctx, StoryRef::Body, &doc.body, &[], (first, last), f, None, 0, at)
    };
    let (mut fb, mut r) = laid(ctx, pb);
    if f.v_rel == Anchor::Paragraph && r.bottom() > pb.bottom + 0.01 && !pb.at_top() {
        pb.advance(first, body_top);
        (ctx.counters, ctx.eq_count) = (counters, eq_count);
        (fb, r) = laid(ctx, pb);
    }
    // The footnotes of its lines go to the foot of its page.
    let mut new_notes = Vec::new();
    for it in &fb.items {
        let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } = it else { continue };
        let Some(p) = path.0.first().and_then(|b| doc.body.get(*b as usize)).and_then(|b| b.as_para()) else { continue };
        let notes = para_notes(doc, p, para);
        for l in para.lines.get(*l0..*l1).unwrap_or_default() {
            let on_line = notes_on_line(ctx, pb, l, &notes, &new_notes);
            new_notes.extend(on_line);
        }
    }
    add_notes(pb, new_notes);
    let by = (r.x, r.y);
    if let Some(pg) = pb.page() {
        pg.items.extend(moved_items(fb.items, by));
    }
    // (Its objects in front are drawn over the page's text laid out later, as the text's own are.)
    if let Some(layers) = pb.layers.last_mut() {
        layers.extend(moved_layers(fb.layers, by));
    }
    let areas: Vec<WrapArea> = frame_wrap_area(r, f).into_iter().chain(moved_areas(fb.wraps, by)).collect();
    pb.framed.extend(areas.iter().map(|a| a.0));
    pb.excl.extend(areas);
}

/// The footnotes referenced on line `l` of a body paragraph (`notes`: its references, see
/// [`para_notes`]), laid out for the foot of the page, but those there already or in `placed`.
fn notes_on_line(ctx: &mut Ctx, pb: &PageBuilder, l: &para::Line, notes: &[(usize, u32)], placed: &[NoteBox]) -> Vec<NoteBox> {
    let mut found: Vec<NoteBox> = Vec::new();
    if pb.web {
        return found;
    }
    for (ci, id) in notes {
        if *ci >= l.c0
            && *ci < l.c1
            && !pb.notes.iter().chain(placed).any(|x| x.id == *id)
            && let Some(part) = ctx.doc.parts.get(id).filter(|p| p.kind == doc4me_doc::PartKind::Footnote)
        {
            let blocks = part.blocks.clone();
            let BoxLayout { items, height: h, .. } = layout_box(ctx, StoryRef::Part(*id), &blocks, &[], pb.sect.text_width(), None, 0, None);
            found.push(NoteBox::new(*id, items, h, !ctx.doc.settings.add_para_spacing));
        }
    }
    found
}

/// Put `notes` at the foot of the page, which raises the bottom of its columns.
fn add_notes(pb: &mut PageBuilder, notes: Vec<NoteBox>) {
    let before = pb.notes_h();
    pb.notes.extend(notes);
    if pb.balance.is_some() {
        // Balanced columns end where the balance puts them unless the notes reach higher.
        pb.cap_columns();
    } else {
        // Relative, so a bottom moved down for notes continuing on the next page stays put.
        pb.bottom -= pb.notes_h() - before;
    }
}

/// The text frame body paragraph `p` (block `block`) stands in, out of the text. One Word leaves
/// in the text has none here (see [`is_flow_frame`]), nor does any in Read Mode, whose pages are
/// as wide as the window: a place on the printed page means nothing there (WordCraft #8533).
/// The empty mark ending a continuous section takes no room, framed or not.
fn body_frame(ctx: &mut Ctx, p: &Paragraph, block: usize) -> Option<FrameProps> {
    if ctx.opts.view == ViewMode::Read {
        return None;
    }
    let f = ctx.resolved(p).frame.filter(|f| !is_flow_frame(f))?;
    (!collapsed_section_mark(ctx, p, block)).then_some(f)
}

/// How far across the page the text of a paragraph formatted `rp` can reach in the column
/// `col` (left, width): past its edges with negative indents.
fn text_reach(rp: &doc4me_doc::resolve::ResolvedPara, (x, w): (f32, f32)) -> (f32, f32) {
    let (start, end) = (rp.indent_left.min(rp.indent_left + rp.indent_first).min(0.0), rp.indent_right.min(0.0));
    let (left, right) = if rp.bidi { (end, start) } else { (start, end) };
    (x + left, x + w - right)
}

/// Whether a body paragraph has a footnote or endnote reference (or a text box holding one),
/// which only the text flow places at the foot of its page.
fn has_notes(doc: &Document, p: &Paragraph) -> bool {
    p.objects.iter().any(|o| matches!(o, InlineObject::NoteRef { .. }) || o.text_boxes().into_iter().any(|id| !doc.notes_in_text_box(id).is_empty()))
}

/// Floating table `f` at `r`, moved below the floating tables in its way when it may not
/// overlap them. In Word 2013+ layout one placed by an offset keeps its distance from the text's
/// left edge (`text_left`).
fn clear_of_float_tables(mut r: Rect, f: &TableFloat, modern: bool, text_left: f32, others: &[Rect]) -> Rect {
    let [dl, dt, dr, db] = f.dist_from_text();
    let keeps_text_distance = modern && f.h_align.is_none() && f.x >= 0.0 && matches!(f.h_rel, Anchor::Margin | Anchor::Column);
    for _ in 0..64 {
        let area = r.inset(-dl, -dt, -dr, -db);
        let Some(below) = others.iter().filter(|o| !f.overlap && o.intersects(&area)).map(|o| o.bottom()).reduce(f32::max) else { break };
        r.y = below + dt;
        if keeps_text_distance {
            r.x = r.x.max(text_left + dl);
        }
    }
    r
}

/// Keep what fits in a box `height` tall (items relative to its top): lines that don't fit are
/// dropped (whole lines; a line that only partly fits too) and so is anything starting below.
/// The first line always stays, so even a tiny box shows the start of its text.
fn fit_box(items: Vec<Placed>, height: f32) -> Vec<Placed> {
    let limit = height + 0.5;
    let mut out = Vec::with_capacity(items.len());
    let mut kept_line = false;
    for it in items {
        if let Some(r) = it.turned_bounds() {
            // Turned text (in a table cell) stays whole.
            if r.y < limit {
                out.push(it);
            }
            continue;
        }
        match it {
            Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
                let Some(first) = para.lines.get(l0) else { continue };
                let mut end = l0;
                for k in l0..l1 {
                    let Some(l) = para.lines.get(k) else { break };
                    if y + (l.top - first.top) + l.height > limit && kept_line {
                        break;
                    }
                    end = k + 1;
                    kept_line = true;
                }
                if end > l0 {
                    out.push(Placed::Lines { story, path, para, l0, l1: end, x, y, turn });
                }
            }
            Placed::Fill { rect, color } if rect.y < limit => {
                out.push(Placed::Fill { rect: Rect::new(rect.x, rect.y, rect.w, rect.h.min(limit - rect.y)), color });
            }
            Placed::Rule { x0, y0, x1, y1, border } if y0.min(y1) < limit => {
                out.push(Placed::Rule { x0, y0: y0.min(limit), x1, y1: y1.min(limit), border });
            }
            Placed::Image { rect, .. }
            | Placed::Shape { rect, .. }
            | Placed::Graphic { rect, .. }
            | Placed::Clip { rect, .. }
            | Placed::Cell { rect, .. }
            | Placed::Object { rect, .. }
                if rect.y < limit =>
            {
                out.push(it);
            }
            _ => {}
        }
    }
    out
}

/// The room Word keeps for a paragraph's borders, points. Paragraphs in a row with the same
/// borders and indents make one box: the top border goes above the first of them, the bottom
/// border below the last, and the between border (if any) between each two.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct BorderBox {
    /// Above the first line: the top border's width and its distance from the text (the between
    /// border's, inside a box).
    top: f32,
    /// Below the last line: the bottom border's (nothing inside a box).
    bottom: f32,
    /// The paragraph before / after is in the same box.
    joined_prev: bool,
    joined_next: bool,
    /// The space between the paragraph before (in the same box) and this one's top band, which
    /// the box's sides and shading run through.
    gap: f32,
    /// The part of `top` that is the bottom border's distance from the text, kept above a between
    /// border (see [`border_box`]); not at the top of a page, where the box starts again.
    extra: f32,
}

/// A border's width plus its distance from the text, points (nothing for no border).
fn border_band(b: Option<Border>) -> f32 {
    b.filter(Border::is_visible).map_or(0.0, |b| b.width.clamp(0.0, 12.0) + b.space.clamp(0.0, 31.0))
}

/// Whether paragraphs `a` and `b` (in this order) share one border box.
fn same_border_box(a: &doc4me_doc::resolve::ResolvedPara, b: &doc4me_doc::resolve::ResolvedPara) -> bool {
    a.borders.is_some_and(|x| [x.top, x.bottom, x.left, x.right, x.between].iter().any(|e| e.is_some_and(|e| e.is_visible())))
        && a.borders == b.borders
        && a.indent_left == b.indent_left
        && a.indent_right == b.indent_right
        // A text frame is a box of its own.
        && a.frame == b.frame
}

/// The border box of a paragraph with formatting `rp` between `prev` and `next` (the resolved
/// formatting of the paragraphs around it, when they are paragraphs).
fn border_box(
    rp: &doc4me_doc::resolve::ResolvedPara,
    prev: Option<&doc4me_doc::resolve::ResolvedPara>,
    next: Option<&doc4me_doc::resolve::ResolvedPara>,
) -> BorderBox {
    let Some(b) = rp.borders else { return BorderBox::default() };
    let joined_prev = prev.is_some_and(|p| same_border_box(p, rp));
    let joined_next = next.is_some_and(|n| same_border_box(rp, n));
    // Between two paragraphs of a box, Word keeps the bottom border's distance from the text above
    // the between border, besides the between border and its own distance: zenodo-011's
    // references (bottom and between borders 0.5 pt, 1 pt from the text) step 2.4 pt more across
    // each border than within a paragraph in Word's PDF, not 1.5 (as zenodo-065 and -119).
    let extra = if joined_prev && b.between.is_some_and(|x| x.is_visible()) {
        b.bottom.filter(Border::is_visible).map_or(0.0, |x| x.space.clamp(0.0, 31.0))
    } else {
        0.0
    };
    BorderBox {
        top: if joined_prev { border_band(b.between) + extra } else { border_band(b.top) },
        bottom: if joined_next { 0.0 } else { border_band(b.bottom) },
        joined_prev,
        joined_next,
        gap: 0.0,
        extra,
    }
}

/// Paragraph lines plus their shading and borders. `y` is the top of the first line; the border
/// box's bands are above and below the lines.
#[allow(clippy::too_many_arguments)]
fn push_para(
    items: &mut Vec<Placed>,
    story: StoryRef,
    path: &[u32],
    pl: &Arc<ParaLayout>,
    (l0, l1): (usize, usize),
    (x, y): (f32, f32),
    width: f32,
    bx: BorderBox,
) {
    let (Some(first), Some(last)) = (pl.lines.get(l0), l1.checked_sub(1).and_then(|k| pl.lines.get(k))) else {
        return;
    };
    let lines = Placed::Lines { story, path: Path(path.to_vec()), para: pl.clone(), l0, l1, x, y, turn: TextDirection::Horizontal };
    // The line a paragraph shares with the one before, whose mark is hidden, shows that one's
    // shading and borders: this one's start on its own next line, open at the top.
    let shared = l0 == 0 && pl.shares_line();
    if shared && l1 < 2 {
        items.push(lines);
        return;
    }
    let own = if shared { pl.lines.get(1).unwrap_or(first) } else { first };
    let y = y + own.top - first.top;
    let first = own;
    let h = last.top + last.height - first.top;
    let (left, right) = text_sides(pl, x, width);
    let (first_piece, last_piece) = (l0 == 0 && !shared, l1 >= pl.lines.len());
    // The box's top and bottom edges around this piece: past the bands where the box starts or
    // ends, and on through the space above where it goes on from the paragraph before.
    let top_edge = if bx.joined_prev { None } else { pl.rp.borders.and_then(|b| b.top) };
    let edge = |e: Option<Border>| e.filter(Border::is_visible).map_or(0.0, |e| e.space.clamp(0.0, 31.0));
    let (ty, by) = match &pl.rp.borders {
        Some(_) => (
            if !first_piece {
                y
            } else if bx.joined_prev {
                y - bx.top - bx.gap
            } else {
                y - edge(top_edge)
            },
            if last_piece && !bx.joined_next { y + h + edge(pl.rp.borders.and_then(|b| b.bottom)) } else { y + h },
        ),
        // Shading alone reaches up to the same one above it.
        None => (if first_piece && bx.joined_prev { y - bx.gap } else { y }, y + h),
    };
    // All the lines lie beyond their distance from the text: the side lines' outer edges.
    let sides = pl.rp.borders.unwrap_or_default();
    let (lx, rx) = (left - border_band(sides.left), right + border_band(sides.right));
    if let Some(c) = pl.rp.shading {
        let pad = pl.rp.borders.as_ref().map(|b| b.left.map(|l| l.space).unwrap_or(4.0)).unwrap_or(0.0);
        let (sl, sr) = (lx.min(left - pad), rx.max(right + pad));
        // Out to the top and bottom lines' outer edges, so nothing shows between them.
        let out = |e: Option<Border>, on: bool| e.filter(|e| on && e.is_visible()).map_or(0.0, |e| e.width.clamp(0.0, 12.0));
        let (st, sb) = (ty - out(sides.top, first_piece && !bx.joined_prev), by + out(sides.bottom, last_piece && !bx.joined_next));
        items.push(Placed::Fill { rect: Rect::new(sl, st, sr - sl, sb - st), color: c });
    }
    items.push(lines);
    if let Some(b) = &pl.rp.borders {
        // A rule is drawn on its middle: half its width further out than its distance.
        let half = |o: Option<Border>| o.filter(Border::is_visible).map_or(0.0, |t| t.width.clamp(0.0, 12.0) / 2.0);
        let mid = |e: Border| e.space.clamp(0.0, 31.0) + e.width.clamp(0.0, 12.0) / 2.0;
        let (cl, cr) = (lx + half(b.left), rx - half(b.right));
        if let Some(t) = b.between.filter(|t| first_piece && bx.joined_prev && t.is_visible()) {
            let ry = y - mid(t);
            items.push(Placed::Rule { x0: lx, y0: ry, x1: rx, y1: ry, border: t });
        }
        let tb = b.top.filter(|t| first_piece && !bx.joined_prev && t.is_visible());
        let bb = b.bottom.filter(|t| last_piece && !bx.joined_next && t.is_visible());
        let (y0, y1) = (tb.map_or(ty, |t| y - mid(t)), bb.map_or(by, |t| y + h + mid(t)));
        box_rules(items, (cl, y0, cr, y1), [tb, bb, b.left, b.right], [shared || (bx.joined_prev && first_piece), bx.joined_next && last_piece]);
    }
}

/// The visible lines of a border box with corners `(x0, y0)` and `(x1, y1)` (`[top, bottom, left,
/// right]`), ending square as Word draws them: a top or bottom line runs on over half the side
/// line it meets, or half its own width where there is none, so single-line boxes close at the
/// corners; a side line runs on to the outer edge of the top or bottom line it meets, or by half
/// its own width where there is none, unless the box goes on there (`joined`: at the top, at the
/// bottom).
fn box_rules(items: &mut Vec<Placed>, (x0, y0, x1, y1): (f32, f32, f32, f32), sides: [Option<Border>; 4], joined: [bool; 2]) {
    let [top, bottom, left, right] = sides.map(|b| b.filter(Border::is_visible));
    let half = |t: &Border| display::rule_width(t).clamp(0.0, 12.0) / 2.0;
    for (t, y) in [(top, y0), (bottom, y1)] {
        if let Some(t) = t {
            let over = |side: Option<Border>| half(&side.unwrap_or(t));
            items.push(Placed::Rule { x0: x0 - over(left), y0: y, x1: x1 + over(right), y1: y, border: t });
        }
    }
    for (t, x) in [(left, x0), (right, x1)] {
        if let Some(t) = t {
            let end = |o: Option<Border>, joined: bool| if joined { 0.0 } else { half(&o.unwrap_or(t)) };
            items.push(Placed::Rule { x0: x, y0: y0 - end(top, joined[0]), x1: x, y1: y1 + end(bottom, joined[1]), border: t });
        }
    }
}

/// In a cell (`edges`: its left and right edges from the text column's left), shading that
/// reaches the text column's edge runs on over the cell margin to the cell's edge, so the cell's
/// own fill doesn't show beside it (Word). A side with a border keeps its shading inside the
/// border. Other fills are left alone.
fn shade_to_cell_edges(items: &mut [Placed], pl: &ParaLayout, width: f32, edges: Option<(f32, f32)>) {
    let (Some((left, right)), Some(shade)) = (edges, pl.rp.shading) else { return };
    let b = pl.rp.borders.unwrap_or_default();
    let open = |b: Option<Border>| b.is_none_or(|b| !b.is_visible());
    for it in items {
        let Placed::Fill { rect, color } = it else { continue };
        if *color != shade {
            continue;
        }
        let l = if open(b.left) && rect.x <= 0.01 { rect.x.min(left) } else { rect.x };
        let r = if open(b.right) && rect.right() >= width - 0.01 { rect.right().max(right) } else { rect.right() };
        *rect = Rect::new(l, rect.y, r - l, rect.h);
    }
}

/// Neighbouring paragraphs with the same shading are one band, as Word draws them: a
/// paragraph's shading ([`push_para`]: a fill just before its lines, in their shading colour)
/// that starts where the one above it ends, with the same colour and sides, is joined to that one,
/// which reaches down over it. Drawn as two, their anti-aliased edges would meet part way across a
/// pixel row and leave a faint line. Only lines and border rules may come between the two; the
/// items of a clip are joined among themselves.
fn join_shading(items: &mut Vec<Placed>) {
    let near = |a: f32, b: f32| (a - b).abs() < 0.01;
    // The paragraph shading that the next one may join.
    let mut open: Option<usize> = None;
    let mut gone = vec![false; items.len()];
    for k in 0..items.len() {
        let shading = match (items.get(k), items.get(k + 1)) {
            (Some(Placed::Fill { rect, color }), Some(Placed::Lines { para, .. })) if para.rp.shading == Some(*color) => Some((*rect, *color)),
            _ => None,
        };
        if let Some((rect, color)) = shading {
            if let Some(Placed::Fill { rect: above, color: c }) = open.and_then(|o| items.get_mut(o))
                && *c == color
                && near(above.x, rect.x)
                && near(above.w, rect.w)
                && near(above.bottom(), rect.y)
            {
                *above = Rect::new(above.x, above.y, above.w, rect.bottom() - above.y);
                if let Some(g) = gone.get_mut(k) {
                    *g = true;
                }
            } else {
                open = Some(k);
            }
            continue;
        }
        match items.get_mut(k) {
            Some(Placed::Lines { .. } | Placed::Rule { .. }) => {}
            Some(Placed::Clip { items: inner, .. }) => {
                join_shading(inner);
                open = None;
            }
            _ => open = None,
        }
    }
    if gone.contains(&true) {
        let mut gone = gone.iter();
        items.retain(|_| !gone.next().copied().unwrap_or(false));
    }
}

/// The lines between a section's columns on one page: where the columns start there, the lines'
/// x, and the section's first block on the page.
#[derive(Clone)]
struct ColumnLines {
    page: usize,
    top: f32,
    xs: Vec<f32>,
    first_block: usize,
}

#[derive(Clone)]
struct PageBuilder<'a> {
    pages: Vec<Page>,
    sect: &'a SectionProps,
    sect_idx: usize,
    col: usize,
    cols: Vec<(f32, f32)>,
    y: f32,
    top: f32,
    bottom: f32,
    number: u32,
    web: bool,
    /// Footnotes waiting for the bottom of the current page (first the rest of notes continued
    /// from the page before).
    notes: Vec<NoteBox>,
    /// The parts of footnotes that didn't fit on their page, continued on the next one.
    carry: Vec<NoteBox>,
    /// Page bottom before footnotes took space.
    orig_bottom: f32,
    /// The previous paragraph: (style, contextual spacing, space after) for contextual spacing.
    /// The paragraph placed last: its style, whether it has contextual spacing, its space after,
    /// and whether it is a list item with automatic space after.
    prev: Option<(String, bool, f32, PrevList)>,
    /// The column top is where a continuous section break started new columns below text on
    /// the page: the paragraph there still collapses its space before with the space after of
    /// the paragraph before the break (zenodo-125: 14 pt between them in Word's PDF, not 28).
    continuous_top: bool,
    /// The paragraph above that top ends the tallest column there, so contextual spacing can
    /// take its space after away and bring the section up.
    prev_at_top: bool,
    /// The page was started by a page break that ended the paragraph before (its mark stayed on
    /// the page before): the next paragraph at the top of this page drops its space before.
    after_break: bool,
    /// That page was started by a section break: the paragraph at its top keeps what its space
    /// before has over the space after of the paragraph that ended the section.
    after_section: bool,
    /// Where the run of paragraphs that keep with the next, ending at the last one placed, starts:
    /// (page index, y). On a later page it continues from that page's top.
    keep_chain: Option<(usize, f32)>,
    /// Where the last paragraph's lines ended, for shading that goes on over the space below it.
    para_end: Option<ParaEnd>,
    /// Wrap areas of floating objects on this page (see [`wrap_area`]).
    excl: Vec<WrapArea>,
    /// The wrap areas pages start with, how many of `excl` this page did, and whether this pass
    /// is the last to add any ([`settle_early`]).
    early: &'a EarlyFloats,
    seeded: usize,
    settle: bool,
    /// Wrap areas of the floating tables on this page, which others may not overlap.
    float_tables: Vec<Rect>,
    /// The lines between the columns of the section's text on its page, drawn when the text
    /// there is laid out ([`PageBuilder::close_column_lines`]).
    column_lines: Option<ColumnLines>,
    /// Line numbering counter.
    line_no: u32,
    /// Index of the first body item of the current page (vertical alignment shifts from here).
    page_items_start: usize,
    /// The current page was given its section's vertical alignment when the section ended.
    valign_done: bool,
    /// Where each top-level block starts on the current page: its body items and drawing layers
    /// before the block. Justified vertical alignment opens its gaps there.
    block_marks: Vec<(usize, usize)>,
    /// The document's own footnote separators, laid out for the section's text width.
    seps: NoteSeps,
    /// Floating drawings kept together with their text and hit areas until their page is done.
    /// A snapshot truncates the layers added since it, just as it truncates body items.
    layers: Vec<Vec<ObjectLayer>>,
    /// The bottom of the tallest column on the current page before the current one.
    max_y: f32,
    /// The bottom of the lowest line or table row placed on the current page (without the space
    /// after it).
    content_bottom: f32,
    /// Balancing columns: (page index, column height) — that page's columns end `height` below
    /// the top of the section on it.
    balance: Option<(usize, f32)>,
    /// Laid out without the strict widow and orphan rules of balanced columns (they can push text
    /// past even the full column on a page whose columns are only a couple of lines high).
    relaxed: bool,
    /// The page with the last explicit column break.
    col_break_page: Option<usize>,
    /// The section's footnotes go right below its text, not at the page bottom ...
    sect_beneath: bool,
    /// ... and so do the current page's (set as the page starts).
    beneath: bool,
    /// Top of the footer of the pages being started: a footer reaching above the bottom margin
    /// pushes the body up (`f32::MAX`: no footer).
    foot_top: f32,
    /// The text frame placed last: its first and last paragraphs.
    frame_group: Option<(usize, usize)>,
    /// The areas of the page's text frames, and of the floating objects in them, that text keeps
    /// clear of: a page they reach into isn't an empty one (see [`Self::framed_here`]).
    framed: Vec<Rect>,
    /// The empty mark closing a section, kept on the current page without room for it: the
    /// footnotes stand as if it weren't there.
    mark_over: Option<usize>,
    /// Where the paragraph placed last ended, when its mark is hidden.
    joint: Option<Joint>,
}

/// The top of the highest and the bottom of the lowest body text line or table cell among
/// `items` of top-level blocks from `first_block` on (the space before and after paragraphs left
/// out), `None` when there are none. Lines in table cells count by their cell's box, which clips
/// what overflows an exact row height. Items are picked by the block they belong to, not by their
/// order (objects behind the text go first) or place (a floating table of an earlier section can
/// sit lower).
fn text_extent(items: &[Placed], first_block: usize) -> Option<(f32, f32)> {
    let ours = |path: &doc4me_doc::Path| path.0.first().is_some_and(|b| *b as usize >= first_block);
    items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Body, path, y, para, l0, l1, .. } if path.depth() == 0 && ours(path) => {
                Some((*y, item_bottom(*y, para, *l0, *l1)?))
            }
            Placed::Cell { story: StoryRef::Body, table, rect, .. } if ours(table) => Some((rect.y, rect.bottom())),
            _ => None,
        })
        .filter(|(t, b)| t.is_finite() && b.is_finite())
        .reduce(|(t0, b0), (t1, b1)| (t0.min(t1), b0.max(b1)))
}

/// Gap above the footnote separator and its length.
const NOTE_SEP: f32 = 12.0;
/// Length of the default (short) note separator line.
pub(crate) const NOTE_SEP_W: f32 = 144.0;
/// The story of text drawn on a page that belongs to no story of the document (line numbers,
/// note separators and continuation notices): not hit by clicks.
pub const DECOR_STORY: StoryRef = StoryRef::Part(u32::MAX);

/// A note separator or continuation notice laid out from y = 0 (its items and height).
type SepBox = (Vec<Placed>, f32);

/// The document's own footnote or endnote separators and continuation notice, laid out (`None`:
/// the defaults).
#[derive(Clone, Default)]
struct NoteSeps {
    sep: Option<SepBox>,
    cont: Option<SepBox>,
    notice: Option<SepBox>,
    /// Room kept below every page's notes for the continuation notice: before Word 2013 layout
    /// (compatibility mode 15) Word leaves it whether or not a note continues. govuk-059 (mode
    /// 14, an empty 12 pt Arial notice) ends each page's notes 13.7 pt above the bottom margin in
    /// Word's PDF; govuk-037 and zenodo-097, the same notice in mode 15, end them at the margin.
    reserve: f32,
}

impl NoteSeps {
    /// Lay out `seps` `width` wide.
    fn new(ctx: &mut Ctx, seps: &doc4me_doc::NoteSeparators, width: f32) -> NoteSeps {
        let legacy = ctx.doc.settings.compat_mode < 15;
        let mut lay = |blocks: &Option<Blocks>| blocks.as_ref().map(|b| sep_box(ctx, b, width));
        let notice = lay(&seps.continuation_notice);
        let reserve = if legacy { notice.as_ref().map_or(0.0, |s| s.1.clamp(0.0, 200.0)) } else { 0.0 };
        NoteSeps { sep: lay(&seps.separator), cont: lay(&seps.continuation_separator), notice, reserve }
    }
    /// Height of the separator above a page's notes (`cont`: the continuation separator, when the
    /// first is continued from the page before).
    fn sep_h(&self, cont: bool) -> f32 {
        let own = if cont { &self.cont } else { &self.sep };
        own.as_ref().map_or(NOTE_SEP, |s| s.1) + self.reserve
    }
    /// Height of the notice below a note that continues on the next page.
    fn notice_h(&self) -> f32 {
        self.notice.as_ref().map_or(0.0, |s| s.1)
    }
}

/// A note separator or continuation notice story (`blocks`) laid out `width` wide.
fn sep_box(ctx: &mut Ctx, blocks: &Blocks, width: f32) -> SepBox {
    let bl = layout_box(ctx, DECOR_STORY, blocks, &[], width, None, 0, None);
    let mut items = bl.items;
    items.extend(separator_rules(blocks, &items));
    (items, bl.height)
}

/// The lines drawn by the note separators (see [`InlineObject::note_separator`]) in a separator
/// story's laid-out `items` (`blocks` its paragraphs): across each one's place in its line, half
/// way down the line.
fn separator_rules(blocks: &Blocks, items: &[Placed]) -> Vec<Placed> {
    let mut rules = Vec::new();
    for it in items {
        let Placed::Lines { para, path, l0, l1, x, y, turn: TextDirection::Horizontal, .. } = it else { continue };
        let [i] = path.0.as_slice() else { continue };
        let Some(Block::Para(p)) = blocks.get(*i as usize).map(|b| &**b) else { continue };
        let Some(first) = para.lines.get(*l0) else { continue };
        for line in para.lines.get(*l0..*l1).unwrap_or(&[]) {
            for k in line.c0..line.c1 {
                let Some(para::ClKind::Object(oi)) = para.clusters.get(k).map(|c| c.kind) else { continue };
                if p.objects.get(oi).and_then(InlineObject::as_note_separator).is_none() {
                    continue;
                }
                let (Some(a), Some(b)) = (line.cl_left(k), line.cl_right(k)) else { continue };
                let ry = y + line.top - first.top + line.height / 2.0;
                rules.push(Placed::Rule { x0: x + a.min(b), y0: ry, x1: x + a.max(b), y1: ry, border: Border::single(0.5) });
            }
        }
    }
    rules
}
/// The most pages added after the body for footnotes still continuing.
const MAX_NOTE_PAGES: usize = 10_000;

/// A footnote waiting for the bottom of a page: its items laid out from y = 0, and its height.
#[derive(Clone)]
struct NoteBox {
    id: u32,
    items: Vec<Placed>,
    h: f32,
    before: f32,
    after: f32,
    /// The rest of a note that didn't fit on an earlier page (drawn below the continuation
    /// separator).
    cont: bool,
}

/// The vertical extent of an item laid out in a horizontal frame.
fn v_span(it: &Placed) -> (f32, f32) {
    if let Some(r) = it.turned_bounds() {
        return (r.y, r.y + r.h);
    }
    match it {
        Placed::Lines { para, l0, l1, y, .. } => (*y, item_bottom(*y, para, *l0, *l1).unwrap_or(*y)),
        Placed::Fill { rect, .. }
        | Placed::Image { rect, .. }
        | Placed::Shape { rect, .. }
        | Placed::Graphic { rect, .. }
        | Placed::Clip { rect, .. }
        | Placed::Cell { rect, .. }
        | Placed::Object { rect, .. } => (rect.y, rect.y + rect.h),
        Placed::Rule { y0, y1, .. } => (y0.min(*y1), y0.max(*y1)),
    }
}

impl NoteBox {
    fn new(id: u32, items: Vec<Placed>, h: f32, collapse_spacing: bool) -> Self {
        let mut edges = items.iter().filter_map(|item| match item {
            Placed::Lines { path, para, .. } if path.0.len() == 1 => Some((item, &para.rp)),
            _ => None,
        });
        let mut before = 0.0;
        let mut after = 0.0;
        if collapse_spacing && let Some((first, first_props)) = edges.next() {
            let (last, last_props) = edges.next_back().unwrap_or((first, first_props));
            before = v_span(first).0.clamp(0.0, first_props.space_before.max(0.0));
            after = (h - v_span(last).1).clamp(0.0, last_props.space_after.max(0.0));
        }
        Self { id, items, h, before, after, cont: false }
    }

    /// Lines of the note's own paragraphs, which may be split between pages (not those of its
    /// tables or text boxes).
    fn splittable(&self, it: &Placed) -> bool {
        matches!(it, Placed::Lines { story: StoryRef::Part(s), path, turn: TextDirection::Horizontal, .. } if *s == self.id && path.0.len() == 1)
    }

    /// Where the note may be split, ascending: the bottoms of its lines that have more lines
    /// below them and don't cut through a picture, table or other unsplittable item.
    fn cuts(&self, footnote: bool) -> Vec<f32> {
        let blocked: Vec<(f32, f32)> =
            self.items.iter().filter(|it| !self.splittable(it) && !matches!(it, Placed::Fill { .. } | Placed::Rule { .. })).map(v_span).collect();
        let mut last_top = f32::MIN;
        let mut cuts = Vec::new();
        for it in &self.items {
            let Placed::Lines { para, l0, l1, y, .. } = it else { continue };
            if !self.splittable(it) {
                continue;
            }
            let Some(first) = para.lines.get(*l0) else { continue };
            // Widow and orphan control holds in notes too: a note paragraph that keeps it doesn't
            // leave a single line on either side of the page end. govuk-059's three-line footnote
            // 3 goes to the next page whole in Word's PDF, with the line holding its reference,
            // rather than leaving its first line under the others.
            let lines = para.lines.get(*l0..*l1).unwrap_or(&[]);
            let n = lines.len();
            let whole = *l0 == 0 && *l1 >= para.lines.len();
            for (i, l) in lines.iter().enumerate() {
                last_top = last_top.max(y + l.top - first.top);
                let (here, there) = (i + 1, n - i - 1);
                // A continued footnote can start with a single line at its callout, but
                // Word takes two lines to the next page when a longer note is split.
                if whole && there > 0 && ((para.rp.widow_control && here < 2) || ((para.rp.widow_control || footnote) && there < 2)) {
                    continue;
                }
                cuts.push(y + l.top - first.top + l.height);
            }
        }
        cuts.retain(|&b| b > 0.01 && b <= last_top + 0.01 && !blocked.iter().any(|&(t, e)| t < b - 0.01 && e > b + 0.01));
        cuts.sort_by(f32::total_cmp);
        cuts.dedup_by(|a, b| (*a - *b).abs() < 0.01);
        cuts
    }

    /// The least of the note that must stay with its reference: its first line (all of it if it
    /// can't be split).
    fn first_piece(&self) -> f32 {
        self.cuts(true).first().copied().unwrap_or(self.h).min(self.h)
    }

    /// Split the note at line bottom `cut`: the part above (`cut` tall) and the rest, moved up to
    /// start at 0 and marked as a continuation.
    fn split(self, cut: f32) -> (NoteBox, NoteBox) {
        let (mut head, mut tail) = (Vec::new(), Vec::new());
        for it in self.items {
            let (top, bottom) = v_span(&it);
            if bottom <= cut + 0.01 {
                head.push(it);
                continue;
            }
            if top >= cut - 0.01 {
                tail.push(it);
                continue;
            }
            match it {
                Placed::Lines { story, path, para, l0, l1, x, y, turn } => {
                    let Some(first) = para.lines.get(l0) else { continue };
                    let ft = first.top;
                    // The first line that ends below the cut starts the tail.
                    let k = (l0..l1).find(|&k| para.lines.get(k).is_none_or(|l| y + l.top - ft + l.height > cut + 0.01)).unwrap_or(l1);
                    let ky = para.lines.get(k).map_or(y, |l| y + l.top - ft);
                    if k > l0 {
                        head.push(Placed::Lines { story, path: path.clone(), para: para.clone(), l0, l1: k, x, y, turn });
                    }
                    if k < l1 {
                        tail.push(Placed::Lines { story, path, para, l0: k, l1, x, y: ky, turn });
                    }
                }
                Placed::Fill { rect, color } => {
                    head.push(Placed::Fill { rect: Rect::new(rect.x, rect.y, rect.w, cut - rect.y), color });
                    tail.push(Placed::Fill { rect: Rect::new(rect.x, cut, rect.w, rect.y + rect.h - cut), color });
                }
                Placed::Rule { x0, y0, x1, y1, border } => {
                    head.push(Placed::Rule { x0, y0: y0.min(cut), x1, y1: y1.min(cut), border });
                    tail.push(Placed::Rule { x0, y0: y0.max(cut), x1, y1: y1.max(cut), border });
                }
                // Not split (cuts avoid them): stays above.
                other => head.push(other),
            }
        }
        // The rest starts at its first line (the space between paragraphs goes with the break).
        let start = tail.iter().filter(|it| matches!(it, Placed::Lines { .. })).map(|it| v_span(it).0).fold(f32::MAX, f32::min);
        let start = if start == f32::MAX { cut } else { start.max(cut) };
        for it in &mut tail {
            it.translate(0.0, -start);
            // Shading cut at the break starts at the rest's top.
            if let Placed::Fill { rect, .. } = it
                && rect.y < 0.0
            {
                rect.h = (rect.h + rect.y).max(0.0);
                rect.y = 0.0;
            }
        }
        let rest = (self.h - start).max(0.0);
        (
            NoteBox { id: self.id, items: head, h: cut, before: self.before, after: 0.0, cont: self.cont },
            NoteBox { id: self.id, items: tail, h: rest, before: 0.0, after: self.after, cont: true },
        )
    }
}

/// Page borders, measured from the page edge (Word's default), so they surround the header,
/// footer and line numbers. The first items of every printed page.
fn page_border_rules(s: &SectionProps) -> Vec<Placed> {
    let mut v = Vec::new();
    if let Some(b) = &s.page_borders {
        let sp = |e: &Option<Border>| e.map(|x| x.space).unwrap_or(24.0);
        let (x0, x1, y0, y1) = (sp(&b.left), s.page_w - sp(&b.right), sp(&b.top), s.page_h - sp(&b.bottom));
        for (e, a, bb) in [(b.top, (x0, y0), (x1, y0)), (b.bottom, (x0, y1), (x1, y1)), (b.left, (x0, y0), (x0, y1)), (b.right, (x1, y0), (x1, y1))] {
            if let Some(e) = e.filter(Border::is_visible) {
                v.push(Placed::Rule { x0: a.0, y0: a.1, x1: bb.0, y1: bb.1, border: e });
            }
        }
    }
    v
}

/// Adjacent notes follow the larger of the previous after and next before spacing.
fn note_heights<'a>(notes: impl IntoIterator<Item = &'a NoteBox>, mut prev_after: f32) -> f32 {
    notes
        .into_iter()
        .map(|note| {
            let h = note.h - prev_after.min(note.before);
            prev_after = note.after;
            h
        })
        .sum()
}

impl PageBuilder<'_> {
    /// Space footnotes take at the bottom of the page.
    fn notes_h(&self) -> f32 {
        match self.notes.first() {
            None => 0.0,
            Some(first) => self.seps.sep_h(first.cont) + note_heights(&self.notes, 0.0),
        }
    }
    /// The lowest bottom of the body text and tables on the current page.
    fn body_floor(&self) -> f32 {
        let Some(pg) = self.pages.last() else { return self.top };
        pg.items
            .iter()
            .skip(self.page_items_start)
            .filter(|it| match it {
                Placed::Lines { story: StoryRef::Body, path, .. } => self.mark_over.is_none_or(|b| path.0 != [u32::try_from(b).unwrap_or(u32::MAX)]),
                Placed::Cell { story: StoryRef::Body, .. } => true,
                _ => false,
            })
            .map(|it| v_span(it).1)
            .fold(self.top, f32::max)
    }
    /// Place the collected footnotes at the bottom of the current page. When they don't all fit
    /// below the body (`bottom`), the note that doesn't is split at a line and its rest, with
    /// the notes after it, continues on the next page.
    fn flush_notes(&mut self) {
        if self.notes.is_empty() {
            return;
        }
        let total = self.notes_h();
        let x = self.sect.margin_left + self.sect.gutter;
        // The note area starts below the text (a page of continued notes alone: at its top).
        let area = self.bottom.max(self.body_floor());
        // The body fit check may keep a line that reaches a fraction of a point into the
        // separator's top padding. Keeping that line must not force an otherwise fitting
        // note to continue on the next page.
        let fits = total <= self.orig_bottom - area + LINE_FIT_TOLERANCE + 0.04;
        let top = match (fits, self.beneath) {
            (false, _) => area,
            // Below the page's last line of text.
            (true, true) => self.body_floor().min(self.orig_bottom - total),
            (true, false) => self.orig_bottom - total,
        };
        let notes = std::mem::take(&mut self.notes);
        // A page that starts with a continued note gets the continuation separator.
        let cont = notes.first().is_some_and(|n| n.cont);
        // (The room kept for the continuation notice is below the notes, not under the separator.)
        let mut y = top + self.seps.sep_h(cont) - self.seps.reserve;
        let mut placed = Vec::new();
        // Where the continuation notice goes, below a note that continues on the next page.
        let mut notice_y = None;
        let mut rest = notes.into_iter();
        let mut prev_after: f32 = 0.0;
        while let Some(n) = rest.next() {
            y -= prev_after.min(n.before);
            prev_after = n.after;
            let room = self.orig_bottom - y;
            if fits || n.h <= room + 0.01 {
                let ny = y;
                y += n.h;
                placed.push((n, ny));
                continue;
            }
            // Split at the last line that fits with the notice below it. The page's first note
            // always leaves something here (its first line, or all of it if it can't be split),
            // so continuing ends.
            let first = placed.is_empty();
            let cuts = n.cuts(true);
            let room = room - self.seps.notice_h();
            match cuts.iter().rev().find(|&&c| c <= room + 0.01).or(cuts.first().filter(|_| first)).copied() {
                Some(c) => {
                    let (head, tail) = n.split(c);
                    notice_y = Some(y + head.h);
                    placed.push((head, y));
                    self.carry.push(tail);
                }
                None if first => placed.push((n, y)),
                None => self.carry.push(n),
            }
            self.carry.extend(rest.by_ref());
            break;
        }
        // What the split leaves over goes above the separator: the last line stands on the bottom
        // margin (notes right below the text stay there).
        let end = notice_y.map_or(y, |n| n + self.seps.notice_h());
        let down = if fits || self.beneath || self.carry.is_empty() { 0.0 } else { (self.orig_bottom - end).max(0.0) };
        let top = top + down;
        for (_, ny) in &mut placed {
            *ny += down;
        }
        let notice_y = notice_y.map(|n| n + down);
        if let Some(pg) = self.pages.last_mut() {
            match if cont { &self.seps.cont } else { &self.seps.sep } {
                Some((items, _)) => pg.items.extend(items.iter().cloned().map(|mut it| {
                    it.translate(x, top);
                    it
                })),
                None => {
                    let len = if cont { self.sect.text_width() } else { NOTE_SEP_W };
                    let sy = top + NOTE_SEP / 2.0;
                    pg.items.push(Placed::Rule { x0: x, y0: sy, x1: x + len, y1: sy, border: Border::single(0.5) });
                }
            }
            for (n, ny) in placed {
                for mut it in n.items {
                    it.translate(x, ny);
                    pg.items.push(it);
                }
            }
            if let (Some(ny), Some((items, _))) = (notice_y, &self.seps.notice) {
                pg.items.extend(items.iter().cloned().map(|mut it| {
                    it.translate(x, ny);
                    it
                }));
            }
        }
    }
    /// Justified vertical alignment: share the room left below the page's text out equally
    /// between its blocks, so the last line sits on the bottom margin (above the footnotes). A
    /// page with one block, or several columns, stays at the top.
    fn justify_page(&mut self) {
        if self.web || self.valign_done || self.cols.len() > 1 {
            return;
        }
        let first = self.page_items_start;
        // The room is measured below the last paragraph's space after, which stays under it.
        let space = (self.orig_bottom - self.notes_h() - self.y).max(0.0);
        let Some(pg) = self.pages.last_mut() else { return };
        // Blocks that moved on to the next page whole leave a mark at the end: not a gap here.
        let mut cuts: Vec<(usize, usize)> = self.block_marks.iter().copied().filter(|&(i, _)| i > first && i < pg.items.len()).collect();
        cuts.sort_unstable();
        cuts.dedup_by_key(|(i, _)| *i);
        if cuts.is_empty() || space <= 0.0 {
            return;
        }
        let gap = space / cuts.len() as f32;
        for (i, it) in pg.items.iter_mut().enumerate().skip(first) {
            it.translate(0.0, gap * cuts.partition_point(|c| c.0 <= i) as f32);
        }
        for (i, layer) in self.layers.last_mut().into_iter().flatten().enumerate() {
            let dy = gap * cuts.partition_point(|c| c.1 <= i) as f32;
            layer.items.iter_mut().for_each(|it| it.translate(0.0, dy));
        }
    }
    /// Section vertical alignment: move the page's body down (centre/bottom), or spread its
    /// blocks out (justified).
    fn apply_valign(&mut self) {
        let k = match self.sect.valign {
            doc4me_doc::props::VAlign::Top => return,
            doc4me_doc::props::VAlign::Justify => return self.justify_page(),
            doc4me_doc::props::VAlign::Center => 0.5,
            doc4me_doc::props::VAlign::Bottom => 1.0,
        };
        if self.web {
            return;
        }
        // Aligned already, when its section ended.
        if self.valign_done {
            return;
        }
        let space = (self.orig_bottom - self.notes_h() - self.y).max(0.0) * k;
        let start = self.page_items_start;
        if let Some(pg) = self.pages.last_mut() {
            for it in pg.items.iter_mut().skip(start) {
                it.translate(0.0, space);
            }
        }
        if let Some(layers) = self.layers.last_mut() {
            for layer in layers {
                for item in &mut layer.items {
                    item.translate(0.0, space);
                }
            }
        }
    }
    fn new_page(&mut self, first_block: usize, body_top: f32) {
        self.close_column_lines();
        self.apply_valign();
        self.flush_notes();
        self.mark_over = None;
        self.beneath = self.sect_beneath;
        self.excl.clear();
        // Floats placed above their anchors further down this page are known from its start.
        let early = self.early;
        self.excl.extend(early.get(&self.pages.len()).into_iter().flatten().map(|(_, _, a)| a.clone()));
        self.seeded = self.excl.len();
        self.float_tables.clear();
        if self.sect.line_numbers.as_ref().is_some_and(|l| l.restart == doc4me_doc::section::LineNumberRestart::Page) {
            self.line_no = 0;
        }
        let s = self.sect;
        // Wrapping: a section restarting at page 0 sets the count one below it (`u32::MAX`).
        self.number = self.number.wrapping_add(1);
        let (w, h) = if self.web { (s.page_w, f32::MAX / 4.0) } else { (s.page_w, s.page_h) };
        // A footer taller than the bottom margin pushes the body up (Word: no gap), leaving it at
        // least a little room. ODF keeps the footer's spacing above it.
        let bottom = (s.page_h - s.margin_bottom.abs()).min((self.foot_top - band_gap(s.footer_gap)).max(body_top + 36.0));
        let body = Rect::new(s.margin_left + s.gutter, body_top, s.text_width(), (bottom - body_top).max(36.0));
        let mut decor = Vec::new();
        if !self.web {
            decor = page_border_rules(s);
        }
        self.page_items_start = decor.len();
        self.valign_done = false;
        self.block_marks.clear();
        self.pages.push(Page { w, h, section: self.sect_idx, number: self.number, body, first_block, items: decor, ..Default::default() });
        self.layers.push(Vec::new());
        self.framed.clear();
        self.col = 0;
        self.cols = s.column_boxes();
        self.top = body_top;
        self.bottom = if self.web { f32::MAX / 8.0 } else { bottom };
        self.orig_bottom = self.bottom;
        self.y = self.top;
        // Notes continued from the page before come first in this page's note area.
        // (`cap_columns` below keeps the columns above them.)
        if !self.carry.is_empty() && !self.web {
            self.notes = std::mem::take(&mut self.carry);
        }
        self.max_y = self.top;
        self.content_bottom = self.top;
        self.cap_columns();
        self.open_column_lines(first_block);
    }
    /// Start the lines between the current section's columns at `top` on this page, when it has
    /// them (Line between, `w:sep`).
    fn open_column_lines(&mut self, first_block: usize) {
        let s = self.sect;
        if self.web || !s.columns.separator || s.columns.count < 2 || self.pages.is_empty() {
            self.column_lines = None;
            return;
        }
        let xs = s
            .column_boxes()
            .windows(2)
            .filter_map(|w| match w {
                // Midway across the space between neighbours (leftwards in an RTL section).
                [(ax, aw), (bx, bw)] => Some(s.margin_left + s.gutter + if bx >= ax { (ax + aw + bx) / 2.0 } else { (bx + bw + ax) / 2.0 }),
                _ => None,
            })
            .collect();
        self.column_lines = Some(ColumnLines { page: self.pages.len() - 1, top: self.top, xs, first_block });
    }
    /// Draw the lines between the columns of the section's text on its page, from the top of
    /// that text to the bottom of its tallest column, as Word does: a continuous section in the
    /// middle of a page (columns for selected text) gets lines its own height, and a
    /// section with no text on the page none (space before alone included). They span the text's
    /// lines and table cells, not the space before its first paragraph or after its last. Called
    /// when the page or the section ends there, so the page's text below the section's top is the
    /// section's.
    fn close_column_lines(&mut self) {
        let Some(c) = self.column_lines.take() else { return };
        if c.page + 1 != self.pages.len() {
            return;
        }
        let flow_bottom = self.text_bottom();
        let Some(pg) = self.pages.get_mut(c.page) else { return };
        let Some((top, bottom)) = text_extent(&pg.items, c.first_block) else { return };
        let (top, bottom) = (top.max(c.top), bottom.min(flow_bottom));
        if bottom <= top + 0.5 {
            return;
        }
        pg.items.extend(c.xs.iter().map(|&x| Placed::Rule { x0: x, y0: top, x1: x, y1: bottom, border: Border::single(0.5) }));
    }
    /// Where the columns end on this page: the page bottom above its footnotes, or higher up
    /// when the columns are balanced.
    fn cap_columns(&mut self) {
        self.bottom = self.uncapped_bottom();
        if let Some((page, h)) = self.balance
            && page + 1 == self.pages.len()
        {
            self.bottom = self.bottom.min(self.top + h);
        }
    }
    /// The bottom of the columns without balancing: above the footnotes.
    fn uncapped_bottom(&self) -> f32 {
        self.orig_bottom - self.notes_h()
    }
    /// Below the text on this page: the tallest column's bottom.
    fn text_bottom(&self) -> f32 {
        self.max_y.max(self.y)
    }
    fn col_x(&self) -> f32 {
        self.sect.margin_left + self.sect.gutter + self.cols.get(self.col).map(|c| c.0).unwrap_or(0.0)
    }
    fn col_w(&self) -> f32 {
        self.cols.get(self.col).map(|c| c.1).unwrap_or_else(|| self.sect.text_width())
    }
    fn at_top(&self) -> bool {
        self.y <= self.top + 0.01
    }
    /// At the top of an empty column: [`Self::at_top`], at the page's own body top (not a
    /// continuous section's top partway down the page, where a line that doesn't fit goes on).
    fn at_empty_top(&self) -> bool {
        self.at_top() && self.pages.last().is_none_or(|pg| self.top <= pg.body.y + 0.01)
    }
    /// Whether a text frame takes room from the text here, `reach` (left, right) across the page:
    /// a line it leaves no room goes on to the next column or page, where the frame isn't.
    fn framed_here(&self, (left, right): (f32, f32)) -> bool {
        self.framed.iter().any(|r| r.x < right && r.right() > left && r.y < self.bottom && r.bottom() > self.y)
    }
    /// A continuous section can have its own column top partway down an existing page.
    fn at_page_top(&self) -> bool {
        self.col == 0 && self.pages.last().is_none_or(|p| self.y <= p.body.y + 0.01)
    }
    /// Move to the next column or page.
    fn advance(&mut self, block: usize, body_top: f32) {
        if self.col + 1 < self.cols.len() {
            self.max_y = self.max_y.max(self.y);
            self.col += 1;
            self.y = self.top;
        } else {
            self.new_page(block, body_top);
        }
    }
    fn page(&mut self) -> Option<&mut Page> {
        self.pages.last_mut()
    }
}

/// Body cell paragraph path → where each new page starts in its text (byte offset, displayed page).
pub(crate) type CellPages = HashMap<Vec<u32>, Vec<(usize, u32)>>;

/// Run `f`, a layout or measurement of the body cell paragraph at `path`, with the pages the pass
/// before found for it as its fields' pages (when it has any). `None`: not in a body cell.
pub(crate) fn with_cell_pages<T>(ctx: &mut Ctx, path: Option<&[u32]>, f: impl FnOnce(&mut Ctx) -> T) -> T {
    let Some(pages) = path.and_then(|p| ctx.cell_pages.get(p)).cloned() else { return f(ctx) };
    let outer = std::mem::replace(&mut ctx.fields.page_from, pages);
    let out = f(ctx);
    ctx.fields.page_from = outer;
    out
}

/// The pages of the parts of each body cell paragraph that has PAGE fields. Like a split body
/// paragraph ([`MAX_PAGE_RELAYS`]), one keeps at most that many entries, its first part included.
fn cell_pages(pages: &[Page]) -> CellPages {
    let mut found = CellPages::new();
    if pages.len() < 2 {
        return found;
    }
    for page in pages {
        for it in &page.items {
            let Placed::Lines { story: StoryRef::Body, path, para, l0, .. } = it else { continue };
            if path.0.len() <= 1 || !para.has_page_fields {
                continue;
            }
            let Some(line) = para.lines.get(*l0) else { continue };
            let parts = found.entry(path.0.clone()).or_default();
            // Only continuations count. A repeated heading starts at the same offset.
            if parts.len() >= MAX_PAGE_RELAYS || parts.last().is_some_and(|&(off, n)| line.start <= off || page.number == n) {
                continue;
            }
            parts.push((line.start, page.number));
        }
    }
    found
}

/// Passes the layout makes at most for page numbers in table cells to settle.
const MAX_CELL_PASSES: usize = 3;

/// Passes the layout makes at most for footnotes numbered again on each page: their numbers
/// depend on the pages they land on, which (barely) depend on the numbers' widths.
const MAX_NOTE_PASSES: usize = 3;

/// Lay out the whole document.
pub fn layout(doc: &Document, cache: &mut LayoutCache, opts: &LayoutOptions) -> DocLayout {
    let t0 = now_ms();
    // Page totals shown in the body (`NUMPAGES`, `SECTIONPAGES`) are known only after
    // paginating: lay out again with the totals found until they hold (bounded). Footnotes
    // numbered again on each page likewise settle over a few more passes.
    let per_page = opts.view == ViewMode::Print
        && doc.sections().iter().any(|(_, s)| doc.note_options(s, false).num_restart == doc4me_doc::section::NoteRestart::EachPage);
    let mut note_pages = HashMap::new();
    let mut cells: Arc<CellPages> = Default::default();
    let mut cell_passes = 0;
    let mut note_passes = 1;
    let mut totals = Totals::first_guess(doc.sections().len());
    let mut passes = 0;
    let (mut early, mut rewraps) = (EarlyFloats::new(), 0);
    let mut l = loop {
        match layout_pass(doc, cache, opts, (&note_pages, &cells), &totals, passes < MAX_TOTAL_PASSES, (&early, rewraps < MAX_REWRAP_PASSES)) {
            Pass::Rewrap(found) => {
                merge_early(&mut early, found);
                rewraps += 1;
            }
            Pass::Again(t) => {
                totals = t;
                passes += 1;
            }
            Pass::Done(l) => {
                if per_page && note_passes < MAX_NOTE_PASSES {
                    // Number each page's footnotes from where the pass before placed them, until they stay.
                    let placed = footnote_pages(doc, &l.pages);
                    if placed != note_pages {
                        note_pages = placed;
                        note_passes += 1;
                        continue;
                    }
                }
                // Where a row lands is known only after its cells are measured: their paragraphs are
                // broken again with the page numbers they show (a wider one can move a row).
                if cell_passes < MAX_CELL_PASSES {
                    let found = cell_pages(&l.pages);
                    if found != *cells {
                        cells = Arc::new(found);
                        cell_passes += 1;
                        passes = 0;
                        note_passes = 1;
                        continue;
                    }
                }
                break l;
            }
        }
    };
    l.ms = now_ms() - t0;
    l
}

/// One layout pass, numbering footnotes restarted on each page by `note_pages` ([`note_info`]),
/// with
/// `cells` for the pages of table cells' fields ([`cell_pages`]) and `totals` assumed for the page
/// totals in the body. With `may_repeat`, a pass whose body
/// shows totals that turn out different asks to be done again. Pages start with the wrap areas
/// of the `early` floats; with `may_rewrap`, a pass that finds others asks to be done again.
fn layout_pass(
    doc: &Document,
    cache: &mut LayoutCache,
    opts: &LayoutOptions,
    (note_pages, cells): (&HashMap<u32, usize>, &Arc<CellPages>),
    totals: &Totals,
    may_repeat: bool,
    (early, may_rewrap): (&EarlyFloats, bool),
) -> Pass {
    let env = env_hash(doc, opts);
    if env != cache.env {
        cache.paras.clear();
        cache.resolved.clear();
        cache.env = env;
    }
    // Revisions of paragraphs long gone: start again (a pass re-resolves what it uses).
    if cache.resolved.len() > 4 * cache.paras.len().max(1024) {
        cache.resolved.clear();
    }
    cache.used.clear();
    // Note references are counted as the body shows them.
    let notes = note_info(doc, opts.hides_deleted(StoryRef::Body), note_pages);
    let notes_hash = hash_of(&{
        let mut v: Vec<_> = notes.iter().map(|(a, b)| (*a, b.n, b.fmt)).collect();
        v.sort_by_key(|(a, ..)| *a);
        v
    });
    // The gutter at the top is part of the top margin.
    let top_gutter = doc.top_gutter_sections();
    let sections = match &top_gutter {
        Some(sections) => sections.iter().map(|(end, s)| (*end, s)).collect(),
        None => doc.sections(),
    };
    let mut ctx = Ctx {
        doc,
        cache,
        opts,
        joined: None,
        hide_deleted: opts.hides_deleted(StoryRef::Body),
        counters: Counters::default(),
        header_repeats: 0,
        fields: FieldCtx {
            page: 1,
            pages: totals.pages,
            section_pages: totals.section(0),
            section: 1,
            notes: Arc::new(notes),
            title: doc.core.title.as_str().into(),
            author: doc.core.creator.as_str().into(),
            filename: opts.file_names.as_ref().map(|n| n.0.clone()).unwrap_or_default(),
            filepath: opts.file_names.as_ref().map(|n| n.1.clone()).unwrap_or_default(),
            styles_used: Some(Arc::new(styles_used(doc))),
            ..Default::default()
        },
        notes_hash,
        numbers: HashMap::new(),
        eq_count: 0,
        boxes: doc4me_doc::BoxBudget::default(),
        chains: Default::default(),
        cell_pages: Arc::clone(cells),
        alphas: Default::default(),
        grid: para::Grid::default(),
        uses_totals: false,
        track_totals: true,
        sections: sections.clone(),
        heads: Vec::new(),
        named: Default::default(),
        pct_base: None,
        section_starts: Vec::new(),
        feet: Vec::new(),
        page_wraps: HashMap::new(),
        cell_end: None,
        float_drops: Vec::new(),
        floats_above: HashMap::new(),
        cell_neighbours: None,
        cell_edges: None,
        pin: None,
    };
    let (all_heads, all_feet) = (linked_all(&sections, |s| s.headers), linked_all(&sections, |s| s.footers));
    ctx.heads = all_heads.clone();
    ctx.named = [named_by(&sections, |s| s.headers), named_by(&sections, |s| s.footers)];
    ctx.section_starts = sections.iter().map(|(end, s)| (*end, s.start != SectionStart::Continuous)).collect();
    ctx.feet = all_feet.clone();
    let web = matches!(opts.view, ViewMode::Web | ViewMode::Draft | ViewMode::Outline);
    let read = opts.view == ViewMode::Read;
    let reflow = web || read;
    let outline = (opts.view == ViewMode::Outline).then(|| OutlinePass::new(doc, opts.outline.clone().unwrap_or_default()));
    let default_sect = SectionProps::default();
    let mut web_sect;
    let first_sect = match sections.first() {
        Some((_, s)) => *s,
        None => &default_sect,
    };
    let sect_ref = if reflow {
        web_sect = first_sect.clone();
        web_sect.page_w = if opts.web_width.is_finite() { opts.web_width.clamp(144.0, 20_000.0) } else { 300.0 };
        if read {
            web_sect.page_h = if opts.read_height.is_finite() { opts.read_height.clamp(144.0, 20_000.0) } else { 500.0 };
            web_sect.margin_bottom = 18.0;
            web_sect.page_borders = None;
            web_sect.line_numbers = None;
        }
        web_sect.margin_left = 18.0;
        web_sect.margin_right = 18.0;
        web_sect.margin_top = 18.0;
        web_sect.gutter = 0.0;
        web_sect.columns = Default::default();
        web_sect.valign = doc4me_doc::props::VAlign::Top;
        &web_sect
    } else {
        first_sect
    };
    let mut pb = PageBuilder {
        pages: Vec::new(),
        sect: sect_ref,
        sect_idx: 0,
        col: 0,
        cols: Vec::new(),
        y: 0.0,
        top: 0.0,
        bottom: 0.0,
        number: 0,
        web,
        notes: Vec::new(),
        carry: Vec::new(),
        orig_bottom: 0.0,
        prev: None,
        continuous_top: false,
        prev_at_top: false,
        after_break: false,
        after_section: false,
        keep_chain: None,
        para_end: None,
        excl: Vec::new(),
        early,
        seeded: 0,
        settle: !may_rewrap && !web,
        float_tables: Vec::new(),
        column_lines: None,
        line_no: 0,
        page_items_start: 0,
        valign_done: false,
        block_marks: Vec::new(),
        seps: NoteSeps::default(),
        layers: Vec::new(),
        max_y: 0.0,
        content_bottom: 0.0,
        balance: None,
        relaxed: false,
        col_break_page: None,
        sect_beneath: false,
        beneath: false,
        foot_top: f32::MAX,
        joint: None,
        frame_group: None,
        framed: Vec::new(),
        mark_over: None,
    };
    // Endnotes in document order, with the section of their reference; placed at the end of a
    // section that keeps them there, else at the end of the document.
    let mut endnotes: std::collections::VecDeque<(u32, usize)> = {
        let mut ids: Vec<(u32, u32, usize)> = ctx
            .fields
            .notes
            .iter()
            .filter(|(id, _)| doc.parts.get(id).is_some_and(|p| p.kind == doc4me_doc::PartKind::Endnote))
            .map(|(id, n)| (n.order, *id, n.section))
            .collect();
        ids.sort();
        ids.into_iter().map(|(_, id, sect)| (id, sect)).collect()
    };
    // Text boxes laid out in balancing attempts that were thrown away.
    let mut boxes_discarded = 0usize;
    let mut block = 0usize;
    // Vertical sections are laid out on their pages turned on their side (see `vertical`).
    let turned: Vec<Option<SectionProps>> = sections
        .iter()
        .enumerate()
        .map(|(si, (_, s))| {
            (!web && s.text_direction.is_turned()).then(|| {
                let top = body_top_for(&mut ctx, si, s, s.headers.default);
                vertical::unturned_sect(s, top)
            })
        })
        .collect();
    let mut prev_turn = TextDirection::Horizontal;
    // The section before ended with its endnotes.
    let mut noted = false;
    for (si, (end, sect)) in sections.iter().enumerate() {
        let turn = if reflow { TextDirection::Horizontal } else { sect.text_direction };
        let sect: &SectionProps = match turned.get(si) {
            Some(Some(t)) => t,
            _ if reflow => sect_ref,
            _ => sect,
        };
        if si > 0 {
            pb.close_column_lines();
        }
        // The page the previous section ends on takes that section's vertical alignment before
        // the new section's settings come in (zenodo-081: a bottom-aligned title page; with the
        // next section's top alignment its content and the boxes anchored to it stayed up).
        let starts_page = si > 0 && !web && (sect.start != SectionStart::Continuous || turn != prev_turn);
        if starts_page && !pb.pages.is_empty() {
            pb.apply_valign();
            pb.valign_done = true;
            // Its footnotes too: they stand at that section's margins and in its columns' width.
            pb.flush_notes();
            // Notes that go on past that page start on the blank page put in to begin the section
            // on the right side: it is the ending section's, with its margins and placement.
            let last_number = pb.pages.last().map(|p| p.number);
            let blank = section_side(sect.start, sect.page_num_start, last_number, doc.settings.even_odd_headers, doc.settings.mirror_margins).0;
            if blank && !pb.carry.is_empty() {
                let heads = si.checked_sub(1).and_then(|k| all_heads.get(k)).copied().unwrap_or_default();
                let top = if reflow || prev_turn.is_turned() {
                    pb.sect.margin_top.abs()
                } else {
                    body_top_for(&mut ctx, si.saturating_sub(1), pb.sect, heads.default)
                };
                pb.new_page(block, top);
                if let Some(page) = pb.pages.last_mut() {
                    page.parity_filler = true;
                }
                pb.valign_done = true;
                pb.flush_notes();
            }
        }
        pb.sect = sect;
        pb.sect_idx = si;
        ctx.grid = para::Grid::default();
        let (foot, end_opts) = (doc.note_options(sect, false), doc.note_options(sect, true));
        pb.sect_beneath = foot.pos == doc4me_doc::section::NotePos::BeneathText;
        if !web && !doc.footnote_separators.is_empty() {
            pb.seps = NoteSeps::new(&mut ctx, &doc.footnote_separators, sect.text_width());
        }
        ctx.fields.section = u32::try_from(si).unwrap_or(u32::MAX).saturating_add(1);
        ctx.fields.section_pages = totals.section(si);
        // (Its own number format, though the reflowing views lay every section out alike.)
        ctx.fields.page_format = sections.get(si).map_or(sect.page_num_format, |(_, own)| own.page_num_format);
        // Headers and footers left out are linked to the previous section's, and take its room.
        let (heads, feet) = (all_heads.get(si).copied().unwrap_or_default(), all_feet.get(si).copied().unwrap_or_default());
        let body_top = if reflow || turn.is_turned() { sect.margin_top.abs() } else { body_top_for(&mut ctx, si, sect, heads.default) };
        let first_top = if reflow || turn.is_turned() || !sect.title_page { body_top } else { body_top_for(&mut ctx, si, sect, heads.first) };
        let foot_top = if reflow || turn.is_turned() { f32::MAX } else { foot_top_for(&mut ctx, si, sect, feet.default) };
        let first_foot = if reflow || turn.is_turned() || !sect.title_page { foot_top } else { foot_top_for(&mut ctx, si, sect, feet.first) };
        ctx.grid = para::Grid::of(doc, sect);
        let restart = sect.page_num_start;
        if sect.line_numbers.as_ref().is_some_and(|l| l.restart == doc4me_doc::section::LineNumberRestart::Section) {
            pb.line_no = 0;
        }
        let start = if si == 0 { SectionStart::NextPage } else { sect.start };
        if web && si > 0 {
            // one long page
        } else if pb.pages.is_empty() || start != SectionStart::Continuous || turn != prev_turn {
            // A page holds text running one way: a section turning the other way starts a page.
            // With different odd/even headers or mirror margins, Word makes a Next Page (or, in
            // one column, Next Column) section restarting at 1 begin on the next recto page
            // (govuk-036; zenodo-114's mirrored front matter ends on page vii, then a blank page).
            // Check the preceding count before applying the restart; the intervening verso
            // belongs to the preceding section.
            let last_number = if web || si == 0 { None } else { pb.pages.last().map(|p| p.number) };
            let (blank, restart) = section_side(start, restart, last_number, doc.settings.even_odd_headers, doc.settings.mirror_margins);
            let filler = blank
                .then(|| {
                    pb.pages.last().map(|previous| Page {
                        w: previous.w,
                        h: previous.h,
                        section: previous.section,
                        number: previous.number.wrapping_add(1),
                        body: previous.body,
                        first_block: block,
                        parity_filler: true,
                        ..Default::default()
                    })
                })
                .flatten();
            if blank && restart.is_none() {
                pb.number = pb.number.wrapping_add(1);
            }
            if let Some(n) = restart {
                // The page before the restart: 0 (Word's `w:start="0"`, a title page counted as
                // page 0) wraps to `u32::MAX`, so the next page is numbered 0.
                pb.number = n.wrapping_sub(1);
            }
            pb.foot_top = first_foot;
            pb.new_page(block, first_top);
            if let Some(filler) = filler {
                // Start the real page normally so notes and paragraph state are finalized as
                // before, then insert the content-free page ahead of it with matching layers.
                let at = pb.pages.len().saturating_sub(1);
                pb.pages.insert(at, filler);
                pb.layers.insert(at.min(pb.layers.len()), Vec::new());
            }
            pb.foot_top = foot_top;
            pb.after_break = si > 0;
            pb.after_section = si > 0;
        } else {
            // Continuous: new column layout below the current text (its tallest column).
            let (last_y, last_max) = (pb.y, pb.max_y);
            pb.cols = sect.column_boxes();
            pb.col = 0;
            // And below the objects on the page the text wraps around: Word starts zenodo-153's
            // two-column section under the wide text box anchored in the section before, not in
            // the gap above the box.
            let floats_bottom = pb.excl.iter().skip(pb.seeded).map(|a| a.0.bottom()).fold(f32::MIN, f32::max);
            pb.top = pb.text_bottom().max(floats_bottom);
            pb.y = pb.top;
            pb.max_y = pb.top;
            pb.continuous_top = true;
            // Its last paragraph's lines (without the space after) end the tallest column.
            pb.prev_at_top = !noted && last_y - pb.prev.as_ref().map_or(0.0, |p| p.2.max(0.0)) + 0.01 >= last_max;
            pb.open_column_lines(block);
        }
        prev_turn = turn;
        noted = false;
        pb.foot_top = foot_top;
        let last = (*end).min(doc.body.len().saturating_sub(1));
        // Newspaper columns are balanced on the section's last page when the next section starts
        // on the same page (a continuous break), as in Word. That page is laid out again from the
        // start of the block that reaches it, with shorter columns (see `balance_columns`).
        // An ODF section may ask for balanced columns at the end of the document too, or for none.
        let next = sections.get(si + 1).map(|(_, s)| s.start);
        let follows = match sect.balance_columns {
            None => next == Some(SectionStart::Continuous),
            Some(true) => next.is_none() || next == Some(SectionStart::Continuous),
            Some(false) => false,
        };
        let balance = !web && pb.cols.len() > 1 && sect.valign == doc4me_doc::props::VAlign::Top && follows;
        pb.col_break_page = None;
        let mut from = balance.then(|| (block, Snap::take(&mut pb, &ctx)));
        while block <= last {
            let Some(b) = doc.body.get(block) else { break };
            pb.block_marks.push((pb.pages.last().map_or(0, |p| p.items.len()), pb.layers.last().map_or(0, Vec::len)));
            let before = balance.then(|| (pb.pages.len(), Snap::take(&mut pb, &ctx)));
            match (&**b, &outline) {
                (Block::Para(p), Some(o)) => place_outline_para(&mut ctx, &mut pb, p, block, o),
                (Block::Table(_), Some(o)) if o.hidden.get(block).copied().unwrap_or(false) => {}
                (Block::Para(p), None) => place_para(&mut ctx, &mut pb, p, block, body_top),
                (Block::Table(t), _) => place_table(&mut ctx, &mut pb, t, block, body_top),
            }
            if let Some((pages, snap)) = before
                && pb.pages.len() != pages
            {
                from = Some((block, snap));
            }
            block += 1;
        }
        if let Some((first, snap)) = from {
            boxes_discarded += balance_columns(&mut ctx, &mut pb, (first, block), &snap, body_top);
        }
        // Endnotes at the end of the section: those referenced so far.
        if end_opts.pos == doc4me_doc::section::NotePos::SectEnd && !pb.pages.is_empty() {
            let mut here = Vec::new();
            while let Some((id, _)) = endnotes.front().filter(|(_, s)| *s <= si).copied() {
                endnotes.pop_front();
                here.push(id);
            }
            noted = !here.is_empty();
            place_endnotes(&mut ctx, &mut pb, here, block.saturating_sub(1));
        }
    }
    if pb.pages.is_empty() {
        pb.new_page(0, sect_ref.margin_top.abs());
    }
    // The rest of the endnotes after the last paragraph.
    let rest: Vec<u32> = endnotes.into_iter().map(|(id, _)| id).collect();
    place_endnotes(&mut ctx, &mut pb, rest, block);
    pb.close_column_lines();
    pb.apply_valign();
    // Each page is aligned once, before its notes go on it: they stand at the bottom margin.
    pb.valign_done = true;
    pb.flush_notes();
    // Footnotes still continuing after the last page get pages of their own. Each page takes at
    // least a line of the first note, so this ends; the cap is a backstop.
    let last_block = doc.body.len().saturating_sub(1);
    for _ in 0..MAX_NOTE_PAGES {
        if pb.carry.is_empty() {
            break;
        }
        let top = pb.top;
        pb.new_page(last_block, top);
        pb.valign_done = true;
        pb.flush_notes();
    }
    pb.carry.clear();
    let mut pages = pb.pages;
    for (page, layers) in pages.iter_mut().zip(pb.layers) {
        // Keep page borders at the start: mirrored margins leave those fixed to the page.
        let borders = sections.get(page.section).map_or(0, |(_, sect)| page_border_rules(sect).len()).min(page.items.len());
        let body = page.items.split_off(borders);
        page.items.extend(stack_objects(body, layers));
    }
    for p in &mut pages {
        if let Some((_, s)) = sections.get(p.section)
            && !web
        {
            vertical::turn_page(p, s.text_direction, s);
        }
    }
    if web && let Some(p) = pages.first_mut() {
        let bottom = p
            .items
            .iter()
            .filter_map(|it| if let Placed::Lines { y, para, l0, l1, .. } = it { item_bottom(*y, para, *l0, *l1) } else { None })
            .fold(0.0f32, f32::max);
        p.h = bottom + 36.0;
    }
    ctx.grid = para::Grid::default();
    if !reflow
        && may_rewrap
        && let Some(found) = uncovered_floats(&mut ctx, early)
    {
        return Pass::Rewrap(found);
    }
    if !reflow && ctx.uses_totals && may_repeat {
        let found = Totals::of(&pages, &sections);
        if found != *totals {
            return Pass::Again(found);
        }
    }
    if !reflow {
        ctx.track_totals = false;
        ctx.fields.bookmark_pages = pagerefs::headers_refer_to_pages(doc).then(|| Arc::new(pagerefs::bookmark_pages(doc, &pages, &sections)));
        headers_footers(&mut ctx, &mut pages, &sections);
        ctx.fields.bookmark_pages = None;
        if doc.settings.mirror_margins {
            mirror_even_pages(&mut pages, &sections);
        }
    }
    // Evict paragraph layouts that weren't used this pass if the cache grew large.
    if ctx.cache.paras.len() > ctx.cache.used.len() + ctx.cache.used.len().clamp(512, 1024) {
        let used = std::mem::take(&mut ctx.cache.used);
        ctx.cache.paras.retain(|k, _| used.contains(k));
        ctx.cache.used = used;
    }
    for p in &mut pages {
        join_shading(&mut p.items);
        join_shading(&mut p.header);
        join_shading(&mut p.footer);
    }
    let mut index: foldhash::HashMap<(StoryRef, Path), Vec<(usize, usize)>> = Default::default();
    index.reserve(pages.iter().map(|p| p.items.len()).sum());
    for (pi, p) in pages.iter().enumerate() {
        for (ii, it) in p.items.iter().enumerate() {
            for line in hit::visible_items(it) {
                if let Placed::Lines { story, path, .. } = line {
                    let pieces = index.entry((*story, path.clone())).or_default();
                    if pieces.last() != Some(&(pi, ii)) {
                        pieces.push((pi, ii));
                    }
                }
            }
        }
    }
    let mut lay = DocLayout { pages, index, stand_ins: stand_ins(doc, opts.hides_deleted(StoryRef::Body)), ms: 0.0, text_boxes: 0 };
    if opts.comment_balloons && !web {
        balloons::add(&mut ctx, &mut lay);
    }
    lay.text_boxes = ctx.boxes.total().saturating_sub(boxes_discarded);
    Pass::Done(lay)
}

/// The floats found above their anchors, if they aren't all in the `early` floats' wrap areas.
fn uncovered_floats(ctx: &mut Ctx, early: &EarlyFloats) -> Option<EarlyFloats> {
    let mut above: Vec<((usize, usize), usize, WrapArea)> =
        ctx.floats_above.drain().filter_map(|(k, v)| v.map(|(page, area)| (k, page, area))).collect();
    above.sort_by_key(|(k, ..)| *k);
    let mut found = EarlyFloats::new();
    for ((block, oi), page, area) in above {
        found.entry(page).or_default().push((block, oi, area));
    }
    (!early_covered(&found, early)).then_some(found)
}

/// Pagination state saved before a block, to lay the blocks from there out again (balancing
/// columns): the builder without its pages, how far its last page had got, and the walk state.
struct Snap<'a> {
    pb: PageBuilder<'a>,
    pages: usize,
    items: usize,
    layers: usize,
    counters: Counters,
    eq_count: u32,
    page_field: u32,
    boxes: usize,
}

impl<'a> Snap<'a> {
    fn take(pb: &mut PageBuilder<'a>, ctx: &Ctx) -> Self {
        // The pages stay out of the copy: it would cost the whole document per block.
        let (pages, layers) = (std::mem::take(&mut pb.pages), std::mem::take(&mut pb.layers));
        let copy = pb.clone();
        (pb.pages, pb.layers) = (pages, layers);
        Snap {
            pb: copy,
            pages: pb.pages.len(),
            items: pb.pages.last().map_or(0, |p| p.items.len()),
            layers: pb.layers.last().map_or(0, Vec::len),
            counters: ctx.counters.clone(),
            eq_count: ctx.eq_count,
            page_field: ctx.fields.page,
            boxes: ctx.boxes.total(),
        }
    }

    /// Go back to this state: drop the pages added since and what was added to the last one
    /// (body items and floating drawings are both appended until the page is finished).
    fn restore(&self, pb: &mut PageBuilder<'a>, ctx: &mut Ctx) {
        let (mut pages, mut layers) = (std::mem::take(&mut pb.pages), std::mem::take(&mut pb.layers));
        pages.truncate(self.pages);
        layers.truncate(self.pages);
        if let Some(pg) = pages.last_mut() {
            pg.items.truncate(self.items);
        }
        if let Some(layers) = layers.last_mut() {
            layers.truncate(self.layers);
        }
        *pb = self.pb.clone();
        (pb.pages, pb.layers) = (pages, layers);
        ctx.counters = self.counters.clone();
        ctx.eq_count = self.eq_count;
        ctx.fields.page = self.page_field;
    }
}

/// One balancing pass: blocks `first..end` laid out again from `snap` with the columns on `page`
/// ending `h` below `top`; true if the page's text fits them.
fn balance_pass<'a>(
    ctx: &mut Ctx,
    pb: &mut PageBuilder<'a>,
    snap: &Snap<'a>,
    (first, end): (usize, usize),
    (page, top, h): (usize, f32, f32),
    body_top: f32,
) -> bool {
    let relaxed = pb.relaxed;
    snap.restore(pb, ctx);
    pb.relaxed = relaxed;
    pb.balance = Some((page, h));
    pb.cap_columns();
    for block in first..end {
        match ctx.doc.body.get(block).map(|b| &**b) {
            Some(Block::Para(p)) => place_para(ctx, pb, p, block, body_top),
            Some(Block::Table(t)) => place_table(ctx, pb, t, block, body_top),
            None => break,
        }
        // Spilled onto another page: too short (and no need to lay out the rest).
        if pb.pages.len() > page + 1 {
            break;
        }
    }
    pb.balance = None;
    pb.cap_columns();
    pb.pages.len() == page + 1 && pb.content_bottom <= top + h + 0.5
}

/// Balancing lays out at most this many pages again per pass (a block reaching the last page
/// from further back is left unbalanced), so its cost stays a small multiple of one page.
const BALANCE_MAX_PAGES: usize = 16;
/// Passes of the binary search on the column height (enough for well under a point).
const BALANCE_PASSES: usize = 12;

/// Balance the columns on the last page of a section followed by a continuous break, as Word
/// does: lay blocks `first..end` out again from `snap` (taken before `first`) with the shortest
/// columns that still hold that page's text — a binary search on the column height, where a
/// height fits when nothing moves to another page and nothing (an unsplittable row, a line
/// taller than the column) runs past it. Keep-together, keep-with-next and widow/orphan control
/// apply as usual, so the columns may come out a little uneven. Not balanced: a page with an
/// explicit column break, which says where the columns end. Returns the text boxes laid out in the
/// passes thrown away.
fn balance_columns<'a>(ctx: &mut Ctx, pb: &mut PageBuilder<'a>, blocks: (usize, usize), snap: &Snap<'a>, body_top: f32) -> usize {
    let page = pb.pages.len().saturating_sub(1);
    let ncols = pb.cols.len().max(1) as f32;
    let top = pb.top;
    let full = pb.uncapped_bottom() - top;
    let used = pb.content_bottom.min(pb.uncapped_bottom()) - top;
    if pb.col_break_page == Some(page)
        || snap.pages == 0
        || (page + 1).saturating_sub(snap.pages) > BALANCE_MAX_PAGES
        || used <= 1.0
        || full <= 1.0
        || pb.cols.len() < 2
    {
        return 0;
    }
    let pass = |ctx: &mut Ctx, pb: &mut PageBuilder<'a>, h: f32| balance_pass(ctx, pb, snap, blocks, (page, top, h), body_top);
    // The text on the page fills `ncols` columns at least `used / ncols` high; the original layout
    // (`full`) fits, and so, nearly always, do columns as high as its tallest one.
    let mut lo = (used / ncols - 1.0).max(0.0);
    let mut hi = full;
    let mut last = None;
    let discard = |ctx: &Ctx| ctx.boxes.total().saturating_sub(snap.boxes);
    let mut thrown = discard(ctx);
    if used < full - 0.5 {
        let ok = pass(ctx, pb, used);
        if ok {
            hi = used;
        }
        last = Some((used, ok));
    }
    for _ in 0..BALANCE_PASSES {
        if hi - lo <= 1.0 {
            break;
        }
        let mid = (lo + hi) / 2.0;
        thrown = discard(ctx);
        let ok = pass(ctx, pb, mid);
        if ok {
            // (As high as its text: a shade less still takes that text, but not the next line in
            // another column.)
            hi = mid.max(pb.content_bottom - top);
        } else {
            lo = mid;
        }
        last = Some((mid, ok));
    }
    // End on the best height (the full column, as laid out first, when none was shorter).
    let mut fits = true;
    if last != Some((hi, true)) {
        thrown = discard(ctx);
        fits = pass(ctx, pb, hi);
        if !fits && hi < full {
            thrown = discard(ctx);
            fits = pass(ctx, pb, full);
        }
    }
    // The strict widow, orphan and keep rules can push text past even the full column. The layout
    // first made, without them, always fit it, so lay the page out as it was then rather than
    // leave the pass that spilled to a new page.
    if !fits {
        thrown = discard(ctx);
        pb.relaxed = true;
        pass(ctx, pb, full);
        pb.relaxed = false;
    }
    thrown
}

/// Place endnotes `ids` below the text so far: a separator (the document's own, else a short
/// line), then each note, moving to the next column or page when one doesn't fit.
fn place_endnotes(ctx: &mut Ctx, pb: &mut PageBuilder, ids: Vec<u32>, block: usize) {
    if ids.is_empty() || pb.web {
        return;
    }
    // The document's own endnote separator, else a short line.
    let width = pb.col_w();
    if let Some((items, h)) = ctx.doc.endnote_separators.separator.as_ref().map(|b| sep_box(ctx, b, width)) {
        let (x, y) = (pb.col_x(), pb.y);
        if let Some(pg) = pb.page() {
            pg.items.extend(items.into_iter().map(|mut it| {
                it.translate(x, y);
                it
            }));
        }
        pb.y += h;
    } else {
        pb.y += 12.0;
        let (x, ry) = (pb.col_x(), pb.y);
        if let Some(pg) = pb.page() {
            pg.items.push(Placed::Rule { x0: x, y0: ry, x1: x + NOTE_SEP_W, y1: ry, border: Border::single(0.5) });
        }
        pb.y += 8.0;
    }
    let mut added = 0usize;
    for id in ids {
        let Some(part) = ctx.doc.parts.get(&id) else { continue };
        let blocks = part.blocks.clone();
        let BoxLayout { items, height: h, .. } = layout_box(ctx, StoryRef::Part(id), &blocks, &[], pb.col_w(), None, 0, None);
        // A note longer than the room left continues at a line break in the next column or on
        // a new page (Word). Each page takes at least a line, so this ends; the page cap is a
        // backstop (the rest then runs off the last page).
        let mut note = NoteBox::new(id, items, h, false);
        loop {
            let room = pb.bottom - pb.y;
            let cut = if note.h <= room + 0.01 || added >= MAX_NOTE_PAGES {
                None
            } else {
                let cuts = note.cuts(false);
                match cuts.iter().rev().find(|&&c| c <= room + 0.01).or(cuts.first().filter(|_| pb.at_top())) {
                    Some(&c) => Some(c),
                    None if pb.at_top() => None,
                    None => {
                        pb.advance(block, pb.top);
                        added += 1;
                        continue;
                    }
                }
            };
            let (head, rest) = match cut {
                Some(c) => {
                    let (head, rest) = note.split(c);
                    (head, Some(rest))
                }
                None => (note, None),
            };
            let (x, y) = (pb.col_x(), pb.y);
            if let Some(pg) = pb.page() {
                for mut it in head.items {
                    it.translate(x, y);
                    pg.items.push(it);
                }
            }
            pb.y += head.h;
            let Some(rest) = rest else { break };
            note = rest;
            pb.advance(block, pb.top);
            added += 1;
        }
    }
    // What follows stands below the notes, not up against the paragraph above them.
    pb.prev = None;
}

fn item_bottom(y: f32, para: &ParaLayout, l0: usize, l1: usize) -> Option<f32> {
    let f = para.lines.get(l0)?;
    let l = para.lines.get(l1.checked_sub(1)?)?;
    Some(y + l.top + l.height - f.top)
}

/// A header or footer with nothing in it: one empty paragraph without borders or shading, as Word
/// leaves an unused one. Word doesn't move the body for it, however far it reaches (govuk-018:
/// the header distance is past the top margin and the body still starts at the margin). Empty
/// paragraphs added to make room do push it.
fn blank_story(doc: &Document, blocks: &Blocks) -> bool {
    // Word 2013 and earlier give even an unused header or footer its line: govuk-009's empty
    // header (saved by Word 2013) starts the body below it, at 41.0 pt, past the 21.3 pt margin,
    // and govuk-060's empty footer (Word 2010) keeps its footnotes above it in Word's PDFs, while
    // govuk-017's and govuk-018's (Word 2016 and later) don't move the body.
    if doc.settings.app_version.is_some_and(|v| v < 16) {
        return false;
    }
    match blocks.as_slice() {
        [b] => match &**b {
            Block::Para(p) => {
                p.text.is_empty() && p.objects.is_empty() && placeholder_style(doc, p.props.style.as_deref()) && {
                    let rp = doc.styles.resolve_para(&p.props);
                    rp.borders.is_none() && rp.shading.is_none()
                }
            }
            _ => false,
        },
        _ => false,
    }
}

/// Whether a section that starts on a new page needs a blank page first so it lands on the right
/// side of the sheet, and the page number it restarts at. `last`: the number of the page before
/// it (`None`: there is none, or the view has no printed pages).
/// - An odd- or even-page break counts on from the section before. A section that restarts its
///   numbering gets no blank page unless the document prints both sides (different odd and even
///   headers, or mirror margins); a restart at the wrong parity takes the next number.
/// - A next-page break needs one when it restarts at a number of the same parity as the page
///   before with different odd and even headers, and when it restarts at 1 after an odd page with
///   mirror margins (govuk-036, zenodo-114; in one column a next-column break too).
fn section_side(start: SectionStart, restart: Option<u32>, last: Option<u32>, even_odd: bool, mirror: bool) -> (bool, Option<u32>) {
    match start {
        SectionStart::OddPage | SectionStart::EvenPage => {
            let want_odd = start == SectionStart::OddPage;
            let next_odd = last.is_some_and(|l| l.is_multiple_of(2));
            let blank = last.is_some() && next_odd != want_odd && (restart.is_none() || even_odd || mirror);
            let own = restart.or(if last.is_none() { Some(1) } else { None });
            let moved = own.map(|n| if n.is_multiple_of(2) != want_odd { n } else { n.saturating_add(1) });
            // (Counting on from the page before needs no restart.)
            (blank, if restart.is_some() || moved != Some(1) { moved } else { None })
        }
        SectionStart::NextPage | SectionStart::NextColumn => {
            let same = |n: u32| last.is_some_and(|l| l.is_multiple_of(2) == n.is_multiple_of(2));
            (restart.is_some_and(|n| same(n) && (even_odd || (mirror && n == 1))), restart)
        }
        SectionStart::Continuous => (false, restart),
    }
}

/// Whether a paragraph in style `id` may be Word's unused header or footer: in the Header or
/// Footer style Word gives it (or no style). An empty paragraph someone set in another style is
/// there to make room: govuk-036's third section inherits a header holding one empty Body Text
/// paragraph (12 pt after), and Word's body starts below that line and its space after (61.25 pt,
/// past the 56.75 pt margin), where govuk-017's and govuk-018's empty Header paragraphs don't move
/// it.
fn placeholder_style(doc: &Document, id: Option<&str>) -> bool {
    let Some(id) = id else { return true };
    let name = doc.styles.get(id).map_or(id, |s| s.name.as_str());
    ["header", "footer"].iter().any(|n| name.eq_ignore_ascii_case(n) || id.eq_ignore_ascii_case(n))
}

/// Run `lay`, a layout that only measures, leaving the list and equation counters as they were.
fn uncounted<T>(ctx: &mut Ctx, lay: impl FnOnce(&mut Ctx) -> T) -> T {
    let before = (ctx.counters.clone(), ctx.eq_count);
    let out = lay(ctx);
    (ctx.counters, ctx.eq_count) = before;
    out
}

/// Where body text starts: the top margin, or below the header if it's taller.
fn body_top_for(ctx: &mut Ctx, si: usize, sect: &SectionProps, header: Option<u32>) -> f32 {
    // A margin set as exact (negative) holds whatever the header's height, which then runs over it.
    if sect.margin_top < 0.0 {
        return -sect.margin_top;
    }
    let Some(id) = header else { return sect.margin_top };
    let Some(part) = ctx.doc.parts.get(&id).filter(|p| !blank_story(ctx.doc, &p.blocks)) else { return sect.margin_top };
    let blocks = part.blocks.clone();
    // Placed as `headers_footers` draws it, so page-relative floats wrap the same way.
    let frame = PageFrame {
        sect,
        margin_area: None,
        origin: (sect.margin_left + sect.gutter, sect.header),
        number: ctx.fields.page,
        mirror: ctx.doc.settings.mirror_margins,
    };
    let track = std::mem::replace(&mut ctx.track_totals, false);
    // (Only measured: its lists and equations count when it is drawn.)
    let h = with_named(ctx, false, si, id, |ctx| {
        uncounted(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, Some(frame))).height
    });
    ctx.track_totals = track;
    // Word starts the body right below a header that reaches past the top margin, no gap; ODF
    // keeps the header's spacing.
    sect.margin_top.max(sect.header + h + band_gap(sect.header_gap))
}

/// ODF's spacing between a header or footer and the body, kept within a page.
fn band_gap(gap: f32) -> f32 {
    if gap.is_finite() { gap.clamp(0.0, 1584.0) } else { 0.0 }
}

/// Where the footer starts (as `headers_footers` places it), `f32::MAX` without one.
fn foot_top_for(ctx: &mut Ctx, si: usize, sect: &SectionProps, footer: Option<u32>) -> f32 {
    if sect.margin_bottom < 0.0 {
        return f32::MAX;
    }
    let Some(part) = footer.and_then(|id| ctx.doc.parts.get(&id).map(|p| (id, p))).filter(|(_, p)| !blank_story(ctx.doc, &p.blocks)) else {
        return f32::MAX;
    };
    let (id, blocks) = (part.0, part.1.blocks.clone());
    // A page total in the footer is filled in after pagination, like the header's: it doesn't
    // make the body lay out again.
    let track = std::mem::replace(&mut ctx.track_totals, false);
    let bl = with_named(ctx, true, si, id, |ctx| {
        uncounted(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, None))
    });
    ctx.track_totals = track;
    // The extra leading of multiple spacing under the footer's last line doesn't count: zenodo-106's
    // page number (11 pt at 1.15) leaves the body 1.9 pt more than its whole line box would, and
    // Word's lines of 1.15 spacing reach that far.
    let last = bl.items.iter().filter_map(|it| match it {
        Placed::Lines { para, l1, y, l0, .. } => para.lines.get(l1.checked_sub(1)?).map(|line| {
            let first_top = para.lines.get(*l0).map_or(0.0, |f| f.top);
            (y + line.top - first_top + line.height, line.height - line.fit_height(para.rp.line_spacing, true))
        }),
        _ => None,
    });
    let trailing = last
        .reduce(|a, b| if b.0 >= a.0 { b } else { a })
        .filter(|(bottom, _)| (*bottom - bl.height).abs() < 0.5)
        .map_or(0.0, |(_, extra)| extra.max(0.0));
    // A picture the footer's text wraps around counts down to its bottom: govuk-061's first-page
    // footer (one 15 pt line, a logo reaching 10.8 pt below it) leaves Word's body 773.5 pt deep, so
    // an empty 14.5 pt paragraph ending at 781.1 pt starts the next page in its PDF.
    // (Only one that starts beside the footer's text: zenodo-029's footer anchors a picture placed
    // from the page, hundreds of points away, which doesn't make the footer taller.)
    let wraps_bottom = bl
        .wraps
        .iter()
        .filter(|a| a.0.y >= -0.01 - bl.height && a.0.y <= bl.height)
        .map(|a| a.0.bottom())
        .filter(|b| b.is_finite())
        .fold(0.0f32, f32::max);
    // The blank paragraph after a framed page number leaves padding that can share
    // space with the body above it. The footer itself still anchors at its full height.
    let frame_padding = blocks
        .windows(2)
        .find_map(|pair| {
            let [first, next] = pair else { return None };
            let (Block::Para(framed), Block::Para(blank)) = (&**first, &**next) else { return None };
            (blank.text.trim().is_empty() && blank.objects.is_empty() && ctx.resolved(framed).frame.is_some())
                .then(|| ctx.resolved_spaced(blank).space_before.max(0.0) / 4.0)
        })
        .unwrap_or(0.0);
    // Half of a top border's stroke stands above the footer's box.
    let stroke = bl
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Rule { y0, y1, border, .. } if (y0 - y1).abs() < 0.01 => Some(border.width / 2.0 - y0),
            _ => None,
        })
        .fold(0.0f32, f32::max)
        .min(12.0);
    sect.page_h
        - sect.footer
        - stroke
        - (bl.height - trailing - frame_padding).max(wraps_bottom.min(sect.page_h)).max(if bl.reach_above > 0.0 {
            bl.height + bl.reach_above
        } else {
            0.0
        })
}

/// Wrapping drawings and tables in a header also keep the body clear of their contour, and so do
/// a footer's floating tables placed from the page. Keep the layout once per page, without
/// advancing the body's lists, equation numbers or text-box budget.
fn page_wraps(ctx: &mut Ctx, pb: &PageBuilder) -> Arc<PageWraps> {
    if pb.web || ctx.opts.view == ViewMode::Read {
        return Arc::default();
    }
    let Some(page) = pb.pages.last() else { return Arc::default() };
    let first = pb.pages.iter().rev().nth(1).is_none_or(|prev| prev.section != page.section) && starts_its_own_page(&ctx.sections, page.section);
    let key = (page.section, page.number, first);
    if let Some(wraps) = ctx.page_wraps.get(&key) {
        return wraps.clone();
    }
    let Some((_, sect)) = ctx.sections.get(page.section).copied() else { return Arc::default() };
    if sect.text_direction.is_turned() {
        return Arc::default();
    }
    let even = ctx.doc.settings.even_odd_headers && page.number % 2 == 0;
    let pick = |sets: &[HeaderSet]| {
        let set = sets.get(page.section).copied().unwrap_or_default();
        if sect.title_page && first {
            set.first
        } else if even {
            set.even.or(set.default)
        } else {
            set.default
        }
    };
    let (header, footer) = (pick(&ctx.heads), pick(&ctx.feet));
    let body = (page.body.y, page.body.bottom());
    let mut wraps = PageWraps::default();
    if let Some(id) = header {
        let set = ctx.heads.get(page.section).copied().unwrap_or_default();
        let slot = if sect.title_page && first { HfSlot::First } else { HfSlot::Default };
        let measured = measured_for_body(sect, set, slot, id);
        with_named(ctx, false, page.section, id, |ctx| part_wraps(ctx, id, sect, page.number, false, (body, measured), &mut wraps));
    }
    if let Some(id) = footer {
        with_named(ctx, true, page.section, id, |ctx| part_wraps(ctx, id, sect, page.number, true, (body, false), &mut wraps));
    }
    let wraps = Arc::new(wraps);
    ctx.page_wraps.insert(key, wraps.clone());
    wraps
}

/// Whether `body_top_for` measured header `id` (the first or default part, with the declared
/// margins) for the page it shows on: an even page can use the default one too. A turned section
/// or an exact (negative) top margin has a fixed body top.
fn measured_for_body(sect: &SectionProps, set: HeaderSet, slot: HfSlot, id: u32) -> bool {
    if sect.margin_top < 0.0 || sect.text_direction.is_turned() {
        return false;
    }
    let measured = if slot == HfSlot::First { set.first } else { set.default };
    measured == Some(id)
}

/// Lay a header out with `frame`. When it was `measured` for the body and grows past `body_top`
/// here, it is laid out again with the declared margins, and that layout kept if it is shorter;
/// only the layout kept advances the list counters and equation numbers.
fn lay_header_box(
    ctx: &mut Ctx,
    frame: PageFrame<'_>,
    body_top: f32,
    measured: bool,
    lay: impl Fn(&mut Ctx, PageFrame<'_>) -> BoxLayout,
) -> BoxLayout {
    let before = (ctx.counters.clone(), ctx.eq_count);
    let laid = lay(ctx, frame);
    if measured && frame.origin.1 + laid.height > body_top + 0.01 {
        let rendered = (std::mem::replace(&mut ctx.counters, before.0), ctx.eq_count);
        ctx.eq_count = before.1;
        let again = lay(ctx, PageFrame { margin_area: None, ..frame });
        if again.height < laid.height - 0.01 {
            return again;
        }
        (ctx.counters, ctx.eq_count) = rendered;
    }
    laid
}

/// The Margin anchor area down the page, start and extent: the rendered body when `f` has one
/// (both edges: Word centres a header picture between the body's top and the footer's top, not
/// down to the declared bottom margin), else the declared margins; at least 18 pt.
fn margin_y(f: &PageFrame) -> (f32, f32) {
    match f.margin_area {
        Some((top, bottom)) => (top, (bottom - top).max(18.0)),
        None => (f.sect.margin_top.abs(), f.sect.text_height()),
    }
}

/// Add what header or footer `id` keeps clear on page `number` to `wraps` ([`page_wraps`]).
/// (`body`: the body's top and bottom there; `measured`: see [`measured_for_body`].)
fn part_wraps(ctx: &mut Ctx, id: u32, sect: &SectionProps, number: u32, footer: bool, (body, measured): ((f32, f32), bool), wraps: &mut PageWraps) {
    let Some(part) = ctx.doc.parts.get(&id) else { return };
    let from_page = |b: &Arc<Block>| {
        let float = b.as_table().and_then(|t| t.props.float);
        float.is_some_and(|f| matches!(f.v_rel, Anchor::Page | Anchor::Margin))
    };
    if footer && !part.blocks.iter().any(from_page) {
        return;
    }
    let blocks = part.blocks.clone();
    let x = sect.margin_left + sect.gutter;
    let counters = std::mem::take(&mut ctx.counters);
    let boxes = std::mem::take(&mut ctx.boxes);
    let chains = std::mem::take(&mut ctx.chains);
    let grid = std::mem::take(&mut ctx.grid);
    let fields = ctx.fields.clone();
    let eq_count = ctx.eq_count;
    let track = std::mem::replace(&mut ctx.track_totals, false);
    ctx.fields.page = number;
    ctx.fields.page_format = sect.page_num_format;
    let (number, mirror) = (ctx.fields.page, ctx.doc.settings.mirror_margins);
    let lay = |ctx: &mut Ctx, frame: Option<PageFrame<'_>>| layout_box(ctx, StoryRef::Part(id), &blocks, &[], sect.text_width(), None, 0, frame);
    // A footer stands as [`headers_footers`] places it.
    let top = if footer { sect.page_h - sect.footer - lay(ctx, None).height } else { sect.header };
    let area = (!footer).then_some(body);
    let frame = PageFrame { sect, margin_area: area, origin: (x, top), number, mirror };
    let laid = if footer { lay(ctx, Some(frame)) } else { lay_header_box(ctx, frame, body.0, measured, |ctx, frame| lay(ctx, Some(frame))) };
    ctx.counters = counters;
    ctx.boxes = boxes;
    ctx.chains = chains;
    ctx.grid = grid;
    ctx.fields = fields;
    ctx.eq_count = eq_count;
    ctx.track_totals = track;
    let on_page = |mut r: Rect| {
        r.x += x;
        r.y += top;
        r
    };
    let tables = laid.page_tables.into_iter().map(on_page);
    let first = wraps.tables.len();
    wraps.tables.extend(tables);
    if footer {
        wraps.areas.extend(wraps.tables.iter().skip(first).map(|r| (*r, false, None, WrapText::BothSides, AreaKind::Table)));
    } else {
        wraps.areas.extend(laid.wraps.into_iter().map(|(r, a, b, c, k)| (on_page(r), a, b, c, k)));
    }
}

/// Whether the paragraph before was a list item, and whether its space after is automatic (HTML):
/// automatic spacing isn't put between the items of a list.
#[derive(Clone, Copy, Debug)]
struct PrevList {
    is_list: bool,
    after_auto: bool,
}

/// Where a box of laid-out items sits on its page, for floating objects positioned relative to
/// the page or its margins.
#[derive(Clone, Copy)]
struct PageFrame<'a> {
    sect: &'a SectionProps,
    /// The Margin anchor area's top and bottom when they are the rendered body's rather than the
    /// declared margins: a header that reaches past its margin moves the area Word measures from.
    margin_area: Option<(f32, f32)>,
    /// Page position of the box's (0, 0); (0, 0) for body text.
    origin: (f32, f32),
    /// The page's number, and whether the document's margins are mirrored on even pages.
    number: u32,
    mirror: bool,
}

impl PageFrame<'_> {
    fn even(&self) -> bool {
        self.number.is_multiple_of(2)
    }

    /// The widths of the page's left and right margins (the gutter is on the inside), and how far
    /// `mirror_even_pages` moves what is laid out on it.
    fn sides(&self) -> (f32, f32, f32) {
        let (inside, outside) = (self.sect.margin_left + self.sect.gutter, self.sect.margin_right);
        let shift = outside - inside;
        if self.mirror && self.even() && shift.is_finite() { (outside, inside, shift) } else { (inside, outside, 0.0) }
    }

    /// Alignment `a` across the page: inside and outside become right and left on an even page.
    fn h_align(frame: Option<&Self>, a: Option<FloatAlign>) -> Option<FloatAlign> {
        match a {
            Some(FloatAlign::Inside) if frame.is_some_and(Self::even) => Some(FloatAlign::End),
            Some(FloatAlign::Outside) if frame.is_some_and(Self::even) => Some(FloatAlign::Start),
            a => a,
        }
    }
}

/// The page `pb` is filling, for placing floating objects on it.
fn page_frame<'a>(pb: &PageBuilder<'a>, mirror: bool) -> PageFrame<'a> {
    PageFrame { sect: pb.sect, margin_area: None, origin: (0.0, 0.0), number: pb.number, mirror }
}

/// What a share of `from` is a share of on the page `f`, across (`across`) or down: the page's
/// width or height, the text area's, or a margin's own. Across, the inside margin is the right
/// one on an odd page and the left one on an even page (left and right swap with mirror margins);
/// down, both the inside and the outside one are the top margin on an odd page and the bottom one
/// on an even page.
fn share_base(f: &PageFrame, from: doc4me_doc::para::SizeFrom, across: bool) -> f32 {
    use doc4me_doc::para::SizeFrom;
    let s = f.sect;
    let even = f.number.is_multiple_of(2);
    let (mut left, mut right) = (s.margin_left + s.gutter, s.margin_right);
    if even && f.mirror {
        std::mem::swap(&mut left, &mut right);
    }
    let (top, bottom) = (s.margin_top.abs(), s.margin_bottom.abs());
    match (from, across) {
        (SizeFrom::Page, true) | (SizeFrom::TopMargin | SizeFrom::BottomMargin, true) => s.page_w,
        (SizeFrom::Page, false) | (SizeFrom::LeftMargin | SizeFrom::RightMargin, false) => s.page_h,
        (SizeFrom::Margin, true) => s.text_width(),
        (SizeFrom::Margin, false) => s.page_h - top - bottom,
        (SizeFrom::LeftMargin, true) => left,
        (SizeFrom::RightMargin, true) => right,
        (SizeFrom::InsideMargin, true) => {
            if even {
                left
            } else {
                right
            }
        }
        (SizeFrom::OutsideMargin, true) => {
            if even {
                right
            } else {
                left
            }
        }
        (SizeFrom::TopMargin, false) => top,
        (SizeFrom::BottomMargin, false) => bottom,
        (SizeFrom::InsideMargin | SizeFrom::OutsideMargin, false) => {
            if even {
                bottom
            } else {
                top
            }
        }
    }
}

/// The size floating object `o`, `w` by `h` and placed as `float`, is drawn at on the page
/// `frame`: its own, or its share of the page or a margin (`wp14:sizeRelH`, `wp14:sizeRelV`; none
/// without a page, as in a table cell); then for a text box that resizes to fit its text, as tall
/// as its text is at that width.
fn drawn_size(ctx: &mut Ctx, frame: Option<PageFrame>, o: &InlineObject, w: f32, h: f32, float: &Float, depth: usize) -> (f32, f32) {
    let (w, h) = relative_size(frame, w, h, float);
    textbox::auto_size(ctx, o, w, h, depth)
}

/// `w` by `h`, or the share of the page `frame` or a margin `float` gives a side.
fn relative_size(frame: Option<PageFrame>, w: f32, h: f32, float: &Float) -> (f32, f32) {
    let share = |rel: Option<doc4me_doc::para::RelSize>, across: bool| frame.and_then(|f| rel.and_then(|r| r.of(share_base(&f, r.from, across))));
    let (rw, rh) = (share(float.rel_w, true), share(float.rel_h, false));
    // A share reaches past the 4000 pt an object's own size stops at.
    let own = |v: f32| doc4me_geom::finite(v).min(4000.0);
    (rw.unwrap_or(own(w)), rh.unwrap_or(own(h)))
}

/// A floating (not inline) picture, chart or shape: its size and placement.
fn floating(o: &InlineObject) -> Option<(f32, f32, &Float)> {
    o.frame().filter(|(_, _, float)| float.wrap != Wrap::Inline)
}

/// Where a floating object goes, in the coordinates of the box `frame` places on the page.
/// `col` is the column (or cell) left edge and width, `y0` the anchor paragraph's top. Without a
/// frame (table cells, text boxes, notes) positions relative to the page or margins fall back
/// to the box itself. `cell_end`: in a table cell, the cell's end margin (see below).
fn float_rect(frame: Option<PageFrame>, col: (f32, f32), y0: f32, w: f32, h: f32, float: &Float, cell_end: Option<f32>) -> Rect {
    let (w, h) = (w.clamp(0.0, doc4me_doc::para::MAX_SHARE_LEN), h.clamp(0.0, doc4me_doc::para::MAX_SHARE_LEN));
    // Each axis: the reference area's start and extent, in page coordinates.
    // Across, as laid out before an even page is mirrored (less the shift it then gets).
    let page_x = |f: &PageFrame| {
        let (s, even) = (f.sect, f.even());
        let (left, right, shift) = f.sides();
        let (start, extent) = match float.h_rel {
            Anchor::Page => (0.0, s.page_w),
            Anchor::Margin => (left, s.text_width()),
            Anchor::LeftMargin => (0.0, left),
            Anchor::RightMargin => (s.page_w - right, right),
            Anchor::InsideMargin if even => (s.page_w - right, right),
            Anchor::OutsideMargin if !even => (s.page_w - right, right),
            Anchor::InsideMargin | Anchor::OutsideMargin => (0.0, left),
            _ => return None,
        };
        Some((start - shift, extent))
    };
    let page_y = |f: &PageFrame| {
        let s = f.sect;
        match float.v_rel {
            Anchor::Page => Some((0.0, s.page_h)),
            Anchor::Margin => Some(margin_y(f)),
            Anchor::TopMargin | Anchor::InsideMargin => Some((0.0, s.margin_top.abs())),
            Anchor::BottomMargin | Anchor::OutsideMargin => Some((s.page_h - s.margin_bottom.abs(), s.margin_bottom.abs())),
            _ => None,
        }
    };
    let hx = frame.and_then(|f| page_x(&f).map(|(a, e)| (a - f.origin.0, e))).unwrap_or(col);
    let page_area = frame.and_then(|f| page_y(&f).map(|(a, e)| (a - f.origin.1, e)));
    let vy = page_area.unwrap_or((y0, 0.0));
    // With no page to measure from (a table cell) there is no area to align in either: the object
    // starts where the text is, not above it.
    let no_area = page_area.is_none() && !matches!(float.v_rel, Anchor::Paragraph | Anchor::Line | Anchor::Column | Anchor::Character);
    let v_align = if no_area { None } else { float.v_align };
    let y_off = if no_area && float.v_align.is_some() { 0.0 } else { float.y };
    let h_align = PageFrame::h_align(frame.as_ref(), float.h_align);
    let mut x = align_in(hx, float.x, w, h_align);
    // In a table cell (`cell_end`: how far the cell reaches past `col`'s end, its end margin), Word
    // keeps a text-wrapping object placed at an offset from the column inside the cell: one that
    // would run past the cell's edge moves back until its right edge meets it (zenodo-157: Square
    // pictures 273.6 pt into a 453 pt cell end at the cell's right edge, 523.9 pt, in Word's PDF).
    // Objects text doesn't wrap around, and ones wider than the cell, keep their offset. So does
    // one placed from the margin, which a cell measures from its text as well (zenodo-053: a
    // Square photo 243 pt from the margin in a cell ending at 538.2 pt ends there in Word's PDF).
    let wraps = matches!(float.wrap, Wrap::Square | Wrap::Tight | Wrap::Through | Wrap::TopAndBottom);
    if let Some(end) = cell_end.filter(|e| e.is_finite())
        && wraps
        && matches!(float.h_rel, Anchor::Column | Anchor::Margin)
        && float.h_align.is_none()
    {
        let right = col.0 + col.1 + end.clamp(0.0, 1584.0);
        if x + w > right && w <= right - col.0 {
            x = right - w;
        }
    }
    Rect::new(x, align_in(vy, y_off, h, v_align), w, h)
}

/// Where an object of `size` starts on one axis of `area` (start, extent): at `offset` from the
/// area's start, or aligned in it when `align` is set.
fn align_in((start, extent): (f32, f32), offset: f32, size: f32, align: Option<FloatAlign>) -> f32 {
    match align {
        None => start + if offset.is_finite() { offset.clamp(-31_680.0, 31_680.0) } else { 0.0 },
        Some(FloatAlign::Start | FloatAlign::Inside) => start,
        Some(FloatAlign::Center) => start + (extent - size) / 2.0,
        Some(FloatAlign::End | FloatAlign::Outside) => start + extent - size,
    }
}

/// What a [`WrapArea`] is around: how narrow a gap beside it text goes into depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AreaKind {
    /// A Square or Top and Bottom object, or a text frame.
    Object,
    /// A Tight or Through object.
    Tight,
    Table,
}

/// An area text keeps clear of: its bounds, whether text may only go above and below it, and
/// (Tight and Through wrapping) the outline text follows inside it, and the sides text may go on.
type WrapArea = (Rect, bool, Option<Arc<contour::Contour>>, WrapText, AreaKind);

/// The area text keeps clear of around a floating object at `r` (its rectangle grown by the
/// distances from text; Tight and Through: around `outline`, unit coordinates across `r`, when
/// it has one), and whether text may only go above and below it. `None` when text flows over
/// or under the object.
fn wrap_area(r: Rect, float: &Float, outline: Option<&[(f32, f32)]>) -> Option<WrapArea> {
    let tight = matches!(float.wrap, Wrap::Tight | Wrap::Through);
    if matches!(float.wrap, Wrap::Inline | Wrap::BehindText | Wrap::InFrontOfText) {
        return None;
    }
    if matches!(float.wrap, Wrap::Tight | Wrap::Through)
        && let Some((area, c)) = outline.and_then(|o| contour::contour_area(r, float, o))
    {
        return Some((area, false, Some(Arc::new(c)), float.wrap_text, AreaKind::Tight));
    }
    let d = |v: f32| if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 };
    // Square and Top and Bottom wrapping also keep the text outside the room the object's effects
    // take around it (a shadow, a glow, a thick outline).
    let [el, et, er, eb] = if matches!(float.wrap, Wrap::Square | Wrap::TopAndBottom) { float.effect_extent() } else { [0.0; 4] };
    let (left, right, top, bottom) = (d(float.dist) + el, d(float.dist) + er, d(float.dist_top) + et, d(float.dist_bottom) + eb);
    // A rotated object keeps text clear of its rotated bounds.
    let r = float.spin().bounds(r);
    Some((
        Rect::new(r.x - left, r.y - top, r.w + left + right, r.h + top + bottom),
        float.wrap == Wrap::TopAndBottom,
        None,
        float.wrap_text,
        if tight { AreaKind::Tight } else { AreaKind::Object },
    ))
}

/// [`wrap_area`] of a drawing in `doc`: before Word 2013's layout (compatibility mode 14 and
/// below) text comes as close above and below a Tight or Through object as if its distances from
/// text there were 0; those at its sides still count.
fn drawing_wrap_area(doc: &Document, r: Rect, float: &Float, outline: Option<&[(f32, f32)]>) -> Option<WrapArea> {
    if matches!(float.wrap, Wrap::Tight | Wrap::Through) && doc.settings.compat_mode < doc4me_doc::COMPAT_MODE_CURRENT {
        return wrap_area(r, &Float { dist_top: 0.0, dist_bottom: 0.0, ..float.clone() }, outline);
    }
    wrap_area(r, float, outline)
}

/// Wrap areas relative to a paragraph whose column starts at `x0` and whose top is `y0`.
fn rel_exclusions(excl: &[WrapArea], x0: f32, y0: f32) -> Vec<para::Exclusion> {
    excl.iter()
        .map(|(r, tb, c, side, kind)| para::Exclusion {
            top: r.y - y0,
            bottom: r.bottom() - y0,
            left: r.x - x0,
            right: r.right() - x0,
            top_bottom: *tb,
            contour: c.clone(),
            side: *side,
            table: *kind == AreaKind::Table,
            tight: *kind == AreaKind::Tight,
        })
        .filter(|e| e.bottom > 0.0)
        .collect()
}

/// The room above a paragraph's first line when a top-and-bottom object of `excl` reaches into the
/// `before` points of space above it, or into the line (about `line` tall): the line starts below
/// the object and the space before again, as in Word. The paragraph's text box starts at
/// `(x0, y0)` and is `width` wide.
fn space_band(excl: &[WrapArea], (x0, y0): (f32, f32), width: f32, before: f32, line: f32) -> Option<para::Exclusion> {
    if before <= 0.0 {
        return None;
    }
    let over = |a: &&WrapArea| a.1 && a.0.x < x0 + width && a.0.right() > x0 && a.0.y.is_finite() && a.0.bottom().is_finite();
    let mut top = 0.0f32;
    // Each round passes at least one object.
    for _ in 0..50 {
        let (from, to) = (y0 + top - before, y0 + top + line.max(1.0));
        let hit = excl.iter().filter(over).filter(|a| a.0.bottom() > from + 0.01 && a.0.y < to).map(|a| a.0.bottom() - y0 + before);
        match hit.reduce(f32::max) {
            Some(below) if below > top + 0.01 => top = below,
            _ => break,
        }
    }
    (top > 0.0).then_some(para::Exclusion {
        top: 0.0,
        bottom: top,
        left: 0.0,
        right: width,
        top_bottom: true,
        contour: None,
        side: WrapText::BothSides,
        table: false,
        tight: false,
    })
}

/// The items drawing floating object `o` at `rect` (a group: its members), turned by its own
/// spin inside `outer` (its group's, about `outer`'s centre point).
fn float_items(o: &InlineObject, rect: Rect, outer: (Spin, Point), story: StoryRef, path: &[u32], off: usize) -> Vec<Placed> {
    let own = o.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    let (ospin, oc) = outer;
    let rect = carried(rect, ospin, oc);
    let spin = own.within(ospin);
    match o {
        InlineObject::Image { media, crop, .. } => {
            vec![Placed::Image { rect, media: media.clone(), crop: *crop, story, path: Path(path.to_vec()), off, spin }]
        }
        InlineObject::Shape { kind, fill, stroke, stroke_width, effects, freeform, extra, .. } => {
            vec![Placed::Shape {
                rect,
                kind: *kind,
                fill: *fill,
                stroke: *stroke,
                stroke_width: *stroke_width,
                effects: *effects,
                freeform: freeform.clone(),
                spin,
                extra: extra.clone(),
            }]
        }
        InlineObject::Graphic { graphic, .. } => {
            vec![Placed::Graphic { rect, graphic: graphic.clone(), story, path: Path(path.to_vec()), off, spin }]
        }
        InlineObject::Group { .. } => {
            let centre = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            match o.canvas_style() {
                // A Drawing Canvas: its background and outline, then its members clipped to its
                // frame, all turned together: the members sit in the unturned frame and the clip
                // carries the turn (drawn as the turn around the clip).
                Some(c) => {
                    let members = group_members(o, rect)
                        .into_iter()
                        .flat_map(|(r, m)| float_items(m, r, (Spin::default(), centre), story, path, off))
                        .collect();
                    vec![
                        Placed::Shape {
                            rect,
                            kind: doc4me_doc::para::ShapeKind::Rectangle,
                            fill: c.fill,
                            stroke: c.stroke,
                            stroke_width: c.stroke_width,
                            effects: Default::default(),
                            freeform: None,
                            spin,
                            extra: Default::default(),
                        },
                        Placed::Clip { rect, spin, items: members },
                    ]
                }
                None => group_members(o, rect).into_iter().flat_map(|(r, c)| float_items(c, r, (spin, centre), story, path, off)).collect(),
            }
        }
        _ => Vec::new(),
    }
}

/// `rect` moved (not turned) to where `spin` about `centre` takes its centre: a group member's
/// frame inside its turned group.
fn carried(rect: Rect, spin: Spin, centre: Point) -> Rect {
    let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
    let (nx, ny) = spin.apply(centre.x, centre.y, cx, cy);
    Rect::new(rect.x + nx - cx, rect.y + ny - cy, rect.w, rect.h)
}

/// A group's members, each with its rectangle when the group is at `rect`.
fn group_members(o: &InlineObject, rect: Rect) -> Vec<(Rect, &InlineObject)> {
    // Hidden members aren't placed (nor their text boxes laid out).
    o.group_rects(rect.x, rect.y, rect.w, rect.h)
        .into_iter()
        .filter(|(_, c)| !c.is_hidden())
        .map(|([x, y, w, h], c)| (Rect::new(x, y, w, h), c))
        .collect()
}

/// [`group_members`] that are text boxes.
pub(crate) fn group_text_boxes<'a>(doc: &Document, o: &'a InlineObject, rect: Rect) -> Vec<(Rect, &'a InlineObject)> {
    let is_box = |c: &InlineObject| c.text_box().is_some_and(|id| doc.parts.get(&id).is_some_and(|p| p.kind == doc4me_doc::PartKind::TextBox));
    group_members(o, rect).into_iter().filter(|(_, c)| is_box(c)).collect()
}

/// Wrap areas a page starts with: by page index, the floating objects (block, object
/// index) placed above the top of their anchor paragraph, with text before it on the page, and
/// their areas. Layout places a float only when it reaches its anchor, so the text above that
/// was laid out without it: the pass is done again with these known from the page's start.
type EarlyFloats = HashMap<usize, Vec<(usize, usize, WrapArea)>>;

/// Layout passes made again at most for [`EarlyFloats`] (a float moving with the text it pushes
/// down may move again). The pass after the last one keeps each float clear of the text laid
/// out before it ([`settle_early`]).
const MAX_REWRAP_PASSES: usize = 3;

/// Whether the text kept clear of `seed` is kept clear of `area` too: the same table-contact
/// rule and wrap side, `area` inside `seed`, and no outline on `seed` other than `area`'s own
/// in the same place.
fn covers(seed: &WrapArea, area: &WrapArea) -> bool {
    let (s, r) = (seed.0, area.0);
    let inside = r.x >= s.x - 0.5 && r.y >= s.y - 0.5 && r.right() <= s.right() + 0.5 && r.bottom() <= s.bottom() + 0.5;
    let same_place = (r.x - s.x).abs() < 0.5 && (r.y - s.y).abs() < 0.5 && (r.w - s.w).abs() < 0.5 && (r.h - s.h).abs() < 0.5;
    let outline = seed.2.is_none() || (same_place && seed.2 == area.2);
    seed.4 == area.4 && (seed.3 == area.3 || seed.1) && (seed.1 || !area.1) && inside && outline
}

/// In a pass no other follows ([`MAX_REWRAP_PASSES`]), a float at `r` with wrap area `area`
/// placed above the top of its paragraph (`top`), beside text laid out before it, that the page
/// did not start with room for: it moves into the room the page started with for it (`seed`), or
/// else down to its paragraph's top, so no text laid out before it runs under it. `wrap` gives
/// the wrap area of a rectangle.
fn settle_early(
    r: Rect,
    area: Option<WrapArea>,
    seed: Option<&WrapArea>,
    top: f32,
    wrap: impl Fn(Rect) -> Option<WrapArea>,
) -> (Rect, Option<WrapArea>) {
    let Some(a) = area.as_ref().filter(|a| a.0.y < top - 0.5) else { return (r, area) };
    if seed.is_some_and(|s| covers(s, a)) {
        return (r, area);
    }
    if let Some(s) = seed {
        let moved = Rect { x: r.x + (s.0.x - a.0.x), y: r.y + (s.0.y - a.0.y), ..r };
        let moved_area = wrap(moved);
        if moved_area.as_ref().is_some_and(|m| covers(s, m)) {
            return (moved, moved_area);
        }
    }
    let down = Rect { y: r.y + (top - a.0.y), ..r };
    (down, wrap(down))
}

/// The early floats a pass found, `found`, are all among those the pass started with, `early`,
/// each inside the area the page started with for it.
fn early_covered(found: &EarlyFloats, early: &EarlyFloats) -> bool {
    found.iter().all(|(page, v)| {
        v.iter().all(|(b, k, area)| early.get(page).is_some_and(|w| w.iter().any(|(eb, ek, seed)| (eb, ek) == (b, k) && covers(seed, area))))
    })
}

/// Adds the early floats a pass found to those pages start with. Nothing is taken away:
/// a float whose wrap area pushes its own anchor onto the next page has no settled place (back
/// on the first page, its anchor fits there again), so the first page keeps the room it was
/// given and the float goes on the next, rather than the passes swapping between the two. A
/// float found somewhere else on the same page keeps text clear of both places (one plain
/// rectangle around them), so the areas only grow.
fn merge_early(early: &mut EarlyFloats, found: EarlyFloats) {
    for (page, v) in found {
        let have = early.entry(page).or_default();
        for (b, k, area) in v {
            match have.iter_mut().find(|(eb, ek, _)| (*eb, *ek) == (b, k)) {
                Some((_, _, seed)) if !covers(seed, &area) => {
                    let beside = seed.3 == area.3 && !seed.1 && !area.1;
                    *seed = (seed.0.union(&area.0), !beside, None, area.3, area.4);
                }
                Some(_) => {}
                None => have.push((b, k, area)),
            }
        }
    }
}

/// Position the floating objects anchored in `p` for a paragraph whose text starts at `y0` in
/// the current column, add their wrap areas to the page (replacing any from an earlier attempt,
/// from `excl_mark` on) and lay the paragraph out around them, with its list `label`. The
/// floats in `skip` go on a later page ([`LateFloats`]) and are left out here.
fn anchor_floats(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    p: &Paragraph,
    (y0, band, before): (f32, f32, f32),
    excl_mark: usize,
    label: &Option<(String, Level)>,
    skip: &[usize],
    block: usize,
) -> (AnchoredFloats, Arc<ParaLayout>, Vec<para::Exclusion>) {
    // `y0` is where the paragraph's text box starts, `before` (its space before) under its top,
    // where its floats are positioned from; its lines start `band` lower, below its top border.
    // (A mark from a page before may be short of the areas this page started with.)
    pb.excl.truncate(excl_mark.max(pb.seeded));
    ctx.fields.page = pb.number;
    let (col_x, width) = (pb.col_x(), pb.col_w());
    let before = before.max(0.0);
    let mut rects = AnchoredFloats::new();
    // The wrap area each float added, by object index.
    let mut areas: HashMap<usize, usize> = HashMap::new();
    let frame = page_frame(pb, ctx.doc.settings.mirror_margins);
    if !pb.web {
        // An object left out of the layout (hidden, or deleted in the final text) is not placed, so
        // it takes no room either.
        let left_out = left_out_objects(ctx.doc, p, None, ctx.opts.show_hidden, ctx.hide_deleted);
        let has_floats = p.objects.iter().any(|o| floating(o).is_some());
        // Paragraph-relative places count from above the space before. (And whether text was placed
        // before it on the page.)
        let top = y0 - before;
        let text_before = top > pb.top + 0.5 || pb.col > 0;
        let page = pb.pages.len().saturating_sub(1);
        let early = if has_floats { pb.early.get(&page) } else { None };
        for (oi, o) in p.objects.iter().enumerate() {
            let Some((w, h, float)) = floating(o) else { continue };
            if left_out(oi) || skip.contains(&oi) {
                ctx.floats_above.remove(&(block, oi));
                continue;
            }
            let (w, h) = drawn_size(ctx, Some(frame), o, w, h, float, 0);
            let mut r = float_rect(Some(frame), (col_x, width), top, w, h, float, None);
            let outline = ctx.wrap_outline(o);
            let outline = outline.as_deref().map(|v| v.as_slice());
            let doc = ctx.doc;
            let mut area = drawing_wrap_area(doc, r, float, outline);
            let at = early.and_then(|v| v.iter().position(|(b, k, _)| (*b, *k) == (block, oi)));
            if pb.settle && text_before {
                let seed = at.and_then(|k| early?.get(k)).map(|(_, _, a)| a);
                (r, area) = settle_early(r, area, seed, top, |r| drawing_wrap_area(doc, r, float, outline));
            }
            rects.insert(oi, (r, None));
            // Above the paragraph, beside text laid out before it: the page is laid out again with
            // it known from the start.
            let above = area.as_ref().filter(|a| text_before && a.0.y < top - 0.5).map(|a| (page, a.clone()));
            ctx.floats_above.insert((block, oi), above);
            if let Some(area) = area {
                // In the place the page started with for it, or a new one.
                if let Some((k, slot)) = at.filter(|k| *k < pb.seeded).and_then(|k| Some((k, pb.excl.get_mut(k)?))) {
                    *slot = area;
                    areas.insert(oi, k);
                } else {
                    areas.insert(oi, pb.excl.len());
                    pb.excl.push(area);
                }
            }
        }
    }
    let mut rel = rel_exclusions(&pb.excl, col_x, y0 + band);
    rel.extend(rel_exclusions(&page_wraps(ctx, pb).areas, col_x, y0 + band));
    let mut pl = ctx.para_labelled(p, width, None, &rel, label.clone());
    if let Some(band) = space_band(&pb.excl, (col_x, y0 + band), width, before, pl.row_est) {
        rel.push(band);
        pl = ctx.para_labelled(p, width, None, &rel, label.clone());
    }
    // A float set above the paragraph goes up from its first line, also when another object has
    // pushed that line down, as in Word.
    let lead = pl.lines.first().map_or(0.0, |l| l.top.max(0.0));
    if !pb.web && lead > 0.0 {
        let line = y0 + band + lead - 0.5;
        for (oi, o) in p.objects.iter().enumerate() {
            let Some((_, _, float)) = floating(o) else { continue };
            if float.y >= 0.0 || !matches!(float.v_rel, Anchor::Paragraph | Anchor::Column) {
                continue;
            }
            let Some(placed) = rects.get_mut(&oi) else { continue };
            let r = placed.0;
            let area = areas.get(&oi).and_then(|k| pb.excl.get_mut(*k));
            let bottom = area.as_ref().map_or(r.bottom(), |a| a.0.bottom());
            let y = float_rect(Some(frame), (col_x, width), y0 - before + lead, r.w, r.h, float, None).y;
            // Not one beside or below the line, nor one that would then cover it: the text is
            // already laid out without it there.
            if bottom >= line || (area.is_some() && bottom + (y - r.y) > line) {
                continue;
            }
            if let Some(a) = area {
                a.0.y += y - r.y;
            }
            *placed = (Rect { y, ..r }, Some(y0 - before + lead));
        }
    }
    (rects, pl, rel)
}

/// A body paragraph's floating objects anchored on a later page than its first line. Word draws
/// them on the page their anchor's line is on, placed from where the paragraph continues there.
#[derive(Default)]
struct LateFloats {
    /// Those not drawn yet.
    waiting: Vec<usize>,
    /// Those placed for the piece being laid out, with their rectangles.
    here: AnchoredFloats,
    /// For the piece being laid out: those let go to a later one, and those it keeps although
    /// their own wrapping moves their anchor past its end.
    held: Vec<usize>,
    kept: Vec<usize>,
    /// The areas the paragraph's lines are broken around, relative to its top.
    rel: Vec<para::Exclusion>,
    /// The lines of the piece being laid out were broken again around its floats.
    broken_again: bool,
    /// [`anchor_lines`] and the paragraph layout they are for: every page of a long paragraph asks.
    lines: Option<(Arc<ParaLayout>, Vec<Option<usize>>)>,
}

impl LateFloats {
    /// The piece is placed, with the floats it holds.
    fn next_piece(&mut self) {
        let here = std::mem::take(&mut self.here);
        self.waiting.retain(|oi| !here.contains_key(oi));
        self.held.clear();
        self.kept.clear();
        self.broken_again = false;
    }

    /// [`anchor_lines`] of `p` laid out as `pl`, by object index.
    fn anchors(&mut self, p: &Paragraph, pl: &Arc<ParaLayout>) -> Vec<Option<usize>> {
        match &self.lines {
            Some((of, v)) if Arc::ptr_eq(of, pl) => v.clone(),
            _ => {
                let v = anchor_lines(p, pl);
                self.lines = Some((pl.clone(), v.clone()));
                v
            }
        }
    }

    /// The floats of `p` (laid out as `pl`) to place with the piece of lines `l0..end`: `true` when
    /// the piece must be laid out again, some of its floats going on to the next piece or
    /// coming back. Each float changes at most twice, so a piece settles.
    fn settle(&mut self, p: &Paragraph, pl: &Arc<ParaLayout>, (l0, end): (usize, usize)) -> bool {
        if l0 > 0 && self.here.is_empty() && self.held.is_empty() {
            return false;
        }
        let lines = self.anchors(p, pl);
        let past = |oi: usize| lines.get(oi).copied().flatten().is_some_and(|li| li >= end);
        let go: Vec<usize> = (0..p.objects.len())
            .filter(|oi| p.objects.get(*oi).is_some_and(|o| floating(o).is_some()))
            .filter(|oi| if l0 == 0 { !self.waiting.contains(oi) } else { self.here.contains_key(oi) })
            .filter(|oi| !self.kept.contains(oi) && past(*oi))
            .collect();
        let back: Vec<usize> = self.held.iter().copied().filter(|oi| !past(*oi)).collect();
        for oi in &go {
            self.here.remove(oi);
            self.waiting.push(*oi);
        }
        self.held.retain(|oi| !back.contains(oi));
        self.held.extend(&go);
        self.waiting.retain(|oi| !back.contains(oi) || l0 > 0);
        self.kept.extend(&back);
        !go.is_empty() || !back.is_empty()
    }

    /// Those to place with the piece starting at line `l0`, whose lines up to `fit` should fit.
    fn due(&mut self, p: &Paragraph, pl: &Arc<ParaLayout>, fit: usize) -> Vec<usize> {
        let lines = self.anchors(p, pl);
        let near = |oi: usize| lines.get(oi).copied().flatten().is_none_or(|li| li < fit);
        self.waiting.iter().copied().filter(|oi| self.kept.contains(oi) || (!self.held.contains(oi) && near(*oi))).collect()
    }
}

/// The line of `pl` each object of `p` goes with (by object index; None when it isn't laid out):
/// the one holding its anchor. An anchor after a page or column break with nothing but markers
/// and other anchors on its line goes with the break: Word keeps a cover page's title box on the
/// cover. With text after it, it is on the new page with that text.
fn anchor_lines(p: &Paragraph, pl: &ParaLayout) -> Vec<Option<usize>> {
    let room = |l: &para::Line| pl.clusters.get(l.c0..l.c1).unwrap_or_default().iter().any(para::takes_room);
    let mut out = vec![None; p.objects.len()];
    let mut after_break = false;
    for (li, l) in pl.lines.iter().enumerate() {
        let clusters = pl.clusters.get(l.c0..l.c1).unwrap_or_default();
        let lead = after_break && !room(l) && !pl.lines.iter().skip(li + 1).take_while(|n| n.beside).any(room);
        for c in clusters {
            let para::ClKind::Object(oi) = c.kind else { continue };
            if let Some(slot) = out.get_mut(oi).filter(|s| s.is_none()) {
                *slot = Some(if lead { li.saturating_sub(1) } else { li });
            }
        }
        after_break = matches!(l.end, LineEnd::PageBreak | LineEnd::ColumnBreak);
    }
    out
}

/// The end of the lines of `pl` from `l0` that fit when line `l0` starts at `top` in a column
/// ending at `bottom`: at least one line, up to a page or column break.
fn fitting(pl: &ParaLayout, l0: usize, top: f32, bottom: f32) -> usize {
    let Some(first) = pl.lines.get(l0) else { return l0 };
    let mut fit = l0 + 1;
    for (li, l) in pl.lines.iter().enumerate().skip(l0) {
        if li > l0 && top + (l.top + l.height - first.top) > bottom + LINE_FIT_TOLERANCE {
            break;
        }
        fit = li + 1;
        if matches!(l.end, LineEnd::PageBreak | LineEnd::ColumnBreak) {
            break;
        }
    }
    fit
}

/// Place the late floats `due` of body paragraph `p` on the page, positioned from `top`, where
/// line `l0` continues the paragraph: their wrap areas join the page's, and the lines from `l0`
/// on are laid out around them and for this column; the ones before stay as they are. `again`:
/// this column's width or wrap areas differ from those the lines were broken for.
#[allow(clippy::too_many_arguments)]
fn place_late(
    ctx: &mut Ctx,
    pb: &mut PageBuilder,
    p: &Paragraph,
    pl: &mut Arc<ParaLayout>,
    due: &[usize],
    (l0, top): (usize, f32),
    again: bool,
    late: &mut LateFloats,
) {
    let (col_x, width) = (pb.col_x(), pb.col_w());
    let frame = page_frame(pb, ctx.doc.settings.mirror_margins);
    let mut wraps = false;
    for oi in due {
        let Some((o, (w, h, float))) = p.objects.get(*oi).and_then(|o| Some((o, floating(o)?))) else { continue };
        let (w, h) = drawn_size(ctx, Some(frame), o, w, h, float, 0);
        let r = float_rect(Some(frame), (col_x, width), top, w, h, float, None);
        late.here.insert(*oi, (r, None));
        let outline = ctx.wrap_outline(o);
        if let Some(area) = drawing_wrap_area(ctx.doc, r, float, outline.as_deref().map(|v| v.as_slice())) {
            wraps = true;
            pb.excl.push(area);
        }
    }
    if !(wraps || again || late.broken_again) {
        return;
    }
    let Some(before) = l0.checked_sub(1).and_then(|k| pl.lines.get(k)) else { return };
    // The lines before keep what they were broken around; this page's areas start where the
    // paragraph goes on.
    let t = before.top + before.height;
    let mut rel: Vec<para::Exclusion> =
        late.rel.iter().filter(|e| e.top < t).map(|e| para::Exclusion { bottom: e.bottom.min(t), ..e.clone() }).collect();
    rel.extend(
        rel_exclusions(&pb.excl, col_x, top - t)
            .into_iter()
            .filter(|e| e.bottom > t)
            .map(|e| if e.top < t && e.contour.is_none() { para::Exclusion { top: t, ..e } } else { e }),
    );
    if let Some(again) = ctx.continue_para(pl, width, &rel, l0) {
        *pl = again;
        late.rel = rel;
        late.broken_again = true;
    }
}

/// How many times one paragraph is laid out again for the page numbers its fields show on later
/// pages: one running over more pages than this keeps the last number it got.
pub(crate) const MAX_PAGE_RELAYS: usize = 64;

/// Where a paragraph's floats go, by object index, and the top of the pushed first line for
/// those placed from it instead of from the paragraph's top.
type AnchoredFloats = HashMap<usize, (Rect, Option<f32>)>;

/// Where a paragraph's floating objects are positioned from, when they aren't placed already:
/// the box on its page, the column (left, width) and the paragraph's top. Also where offsets
/// relative to the column and paragraph start, for dragging.
#[derive(Clone, Copy)]
struct ObjFrame<'a> {
    page: Option<PageFrame<'a>>,
    col: (f32, f32),
    para_y: f32,
    /// A table's character formatting under the paragraph's (see `left_out_objects`).
    table_chr: Option<&'a CharProps>,
    /// The numbered page of a body paragraph paginated across explicit page/column breaks.
    body_page: Option<u32>,
}

/// The pictures, shapes and text boxes in lines `l0..l1` of paragraph `p` (story `story`, at
/// `path`), whose lines start at (x, y): floating ones drawn, every one's area (hit testing,
/// selection) and text boxes' text. Floating rects come from `floats` (by object index) or are
/// worked out from `at`. Returns inline hit areas/text and floating drawing layers.
#[allow(clippy::too_many_arguments)]
fn place_objects(
    ctx: &mut Ctx,
    story: StoryRef,
    path: &[u32],
    p: &Paragraph,
    pl: &ParaLayout,
    (l0, l1): (usize, usize),
    (x, y): (f32, f32),
    at: &ObjFrame,
    (floats, late): (&AnchoredFloats, Option<&LateFloats>),
    depth: usize,
) -> (Vec<Placed>, Vec<ObjectLayer>) {
    let (mut inline, mut layers) = (Vec::new(), Vec::new());
    // Most paragraphs hold no objects: nothing to look for in their lines.
    if p.objects.is_empty() {
        return (inline, layers);
    }
    let Some(fl) = pl.lines.get(l0) else { return (inline, layers) };
    // Objects left out of the layout (hidden, or deleted in the final text) aren't placed.
    let left_out = left_out_objects(ctx.doc, p, at.table_chr, ctx.opts.show_hidden, ctx.hide_deleted);
    // Most floats belong to the paragraph's first piece, whichever line holds the anchor.
    // Paragraph-relative objects in front of/behind text instead follow an explicit break
    // before their anchor (govuk-001, zenodo-097). They belong to that segment's first piece,
    // even if the anchor line wraps onto a later page. Page-relative cover art stays put.
    // Inline objects go with their own line. Boxes and web/outline views don't paginate here.
    let first = l0 == 0;
    let mut segment = 0;
    for (li, line) in pl.lines.iter().enumerate() {
        let in_piece = (l0..l1).contains(&li);
        let segment_first = l0 == segment;
        let after_break = segment > 0 && at.body_page.is_some();
        if matches!(line.end, para::LineEnd::PageBreak | para::LineEnd::ColumnBreak) {
            segment = li + 1;
        }
        if !in_piece && !first && !segment_first && late.is_none_or(|l| l.here.is_empty()) {
            continue;
        }
        for k in line.c0..line.c1 {
            let Some(c) = pl.clusters.get(k) else { continue };
            let para::ClKind::Object(oi) = c.kind else { continue };
            if left_out(oi) {
                continue;
            }
            let Some(obj) = p.objects.get(oi) else { continue };
            let Some((w, h, float)) = obj.frame() else { continue };
            let floating = float.wrap != Wrap::Inline;
            let follows_break = after_break && float.v_rel == Anchor::Paragraph && matches!(float.wrap, Wrap::InFrontOfText | Wrap::BehindText);
            let float_first = match late {
                Some(l) if l.here.contains_key(&oi) => true,
                Some(l) if l.waiting.contains(&oi) => false,
                _ if follows_break => segment_first,
                _ => first,
            };
            if (floating && !float_first) || (!floating && !in_piece) {
                continue;
            }
            let placed = match late.and_then(|l| l.here.get(&oi)) {
                Some(at) => Some(*at),
                None if floating && !follows_break => floats.get(&oi).copied(),
                None => None,
            };
            let rect = if floating {
                placed.map(|(rect, _)| rect).unwrap_or_else(|| {
                    let (w, h) = drawn_size(ctx, at.page, obj, w, h, float, depth);
                    float_rect(at.page, at.col, at.para_y, w, h, float, None)
                })
            } else {
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                display::inline_rect(
                    Some(obj),
                    cx,
                    c.object_base(y + (line.baseline - fl.top)),
                    c.adv,
                    c.obj_h,
                    pl.rule_room(line, k),
                    ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT,
                )
            };
            let mut items = Vec::new();
            // Floating ones are drawn here; inline ones with their line.
            if floating {
                items.extend(float_items(obj, rect, (Spin::default(), Point::default()), story, path, c.start));
            }
            let text_box = match obj {
                InlineObject::Shape { story: Some(id), .. } if ctx.doc.parts.get(id).is_some_and(|p| p.kind == doc4me_doc::PartKind::TextBox) => {
                    Some(*id)
                }
                _ => None,
            };
            // A box linked from another shows (and edits) that box's story.
            let shown = text_box.map(|id| textbox::shown_story(ctx, id));
            // Its text (a group: its text boxes', each where the group's turn carries it; the
            // text itself stays upright), unless the box budget says no (a box inside itself,
            // too deep, too many).
            let centre = Point::new(rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
            let boxes: Vec<(u32, Rect)> = match obj {
                InlineObject::Group { .. } => group_text_boxes(ctx.doc, obj, rect)
                    .into_iter()
                    .filter_map(|(r, c)| Some((c.text_box()?, carried(r, float.spin(), centre))))
                    .collect(),
                _ => text_box.map(|id| (id, rect)).into_iter().collect(),
            };
            // Where a click edits a grouped text box's text.
            let group_boxes = match obj {
                InlineObject::Group { .. } => {
                    boxes.iter().map(|&(id, r)| (Rect::new(r.x - rect.x, r.y - rect.y, r.w, r.h), textbox::shown_story(ctx, id))).collect()
                }
                _ => Vec::new(),
            };
            items.push(Placed::Object {
                rect,
                spin: float.spin(),
                story,
                path: Path(path.to_vec()),
                off: c.start,
                text_box: shown,
                wrap: float.wrap,
                origin: Point::new(at.col.0, placed.and_then(|(_, top)| top).unwrap_or(at.para_y)),
                group_boxes,
            });
            let saved_page = ctx.fields.page;
            if follows_break && let Some(page) = at.body_page {
                ctx.fields.page = page;
            }
            for (id, rect) in boxes {
                items.extend(textbox::box_items(ctx, id, rect, depth));
            }
            ctx.fields.page = saved_page;
            if floating {
                layers.push(ObjectLayer { behind: float.wrap == Wrap::BehindText, z_order: float.z_order, anchor: Some((oi, c.start)), items });
            } else {
                inline.extend(items);
            }
        }
    }
    (inline, layers)
}

/// A drawing, its text boxes and hit areas paint as one unit. Keep them out of the text flow
/// until the enclosing page or box is done, so anchors in different paragraphs stack together.
#[derive(Clone)]
struct ObjectLayer {
    behind: bool,
    z_order: u32,
    /// The object's index in its paragraph and its byte offset there, when it is one.
    anchor: Option<(usize, usize)>,
    items: Vec<Placed>,
}

fn stack_objects(items: Vec<Placed>, mut layers: Vec<ObjectLayer>) -> Vec<Placed> {
    if layers.is_empty() {
        return items;
    }
    // Stable sorting keeps document order for equal or absent relativeHeight values.
    layers.sort_by_key(|layer| (!layer.behind, layer.z_order));
    let front = layers.partition_point(|layer| layer.behind);
    let mut out = Vec::new();
    for layer in layers.drain(..front) {
        out.extend(layer.items);
    }
    out.extend(items);
    for layer in layers {
        out.extend(layer.items);
    }
    out
}

/// Footnotes referenced in a paragraph laid out as `pl`: in its text, and inside its text boxes
/// (on the box's cluster), as (cluster, note id).
fn para_notes(doc: &Document, p: &Paragraph, pl: &ParaLayout) -> Vec<(usize, u32)> {
    let mut notes = pl.notes.clone();
    if p.objects.iter().any(|o| !o.text_boxes().is_empty()) {
        for (ci, c) in pl.clusters.iter().enumerate() {
            if let para::ClKind::Object(oi) = c.kind
                && let Some(o) = p.objects.get(oi).filter(|o| !o.is_hidden())
            {
                for id in o.text_boxes() {
                    notes.extend(doc.notes_in_text_box(id).into_iter().map(|n| (ci, n)));
                }
            }
        }
    }
    notes
}

/// The section after the one that body block `block` ends starts on a new page.
fn next_section_starts_page(ctx: &Ctx, block: usize) -> bool {
    ctx.section_starts.get(ctx.section_starts.partition_point(|(end, _)| *end <= block)).is_some_and(|(_, starts_page)| *starts_page)
}

/// Body paragraph `p` (block `block`) ends a section with a continuous break: the next section
/// starts on the same page (a break's kind is the next section's start, ECMA-376 §17.6.22).
/// zenodo-155's abstract ends a page-start section with an empty paragraph before a continuous
/// two-column section, and Word gives that paragraph no room.
/// (A multi-column section's own mark still counts in balancing its columns, as before:
/// zenodo-010's three-column title section; only one that began continuously, as zenodo-125's,
/// leaves it out.)
fn ends_with_continuous_break(ctx: &Ctx, p: &Paragraph, block: usize) -> bool {
    p.section.as_deref().is_some_and(|s| s.start == SectionStart::Continuous || s.columns.count <= 1) && !next_section_starts_page(ctx, block)
}

/// Body paragraph `p` (block `block`) is an empty mark of a continuous section break that takes
/// no room (see [`ends_with_continuous_break`]). One straight after a table, with text (not
/// another table) after it, keeps its line and spacing: it is the paragraph Word always puts
/// below a table, and zenodo-155's text below Table 2 starts one blank line (and its space
/// after) further down in Word's PDF. Between two tables it still takes no room (zenodo-057's
/// tables on page 26 follow each other with nothing between them).
fn collapsed_section_mark(ctx: &Ctx, p: &Paragraph, block: usize) -> bool {
    let doc = ctx.doc;
    let is_table = |b: Option<usize>| b.and_then(|b| doc.body.get(b)).is_some_and(|b| matches!(&**b, Block::Table(_)));
    // (Anchors of floating objects aren't content: zenodo-153's first paragraph, an empty
    // Heading 1 holding only its title box and introduction box and ending a continuous
    // section, takes no room in Word's PDF, so the boxes stand from the top margin.)
    // (Nor are drawings that aren't shown: hidden ones, and those in hidden text.)
    let left_out = left_out_objects(doc, p, None, ctx.opts.show_hidden, HideDeleted::default());
    let floats_only = p.objects.iter().enumerate().all(|(k, o)| o.is_floating() || left_out(k)) && p.text.chars().all(|c| c == doc4me_doc::para::OBJ);
    floats_only
        && ends_with_continuous_break(ctx, p, block)
        && (!is_table(block.checked_sub(1)) || is_table(block.checked_add(1)))
        && !stacked_section_mark(ctx, p, block)
}

/// Body paragraph `p` (block `block`) is an empty mark of a continuous section break right after
/// another empty section mark: only the first of a run takes no room, the ones after it keep a
/// line each while the page has one, as Word does.
fn stacked_section_mark(ctx: &Ctx, p: &Paragraph, block: usize) -> bool {
    let doc = ctx.doc;
    let above = || block.checked_sub(1).and_then(|b| doc.body.get(b)).and_then(|b| b.as_para());
    p.text.is_empty()
        && p.section.is_some()
        && above().is_some_and(|q| q.text.is_empty() && q.section.is_some())
        && !next_section_starts_page(ctx, block)
}

/// The empty mark `p` (block `block`) is all a section starting this page has: Word keeps its
/// line there. (One that anchors objects still takes no room, see [`collapsed_section_mark`].)
fn mark_alone_on_page(ctx: &mut Ctx, pb: &PageBuilder, p: &Paragraph, block: usize) -> bool {
    let follows_section = || block.checked_sub(1).and_then(|i| ctx.doc.body.get(i)).and_then(|b| b.as_para()).is_some_and(|q| q.section.is_some());
    p.objects.is_empty()
        && (block == 0 || follows_section())
        && pb.at_top()
        && pb.pages.last().is_some_and(|page| page.section == pb.sect_idx)
        && !shown_mark_hidden(ctx, p)
        && !is_list(&ctx.resolved(p))
}

/// The paragraph mark of `p` is hidden text, with hidden text not shown.
fn shown_mark_hidden(ctx: &Ctx, p: &Paragraph) -> bool {
    !ctx.opts.show_hidden && ctx.doc.styles.resolve_char_in(p.props.style.as_deref(), None, &p.mark).hidden
}

/// Place a [`stacked_section_mark`]: it uses a line the page still has but never starts a page of
/// its own; one past the bottom stays there without its list label, and the text after the run
/// starts the next page.
fn place_stacked_mark(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, body_top: f32) {
    let (y, prev, bottom, content_bottom, at) = (pb.y, pb.prev.clone(), pb.bottom, pb.content_bottom, (pb.pages.len(), pb.col));
    let drawn = pb.pages.last().map_or(0, |page| page.items.len());
    pb.bottom = f32::MAX / 4.0;
    place_para_alone(ctx, pb, p, block, body_top);
    if pb.pages.len() == at.0 {
        pb.bottom = bottom;
    }
    if (pb.pages.len(), pb.col) != at || pb.y <= bottom + 0.01 {
        return;
    }
    (pb.y, pb.prev, pb.content_bottom) = (bottom.max(y), prev, content_bottom);
    if let Some(page) = pb.pages.last_mut() {
        // (Nor is its line numbered there.)
        let mut at = 0;
        page.items.retain(|item| {
            at += 1;
            at <= drawn || !matches!(item, Placed::Lines { story, y, .. } if *story == DECOR_STORY && *y >= bottom - 0.01)
        });
        for item in page.items.iter_mut().skip(drawn) {
            if let Placed::Lines { para, .. } = item
                && para.label.is_some()
            {
                Arc::make_mut(para).label = None;
            }
        }
    }
}

/// A one-line paragraph that takes no room: its line and the paragraph are 0 high.
fn collapse_line(pl: &mut Arc<para::ParaLayout>) {
    let pl = Arc::make_mut(pl);
    pl.height = 0.0;
    pl.label = None;
    // (Nothing of it is drawn, in whatever font.)
    pl.substituted.clear();
    if let Some(line) = pl.lines.first_mut() {
        line.height = 0.0;
    }
}

/// Body paragraph `p` holds nothing (but zero-width markers such as bookmarks) and its paragraph
/// mark is hidden text, with hidden text not shown: like a hidden row, it takes no room, as in
/// Word (govuk-048's hidden empty paragraph holding a bookmark between two tables).
fn hidden_empty_para(ctx: &mut Ctx, p: &Paragraph) -> bool {
    if ctx.opts.show_hidden || p.section.is_some() || !(table::markers_only(p, 0..p.text.len()) || ctx.text_hidden(p, None)) {
        return false;
    }
    let style = p.props.style.as_deref();
    ctx.doc.styles.resolve_char_in(style, None, &p.mark).hidden
}

/// Body paragraph `p` (block `block`) is empty and only ends its section, and the next section
/// starts on a new page. Word never gives such a paragraph a page of its own: one that doesn't fit
/// stays below the page's last line (zenodo-135), and one after a page break stays on the break's
/// page (zenodo-160).
fn only_ends_section(ctx: &Ctx, p: &Paragraph, block: usize) -> bool {
    p.section.is_some() && p.text.is_empty() && p.objects.is_empty() && next_section_starts_page(ctx, block)
}

/// The styles the body's paragraphs use, by lower-case id
/// and name: what a STYLEREF field can find (see [`fields::FieldCtx::styles_used`]).
fn styles_used(doc: &Document) -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::new();
    for path in doc.para_paths(StoryRef::Body) {
        if let Some(p) = doc.para(StoryRef::Body, &path) {
            ids.insert(p.props.style.clone().unwrap_or_else(|| "Normal".into()));
        }
    }
    let mut out = std::collections::HashSet::new();
    for id in ids {
        if let Some(st) = doc.styles.get(&id) {
            out.insert(st.name.to_lowercase());
        }
        out.insert(id.to_lowercase());
    }
    out
}

/// With tracked deletions hidden, a paragraph whose text and end mark were deleted
/// disappears with its list label. A section-ending paragraph still carries the section break.
fn wholly_deleted(doc: &Document, p: &Paragraph, hide: HideDeleted) -> bool {
    hide.hides(doc, p.mark.del)
        && p.section.is_none()
        && p.run_ranges().all(|(range, props)| range.is_empty() || hide.hides(doc, props.del) || table::markers_only(p, range))
}

/// See [`DocLayout::stand_ins`].
fn stand_ins(doc: &Document, hide: HideDeleted) -> foldhash::HashMap<Path, Pos> {
    let mut out: foldhash::HashMap<Path, Pos> = Default::default();
    if hide == HideDeleted::default() || doc.revisions.is_empty() {
        return out;
    }
    let gone = |i: usize| doc.body.get(i).and_then(|b| b.as_para()).is_some_and(|p| wholly_deleted(doc, p, hide));
    let mut i = 0;
    while i < doc.body.len() {
        if !gone(i) {
            i += 1;
            continue;
        }
        let first = i;
        while gone(i) {
            i += 1;
        }
        let para = |at: usize| doc.body.get(at).and_then(|b| b.as_para());
        let shown = match (para(i), first.checked_sub(1).and_then(|before| Some((before, para(before)?)))) {
            (Some(_), _) => Pos::body(i, 0),
            (None, Some((before, p))) => Pos::body(before, p.len()),
            (None, None) => continue,
        };
        out.extend((first..i).map(|at| (Path::top(at), shown.clone())));
    }
    out
}

fn place_para(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, body_top: f32) {
    let joint = pb.joint.take().filter(|j| !pb.web && j.next == block && j.page == pb.pages.len() && j.col == pb.col);
    let mark_hidden = ctx.mark_hidden(p, None);
    // Nothing of it is shown: the place passes on to the paragraph after it.
    if mark_hidden && ctx.text_hidden(p, None) {
        place_para_alone(ctx, pb, p, block, body_top);
        pb.joint = joint.map(|j| Joint { next: block + 1, ..j });
        return;
    }
    let goes_on = joint.filter(|_| {
        let rp = ctx.resolved(p);
        p.section.is_none() && !rp.page_break_before && !rp.bidi && rp.frame.is_none()
    });
    match goes_on {
        Some(j) => place_para_joined(ctx, pb, p, (block, body_top), j),
        None if !pb.web && stacked_section_mark(ctx, p, block) => place_stacked_mark(ctx, pb, p, block, body_top),
        None => place_para_alone(ctx, pb, p, block, body_top),
    }
    if mark_hidden && !pb.web {
        let path = Path::top(block);
        let bottom = body_border_box(ctx, p, block).bottom;
        pb.joint = pb.pages.last().and_then(|page| {
            page.items.iter().rev().find_map(|it| match it {
                Placed::Lines { story: StoryRef::Body, path: at, para, l0, l1, x, y, turn: TextDirection::Horizontal } if *at == path => {
                    Joint::after(para, (*l0, *l1), block, (*x, *y), if *l1 >= para.lines.len() { bottom } else { 0.0 })
                }
                _ => None,
            })
        });
        if let Some(j) = pb.joint.as_mut() {
            (j.page, j.col) = (pb.pages.len(), pb.col);
            *j = j.with_previous(goes_on.filter(|prev| (prev.page, prev.col) == (j.page, j.col)));
        }
    }
}

/// `p` going on from the last line of the paragraph before (`j`): its first line starts at that
/// line's top, beside that paragraph's text, with no space before and its list number counted
/// but not drawn; its space after and line spacing are its own.
fn place_para_joined(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, (block, body_top): (usize, f32), j: Joint) {
    let mut q = p.clone();
    q.props.space_before = Some(0.0);
    q.props.space_before_lines = Some(0.0);
    q.props.space_before_auto = Some(false);
    let outer = ctx.joined.replace(Joining { rev: q.rev, before: 0.0, shares: true });
    let Some((gap, areas)) = j.fit(ctx, &q, pb.col_w(), None) else {
        ctx.joined = outer;
        place_para_alone(ctx, pb, p, block, body_top);
        return;
    };
    if gap > 0.0 {
        q.props.space_before = Some(gap);
        ctx.joined = Some(Joining { rev: q.rev, before: gap, shares: true });
    }
    pb.y = j.top;
    pb.prev = None;
    // (The two stand on one line: vertical alignment puts no gap between them.)
    pb.block_marks.pop();
    pb.excl.extend(areas.iter().cloned());
    place_para_alone(ctx, pb, &q, block, body_top);
    ctx.joined = outer;
    Joint::unfit(&areas, &mut pb.excl);
    // The shared line is at least as tall as the first paragraph's, with its bottom border: what
    // follows starts below it.
    if (pb.pages.len(), pb.col) == (j.page, j.col) {
        let after = ctx.resolved_spaced(&q).space_after;
        pb.y = pb.y.max(j.bottom + after);
    }
}

/// A paragraph going on from the line of the one before whose first line moves on to the next
/// column or page no longer shares that line: it is laid out there as on its own.
fn unjoin(ctx: &mut Ctx, p: &Paragraph) {
    if let Some(j) = ctx.joined.as_mut().filter(|j| j.rev == p.rev) {
        j.shares = false;
    }
}

/// A paragraph going on from the line of the one before, whose mark is hidden: a copy of the
/// document's, which keeps its revision, given the space before that puts its text on that
/// line's baseline.
#[derive(Clone, Copy, Debug)]
struct Joining {
    rev: u64,
    before: f32,
    /// Whether it still shares that line (see [`unjoin`]).
    shares: bool,
}

/// The left and right edges of paragraph `pl`'s text area, `width` wide at `x`: where its borders
/// and shading go from.
fn text_sides(pl: &ParaLayout, x: f32, width: f32) -> (f32, f32) {
    // Indents are logical: a right-to-left paragraph's start indent (and hanging indent) is on the right.
    let start = pl.rp.indent_left.min(pl.rp.indent_left + pl.rp.indent_first);
    let (li, ri) = if pl.rp.bidi { (pl.rp.indent_right, start) } else { (start, pl.rp.indent_right) };
    (x + li, x + width - ri)
}

/// The shading of a paragraph without borders: its colour and the sides it is drawn with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Band {
    color: Rgb,
    left: f32,
    right: f32,
}

impl Band {
    /// That of paragraph `pl`, `width` wide at `x`, in a cell with `edges` if it is in one (its
    /// shading runs out to them, [`shade_to_cell_edges`]); `None` with borders or no shading.
    fn of(pl: &ParaLayout, x: f32, width: f32, edges: Option<(f32, f32)>) -> Option<Band> {
        let color = pl.rp.shading.filter(|_| pl.rp.borders.is_none())?;
        let (left, right) = reach_cell_edges(text_sides(pl, x, width), width, edges.map_or((None, None), |(l, r)| (Some(l), Some(r))));
        Some(Band { color, left, right })
    }

    /// Whether the shading of the paragraph below, `below`, reaches up to this one's over the
    /// space between them: both have the same colour between the same sides, as drawn (Word).
    fn joins(self, below: Band) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        self.color == below.color && near(self.left, below.left) && near(self.right, below.right)
    }
}

/// Whether a paragraph shows the fill of its shading among `items`, what [`push_para`] made of it:
/// one that goes on from the line of the one before shows none on that line.
fn shows_fill(pl: &ParaLayout, items: &[Placed]) -> bool {
    pl.rp.shading.is_none() || items.iter().any(|it| matches!(it, Placed::Fill { .. }))
}

/// The sides `(l, r)` of a fill in a text column `width` wide once it reaches out to the cell's
/// edges `(left, right)` (a side without one stays): a side at the column's edge, or beyond it,
/// goes out to the cell's.
fn reach_cell_edges((l, r): (f32, f32), width: f32, (left, right): (Option<f32>, Option<f32>)) -> (f32, f32) {
    let l = left.filter(|_| l <= 0.01).map_or(l, |left| l.min(left));
    let r = right.filter(|_| r >= width - 0.01).map_or(r, |right| r.max(right));
    (l, r)
}

/// Where the last body paragraph's lines ended.
#[derive(Clone, Copy, Debug)]
struct ParaEnd {
    /// The count of pages and the column there, and the paragraph's block.
    page: usize,
    col: usize,
    block: usize,
    y: f32,
    band: Option<Band>,
}

/// Where a paragraph whose mark is hidden ends. Word shows it on one line with the next
/// paragraph: that one's text goes on from where this one's ends, beside it on its last line.
/// Paragraphs that show nothing (an empty one with a hidden mark, say) pass the place on.
#[derive(Clone, Copy, Debug)]
struct Joint {
    /// The block that goes on from here.
    next: usize,
    /// The page (the count of pages) and column of the last line (body text only).
    page: usize,
    col: usize,
    /// The last line's top, height and baseline (from its top), the left edge of its column and
    /// the x its text ends at.
    top: f32,
    height: f32,
    baseline: f32,
    left: f32,
    end: f32,
    /// The lowest edge the shared line and its bottom borders take.
    bottom: f32,
}

impl Joint {
    /// After lines `l0..l1` of paragraph layout `pl`, block `block`, the first of them at `y` in
    /// a column whose left edge is at `x`, with `room` under them for its bottom border.
    fn after(pl: &ParaLayout, (l0, l1): (usize, usize), block: usize, (x, y): (f32, f32), room: f32) -> Option<Joint> {
        let li = l1.checked_sub(1)?;
        let (first, last) = (pl.lines.get(l0)?, pl.lines.get(li)?);
        // Right-to-left text runs the other way: its lines aren't joined.
        if pl.rp.bidi || !last.vis.is_empty() {
            return None;
        }
        let end = pl.x_of(li, pl.text_len)?;
        let (top, height, baseline) = (y + last.top - first.top, last.height, last.baseline - last.top);
        let bottom = top + height + room;
        Some(Joint { next: block + 1, page: 0, col: 0, top, height, baseline, left: x, end: x + end, bottom })
    }

    /// A shorter paragraph can continue the same line. Its own baseline and end guide the
    /// next join, but the space already occupied by the earlier paragraphs still counts.
    pub(crate) fn with_previous(mut self, previous: Option<Joint>) -> Self {
        if let Some(previous) = previous {
            self.bottom = self.bottom.max(previous.bottom);
        }
        self
    }

    /// How the next paragraph `q`, laid out `width` wide, goes on from here: how far below the
    /// shared line's top it starts (the two paragraphs' text sits on one baseline), and the areas
    /// it keeps clear of: its first line, this paragraph's text; its later lines, the rest of the
    /// shared line (a heading's, taller than the text going on from it).
    fn fit(&self, ctx: &mut Ctx, q: &Paragraph, width: f32, table: Option<&para::CellText>) -> Option<(f32, Vec<WrapArea>)> {
        let eq = ctx.eq_count;
        let probe = ctx.para_labelled(q, width, table, &[], None);
        ctx.eq_count = eq;
        if probe.rp.bidi || probe.lines.first().is_some_and(|l| !l.vis.is_empty()) {
            return None;
        }
        let (gap, height) = probe.lines.first().map_or((0.0, self.height), |l| ((self.baseline - (l.baseline - l.top)).max(0.0), l.height));
        let rect = Rect::new(self.left, self.top, (self.end - self.left).max(0.0), (gap + height - 0.01).max(0.01));
        let mut areas = vec![(rect, false, None, WrapText::Right, AreaKind::Table)];
        // Just below the first row as the line breaker tries it (`row_est`): the first row never
        // meets this area, and every later one does and moves below it.
        let below = self.top + gap + probe.row_est + 0.01;
        if self.bottom > below {
            areas.push((Rect::new(self.left, below, width.max(0.01), self.bottom - below), true, None, WrapText::BothSides, AreaKind::Table));
        }
        Some((gap, areas))
    }

    /// The areas [`Joint::fit`] gave taken out of `excl` again, the paragraph laid out.
    fn unfit(areas: &[WrapArea], excl: &mut Vec<WrapArea>) {
        for area in areas {
            if let Some(k) = excl.iter().position(|a| a.0 == area.0 && a.1 == area.1 && a.2.is_none() && a.3 == area.3) {
                excl.remove(k);
            }
        }
    }
}

/// A paragraph of a box going on from a [`Joint`]: the paragraph without its space before, how
/// far below the shared line's top it starts and the areas its lines keep clear of.
struct TakenUp {
    joint: Joint,
    para: Paragraph,
    gap: f32,
    areas: Vec<WrapArea>,
}

fn place_para_alone(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, body_top: f32) {
    if wholly_deleted(ctx.doc, p, ctx.opts.hides_deleted(StoryRef::Body)) {
        return;
    }
    // A text frame: placed with its first paragraph.
    if !pb.web
        && let Some(f) = body_frame(ctx, p, block)
    {
        if pb.frame_group.is_none_or(|(first, last)| block <= first || block > last) {
            let doc = ctx.doc;
            let last = frame_group_end(ctx, &doc.body, block, &f, None);
            pb.frame_group = Some((block, last));
            place_frame(ctx, pb, (block, last), &f, body_top);
        }
        return;
    }
    let mut width = pb.col_w();
    // Floating objects anchored here join the page's wrap areas before the text is laid out; if
    // the paragraph then starts somewhere else (another column or page, or contextual spacing
    // drops its space before), they are placed again there.
    // (A section mark that takes no room has no space before either: its floats stand from here.)
    let collapsed = collapsed_section_mark(ctx, p, block) && (pb.web || !mark_alone_on_page(ctx, pb, p, block));
    let space_before = if collapsed { 0.0 } else { ctx.resolved_spaced(p).space_before };
    let mut bx = body_border_box(ctx, p, block);
    // Where the paragraph before ended (above its space after), for the gap a border box runs through.
    let prev_end = pb.y - pb.prev.as_ref().map_or(0.0, |prev| prev.2);
    let excl_mark = pb.excl.len();
    let guess = pb.y + space_before;
    let label = ctx.next_label(p);
    // Each time the paragraph is laid out here its equations count from the same number.
    let eq0 = ctx.eq_count;
    let has_floats = !pb.web && p.objects.iter().any(|o| floating(o).is_some());
    let mut late = LateFloats::default();
    let (mut float_rects, mut pl);
    (float_rects, pl, late.rel) = anchor_floats(ctx, pb, p, (guess, bx.top, space_before), excl_mark, &label, &[], block);
    // On a line shared with the paragraph before, no top border; all of it there, no bottom one.
    if pl.shares_line() {
        bx.top = 0.0;
        if pl.lines.len() == 1 {
            bx.bottom = 0.0;
        }
    }
    // The anchor paragraph's top the floats were placed from.
    let mut anchor_y = guess - space_before.max(0.0);
    let spot = |pb: &PageBuilder| (pb.pages.len(), pb.col);
    let placed_at = spot(pb);
    if pl.rp.page_break_before && !pb.at_page_top() && !pb.web {
        pb.new_page(block, body_top);
        // Like a page started by a page break, its space before goes at the top: govuk-029's
        // "ANNEX 2" (page break before, 18 pt before) sits at the top margin in Word's PDF, as do
        // govuk-053's section headings on pages 6, 17, 29 and 30.
        pb.after_break = true;
    }
    // An empty paragraph that only ends a continuous section takes no room in Word, not even its
    // spacing: zenodo-125's 1- and 2-column sections are separated by empty Normal (Web)
    // paragraphs with automatic spacing, and Word steps the text across them as if they weren't
    // there (14 pt, not 28). The paragraph before keeps its space after for what follows.
    let hidden_empty = hidden_empty_para(ctx, p) && pl.lines.len() == 1;
    let section_mark = (collapsed && pl.lines.len() == 1) || hidden_empty;
    let below_content = !pb.at_top();
    let prev_kept = if section_mark { pb.prev.clone() } else { None };
    // Contextual spacing subtracts each paragraph's own side from the same-style gap.
    let mut before = pl.rp.space_before;
    // The first paragraph of a page opened by a page break that ended the paragraph before, or by
    // a section break, drops its space before at the top of the new page, in every compatibility
    // mode (corpus: govuk-034, govuk-047, zenodo-123 in modes 14 and 12; zenodo-022, -069, -081,
    // -102 and govuk-046 in mode 15, whose headings sit at the top margin in Word's PDFs).
    let after_section = std::mem::take(&mut pb.after_section);
    if std::mem::take(&mut pb.after_break) && pb.at_top() {
        // After a section break the paragraph keeps the part of its space before that is more
        // than the space after of the paragraph ending the section (the two collapse between
        // paragraphs, and that space after stays on the page before): zenodo-138's "References"
        // (Heading 1, 12 pt before) starts its section 6 pt down in Word's PDF, under an empty
        // Heading 1 (6 pt after) that ended the section before.
        before = match pb.prev.as_ref() {
            // (Only under a paragraph of its own style, so far: Word keeps the whole space before
            // in more cases, zenodo-081's pages 10 and 15 and zenodo-069's "Table des matières",
            // but doing so everywhere ran zenodo-069's references onto a 25th page.)
            Some((style, _, after, _)) if after_section && !ctx.doc.settings.add_para_spacing && *style == pl.rp.style => {
                (before - after.max(0.0)).max(0.0)
            }
            _ => 0.0,
        };
    }
    // An empty paragraph after a document's leading floating table has no space before: in Word 0
    // and 12 pt of it put the text after it at the same place. (Only that shape is known: later
    // pages and columns keep theirs.)
    if block == 1
        && !pb.web
        && pb.pages.len() <= 1
        && pb.at_top()
        && pb.pages.last().is_some_and(|page| page.float_tables.contains(&Path::top(0)))
        && table::markers_only(p, 0..p.text.len())
    {
        before = 0.0;
    }
    // Automatic (HTML) space before isn't put above the document's first paragraph.
    if pl.rp.space_before_auto && block == 0 && pb.pages.len() <= 1 && pb.at_top() {
        before = 0.0;
    }
    // (A mark that takes no room leaves the section's top to the paragraph after it.)
    let continuous_top = if section_mark { pb.continuous_top } else { std::mem::take(&mut pb.continuous_top) } && pb.at_top();
    let mark_y = pb.y;
    if let Some((style, ctxl, mut after, prev_list)) = pb.prev.take()
        && (!pb.at_top() || continuous_top)
    {
        let y_before = pb.y;
        // Automatic (HTML) spacing isn't put between the items of a list, as in a web page. The
        // first item after another paragraph keeps its automatic space before: zenodo-083's
        // bulleted lists start 14 pt below an Heading 4 with no space after in Word's PDF.
        // (An item is one whose list exists: a paragraph naming a missing list has no label.)
        let item = is_list(&pl.rp) && pl.rp.numbering.is_some_and(|n| ctx.doc.numbering.num(n.num).is_some());
        if item && prev_list.is_list {
            if prev_list.after_auto {
                pb.y -= after;
                after = 0.0;
            }
            if pl.rp.space_before_auto {
                before = 0.0;
            }
        }
        if style == pl.rp.style {
            if ctxl {
                pb.y -= after;
                if !ctx.doc.settings.add_para_spacing {
                    before = (before - after.max(0.0)).max(before.min(0.0));
                }
                after = 0.0;
            }
            if pl.rp.contextual_spacing {
                before = 0.0;
            }
        }
        // Word (since 2007) puts the larger of the space after and the space before between two
        // paragraphs, unless the document asks for both (Don't use HTML paragraph auto spacing).
        if !ctx.doc.settings.add_para_spacing {
            before = (before - after.max(0.0)).max(before.min(0.0));
        }
        if continuous_top && pb.at_top() && pb.y < y_before && !section_mark {
            if pb.prev_at_top {
                // The space after above came off: the section's columns, and the lines between
                // them, start that much higher; balanced ones end as far below the new top.
                if let Some((page, h)) = pb.balance
                    && page + 1 == pb.pages.len()
                    && pb.bottom <= pb.top + h + 0.01
                {
                    pb.bottom = pb.bottom.min(pb.y + h);
                }
                (pb.top, pb.max_y) = (pb.y, pb.y);
                pb.open_column_lines(block);
            } else {
                // The paragraph above ends higher than another column: the section stays below
                // the tallest one.
                pb.y = y_before;
            }
        }
    }
    let mut prev_kept = prev_kept;
    if section_mark {
        before = 0.0;
        // A section's visible closing mark takes no room but is the paragraph above for the next
        // one's spacing: it settles the space after above it, and a mark of another style keeps
        // the next paragraph's space before. (A hidden one is no paragraph at all.)
        let settles = p.section.is_some() && !hidden_empty && !shown_mark_hidden(ctx, p) && !pb.web;
        if settles {
            let listed = is_list(&pl.rp);
            prev_kept = match prev_kept {
                Some((above, ctxl, mut after, list)) => {
                    // (Its own top is where the text above ended: `pb.y` went up by what it dropped.)
                    let dropped = (list.is_list && list.after_auto && listed) || (ctxl && above == pl.rp.style);
                    if dropped && below_content {
                        after = 0.0;
                    }
                    let same = above == pl.rp.style;
                    Some((pl.rp.style.clone(), ctxl && same, after, PrevList { is_list: listed, after_auto: list.after_auto && list.is_list }))
                }
                None if below_content => Some((pl.rp.style.clone(), false, 0.0, PrevList { is_list: listed, after_auto: false })),
                None => None,
            };
        }
        // (Any other mark drops nothing itself.)
        if !settles || !below_content {
            pb.y = mark_y;
        }
        // (Restored now: a section's end can leave this function before its last line.)
        pb.prev = prev_kept.clone();
    }
    // A paragraph starting a page stays there when a floating object of its own as tall as the page
    // leaves its lines no room: moving on would leave the page blank.
    let fresh_at = (has_floats && pb.at_empty_top()).then(|| spot(pb));
    pb.y += before;
    // The space laid out above it: its floats are placed from the top of that.
    let mut space_above = before.max(0.0);
    // A box going on from the paragraph before runs through the space between them.
    bx.gap = if bx.joined_prev && spot(pb) == placed_at && !pb.at_top() { (pb.y - prev_end).max(0.0) } else { 0.0 };
    // Keep lines together: if it doesn't fit but would on an empty column, move it. (Not a
    // paragraph holding a page or column break: that ends the page itself.)
    let breaks = |pl: &para::ParaLayout| pl.lines.iter().any(|l| matches!(l.end, para::LineEnd::PageBreak | para::LineEnd::ColumnBreak));
    // Keep with next only ties the paragraph's last line to the next one's start: one that may
    // break across pages (see `may_split`) keeps just its last lines with it, below.
    let mut keep_tail = None;
    // A paragraph whose sole purpose is ending a section must not be pulled onto a page of
    // its own by inherited heading keep flags. The next section starts a new page regardless
    // (zenodo-149); the marker may remain below this page's last line, as handled below.
    let section_marker = only_ends_section(ctx, p, block);
    // Nor does any paragraph closing a section keep with what starts on another page.
    let closes_page = p.section.is_some() && next_section_starts_page(ctx, block);
    let keep_next = pl.rp.keep_next && !closes_page;
    // What keeps with this paragraph and ends on this page needs its space after above the
    // notes too, as when it is placed (see `place_para`): govuk-036's Heading 3 goes on with it.
    let after_clear = !pb.notes.is_empty() && ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT;
    let keep_leading = keep_next && pb.bottom >= pb.sect.page_h - pb.sect.margin_bottom.abs() - 0.01 && pb.notes.is_empty() && !has_notes(ctx.doc, p);
    let room = pb.uncapped_bottom() - pb.top;
    // One that would stand here by itself goes on whole with the next (Word).
    let own_end = || {
        let last = pl.lines.last().map_or(0.0, |l| l.height - l.fit_height(pl.rp.line_spacing, keep_leading));
        pb.y + bx.top + pl.height - last + bx.bottom
    };
    if keep_next && !pl.rp.keep_lines && may_split(&pl) && !breaks(&pl) && own_end() > pb.bottom + LINE_FIT_TOLERANCE {
        keep_tail = Some(keep_next_need(ctx, block, width, pl.rp.space_after, keep_leading, after_clear, room));
    } else if !section_marker && (pl.rp.keep_lines || keep_next) && !breaks(&pl) {
        let need = bx.top
            + pl.height
            + bx.bottom
            + if keep_next { keep_next_need(ctx, block, width, pl.rp.space_after, keep_leading, after_clear, room) } else { 0.0 };
        // The paragraphs before it that keep with it already stand on this page: moving it on
        // only helps when the whole run fits on a page. zenodo-128's Heading 1 paragraphs (one
        // picture each, empty ones between) all keep with the next; Word leaves the run where it
        // falls rather than move its second picture away from the first.
        let chain_top = match pb.keep_chain {
            Some((page, y)) if page == pb.pages.len() => y.min(pb.y),
            Some(_) => pb.top,
            None => pb.y,
        };
        // A continuous section that starts low on the page, or under a taller first-page header,
        // has a whole page to move on to.
        let low_section = pb.cols.len() <= 1 && !pb.web && !pb.at_page_top();
        let page_room = pb.sect.page_h - pb.sect.margin_bottom.abs() - body_top;
        let full = pb.uncapped_bottom() - pb.top;
        let full = if pb.cols.len() <= 1 && !pb.web { full.max(page_room.min(pb.foot_top - band_gap(pb.sect.footer_gap) - body_top)) } else { full };
        // (Against the whole column: balanced columns grow to hold it.) With the fraction of a
        // point a line may run past the room left: zenodo-113's Heading 2 and the line it keeps
        // with end 0.02 pt past the bottom margin here as on Word's page 3.
        // (Balancing from Word 2013's layout keeps them together at the top of a column too.)
        while pb.y + need > pb.bottom + LINE_FIT_TOLERANCE
            && (!pb.at_top() || low_section || strict_widow_control(ctx, pb))
            && need + (pb.y - chain_top) <= full + LINE_FIT_TOLERANCE
        {
            pb.advance(block, body_top);
            unjoin(ctx, p);
            space_above = 0.0;
            pb.y += pl.rp.space_before.min(0.0);
            if !strict_widow_control(ctx, pb) {
                break;
            }
        }
    } else if !section_marker
        && !pb.web
        && pl.rp.keep_lines
        && !pb.at_top()
        && let Some(k) = break_line(&pl).filter(|k| *k > 0 || !only_breaks(&pl, 0))
    {
        // Its lines down to the break stay together too.
        let need = bx.top + height_to_break(&pl, k, bx.bottom);
        if pb.y + need > pb.bottom + LINE_FIT_TOLERANCE && need <= pb.uncapped_bottom() - pb.top {
            pb.advance(block, body_top);
            unjoin(ctx, p);
            space_above = 0.0;
            pb.y += pl.rp.space_before.min(0.0);
        }
    }
    pb.keep_chain = if keep_next { Some(pb.keep_chain.unwrap_or((pb.pages.len(), pb.y))) } else { None };
    // A different top only matters when there is something to wrap around or to place from it.
    if spot(pb) != placed_at || ((pb.y - guess).abs() > 0.01 && (has_floats || !pb.excl.is_empty())) {
        let y0 = pb.y;
        ctx.eq_count = eq0;
        (float_rects, pl, late.rel) = anchor_floats(ctx, pb, p, (y0, bx.top, space_above), excl_mark, &label, &[], block);
        anchor_y = y0 - space_above;
    }
    // Word does not give an empty paragraph whose only content is a continuous section break
    // its own line of height. In govuk-005, an empty 7pt paragraph carrying `sectPr` follows an
    // ordinary empty 7pt paragraph after a table; Word leaves one blank line there while our
    // second line shifted the following paragraph down by 8.4pt. Keep the marker in the layout
    // for navigation, but don't let its invisible paragraph mark advance the text flow.
    if (collapsed && pl.lines.len() == 1) || hidden_empty {
        collapse_line(&mut pl);
    }
    let mut n = pl.lines.len();
    let mut l0 = 0;
    // The paragraph ends with a page break: what follows starts the next page, and its space
    // after stays on the page before.
    let mut ends_on_break = false;
    // A standalone break just before an empty continuous-section marker must first fit its
    // own line (govuk-037). Ordinary break paragraphs can stay at the bottom, like #534.
    let break_needs_line = p.text == "\u{000C}"
        && ctx.doc.body.get(block.saturating_add(1)).and_then(|b| b.as_para()).is_some_and(|q| {
            q.section.is_some() && q.text.is_empty() && q.objects.is_empty() && !next_section_starts_page(ctx, block.saturating_add(1))
        });
    // A paragraph holding only an inline picture can use the blank space above the
    // footnote separator for its after spacing (govuk-053, Figure 1-1).
    let picture_only = !p.objects.is_empty()
        && p.objects.iter().all(|o| matches!(o, InlineObject::Image { .. }) && !o.is_floating())
        && p.text.chars().all(|c| c == doc4me_doc::para::OBJ || c.is_whitespace());
    // The page's wrap areas before those of the piece being laid out.
    let mut piece_mark = None;
    // The page its fields were laid out for, and the later ones they are on.
    let mut laid_page = ctx.fields.page;
    let mut page_from: Vec<(usize, u32)> = Vec::new();
    // The column its lines are broken for: where it starts, then each it goes on in.
    let mut broken_for = spot(pb);
    while l0 < n {
        if l0 == 0 {
            laid_page = ctx.fields.page;
        }
        if l0 > 0 && spot(pb) != broken_for && !pb.web {
            broken_for = spot(pb);
            // Page fields in the lines going on to a new page show that page's number: the
            // paragraph is laid out again with its fields from there on on this page. The lines
            // before stay as they were, so the rest still starts with the same one.
            if pl.has_page_fields
                && page_from.last().map_or(laid_page, |e| e.1) != pb.number
                && page_from.len() < MAX_PAGE_RELAYS
                && let Some(resume) = pl.lines.get(l0).map(|l| l.start)
            {
                page_from.push((resume, pb.number));
                let eq = std::mem::replace(&mut ctx.eq_count, eq0);
                ctx.fields.page = laid_page;
                ctx.fields.page_from = std::mem::take(&mut page_from);
                let again = ctx.para_labelled(p, width, None, &late.rel, label.clone());
                page_from = std::mem::take(&mut ctx.fields.page_from);
                ctx.fields.page = pb.number;
                ctx.eq_count = eq;
                match again.lines.iter().position(|l| l.start == resume) {
                    Some(k) => {
                        pl = again;
                        l0 = k;
                        n = pl.lines.len();
                    }
                    None => {
                        page_from.pop();
                    }
                }
            }
            // Text going on in a column of another width, or beside other objects than the lines
            // were broken around, is broken again from there.
            let t = pl.lines.get(l0 - 1).map_or(0.0, |k| k.top + k.height);
            let differs = (pb.col_w() - width).abs() > 0.01
                || late.rel.iter().any(|e| e.bottom > t + 0.01)
                || rel_exclusions(&pb.excl, pb.col_x(), pb.y - t).iter().any(|e| e.bottom > t + 0.01);
            width = pb.col_w();
            if differs {
                place_late(ctx, pb, p, &mut pl, &[], (l0, pb.y), true, &mut late);
                n = pl.lines.len();
            }
        }
        if l0 > 0 && !late.waiting.is_empty() && piece_mark.is_none() {
            piece_mark = Some(pb.excl.len());
            let due = late.due(p, &pl, fitting(&pl, l0, pb.y, pb.bottom));
            place_late(ctx, pb, p, &mut pl, &due, (l0, pb.y), false, &mut late);
            n = pl.lines.len();
        }
        // A continued paragraph keeps its breaks but clears a full-width header here. Keep
        // this in the leading, not pb.y: an oversized first line still needs at_top()'s
        // overflow fallback to make progress on a page whose header takes room.
        let header_lead = if l0 > 0
            && pb.at_top()
            && let Some(line) = pl.lines.get(l0)
        {
            let wraps = page_wraps(ctx, pb);
            let rel = rel_exclusions(&wraps.areas, pb.col_x(), 0.0);
            (para::full_width_wrap_top(&rel, pb.y, line.height, pb.col_w()) - pb.y).max(0.0)
        } else {
            0.0
        };
        // How many lines fit?
        let Some(first) = pl.lines.get(l0) else { break };
        // A paragraph's first line may start below its top (pushed down by a floating object),
        // and starts below its top border.
        // At the top of a page the box starts again: no bottom border's distance above it.
        if l0 == 0 && pb.at_top() && bx.extra > 0.0 {
            bx.top -= bx.extra;
            bx.extra = 0.0;
        }
        // (Below what a float placed with this piece pushes it down by.)
        let pushed = l0.checked_sub(1).and_then(|k| pl.lines.get(k)).filter(|_| late.broken_again).map_or(0.0, |k| first.top - (k.top + k.height));
        let lead = if l0 == 0 { first.top.max(0.0) + bx.top } else { header_lead.max(pushed) };
        let mut l1 = l0;
        let mut forced_break = None;
        let framed = !pb.web && pb.framed_here(text_reach(&pl.rp, (pb.col_x(), width)));
        let mut new_notes: Vec<NoteBox> = Vec::new();
        let notes = para_notes(ctx.doc, p, &pl);
        while l1 < n {
            let Some(l) = pl.lines.get(l1) else { break };
            // Footnotes referenced on this line go to the bottom of this page.
            let line_notes = notes_on_line(ctx, pb, l, &notes, &new_notes);
            let prev_after = pb.notes.last().map_or(0.0, |note| note.after);
            let added = note_heights(new_notes.iter().chain(&line_notes), prev_after);
            let sep = if pb.notes.is_empty() && (!new_notes.is_empty() || !line_notes.is_empty()) { pb.seps.sep_h(false) } else { 0.0 };
            let limit = pb.bottom - added - sep;
            // Word lets multiple spacing's extra leading run into the bottom margin while
            // the text still fits. Footnotes and a footer extending above that margin instead
            // keep the whole line clear (WordCraft 627ded32; corpus zenodo-114).
            let at_margin = pb.bottom >= pb.sect.page_h - pb.sect.margin_bottom - 0.01;
            let fit_h = l.fit_height(pl.rp.line_spacing, at_margin && pb.notes.is_empty() && new_notes.is_empty() && line_notes.is_empty());
            let bottom = pb.y + lead + (l.top + fit_h - first.top);
            // A paragraph with footnotes of its own on this page leaves room for its space after
            // above the notes, under its last line: govuk-037's fourth bullet (6 pt after) and
            // its note, and on page 8 the last line of a paragraph citing note 9 (12 pt after),
            // go on to the next page in Word's PDF though the lines alone fit. (A paragraph
            // without notes of its own doesn't: govuk-044's paragraph 5 ends on page 3, its
            // space after reaching past the separator of earlier notes.)
            // From Word 2013 layout (compatibility mode 15) any paragraph does so on a page that
            // has notes: govuk-036's two-line paragraph (12 pt after) under its Heading 3 goes on
            // to page 18 in Word's PDF though its lines fit above earlier notes. (govuk-044 is in
            // mode 14.)
            let own_notes = !new_notes.is_empty()
                || !line_notes.is_empty()
                || (!pb.notes.is_empty() && ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT);
            let bottom = if own_notes && l1 + 1 == n && !pb.web && !picture_only { bottom + pl.rp.space_after.max(0.0) } else { bottom };
            // Notes too long for the rest of the page continue on the next one: the line still
            // fits if the notes before its last one, and that one's first line, fit below it.
            // The notes then take the rest of the page.
            let split = bottom > limit + 0.01
                && line_notes.split_last().is_some_and(|(last, others)| {
                    let prior = pb.notes.iter().chain(&new_notes).chain(others);
                    let overlap = others.last().or(new_notes.last()).or(pb.notes.last()).map_or(0.0, |n| n.after.min(last.before));
                    let before = note_heights(prior, 0.0) - overlap;
                    let sep = pb.seps.sep_h(pb.notes.first().is_some_and(|n| n.cont));
                    pb.body_floor().max(bottom) + sep + before + last.first_piece() + pb.seps.notice_h() <= pb.orig_bottom + 0.01
                });
            // A line may run a fraction of a point past the room left, as in Word (zenodo-049's
            // footer clears a page's last line by less than 0.1 pt; govuk-036's last body line
            // reaches 0.26 pt into the footnote separator's place in Word's PDF), but not 0.28 pt
            // (zenodo-083's list item moves on in Word).
            // Word 2013 moves govuk-046's third line of paragraph 3.15 at about 0.24 pt
            // over the body edge. Keep the existing tolerance when notes set that edge.
            let tolerance = if ctx.doc.settings.app_version == Some(15) && pb.notes.is_empty() && new_notes.is_empty() && line_notes.is_empty() {
                0.15
            } else {
                LINE_FIT_TOLERANCE
            };
            // Compare the adjusted footer consistently with Word 2013's 600 dpi positions.
            let (fit_bottom, fit_limit) =
                if ctx.doc.settings.app_version == Some(15) && !pb.notes.is_empty() && pb.orig_bottom < pb.sect.page_h - pb.sect.margin_bottom - 0.01
                {
                    let snap = |pt: f32| (pt / 0.12).round() * 0.12;
                    (snap(bottom), snap(limit))
                } else {
                    (bottom, limit)
                };
            if fit_bottom > fit_limit + tolerance && l1 > l0 && !split {
                break;
            }
            // A line holding nothing but a page or column break can stay at the bottom even
            // when it doesn't fit (#534, zenodo-149). The continuous-section case above instead
            // needs its own line before breaking. So does one at the foot of a page whose end a
            // footer or footnotes set above the bottom margin, as other lines keep clear of them
            // (`fit_height` above): govuk-016's break paragraph, reaching 0.7 pt into the
            // footer's place below page 5's last box, goes on to page 6 in Word's PDF, which
            // stays blank.
            let only_break = matches!(l.end, LineEnd::PageBreak | LineEnd::ColumnBreak)
                && !break_needs_line
                && at_margin
                && pb.notes.is_empty()
                && new_notes.is_empty()
                && p.text.get(l.start..l.stop).is_some_and(|t| {
                    t.char_indices().all(|(i, c)| match c {
                        doc4me_doc::para::PAGE_BREAK | doc4me_doc::para::COLUMN_BREAK => true,
                        doc4me_doc::para::OBJ => p.object_at(l.start + i).is_some_and(|o| o.is_floating() || o.is_marker()),
                        _ => false,
                    })
                });
            // So does an empty paragraph that only ends its section when the next section starts
            // on a new page (zenodo-135: Word keeps it below the page's last line).
            let only_section_end = bottom > limit + 0.01 && l1 == l0 && only_ends_section(ctx, p, block);
            // (At a continuous section's top partway down the page, too: zenodo-125's two-column
            // text after a page number at the foot of page 2 starts page 3 in Word's PDF.)
            if bottom > limit + 0.01 && l1 == l0 && (!pb.at_empty_top() || framed) && !split && !only_break && !only_section_end {
                break;
            }
            // (One that draws a number, borders or shading keeps its place above them.)
            if !pb.web
                && l0 == 0
                && pb.y + lead + l.height > limit + 0.01
                && pl.label.is_none()
                && pl.rp.shading.is_none()
                && pl.rp.borders.is_none()
                && only_ends_section(ctx, p, block)
            {
                pb.mark_over = Some(block);
            }
            new_notes.extend(line_notes);
            l1 += 1;
            if matches!(l.end, LineEnd::PageBreak | LineEnd::ColumnBreak) && !pb.web {
                forced_break = Some(l.end);
                break;
            }
            if split {
                break;
            }
        }
        // Word keeps the paragraph mark after a page break that ends a paragraph on the break's
        // page, so the next page doesn't start with an empty line; only `w:splitPgBreakAndParaMark`
        // sends it on. That holds for Word 2010 documents (compatibility mode 14) too: Word's
        // layout of the corpus's mode-14 documents has no such line (govuk-043, -045, -054).
        if forced_break == Some(LineEnd::PageBreak)
            && l1 + 1 == n
            && !ctx.doc.settings.split_page_break_mark
            && pl.lines.get(l1).is_some_and(|l| pl.clusters.get(l.c0..l.c1).is_some_and(|cs| cs.iter().all(|c| c.kind == para::ClKind::Marker)))
        {
            l1 = n;
        }
        ends_on_break = forced_break == Some(LineEnd::PageBreak) && l1 >= n;
        // Widow/orphan control (2-line minimum at either end): a paragraph's first line never
        // stays alone at the bottom of a page, nor its last line alone at the top of the next.
        // When taking a line along for the last one would leave the first alone, the whole
        // paragraph moves (Word: a three-line paragraph with room for two goes to the next page).
        // Balancing columns from Word 2013's layout holds that at the top of a column too, where
        // moving on is no loss, and never leaves one line of a paragraph that goes on in the next
        // column, even when the paragraph began in an earlier one.
        let strict = strict_widow_control(ctx, pb);
        let fitted = l1;
        // Before mode 15 a three-line continuation splits two and one. A new pair stays together
        // after column one, though a two-line tail can split.
        let legacy_pair = !strict && balancing_last_page(pb) && ((l0 > 0 && n - l0 == 3) || (l0 == 0 && n == 2 && pb.col > 0));
        if forced_break.is_none() && l1 < n && pl.rp.widow_control && n >= 2 {
            if legacy_pair {
                if l1 == l0 + 1 {
                    l1 = l0;
                }
            } else if l1 - l0 == 1 && l0 == 0 && (!pb.at_top() || strict) {
                l1 = l0; // orphan: move the first line to the next page
            } else if n - l1 == 1 {
                let keep = if l0 == 0 { 2 } else { 1 };
                if l1 - l0 > keep {
                    l1 -= 1; // widow: take one more line along
                } else if l0 == 0 && (!pb.at_top() || strict) {
                    l1 = l0;
                }
            }
            if strict && l0 > 0 && l1 - l0 == 1 && l1 < n {
                l1 = l0;
            }
        }
        let moved_on = (strict || legacy_pair) && fitted > l0 && l1 == l0;
        // (The end of a paragraph begun in an earlier column goes on from a column's top too while
        // the columns are being balanced: they are then tried taller.)
        let balanced_tail = l0 > 0
            && p.section.is_none()
            && !pb.web
            && !pb.relaxed
            && pb.balance.is_some_and(|(page, h)| page + 1 == pb.pages.len() && h + 0.01 < pb.uncapped_bottom() - pb.top);
        let mut tail_moved = false;
        // Keep with next on a paragraph that may break: when its end and the start of what follows
        // don't fit together here, its last lines (two with widow control) go on with it; if that
        // would leave its first line alone, all of it does.
        if let Some(tail) = keep_tail
            && l1 == n
            && l1 > l0
            && forced_break.is_none()
            && (!pb.at_top() || balanced_tail)
            && let (Some(first), Some(last)) = (pl.lines.get(l0), pl.lines.get(n - 1))
        {
            let lead = if l0 == 0 { first.top.max(0.0) + bx.top } else { header_lead };
            let end = pb.y + lead + (last.top + last.height - first.top) + bx.bottom;
            let take = if pl.rp.widow_control { 2 } else { 1 };
            let carried: f32 = pl.lines.iter().skip(n.saturating_sub(take)).map(|l| l.height).sum();
            if end + tail > pb.bottom + 0.01 && carried + tail <= pb.uncapped_bottom() - pb.top {
                let keep_here = n.saturating_sub(take);
                l1 = if keep_here > l0 && !(l0 == 0 && pl.rp.widow_control && keep_here - l0 < 2) { keep_here } else { l0 };
                tail_moved = balanced_tail && l1 == l0;
            }
        }
        // A row (text both sides of a floating object) stays together.
        while l1 > l0 && l1 < n && pl.lines.get(l1).is_some_and(|l| l.beside) {
            l1 -= 1;
        }
        if l1 == l0 {
            // (A continuous section's own top partway down a page is no empty page: its first line
            // that doesn't fit there goes on to the next column or page. zenodo-125's two-column
            // text after a page number at the foot of page 2 starts page 3 in Word's PDF.)
            if ((pb.at_empty_top() && !framed) || (l0 == 0 && fresh_at == Some(spot(pb)))) && !moved_on && !tail_moved {
                l1 = l0 + 1; // can't fit even one line on an empty page: overflow
            } else {
                if let Some(mark) = piece_mark.take() {
                    pb.excl.truncate(mark);
                }
                pb.advance(block, body_top);
                late.here.clear();
                late.next_piece();
                if l0 == 0 {
                    unjoin(ctx, p);
                    space_above = 0.0;
                    (width, broken_for) = (pb.col_w(), spot(pb));
                    let y0 = pb.y;
                    ctx.eq_count = eq0;
                    late.waiting.clear();
                    (float_rects, pl, late.rel) = anchor_floats(ctx, pb, p, (y0, bx.top, space_above), excl_mark, &label, &[], block);
                    anchor_y = y0 - space_above;
                    n = pl.lines.len();
                    // A section mark that takes no room still takes none here: zenodo-125's page
                    // numbers fill their pages to the bottom margin, and laid out again on the
                    // next page the mark took its line back and pushed the two-column text there
                    // 14.5 pt below Word's.
                    if section_mark && n == 1 {
                        collapse_line(&mut pl);
                    }
                    // At the top of a column the box doesn't reach up to the paragraph before.
                    bx.gap = 0.0;
                }
                continue;
            }
        }
        // Floats whose anchor isn't on this page after all go on with it.
        if has_floats && (l1 < n || !late.held.is_empty()) && pb.col + 1 >= pb.cols.len() && late.settle(p, &pl, (l0, l1)) {
            if l0 == 0 {
                let y0 = pb.y;
                ctx.eq_count = eq0;
                (float_rects, pl, late.rel) = anchor_floats(ctx, pb, p, (y0, bx.top, space_above), excl_mark, &label, &late.waiting, block);
            } else {
                if let Some(mark) = piece_mark {
                    pb.excl.truncate(mark);
                }
                late.here.clear();
                let due = late.due(p, &pl, l1);
                place_late(ctx, pb, p, &mut pl, &due, (l0, pb.y), false, &mut late);
            }
            n = pl.lines.len();
            continue;
        }
        // Keep only the notes of the lines that are placed.
        let placed_end = pl.lines.get(l1.saturating_sub(1)).map(|l| l.c1).unwrap_or(0);
        new_notes.retain(|n| notes.iter().any(|(ci, nid)| *nid == n.id && *ci < placed_end));
        add_notes(pb, new_notes);
        // Mirror indents: on an even (left-hand) page the inside indent is on the right, so the
        // paragraph's lines (broken for the same width) move over by the indents' difference.
        let x = pb.col_x() + mirror_shift(&pl.rp, pb.number, pb.web);
        let y = pb.y + lead;
        // Notes that no longer fit below the text (a long one, or the rest of one continued from
        // the page before) get what's left under it and continue on the next page. (Not below an
        // empty mark ending a section past that: they stand as they would without it.)
        if !pb.notes.is_empty()
            && !pb.web
            && pb.mark_over != Some(block)
            && let Some(placed_bottom) = item_bottom(y, &pl, l0, l1)
            && placed_bottom > pb.bottom + 0.01
        {
            pb.bottom = pb.body_floor().max(placed_bottom).min(pb.orig_bottom);
        }
        let mut items = Vec::new();
        // Shading goes on over the space between two paragraphs with the same one.
        let band = Band::of(&pl, x, width, None);
        let above = pb.para_end.filter(|e| (e.page, e.col) == (pb.pages.len(), pb.col) && e.block + 1 == block);
        if l0 == 0
            && !pb.web
            && let Some((end, above, band)) = above.and_then(|e| Some((e.y, e.band?, band?)))
            && above.joins(band)
        {
            (bx.joined_prev, bx.gap) = (true, (y - end).max(0.0));
        }
        push_para(&mut items, StoryRef::Body, &[block as u32], &pl, (l0, l1), (x, y), width, bx);
        // (One that shows no fill of its own on the line it shares: what follows joins the fill there.)
        pb.para_end = match above {
            Some(e) if !shows_fill(&pl, &items) => Some(ParaEnd { block, ..e }),
            _ => item_bottom(y, &pl, l0, l1).map(|y| ParaEnd { page: pb.pages.len(), col: pb.col, block, y, band }),
        };
        // Pictures, shapes and text boxes in these lines (web view: floats placed by this piece).
        let at = ObjFrame {
            page: Some(page_frame(pb, ctx.doc.settings.mirror_margins)),
            col: (pb.col_x(), width),
            para_y: if pb.web { y } else { anchor_y },
            table_chr: None,
            body_page: (!pb.web).then_some(pb.number),
        };
        let (inline, floating) = place_objects(ctx, StoryRef::Body, &[block as u32], p, &pl, (l0, l1), (x, y), &at, (&float_rects, Some(&late)), 0);
        late.next_piece();
        items.extend(inline);
        // Line numbers beside the column.
        if let Some(ln) = pb.sect.line_numbers.clone().filter(|_| !pb.web && pl.rp.style != "Header" && !pl.rp.suppress_line_numbers)
            && let Some(first) = pl.lines.get(l0)
        {
            for li in l0..l1 {
                let Some(line) = pl.lines.get(li).filter(|l| !l.beside) else { continue };
                // The line a paragraph goes on in, after one whose mark is hidden, is one line
                // with that one's last, numbered already (WordCraft #3986).
                if li == 0 && pl.shares_line() {
                    continue;
                }
                // The empty rest of a paragraph after its page or column break (its mark) isn't
                // a numbered line in Word: zenodo-106's keywords end with a page break, and Word's
                // next page goes on with the number after the keywords' last line.
                let after_break =
                    li.checked_sub(1).and_then(|k| pl.lines.get(k)).is_some_and(|p| matches!(p.end, LineEnd::PageBreak | LineEnd::ColumnBreak));
                if after_break && line.start >= line.stop {
                    continue;
                }
                pb.line_no = pb.line_no.saturating_add(1);
                let n = pb.line_no.saturating_add(ln.start.saturating_sub(1));
                if ln.count_by > 1 && !n.is_multiple_of(ln.count_by) {
                    continue;
                }
                let num = ctx.number_para(n);
                let w = num.lines.first().and_then(|l| l.xs.last().copied()).unwrap_or(10.0);
                let dist = if ln.distance > 0.0 { ln.distance } else { 18.0 };
                let ly = y + (line.top - first.top) + (line.baseline - line.top) - num.lines.first().map(|l| l.baseline).unwrap_or(10.0);
                items.push(Placed::Lines {
                    story: DECOR_STORY,
                    path: Path(vec![]),
                    para: num.clone(),
                    l0: 0,
                    l1: 1,
                    x: pb.col_x() - dist - w,
                    y: ly,
                    turn: TextDirection::Horizontal,
                });
            }
        }
        if let Some(pg) = pb.pages.last_mut() {
            pg.items.extend(items);
        }
        if let Some(layers) = pb.layers.last_mut() {
            layers.extend(floating);
        }
        if let (Some(f), Some(l)) = (pl.lines.get(l0), pl.lines.get(l1 - 1)) {
            pb.y = y + (l.top + l.height - f.top);
            pb.content_bottom = pb.content_bottom.max(pb.y);
            if l0 == 0 && l1 == n {
                wrap_drop_cap(pb, &pl, f, x, y);
            }
        }
        l0 = l1;
        piece_mark = None;
        match forced_break {
            // A page break ending a paragraph that ends its section, or that comes just before an
            // empty paragraph only ending its section, when the next section starts on a new page:
            // the section break starts the next page, leaving no blank page after the break
            // (zenodo-149 and zenodo-160, as in Word).
            Some(LineEnd::PageBreak)
                if l0 >= n
                    && ((p.section.is_some() && next_section_starts_page(ctx, block))
                        || ctx
                            .doc
                            .body
                            .get(block.saturating_add(1))
                            .and_then(|b| b.as_para())
                            .is_some_and(|q| only_ends_section(ctx, q, block.saturating_add(1)))) => {}
            Some(LineEnd::PageBreak) => pb.new_page(block, body_top),
            Some(LineEnd::ColumnBreak) => {
                pb.col_break_page = Some(pb.pages.len().saturating_sub(1));
                pb.advance(block, body_top)
            }
            _ if l0 < n => pb.advance(block, body_top),
            _ => {}
        }
        if !pb.web && matches!(forced_break, Some(LineEnd::PageBreak | LineEnd::ColumnBreak)) {
            anchor_y = pb.y;
        }
    }
    if ends_on_break {
        pb.after_break = true;
        return;
    }
    // The bottom border's band below the last line.
    if bx.bottom > 0.0 {
        pb.y += bx.bottom;
        pb.content_bottom = pb.content_bottom.max(pb.y);
    }
    if section_mark {
        pb.prev = prev_kept;
        return;
    }
    pb.y += pl.rp.space_after;
    pb.prev = Some((
        pl.rp.style.clone(),
        pl.rp.contextual_spacing,
        pl.rp.space_after,
        PrevList { is_list: is_list(&pl.rp), after_auto: pl.rp.space_after_auto },
    ));
}

/// The border box of body paragraph `p` (block `block`), from the body paragraphs around it.
fn body_border_box(ctx: &mut Ctx, p: &Paragraph, block: usize) -> BorderBox {
    // An empty paragraph that ends a section shows neither borders nor shading.
    if (p.text.is_empty() && p.section.is_some()) || ctx.resolved(p).borders.is_none() {
        return BorderBox::default();
    }
    let doc = ctx.doc;
    block_border_box(ctx, &doc.body, block)
}

/// The border box of paragraph `i` of `blocks`, from the paragraphs next to it there.
fn block_border_box(ctx: &mut Ctx, blocks: &Blocks, i: usize) -> BorderBox {
    block_border_box_in(ctx, blocks, i, &(0..blocks.len()))
}

/// [`block_border_box`] counting only the paragraphs in `range` (a frame's) as next to it.
fn block_border_box_in(ctx: &mut Ctx, blocks: &Blocks, i: usize, range: &std::ops::Range<usize>) -> BorderBox {
    let mut resolved = |i: Option<usize>| match i.filter(|i| range.contains(i)).and_then(|i| blocks.get(i)).map(|b| &**b) {
        // (An empty paragraph that ends a section shows no borders.)
        Some(Block::Para(q)) if !(q.text.is_empty() && q.section.is_some()) => Some(ctx.resolved(q)),
        _ => None,
    };
    let Some(me) = resolved(Some(i)).filter(|r| r.borders.is_some()) else { return BorderBox::default() };
    let prev = resolved(i.checked_sub(1));
    let next = resolved(i.checked_add(1));
    border_box(&me, prev.as_deref(), next.as_deref())
}

/// The outline of the body for an Outline view pass.
struct OutlinePass {
    view: outline::OutlineView,
    levels: Vec<u8>,
    hidden: Vec<bool>,
}

impl OutlinePass {
    fn new(doc: &Document, view: outline::OutlineView) -> Self {
        let levels = outline::levels(doc);
        let hidden = outline::hidden(&levels, &view);
        OutlinePass { view, levels, hidden }
    }
}

/// A body paragraph in Outline view (one long sheet: no page or column breaks, no floats
/// wrapping): indented by its level behind its symbol; hidden when collapsed or deeper than Show
/// Level; body text cut to its first line with Show First Line Only.
fn place_outline_para(ctx: &mut Ctx, pb: &mut PageBuilder, p: &Paragraph, block: usize, o: &OutlinePass) {
    // List numbers count the hidden paragraphs too.
    let label = ctx.next_label(p);
    if o.hidden.get(block).copied().unwrap_or(false) {
        return;
    }
    let level = o.levels.get(block).copied().unwrap_or(outline::BODY);
    let indent = outline::indent(&o.levels, block);
    let x = pb.col_x() + indent + outline::SYMBOL_W;
    let width = (pb.col_w() - indent - outline::SYMBOL_W).max(72.0);
    let q = outline::outline_para(ctx.doc, p, o.view.plain);
    ctx.fields.page = pb.number;
    let pl = ctx.para_labelled(&q, width, None, &[], label);
    pb.y += pl.rp.space_before.max(0.0);
    let n = pl.lines.len();
    let l1 = if o.view.first_line_only && level >= outline::BODY { n.min(1) } else { n };
    // Its borders take their room as in the other views.
    let doc = ctx.doc;
    let bx = if pl.rp.borders.is_some() { block_border_box(ctx, &doc.body, block) } else { BorderBox::default() };
    let y = pb.y + bx.top + pl.lines.first().map(|f| f.top.max(0.0)).unwrap_or(0.0);
    let mut items = Vec::new();
    push_para(&mut items, StoryRef::Body, &[block as u32], &pl, (0, l1), (x, y), width, bx);
    let at = ObjFrame { page: Some(page_frame(pb, ctx.doc.settings.mirror_margins)), col: (x, width), para_y: y, table_chr: None, body_page: None };
    let (inline, floating) = place_objects(ctx, StoryRef::Body, &[block as u32], &q, &pl, (0, l1), (x, y), &at, (&HashMap::new(), None), 0);
    items.extend(inline);
    let children = level < outline::BODY && outline::has_children(&o.levels, block);
    // Collapsed, or with something under it hidden by Show Level: the wavy line says so.
    let collapsed = children && o.hidden.get(block + 1).copied().unwrap_or(false);
    items.extend(outline::symbol_items(&pl, x, y, level, children, collapsed));
    if let Some(pg) = pb.page() {
        pg.items.extend(items);
    }
    if let Some(layers) = pb.layers.last_mut() {
        layers.extend(floating);
    }
    if let (Some(f), Some(l)) = (pl.lines.first(), l1.checked_sub(1).and_then(|k| pl.lines.get(k))) {
        pb.y = y + (l.top + l.height - f.top) + if l1 == n { bx.bottom } else { 0.0 };
    }
    pb.y += pl.rp.space_after.max(0.0);
}

/// A short paragraph ends before its dropped initial does: keep the rest of the letter's height
/// clear without pushing the following paragraph below it (its text runs beside the letter).
fn wrap_drop_cap(pb: &mut PageBuilder, pl: &para::ParaLayout, first: &para::Line, x: f32, y: f32) {
    let Some((_, lines, width)) = pl.drop_cap else { return };
    let bottom = y + (pl.height - first.top);
    if width <= 0.0 || pl.lines.len() >= usize::from(lines) || bottom <= pb.y {
        return;
    }
    // The zero-advance cluster marks the text edge, including the requested gap. The letter
    // hangs to its left in left-to-right paragraphs and to its right in right-to-left ones.
    let Some(edge) = first.cl_left(first.c0) else { return };
    let left = x + edge - if first.rtl { 0.0 } else { width };
    let area = Rect::new(left, pb.y, width, bottom - pb.y);
    // Web view has one continuous page, so page breaks never clear expired areas there.
    if pb.web {
        pb.excl.retain(|a| a.0.bottom() > pb.y);
    }
    pb.excl.push((area, false, None, WrapText::BothSides, AreaKind::Object));
    pb.content_bottom = pb.content_bottom.max(bottom);
}

/// Whether the columns of this page are being balanced (`balance_columns`) and the document has
/// Word 2013's layout: Word then keeps the lines of a paragraph together that widow or orphan
/// control would split, at the top of a column as anywhere.
fn strict_widow_control(ctx: &Ctx, pb: &PageBuilder) -> bool {
    ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT && balancing_last_page(pb)
}

/// Whether the columns of the last page so far are being balanced (`balance_columns`).
fn balancing_last_page(pb: &PageBuilder) -> bool {
    !pb.relaxed && pb.balance.is_some_and(|(page, _)| page + 1 == pb.pages.len())
}

/// How far a paragraph with mirrored indents (`w:mirrorIndents`) moves right on page `number`:
/// its left and right indents are the inside and outside ones, which swap sides on even pages.
fn mirror_shift(rp: &doc4me_doc::resolve::ResolvedPara, number: u32, web: bool) -> f32 {
    if !rp.mirror_indents || web || !number.is_multiple_of(2) {
        return 0.0;
    }
    let (left, right) = rp.visual_indents();
    right - left
}

/// Most paragraphs a keep-with-next chain is followed over (thousands of empty hidden ones take
/// no room, so the page doesn't end the search).
const MAX_KEEP_CHAIN: usize = 128;

/// Height of the first line of the block after `block` (for keep-with-next).
/// How much of what follows block `block` has to stand on the same page for Keep with next:
/// the paragraphs after it that keep with the next one in turn, whole, then the start of the one
/// after them — its first line, or its first two with widow control (Word won't leave one there)
/// — or a table's header/body prefix. Between paragraphs, the larger of the space after and the space
/// before, as they are placed; `after` is the space after block `block`. Stops once more than
/// `room`, a whole page's, is needed: such a chain is not carried over.
fn keep_next_need(ctx: &mut Ctx, block: usize, width: f32, after: f32, margin_leading: bool, after_clear: bool, room: f32) -> f32 {
    // (A look ahead: the lists it passes count when they are laid out.)
    uncounted(ctx, |ctx| keep_next_room(ctx, block, width, after, margin_leading, after_clear, room))
}

/// The first line of `pl` that ends with a page or column break.
fn break_line(pl: &para::ParaLayout) -> Option<usize> {
    pl.lines.iter().position(|l| matches!(l.end, para::LineEnd::PageBreak | para::LineEnd::ColumnBreak))
}

/// Whether line `k` of `pl` holds nothing but breaks and zero-width markers.
fn only_breaks(pl: &para::ParaLayout, k: usize) -> bool {
    pl.lines
        .get(k)
        .and_then(|l| pl.clusters.get(l.c0..l.c1))
        .is_some_and(|cs| cs.iter().all(|c| matches!(c.kind, para::ClKind::PageBreak | para::ClKind::ColumnBreak | para::ClKind::Marker)))
}

/// The height of the lines of `pl` down to its break on line `k`, with the room of its bottom
/// border (`bottom`) unless the break ends the paragraph.
fn height_to_break(pl: &para::ParaLayout, k: usize, bottom: f32) -> f32 {
    let lines: f32 = pl.lines.iter().take(k.saturating_add(1)).map(|l| l.height).sum();
    let goes_on = pl.lines.get(k.saturating_add(1)).is_some_and(|l| l.stop > l.start);
    if goes_on { lines + bottom } else { lines }
}

fn keep_next_room(ctx: &mut Ctx, block: usize, width: f32, after: f32, mut margin_leading: bool, after_clear: bool, room: f32) -> f32 {
    let mut need = 0.0;
    let mut after = after.max(0.0);
    let mut prev = ctx.doc.body.get(block).and_then(|b| b.as_para()).map(|p| ctx.resolved(p)).map(|rp| (rp.style.clone(), rp.contextual_spacing));
    for b in block + 1..block.saturating_add(MAX_KEEP_CHAIN) {
        if need > room {
            break;
        }
        match ctx.doc.body.get(b).map(|b| &**b) {
            Some(Block::Para(p)) => {
                if wholly_deleted(ctx.doc, p, ctx.opts.hides_deleted(StoryRef::Body)) {
                    continue;
                }
                // The empty mark closing a section before a new page stays on this one anyway, room
                // or not (one that keeps its lines together goes on, and takes what is kept with it).
                if only_ends_section(ctx, p, b) && !ctx.resolved(p).keep_lines {
                    break;
                }
                // A text frame takes no room in the text.
                if body_frame(ctx, p, b).is_some() {
                    continue;
                }
                let pl = lookahead_para(ctx, p, width);
                margin_leading &= !has_notes(ctx.doc, p);
                // A page break (before it or in it) ends what has to stand on this page.
                if pl.rp.page_break_before {
                    break;
                }
                let broken = break_line(&pl);
                // (One it starts with takes no room here.)
                if broken == Some(0) && only_breaks(&pl, 0) {
                    break;
                }
                // Contextual spacing drops each paragraph's own side between two of one style.
                let mut before = pl.rp.space_before;
                if let Some((style, contextual)) = prev.take()
                    && style == pl.rp.style
                {
                    after = if contextual { 0.0 } else { after };
                    before = if pl.rp.contextual_spacing { 0.0 } else { before };
                }
                let gap = if ctx.doc.settings.add_para_spacing { before.max(0.0) + after } else { before.max(after) };
                let bx = body_border_box(ctx, p, b);
                // The lines down to a break in it stand here: its first ones, or all of them with
                // Keep lines together.
                if let Some(k) = broken {
                    need += gap + bx.top;
                    if pl.rp.keep_lines {
                        need += height_to_break(&pl, k, bx.bottom);
                    } else {
                        let lines = if pl.rp.widow_control { 2 } else { 1 };
                        need += pl.lines.iter().take(lines.min(k + 1)).map(|l| l.height).sum::<f32>();
                    }
                    break;
                }
                // One that keeps with the next in turn and can't break across pages stands here
                // whole, and so does the start of what follows it.
                if pl.rp.keep_next && (pl.rp.keep_lines || !may_split(&pl)) && b + 1 < ctx.doc.body.len() && p.section.is_none() {
                    need += gap + bx.top + pl.height + bx.bottom;
                    after = pl.rp.space_after.max(0.0);
                    prev = Some((pl.rp.style.clone(), pl.rp.contextual_spacing));
                    continue;
                }
                // One that can't break across pages (Keep lines together, or too short to leave
                // two lines on each page under widow control) needs all of its lines here:
                // zenodo-090's Heading 2 goes to the next page with its three-line paragraph.
                let lines = if pl.rp.keep_lines || !may_split(&pl) {
                    pl.lines.len().max(1)
                } else if pl.rp.widow_control {
                    2
                } else {
                    1
                };
                // The multiple spacing's extra leading under the last line it needs here may run
                // into the bottom margin, as when the line is placed: zenodo-093's empty
                // paragraph, and zenodo-113's Heading 2 whose next line (1.15 spacing) ends 2 pt
                // into the margin with its leading on Word's page 3 (zenodo-146 alike).
                let trailing = pl.lines.get(lines - 1).map_or(0.0, |l| l.height - l.fit_height(pl.rp.line_spacing, margin_leading));
                need += gap + bx.top + pl.lines.iter().take(lines).map(|l| l.height).sum::<f32>() - trailing;
                if lines >= pl.lines.len() {
                    need += bx.bottom;
                }
                if after_clear && lines >= pl.lines.len() {
                    need += pl.rp.space_after.max(0.0);
                }
                break;
            }
            // A table that starts a new page (a page break before its first cell) always starts on
            // a later page than the paragraph above it, which reserves no room for it.
            Some(Block::Table(t)) if t.props.float.is_none() && table_page_break_before(ctx, t) => break,
            Some(Block::Table(t)) => {
                // A look ahead: list and equation numbers in the cells don't count yet.
                let (counters, eq_count) = (ctx.counters.clone(), ctx.eq_count);
                let tl = table::layout_table(ctx, StoryRef::Body, t, &[b as u32], width, 1);
                (ctx.counters, ctx.eq_count) = (counters, eq_count);
                let cant_split = t.rows.first().is_some_and(|r| r.props.cant_split) || is_layered_panel(t);
                // The space after the paragraph before stands above the table too: zenodo-069's
                // "Tableau 3" caption (10 pt after) goes to page 11 with its table in Word's PDF.
                need += after + t.props.own_space().0;
                need += table_header_start_need(ctx, t, &tl).unwrap_or_else(|| {
                    // (All of a first row that can't leave a line for the next page: zenodo-069's
                    // "Tableau 3" caption goes to page 11 with its table in Word's PDF.)
                    start_with_edge(ctx, t, &tl, 0, cant_split)
                });
                // (A row is allowed less over the page's end than the line of text this is checked
                // as: one just past that would leave its caption alone. A hair more, for rounding.)
                need += LINE_FIT_TOLERANCE - ROW_FIT_TOLERANCE + 0.002;
                break;
            }
            None => break,
        }
    }
    need
}

/// Whether a paragraph is a list item (numbered or bulleted).
fn is_list(rp: &doc4me_doc::resolve::ResolvedPara) -> bool {
    rp.numbering.is_some_and(|n| n.num != 0)
}

/// Whether a paragraph may break across pages: two lines or more, four with widow control (two
/// on each page).
fn may_split(pl: &para::ParaLayout) -> bool {
    pl.lines.len() >= if pl.rp.widow_control { 4 } else { 2 }
}

/// A paragraph laid out for a look ahead: no list label (that would advance the counters).
fn lookahead_para(ctx: &mut Ctx, p: &doc4me_doc::Paragraph, width: f32) -> para::ParaLayout {
    let label = ctx.next_label(p);
    let env = para::ParaEnv {
        joined: false,
        doc: ctx.doc,
        width,
        label,
        fields: &ctx.fields,
        show_hidden: ctx.opts.show_hidden,
        field_codes: ctx.opts.field_codes,
        form_shading: ctx.opts.form_shading,
        hide_deleted: ctx.opts.hides_deleted(StoryRef::Body),
        table: None,
        proofing: None,
        typing_word: None,
        numeral: ctx.opts.numeral,
        exclusions: &[],
        eq_number: ctx.eq_count,
        read_line_spacing: if ctx.opts.view == ViewMode::Read { ctx.opts.read_line_spacing } else { None },
        grid: ctx.grid,
        fit_objects: ctx.fit_inline_objects(),
        fitted: &[],
    };
    para::layout_para(p, &env)
}

/// The least room row `ri` (laid out as `row`) starts in: all of it, or the part that splits off
/// where `place_table` would split it.
fn row_start_need(ctx: &Ctx, t: &doc4me_doc::Table, row: &table::RowLayout, ri: usize) -> f32 {
    let least = match t.rows.get(ri).map(|r| (r.props.height, r.props.height_rule)) {
        Some((Some(h), HeightRule::AtLeast)) if h.is_finite() => {
            (h + table::row_top_margin(ctx, t, ri) + table::row_bottom_margin(ctx, t, ri)).max(0.0)
        }
        _ => 0.0,
    };
    // A start that splits the row closes with its bottom cell margin, as a split row does
    // (govuk-052: a heading row and its answer row's first line with the 5.65 pt margin under it
    // don't fit 2.6 pt above the page's foot, and Word moves the table on).
    let margin = table::row_bottom_margin(ctx, t, ri);
    let starts = |room: f32| {
        // (A nested row that can't split starts here whole or not at all.)
        let room = if room >= least { table::nested_keep_cut(ctx.doc, row, room, margin) } else { return false };
        table::split_row_keeping(row, room).is_some() && (margin <= 0.0 || table::split_row_keeping(row, room - margin).is_some())
    };
    // (Starting a row gets no harder with more room.)
    let (mut lo, mut hi) = (0.0f32, row.height.max(0.0));
    for _ in 0..24 {
        if hi - lo <= 0.01 {
            break;
        }
        let mid = (lo + hi) / 2.0;
        if starts(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

/// What row `ri` needs to start on a page: all of it (`whole`, or when it can't leave a line for
/// the next page) or its first lines, with the border under what stays.
fn start_with_edge(ctx: &Ctx, t: &doc4me_doc::Table, tl: &table::TableLayout, ri: usize, whole: bool) -> f32 {
    let Some(row) = tl.rows.get(ri) else { return 0.0 };
    let need = if whole { row.height } else { row_start_need(ctx, t, row, ri) };
    if need >= row.height - 0.01 {
        return row.height + edge_below(t, tl, ri);
    }
    // (The row's own bottom border is counted where it splits.)
    need + if ri + 1 < tl.rows.len() { break_edge_width(t) } else { 0.0 }
}

/// Headers cannot stand alone above the first body row. Captions keeping with a table need
/// the same prefix as the table itself; otherwise moving the header strands its caption.
fn table_header_start_need(ctx: &Ctx, t: &doc4me_doc::Table, tl: &table::TableLayout) -> Option<f32> {
    let headers = t.rows.iter().take_while(|r| r.props.header).count();
    if headers == 0 {
        return None;
    }
    // Before Word 2013 layout (compatibility mode 15) the header rows may stay alone at the foot
    // of a page (measured by WordCraft in modes 12 and 14), so a paragraph above keeps with them only.
    if ctx.doc.settings.compat_mode < doc4me_doc::COMPAT_MODE_CURRENT {
        return Some(tl.rows.iter().take(headers).map(|r| r.height).sum::<f32>() + edge_below(t, tl, headers - 1));
    }
    let body = t.rows.get(headers)?;
    let exact = body.props.height_rule == HeightRule::Exact && body.props.height.is_some_and(|h| h > 0.0);
    let start = start_with_edge(ctx, t, tl, headers, body.props.cant_split || exact);
    Some(tl.rows.iter().take(headers).map(|r| r.height).sum::<f32>() + start)
}

/// The first line's height of the paragraph a floating table after body block `block` is
/// anchored to: the next paragraph, past any other tables (0 when none follows).
fn anchor_line(ctx: &mut Ctx, block: usize, width: f32) -> f32 {
    for b in block + 1..block + 9 {
        match ctx.doc.body.get(b).map(|b| &**b) {
            Some(Block::Para(p)) => {
                let pl = uncounted(ctx, |ctx| lookahead_para(ctx, p, width));
                return pl.lines.first().map_or(0.0, |l| l.height.max(0.0));
            }
            Some(Block::Table(_)) => continue,
            None => break,
        }
    }
    0.0
}

/// Whether the first paragraph of the table's first cell starts a new page.
fn table_page_break_before(ctx: &mut Ctx, t: &doc4me_doc::Table) -> bool {
    let first = t.rows.first().and_then(|r| r.cells.first()).and_then(|c| c.blocks.first());
    first.and_then(|b| b.as_para()).is_some_and(|p| ctx.resolved(p).page_break_before)
}

/// Whether a table row keeps with the next one (how a heading row stays with the rows it heads):
/// Word takes the row's keep flag from the first paragraph of its first cell.
fn row_keeps_with_next(ctx: &mut Ctx, row: &doc4me_doc::Row) -> bool {
    let first = row.cells.first().and_then(|c| c.blocks.first());
    first.and_then(|b| b.as_para()).is_some_and(|p| ctx.resolved(p).keep_next)
}

/// How far, points, a line may run past the room left on a page and still stay on it.
const LINE_FIT_TOLERANCE: f32 = 0.27;

/// And how far a table row may.
const ROW_FIT_TOLERANCE: f32 = 0.01;

/// Most header-row items repeated across the pages of all the document's tables (a row counts at
/// least one): far above any real table (three ordinary header rows over some 5,000 pages).
const MAX_HEADER_ITEMS: usize = 500_000;

/// How many items placing `items` again clones: each, and a clipped group's members at any depth.
/// Counting stops past `limit`, and keeps its own stack, so neither a huge nor a deeply nested
/// group makes the count itself costly.
fn placed_cost(items: &[Placed], limit: usize) -> usize {
    let mut count = 0usize;
    let mut stack = vec![items.iter()];
    while let Some(top) = stack.last_mut() {
        let Some(it) = top.next() else {
            stack.pop();
            continue;
        };
        count = count.saturating_add(1);
        if count > limit {
            break;
        }
        if let Placed::Clip { items, .. } = it {
            stack.push(items.iter());
        }
    }
    count
}

/// The first cell's first paragraph is adjacent to the paragraph before an in-flow table for
/// contextual spacing (it need not request contextual spacing itself).
fn table_starts_with_style(ctx: &mut Ctx, t: &doc4me_doc::Table, style: &str) -> bool {
    let first = t.rows.first().and_then(|r| r.cells.first()).and_then(|c| c.blocks.first());
    matches!(first.map(|b| &**b), Some(Block::Para(p)) if ctx.resolved(p).style == style)
}

/// A picture that splitting a table row into `a` (kept on this page) and `b` (the next page's
/// part) moves on while its paragraph keeps lines on this page: (the paragraph's path, the
/// picture's byte offset, its offset below the paragraph). Only pictures placed from their
/// paragraph (no alignment) that text wraps around.
fn float_going_on(ctx: &Ctx, a: &table::RowLayout, b: &table::RowLayout) -> Option<(Vec<u32>, usize, f32)> {
    b.items.iter().find_map(|it| {
        let Placed::Image { story, path, off, .. } = it else { return None };
        let float = ctx.doc.para(*story, path).and_then(|p| p.object_at(*off)).and_then(floating).map(|(_, _, f)| f)?;
        let wraps = matches!(float.wrap, Wrap::Square | Wrap::Tight | Wrap::Through);
        let kept = a.items.iter().any(|it| matches!(it, Placed::Lines { path: p, l0, l1, .. } if p == path && l1 > l0));
        (float.v_rel == Anchor::Paragraph && float.v_align.is_none() && wraps && kept && float.y.is_finite()).then(|| (path.0.clone(), *off, float.y))
    })
}

/// Where the line holding byte `off` of the paragraph at `path` starts in `row` (from its top).
fn anchor_line_top(row: &table::RowLayout, path: &[u32], off: usize) -> Option<f32> {
    row.items.iter().find_map(|it| match it {
        Placed::Lines { path: p, para, l0, l1, y, .. } if p.0 == path => {
            let lines = para.lines.get(*l0..*l1)?;
            let base = lines.first()?.top;
            let line = lines.iter().rev().find(|l| l.start <= off)?;
            Some(y + line.top - base)
        }
        _ => None,
    })
}

/// The picture at byte `off` of the paragraph at `path` in `row`, and the top of that
/// paragraph's first line there.
fn picture_and_text_top(row: &table::RowLayout, path: &[u32], off: usize) -> Option<(Rect, f32)> {
    let pic = row.items.iter().find_map(|it| match it {
        Placed::Image { rect, path: p, off: o, .. } if p.0 == path && *o == off => Some(*rect),
        _ => None,
    })?;
    let top = row.items.iter().find_map(|it| match it {
        Placed::Lines { path: p, l0, l1, y, .. } if p.0 == path && l1 > l0 => Some(*y),
        _ => None,
    })?;
    Some((pic, top))
}

/// A floating form's checkbox question and the response row below it share a page. The
/// response has an empty label column and a cell spanning the question and checkbox columns.
fn form_response(question: &doc4me_doc::table::Row, response: &doc4me_doc::table::Row) -> bool {
    if question.cells.len() < 3 {
        return false;
    }
    let response_shape = match response.cells.as_slice() {
        [field] => field.props.span >= 2,
        [label, field] => {
            label.props.span <= 1 && field.props.span >= 2 && label.blocks.iter().all(|b| matches!(&**b, Block::Para(p) if p.text.trim().is_empty()))
        }
        _ => false,
    };
    let has_label = question.cells.first().is_some_and(|c| c.blocks.iter().any(|b| matches!(&**b, Block::Para(p) if !p.text.trim().is_empty())));
    let labels = question
        .cells
        .iter()
        .filter_map(|c| {
            c.blocks.iter().find_map(|b| match &**b {
                Block::Para(p) if !p.text.trim().is_empty() => Some(p.text.trim()),
                _ => None,
            })
        })
        .collect::<Vec<_>>();
    let has_response_prompt = response.cells.iter().flat_map(|c| &c.blocks).any(
        |b| matches!(&**b, Block::Para(p) if { let text = p.text.trim_start().to_lowercase(); text.starts_with("if") || text.starts_with("as") }),
    );
    response_shape
        && has_label
        && has_response_prompt
        && labels.iter().any(|s| s.trim_end().ends_with(['?', ':', '.']))
        && question.cells.iter().skip(1).any(|c| c.blocks.iter().any(|b| matches!(&**b, Block::Para(p) if p.text.contains(['☐', '☑', '☒']))))
}

/// A single-cell panel with an inline image and separately anchored graphics may use the
/// graphics as overlays on that image. When the panel fits a page, keep those layers together.
fn is_layered_panel(t: &doc4me_doc::Table) -> bool {
    let [row] = t.rows.as_slice() else { return false };
    let [cell] = row.cells.as_slice() else { return false };
    if row.props.height_rule != doc4me_doc::props::HeightRule::AtLeast {
        return false;
    }
    let objects = cell
        .blocks
        .iter()
        .filter_map(|b| match &**b {
            Block::Para(p) => Some(p.objects.iter()),
            _ => None,
        })
        .flatten();
    let inline_image = objects.clone().any(|o| matches!(o, InlineObject::Image { .. }) && !o.is_floating());
    inline_image && objects.filter(|o| o.is_floating()).take(2).count() == 2
}

/// The table's own bottom border, drawn under its part on each page but the last: only without
/// repeated header rows and inside horizontal borders.
fn break_edge(t: &doc4me_doc::Table) -> Option<Border> {
    let headed = t.rows.first().is_some_and(|r| r.props.header);
    t.props.borders.as_ref().filter(|b| !headed && !b.between.is_some_and(|e| e.is_visible())).and_then(|b| b.bottom).filter(Border::is_visible)
}

/// The width of [`break_edge`].
fn break_edge_width(t: &doc4me_doc::Table) -> f32 {
    break_edge(t).map_or(0.0, |b| b.width.clamp(0.0, 12.0))
}

/// The room row `ri` needs under it on its page for the border there, when another row follows
/// (the last row's own border is part of it).
fn edge_below(t: &doc4me_doc::Table, tl: &table::TableLayout, ri: usize) -> f32 {
    if ri + 1 >= tl.rows.len() {
        return 0.0;
    }
    let own = tl.rows.get(ri).map_or(0.0, table::bottom_border);
    break_edge_width(t).max(own)
}

/// The rows from `ri` on that keep with the next one: how tall they are together (with the start
/// of what follows the table when they run to its end), and what the row after them needs to
/// start. `None` when nothing keeps with row `ri`.
fn kept_run(
    ctx: &mut Ctx,
    pb: &PageBuilder,
    (t, tl, block): (&doc4me_doc::Table, &table::TableLayout, usize),
    keeps: &[bool],
    ri: usize,
    cant_split: &dyn Fn(usize) -> bool,
) -> Option<(f32, f32)> {
    let mut need = 0.0;
    let mut k = ri;
    while keeps.get(k) == Some(&true) && k + 1 < tl.rows.len() {
        need += tl.rows.get(k).map_or(0.0, |r| r.height);
        k += 1;
    }
    // The run reaches the table's last row: it keeps with the start of what follows the
    // table (zenodo-051's one-cell table holding a picture set to keep with next goes to
    // the next page with the caption under the table in Word's PDF).
    let to_end = keeps.get(k) == Some(&true) && k + 1 == tl.rows.len() && t.props.float.is_none();
    if to_end {
        need += tl.rows.get(k).map_or(0.0, |r| r.height);
        need += keep_next_need(ctx, block, pb.col_w(), 0.0, false, false, pb.uncapped_bottom() - pb.top);
        return Some((need, 0.0));
    }
    if k == ri {
        return None;
    }
    let next_start = tl.rows.get(k).map_or(0.0, |next| {
        // (A row of a minimum height starts only where that height fits.)
        let least = t.rows.get(k).and_then(|r| r.props.height).filter(|h| h.is_finite()).unwrap_or(0.0).min(next.height);
        if cant_split(k) { next.height } else { table::start_need(next).max(least) }
    });
    Some((need, next_start))
}

fn place_table(ctx: &mut Ctx, pb: &mut PageBuilder, t: &doc4me_doc::Table, block: usize, body_top: f32) {
    pb.keep_chain = None;
    // A table in the flow is the first thing on the page after the break: a paragraph that later
    // starts another page at its top isn't the page's first after a break.
    if t.props.float.is_none() {
        pb.after_break = false;
    }
    if let Some((style, true, after, _)) = pb.prev.take()
        && !pb.at_top()
        && t.props.float.is_none()
        && table_starts_with_style(ctx, t, &style)
    {
        pb.y -= after;
    }
    // A page break before the first row's paragraph moves the whole table to a new page, as Word
    // does (and as an ODT table starting a page opens). Before the table is laid out, so its
    // cells' fields (PAGE) are those of the page it lands on.
    if t.props.float.is_none() && !pb.at_top() && !pb.web && table_page_break_before(ctx, t) {
        pb.new_page(block, body_top);
    }
    ctx.fields.page = pb.number;
    let width = pb.col_w();
    let mut tl = table::layout_table(ctx, StoryRef::Body, t, &[block as u32], width, 1);
    let mut tall_text_float: Option<f32> = None;
    if let Some(f) = t.props.float.filter(|_| !pb.web) {
        // Before Word 2013 layout (compatibility mode 15) an offset places the first cell's text,
        // so the edge sits a cell margin further out (and the indent further); from it the edge
        // is there, half its border in.
        let legacy = table::float_offset_shift(ctx, t);
        let h: f32 = tl.rows.iter().map(|r| r.height).sum();
        // A blank page/margin-positioned background can extend through the margins, like a
        // page-positioned drawing (zenodo-136). Its minimum-height insets may bleed across the
        // page edge. Content-bearing tables and paragraph anchors retain the body-height limit
        // and the existing split path, so this cannot clip table text onto a single page.
        let blank_panel = matches!(f.v_rel, Anchor::Page | Anchor::Margin)
            && t.rows
                .iter()
                .flat_map(|r| &r.cells)
                .flat_map(|c| &c.blocks)
                .all(|b| matches!(&**b, Block::Para(p) if p.text.is_empty() && p.objects.is_empty()));
        let fits = if blank_panel { tl.float_fit_height <= pb.sect.page_h + 0.01 } else { h <= pb.uncapped_bottom() - pb.top + 0.01 };
        // One placed from the text that would run past the page's end splits across pages
        // like a table in the text (Word's multi-page floating tables): zenodo-136's last
        // activity table keeps its five heading rows at the foot of page 24 in Word's PDF, and
        // govuk-067's "Health declaration" table keeps its C1 rows on page 7 and goes on to C2
        // on page 8. A table that starts a page and fits is placed whole as before.
        let runs_off = matches!(f.v_rel, Anchor::Paragraph | Anchor::Line)
            && f.v_align.is_none()
            && f.y >= 0.0
            && !pb.at_top()
            && pb.y + f.y + h > pb.bottom + 0.01;
        if fits && !runs_off {
            place_floating_table(ctx, pb, &tl, &f, legacy, block, body_top);
            return;
        }
        // Placed from the text, it starts a new page below its anchor's first line: govuk-067's
        // "Role details" table, 1 twip below an empty 12 pt Tahoma paragraph and pushed to the
        // next page by the table above it, starts that line's 14.5 pt down there in Word's PDF.
        if matches!(f.v_rel, Anchor::Paragraph | Anchor::Line) && f.v_align.is_none() && f.y >= 0.0 {
            tall_text_float = Some(f.y.max(anchor_line(ctx, block, pb.col_w())));
        }
        // Too tall for a page: Word lets it run across pages like a table in the text, from its
        // own left edge.
        tl.x = float_table_x(pb, tl.width, &f, legacy, ctx.doc.settings.mirror_margins) - pb.col_x();
        // It starts at its own place on the page when that is below the text so far: zenodo-053's
        // activity tables (2411 twips from the page top, longer than a page) begin there in
        // Word's PDF and run on to the next page, under the floating heading table above them.
        if f.v_align.is_none() {
            // One placed from the text starts its offset below where it stands in the text:
            // zenodo-068's checklist table (353 twips below the text, too long for a page)
            // starts 17.65 pt under the heading before it in Word's PDF.
            let top = match f.v_rel {
                Anchor::Page => Some(f.y),
                Anchor::Margin => Some(pb.sect.margin_top.abs() + f.y),
                Anchor::Paragraph | Anchor::Line if f.y > 0.0 => Some(pb.y + f.y),
                _ => None,
            };
            // At the top of a page it stands at its own place even above the top margin: zenodo-053's
            // activity tables 1324 twips from the page top start at 66.2 pt on a fresh page in
            // Word's PDF, as the ones that fit a page do.
            let fresh = pb.at_top();
            if let Some(top) = top.filter(|t| t.is_finite() && (*t > pb.y || (fresh && *t >= 0.0)) && *t < pb.bottom) {
                pb.y = top;
            }
        }
    }
    // A table in the text flow starts below the floating objects in its way. Any table also
    // clears one placed (about) where it starts: govuk-067's "Role details" table follows
    // "Personal details", both 1 twip below the same paragraph, and runs on below it in Word's
    // PDF instead of over it; its "E3" table, in the text right after the floating "E" table
    // 1 twip down, starts the next page below it instead of over it.
    if !pb.web {
        let (x0, x1) = (pb.col_x() + tl.x, pb.col_x() + tl.x + tl.width);
        let same_spot: Vec<WrapArea> = pb
            .excl
            .iter()
            .skip(pb.seeded)
            .filter(|(r, ..)| r.y > pb.y && r.y <= pb.y + 1.0)
            .map(|(r, b, c, w, k)| (Rect::new(r.x, pb.y, r.w, (r.bottom() - pb.y).max(0.0)), *b, c.clone(), *w, *k))
            .collect();
        pb.y = below(&same_spot, pb.y, x0, x1);
    }
    // Its own space above (ODT), not at the top of a page.
    if !pb.at_top() {
        pb.y += t.props.own_space().0;
    }
    // One narrow enough stands beside the drawings there instead, as in Word, and its rows above a
    // drawing further down stay there, the others going on below it.
    let inline = t.props.float.is_none() && !pb.web;
    // The height of the rows from each one on.
    let mut rest_h = vec![0.0f32; tl.rows.len() + 1];
    for (i, row) in tl.rows.iter().enumerate().rev() {
        let below = rest_h.get(i + 1).copied().unwrap_or(0.0);
        if let Some(h) = rest_h.get_mut(i) {
            *h = below + row.height;
        }
    }
    let begun = tl.rows.first().filter(|_| inline).map(|row| beside::Need {
        all: rest_h.first().copied().unwrap_or(0.0),
        first: row.height + edge_below(t, &tl, 0),
        leading: -beside::merged_span(row).0,
    });
    let begun = begun.and_then(|need| beside::fit(ctx, pb, (&tl, block), need, (pb.y, None), true));
    if begun.is_none() {
        below_floats(pb, pb.col_x() + tl.x, pb.col_x() + tl.x + tl.width);
    }
    if let Some(off) = tall_text_float
        && !pb.at_top()
        && let Some(first) = tl.rows.first()
    {
        let cant_split = t.rows.first().is_some_and(|r| r.props.cant_split) || is_layered_panel(t);
        let start = if cant_split { first.height } else { table::first_line_bottom(first).min(first.height) };
        if pb.y + start > pb.bottom + 0.01 && off + start <= pb.uncapped_bottom() - pb.top + 0.01 {
            pb.advance(block, body_top);
            pb.y += off;
        }
    }
    let header_rows: Vec<usize> = (0..t.rows.len()).take_while(|r| t.rows.get(*r).is_some_and(|row| row.props.header)).collect();
    // The part of the table being placed: on a page or in a column, above, between or below the
    // drawings there. Where it has to end above one, the page ends there for its rows
    // (`pb.bottom`); `full` is then the page's own bottom.
    let begun = begun.unwrap_or(beside::Part { x: pb.col_x() + tl.x, top: pb.y, bottom: f32::INFINITY });
    let part = std::cell::Cell::new(begun);
    let full = std::cell::Cell::new(pb.bottom);
    let parts = std::cell::Cell::new(0usize);
    let start_part = |pb: &mut PageBuilder, p: beside::Part| {
        pb.y = p.top;
        full.set(pb.bottom);
        pb.bottom = pb.bottom.min(p.bottom);
        part.set(p);
        parts.set(parts.get() + 1);
    };
    let whole_page = |pb: &mut PageBuilder| {
        if part.get().bottom.is_finite() {
            pb.bottom = full.get();
        }
    };
    let obstructed = || part.get().bottom < full.get();
    let notes = |ctx: &mut Ctx, pb: &mut PageBuilder, items: &[Placed]| {
        whole_page(pb);
        table_notes(ctx, pb, items);
        full.set(pb.bottom);
        pb.bottom = pb.bottom.min(part.get().bottom);
    };
    start_part(pb, begun);
    let place = |pb: &mut PageBuilder, row: &table::RowLayout| {
        let (x, y) = (part.get().x, pb.y);
        if let Some(pg) = pb.page() {
            for it in &row.items {
                let mut it = it.clone();
                it.translate(x, y);
                pg.items.push(it);
            }
        }
        pb.y += row.height;
        pb.content_bottom = pb.content_bottom.max(pb.y);
    };
    // A cell merged down over a page break: on each page its area is the rows there, closed by its
    // bottom border, and its fill and top border go on at the top of the next one.
    #[derive(Default)]
    struct Running {
        /// Where the items of the table's part on this page start; none before a row is placed.
        from: Option<usize>,
        /// The closing borders of the merges that run past the last row placed, and their cells.
        end: Vec<Placed>,
        spans: Vec<(f32, f32)>,
    }
    let running = std::cell::RefCell::new(Running::default());
    let in_spans = |spans: &[(f32, f32)], r: &Rect| spans.iter().any(|&(x, w)| (r.x - x).abs() < 0.01 && (r.w - w).abs() < 0.01);
    let place_body = |pb: &mut PageBuilder, row: &table::RowLayout| {
        // (A hidden row draws nothing.)
        if row.items.is_empty() && row.height <= 0.0 {
            return;
        }
        let (x, y) = (part.get().x, pb.y);
        let mut run = running.borrow_mut();
        let mut rules = Vec::new();
        if let Some(pg) = pb.page().filter(|_| run.from.is_none()) {
            run.from = Some(pg.items.len());
            // (The fill goes under the row's content, the border over it.)
            for it in &row.merge.top {
                let mut it = it.clone();
                it.translate(x, y);
                if matches!(it, Placed::Fill { .. }) || table::is_backdrop(&it) {
                    pg.items.push(it);
                } else {
                    rules.push(it);
                }
            }
        }
        place(pb, row);
        if let Some(pg) = pb.page() {
            pg.items.extend(rules);
        }
        run.end.clone_from(&row.merge.end);
        for it in &mut run.end {
            it.translate(x, y);
        }
        run.spans.clear();
        run.spans.extend(row.merge.spans.iter().map(|&(mx, w)| (x + mx, w)));
    };
    // The table's part on this page ends here: close the merges that run on.
    let close_merges = |pb: &mut PageBuilder| {
        let run = running.take();
        let bottom = pb.y;
        if let Some(pg) = pb.page() {
            for it in pg.items.iter_mut().skip(run.from.unwrap_or(usize::MAX)) {
                if let Placed::Fill { rect, .. } | Placed::Cell { rect, .. } = it
                    && in_spans(&run.spans, rect)
                    && rect.y < bottom
                    && rect.bottom() > bottom
                {
                    rect.h = bottom - rect.y;
                } else if let Placed::Clip { rect, .. } = &*it
                    && in_spans(&run.spans, rect)
                    && rect.y < bottom
                    && rect.bottom() > bottom
                    && table::is_backdrop(it)
                {
                    table::resize_backdrop(it, bottom);
                }
            }
            pg.items.extend(run.end);
        }
    };
    // Rows that keep with the next one (see `row_keeps_with_next`).
    let form_responses: Vec<bool> = std::iter::once(false).chain(t.rows.windows(2).map(|pair| form_response(&pair[0], &pair[1]))).collect();
    let form_questions: Vec<bool> = t.rows.iter().enumerate().map(|(ri, _)| form_responses.get(ri + 1) == Some(&true)).collect();
    let layered_panel = is_layered_panel(t);
    // (Of a whole page: a continuous section can start partway down one.)
    let whole_column = move |pb: &PageBuilder| pb.uncapped_bottom() - pb.top.min(body_top);
    let pb_page_h = whole_column(pb);
    // A row of exact height never breaks either: it moves on whole.
    let exact_row = |ri: usize| {
        t.rows.get(ri).is_some_and(|r| r.props.height_rule == HeightRule::Exact && r.props.height.is_some_and(|h| h > 0.0 && h <= pb_page_h))
    };
    let cant_split_row = |ri: usize| {
        layered_panel
            || exact_row(ri)
            || t.rows.get(ri).is_some_and(|r| r.props.cant_split)
            || form_responses.get(ri) == Some(&true)
            || form_questions.get(ri) == Some(&true)
    };
    let keeps: Vec<bool> =
        t.rows.iter().enumerate().map(|(ri, r)| form_responses.get(ri + 1) == Some(&true) || row_keeps_with_next(ctx, r)).collect();
    let header_h: f32 = header_rows.iter().filter_map(|r| tl.rows.get(*r)).map(|r| r.height).sum();
    // Header rows are re-placed on every page a table spills onto, so a table is O(header items ×
    // pages) placed items, and an exact-height header row keeps all its overflowing text without
    // growing: a few KB of document could otherwise fill memory (WordCraft #1235, #3692). Once
    // `MAX_HEADER_ITEMS` items have been repeated across the document's tables, later pages carry
    // no header rows; pagination still finishes.
    let header_cost =
        header_rows.iter().filter_map(|i| tl.rows.get(*i)).map(|r| placed_cost(&r.items, MAX_HEADER_ITEMS).max(1)).fold(0, usize::saturating_add);
    // The caption said again over each further part ([`TableProps::continued_caption`]).
    let again = match &t.props.continued_caption {
        Some(words) if !pb.web => continued::caption(ctx, block, words, pb.col_w()).filter(|(_, h)| *h < (pb.uncapped_bottom() - pb.top) / 2.0),
        _ => None,
    };
    let again_h = again.as_ref().map_or(0.0, |(_, h)| *h);
    // Merged cells' text left over from an earlier page: the last row of its merge, the part of
    // the table it was cut in, and the rest (from its continuation's top).
    let mut carry: Vec<(usize, usize, table::RowLayout)> = Vec::new();
    // It goes on at the top of the first row of its merge placed on a later page, column or part of one (row
    // `ri`; `None` places all that is left). Returns what it placed, for its footnotes.
    let drop_carry = |pb: &mut PageBuilder, carry: &mut Vec<(usize, usize, table::RowLayout)>, ri: Option<usize>| {
        let key = parts.get();
        let (x, y) = (part.get().x, pb.y);
        let mut placed = Vec::new();
        let mut i = 0;
        while i < carry.len() {
            let Some((end, at, _)) = carry.get(i) else { break };
            if ri.is_some_and(|ri| ri > *end || *at == key) {
                i += 1;
                continue;
            }
            let (_, _, rest) = carry.remove(i);
            if let Some(pg) = pb.page() {
                for it in &rest.items {
                    let mut it = it.clone();
                    it.translate(x, y);
                    pg.items.push(it);
                }
            }
            pb.content_bottom = pb.content_bottom.max(y + rest.height);
            placed.extend(rest.items);
        }
        placed
    };
    // The table's own top border, drawn again at the top of each later page the table runs onto
    // (no repeated header rows, no inside horizontal border): zenodo-103's appendix tables, whose
    // 1.5 pt top border stands at the top of page 5 above the rows continued there in Word's
    // PDF, 1.5 pt above their text.
    let top_edge = t
        .props
        .borders
        .as_ref()
        .filter(|b| !b.between.is_some_and(|e| e.is_visible()))
        .and_then(|b| b.top)
        .filter(|b| b.is_visible() && header_rows.is_empty() && !pb.web);
    // And its bottom border under the part of it on each page but the last, which the rows there
    // leave room for: zenodo-103's page 10 ends its split row a line early in Word's PDF, above
    // the 1.5 pt bottom border drawn there.
    let bottom_edge = break_edge(t).filter(|_| !pb.web);
    let bottom_w = bottom_edge.map_or(0.0, |b| b.width.clamp(0.0, 12.0));
    // Where the table's rows start on the current page (to draw no border under none).
    let page_start = std::cell::Cell::new(pb.y);
    let close = |pb: &mut PageBuilder| {
        let Some(b) = bottom_edge.filter(|_| pb.y > page_start.get() + 0.01) else { return };
        let (x0, x1, y) = (part.get().x, part.get().x + tl.width, pb.y + bottom_w / 2.0);
        if let Some(pg) = pb.page() {
            pg.items.push(Placed::Rule { x0, y0: y, x1, y1: y, border: b });
        }
    };
    let edge = |pb: &mut PageBuilder| {
        let Some(b) = top_edge else { return };
        let w = b.width.clamp(0.0, 12.0);
        let (x0, x1, y) = (part.get().x, part.get().x + tl.width, pb.y + w / 2.0);
        if let Some(pg) = pb.page() {
            pg.items.push(Placed::Rule { x0, y0: y, x1, y1: y, border: b });
        }
        pb.y += w;
    };
    let edge_w = top_edge.map_or(0.0, |b| b.width.clamp(0.0, 12.0));
    // What the header rows' merged text paints above and below them.
    let mut header_span = (0.0f32, 0.0f32);
    let mut header_y = 0.0;
    for row in header_rows.iter().filter_map(|r| tl.rows.get(*r)) {
        let (a, b) = beside::merged_span(row);
        header_span = (header_span.0.min(header_y + a), header_span.1.max(header_y + b));
        header_y += row.height;
    }
    // The table goes on from row `ri` (`row`: what is left of it, which starts with `kept` points
    // of rows at least): below what ended this part of it, at the same place across the page, when
    // there is room (`true`), otherwise in the next column or page. `above`: what is placed over
    // the row in either case. A typed page break (`forced`) always ends the page.
    let move_on = |ctx: &mut Ctx,
                   pb: &mut PageBuilder,
                   (ri, row, kept): (usize, &table::RowLayout, f32),
                   (above_here, above_next): (f32, f32),
                   (joined, forced): (bool, bool)|
     -> bool {
        let (over, under) = beside::merged_span(row);
        let whole = row.height + edge_below(t, &tl, ri);
        let need = |above: f32| {
            let (top, bottom) = if above > 0.0 && !header_rows.is_empty() { header_span } else { (0.0, 0.0) };
            let first = (above + whole.max(under)).max(bottom);
            let all = above + row.height + rest_h.get(ri + 1).copied().unwrap_or(0.0);
            beside::Need { all: all.max(first), first, leading: (-top).max(-over - above) }
        };
        let room_for = |ctx: &mut Ctx, pb: &PageBuilder, p: &beside::Part, above: f32| {
            let start = if cant_split_row(ri) || header_rows.contains(&ri) { whole } else { (row_start_need(ctx, t, row, ri) + bottom_w).min(whole) };
            p.top + above + start.max(under).max(kept) <= pb.bottom.min(p.bottom) + 0.01
        };
        let ended = part.get();
        let boundary = ended.bottom.max(pb.y);
        let stays = inline && obstructed() && !forced;
        whole_page(pb);
        if stays
            && boundary < pb.bottom
            && let Some(p) = beside::fit(ctx, pb, (&tl, block), need(above_here), (boundary, Some(ended.x)), false)
            && room_for(ctx, pb, &p, above_here)
        {
            if joined {
                close(pb);
            }
            close_merges(pb);
            start_part(pb, p);
            return true;
        }
        if joined {
            close(pb);
        }
        close_merges(pb);
        // A drawing can leave too little room in the next column too: try them all, and a new page.
        for left in (0..=pb.cols.len()).rev() {
            if forced && left == pb.cols.len() {
                pb.new_page(block, body_top);
            } else {
                pb.advance(block, body_top);
            }
            let top = pb.y;
            let found = if inline { beside::fit(ctx, pb, (&tl, block), need(above_next), (top, None), false) } else { None };
            let p = found.unwrap_or(beside::Part { x: pb.col_x() + tl.x, top, bottom: f32::INFINITY });
            // A continuous section can leave every column on this page short.
            let clear = p.bottom >= pb.bottom && p.top <= top && pb.at_empty_top();
            if left == 0 || clear || room_for(ctx, pb, &p, above_next) {
                start_part(pb, p);
                break;
            }
        }
        false
    };
    // The same between two rows or parts of a row, with the table's bottom edge under what is
    // placed (`open`; the last row closes itself), its top edge over the rest (`joined`) and, on a
    // new page or in a new column, its header rows again (`false`).
    let go_on =
        |ctx: &mut Ctx, pb: &mut PageBuilder, (ri, row, kept): (usize, &table::RowLayout, f32), (open, joined, forced): (bool, bool, bool)| -> bool {
            let edge_w = if joined { edge_w } else { 0.0 };
            let repeat = !header_rows.contains(&ri) && ctx.header_repeats.saturating_add(header_cost) <= MAX_HEADER_ITEMS;
            let headers = if repeat { header_h } else { 0.0 };
            let caption = again.as_ref().filter(|_| !header_rows.contains(&ri));
            let over = edge_w + headers + if caption.is_some() { again_h } else { 0.0 };
            let here = move_on(ctx, pb, (ri, row, kept), (edge_w, over), (open, forced));
            if let Some((para, h)) = caption.filter(|_| !here) {
                let (x, y) = (pb.col_x(), pb.y);
                if let Some(pg) = pb.page() {
                    let (path, para, l1) = (Path::default(), para.clone(), para.lines.len());
                    pg.items.push(Placed::Lines { story: DECOR_STORY, path, para, l0: 0, l1, x, y, turn: TextDirection::Horizontal });
                }
                pb.y += h;
            }
            if joined {
                edge(pb);
            }
            page_start.set(pb.y);
            if repeat && !here {
                ctx.header_repeats += header_cost;
                for h in header_rows.iter().filter_map(|hr| tl.rows.get(*hr)) {
                    place(pb, h);
                }
            }
            here
        };
    // Initial headers and the first body row's start form one page prefix (govuk-052).
    // Oversized prefixes retain the existing overflow behavior.
    // (A continuous section can leave every column on this page short: only a full-height one can
    // take a row that is too tall for it.)
    let mut prefix = if pb.at_empty_top() && !obstructed() { None } else { table_header_start_need(ctx, t, &tl) };
    // Rows kept with the next one go over together, their header rows with them (not a first row
    // that splits where it stands).
    if let Some(need) = &mut prefix
        && ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT
    {
        let first = header_rows.len();
        let stays = cant_split_row(first) || pb.y + header_h + tl.rows.get(first).map_or(0.0, |r| r.height) <= pb.bottom + 0.01;
        if stays && let Some((kept, next_start)) = kept_run(ctx, pb, (t, &tl, block), &keeps, first, &cant_split_row) {
            let all = header_h + kept + next_start;
            if all <= whole_column(pb) {
                *need = need.max(all);
            }
        }
    }
    // (Above a drawing the text of a merge starting in that row has to fit too.)
    if let Some(need) = &mut prefix
        && obstructed()
        && ctx.doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT
        && let Some(row) = tl.rows.get(header_rows.len())
    {
        *need = need.max(header_h + beside::merged_span(row).1);
    }
    if let Some(need) = prefix
        && pb.y + need > pb.bottom + 0.01
        && need <= whole_column(pb) + 0.01
    {
        let first = header_rows.len();
        if let Some(row) = tl.rows.get(first).or(tl.rows.last()) {
            move_on(ctx, pb, (first, row, need - header_h), (header_h, header_h), (false, false));
        }
        page_start.set(pb.y);
    }
    // The page the table starts, when it is at its top.
    let opened = (pb.at_empty_top() && !obstructed()).then_some((pb.pages.len(), pb.col));
    for (ri, row) in tl.rows.iter().enumerate() {
        let splittable = !header_rows.contains(&ri) && !cant_split_row(ri);
        // A run of rows that keep with the next goes to the next page with that row's start when
        // they don't fit together here (and would on a page of their own).
        if keeps.get(ri) == Some(&true)
            && !header_rows.contains(&ri)
            && (!pb.at_empty_top() || obstructed())
            && (ri == 0 || keeps.get(ri - 1) != Some(&true))
            && let Some((kept, next_start)) = kept_run(ctx, pb, (t, &tl, block), &keeps, ri, &cant_split_row)
        {
            // A row that starts here but goes on past the page anyway splits where it stands. A
            // run whose follower is taller than a page starts a page of its own all the same.
            let splits_here = pb.y + tl.rows.get(ri).map_or(0.0, |r| r.height) > pb.bottom + 0.01 && !cant_split_row(ri);
            let need = kept + next_start;
            if pb.y + need > pb.bottom + 0.01 && !splits_here && kept + header_h <= whole_column(pb) {
                go_on(ctx, pb, (ri, row, need), (ri > 0, ri > 0, false));
            }
        }
        // Text of a merge starting here that would run into the drawing below goes on past it with
        // the row.
        for _ in 0..=pb.cols.len() + 1 {
            let under = if obstructed() { beside::merged_span(row).1 } else { 0.0 };
            if under <= 0.0 || pb.y + under <= pb.bottom + 0.01 {
                break;
            }
            go_on(ctx, pb, (ri, row, 0.0), (ri > 0, ri > 0, false));
        }
        // A page break typed in a cell ends the page there; the rest of the row starts the next
        // one (Word).
        // (Not in a row of exact height: it never breaks, and Word ignores the break there.)
        let exact = t.rows.get(ri).is_some_and(|r| r.props.height_rule == doc4me_doc::props::HeightRule::Exact && r.props.height.is_some());
        let mut pieces: Vec<std::borrow::Cow<'_, table::RowLayout>> = vec![std::borrow::Cow::Borrowed(row)];
        let mut leading_break = false;
        while !exact && pieces.len() < 64 {
            let Some(last) = pieces.last() else { break };
            let Some((a, b)) = table::page_break_cut(last).and_then(|c| table::split_row(last, c)) else { break };
            let first_piece = pieces.len() == 1 && !leading_break;
            pieces.pop();
            if first_piece && table::only_page_breaks(&a) {
                leading_break = true;
            } else {
                pieces.push(std::borrow::Cow::Owned(a));
            }
            pieces.push(std::borrow::Cow::Owned(b));
        }
        if leading_break && (!pb.at_top() || pb.col > 0) {
            go_on(ctx, pb, (ri, row, 0.0), (false, false, true));
        }
        // A merge that starts in a row placed whole here but goes on past this page: its centred
        // or bottom-aligned text is aligned within the part of it on this page (Word).
        if let [only] = pieces.as_mut_slice()
            && !only.merged.is_empty()
            && pb.y + only.height <= pb.bottom + 0.01
        {
            let only_h = only.height;
            let room = |m: &table::MergedSpan| {
                let mut y = pb.y + only_h;
                let mut vis = only_h;
                // What shows above rows that fit but keep with one that doesn't, and go on with it.
                let mut above_kept = None;
                for k in ri + 1..=ri.saturating_add(m.rows) {
                    let Some(next) = tl.rows.get(k) else { break };
                    // (Nor does one whose own merged text goes on past the drawing below.)
                    let moved = obstructed() && y + beside::merged_span(next).1 > pb.bottom + 0.01;
                    if moved {
                        vis = above_kept.unwrap_or(vis);
                        break;
                    }
                    if y + next.height <= pb.bottom + 0.01 {
                        above_kept = if keeps.get(k) == Some(&true) { above_kept.or(Some(vis)) } else { None };
                        y += next.height;
                        vis += next.height;
                        continue;
                    }
                    // A row that splits here leaves the rest of the page to the merge.
                    // (Not one that moves on whole for want of room for its minimum height, as
                    // below: zenodo-068's last website row, 1297 twips at least.)
                    let can_split = !cant_split_row(k) && !t.rows.get(k).is_some_and(|r| r.props.header);
                    let min_room = match t.rows.get(k).map(|r| (r.props.height, r.props.height_rule)) {
                        Some((Some(h), HeightRule::AtLeast)) if h.is_finite() => {
                            h + table::row_top_margin(ctx, t, k) + table::row_bottom_margin(ctx, t, k)
                        }
                        _ => 0.0,
                    };
                    if can_split && pb.bottom - y >= min_room - 0.01 && y + table::first_line_bottom(next).min(next.height) <= pb.bottom + 0.01 {
                        vis += (pb.bottom - y).max(0.0);
                    } else if let Some(above) = above_kept {
                        vis = above;
                    }
                    break;
                }
                vis
            };
            if let Some(cut) = only.with_merges_cut(room) {
                *only = std::borrow::Cow::Owned(cut);
            }
            // Text of a merge that runs past the part of the merge on this page goes on in the
            // merge's rows on the next page, as in Word: zenodo-068's website questions, one
            // merged cell over six rows, start page 3 with "Will it need continued maintenance"
            // beside that row's "Yes [ ]" in Word's PDF instead of running over the footer.
            // (Last span first: splicing one moves only the items after it.)
            let mut spans: Vec<(table::MergedSpan, f32)> = only.merged.iter().filter(|m| m.rows > 0).map(|m| (m.clone(), room(m))).collect();
            spans.sort_by_key(|(m, _)| std::cmp::Reverse(m.items.start));
            let key = parts.get();
            for (m, vis) in spans {
                if let Some(turned) = &m.turned {
                    if only.items.get(m.items.clone()).is_some()
                        && let Some(items) = turned.layout_cut(ctx, t, block, ri, vis)
                    {
                        let row = only.to_mut();
                        row.items.splice(m.items.clone(), [items]);
                        row.merged.retain(|s| s.items.start < m.items.start);
                    }
                    continue;
                }
                let Some(cell) = only.items.get(m.items.clone()) else { continue };
                let bottom = cell.iter().filter_map(Placed::content_bottom).fold(0.0f32, f32::max);
                // (Only into rows of this table: one never reached would lose the text.)
                if !vis.is_finite() || vis <= 0.0 || bottom <= vis + 0.01 || ri.saturating_add(m.rows) >= tl.rows.len() {
                    continue;
                }
                let part = table::RowLayout {
                    height: bottom,
                    items: cell.to_vec(),
                    merged: Vec::new(),
                    lifts: only.lifts.clone(),
                    merge: Default::default(),
                };
                let Some((kept, rest)) = table::split_row(&part, vis) else { continue };
                let row = only.to_mut();
                row.items.splice(m.items.clone(), kept.items);
                // The spans after this one no longer index their content (it moved).
                row.merged.retain(|s| s.items.start < m.items.start);
                carry.push((ri.saturating_add(m.rows), key, rest));
            }
        }
        let n_pieces = pieces.len();
        for (pi, piece) in pieces.iter().enumerate() {
            let row: &table::RowLayout = piece;
            // Whether the row is one taller than a page by its minimum height, now going on.
            let mut tall_rest = false;
            let mut rest: Option<table::RowLayout> = None;
            // The row laid out again with a picture moved on with its paragraph's next part, and
            // where that part starts in it.
            let mut relaid: Option<table::RowLayout> = None;
            let mut relaid_limit = f32::MAX;
            // On a new page holding only the repeated header rows.
            let mut fresh = false;
            // Each pass places the part of the row that fits, then breaks the page.
            for _ in 0..1000 {
                let cur = rest.as_ref().or(relaid.as_ref()).unwrap_or(row);
                // (Below a row before the last, room for the table's bottom border at the break.)
                let edge_room = if pb.web { 0.0 } else { edge_below(t, &tl, ri) };
                if pb.y + cur.height <= pb.bottom - edge_room + 0.01 {
                    break;
                }
                // A row doesn't start on a page with less room than its minimum height (`w:trHeight`
                // at least) with its cells' top and bottom margins, which Word adds to that height:
                // zenodo-173 moves a 29.45pt row whole with about 28pt left in Word, zenodo-140 a
                // 21 pt row with 5 pt margins whose first line would fit in the 27 pt left.
                let min_room = t
                    .rows
                    .get(ri)
                    .filter(|_| rest.is_none())
                    .and_then(|r| match (r.props.height, r.props.height_rule) {
                        (Some(h), HeightRule::AtLeast) if h.is_finite() => {
                            Some(h + table::row_top_margin(ctx, t, ri) + table::row_bottom_margin(ctx, t, ri))
                        }
                        _ => None,
                    })
                    .unwrap_or(0.0);
                // A row whose minimum height is more than a whole page (under the header rows
                // repeated there) never finds that room: it starts a page of its own, as in Word,
                // and splits there where its text does. Its parts are that tall together.
                let repeated = if header_rows.contains(&ri) { 0.0 } else { header_h + again_h };
                let oversized = min_room > full.get() - pb.top.min(body_top) - repeated + 0.01;
                let whole_height = cur.height;
                // The part of a split row kept on this page closes with the row's bottom cell
                // margin under its last line, as with its bottom border: zenodo-173 moves on a row
                // whose second line fits only without its 4 pt margin. (Only when the row splits
                // at all: one whose lines all fit but not its margin moves on whole.)
                let margin = table::row_bottom_margin(ctx, t, ri);
                // A row that can't split but doesn't fit even on a page of its own (under any
                // repeated header rows) splits all the same, as in Word: govuk-006's form panel,
                // one "can't split" row taller than a page, goes on to the next page from the
                // first page's last line in Word's PDF.
                let at_start = (pb.at_empty_top() || fresh) && !obstructed();
                // Moving on gains nothing either under the table's own header rows at the top of
                // the page they started on.
                let headed = ri > 0 && ri == header_rows.len() && opened == Some((pb.pages.len(), pb.col));
                let too_tall = at_start && !header_rows.contains(&ri) && cant_split_row(ri);
                // Its centred and bottom-aligned cells of one row align within the room left on
                // the page before it splits, as Word aligns them within the part kept here:
                // zenodo-136's publication row, whose centred "Yes" sat mid-row 94 pt down, splits
                // two lines into page 15 in Word's PDF instead of moving on whole.
                let room_left = pb.bottom - pb.y;
                let realigned = if room_left < cur.height {
                    cur.with_merges_cut(|m| if m.rows == 0 { room_left.max(m.content) } else { m.room() })
                } else {
                    None
                };
                let cur = realigned.as_ref().unwrap_or(cur);
                // Paragraphs kept with the next one go on with it, unless the row already starts
                // this page (it would never fit).
                let split_fn: fn(&table::RowLayout, f32) -> _ = if at_start { table::split_row } else { table::split_row_keeping };
                let room = pb.bottom - pb.y - if ri + 1 < tl.rows.len() { bottom_w } else { 0.0 };
                let can_split = (splittable || too_tall) && (pb.bottom - pb.y >= min_room - 0.01 || (oversized && (at_start || headed)));
                let split_to = |r: &table::RowLayout, room: f32| match split_fn(r, room) {
                    Some(_) if margin > 0.0 => split_fn(r, room - margin),
                    other => other,
                };
                // A nested row that can't split moves on with the rest of its cell; one that
                // doesn't fit on a page of its own splits all the same.
                let split_at = |r: &table::RowLayout| {
                    let cut = table::nested_keep_cut(ctx.doc, r, room, margin);
                    match split_to(r, cut) {
                        None if cut < room && at_start => split_to(r, room),
                        found => found,
                    }
                };
                let split = if !can_split {
                    None
                } else if relaid.is_some() && rest.is_none() {
                    table::split_row_before(cur, room - margin, relaid_limit)
                } else {
                    split_at(cur)
                };
                // They line up with the other cells' text kept here rather than with the page's end.
                let split = match split {
                    Some((first, rest)) if realigned.is_some() && relaid.is_none() => {
                        let part = table::kept_beside(cur, &first).map(|kept| (kept + margin).min(room));
                        let again = part.and_then(|part| {
                            cur.with_merges_cut(|m| {
                                if m.rows != 0 {
                                    m.room()
                                } else if m.content <= room {
                                    part.max(m.content)
                                } else {
                                    m.content
                                }
                            })
                        });
                        again.and_then(|r| split_at(&r)).or(Some((first, rest)))
                    }
                    other => other,
                };
                let split = split.filter(|(first, rest)| {
                    !(min_room > 0.0
                        && !at_start
                        && t.props.float.is_some_and(|float| matches!(float.v_rel, Anchor::Page | Anchor::Margin))
                        && table::leaves_single_line_cells(first, rest))
                });
                // A picture placed from its paragraph that runs past the page's end goes on to
                // the next page, and the line holding its anchor with it; it stands where that
                // part of the paragraph puts it, which wraps around it there, while the lines
                // kept here run on clear of it. zenodo-157's lens picture, Square-wrapped 9 pt
                // below the last paragraph of a one-cell page frame and anchored at its end,
                // stands 9 pt below page 3's top in Word's PDF; page 2 keeps three full-width
                // lines of that paragraph, the anchor's line and the line before it (widow
                // control) going on. (Once per row, for a row placed whole so far.)
                if relaid.is_none()
                    && rest.is_none()
                    && realigned.is_none()
                    && n_pieces == 1
                    && row.merged.iter().all(|span| span.turned.is_some())
                    && let Some((a, b)) = &split
                    && let Some((path, off, dy)) = float_going_on(ctx, a, b)
                    && let Some((pic, _)) = picture_and_text_top(cur, &path, off)
                {
                    let lay = |ctx: &mut Ctx, d: f32| {
                        let saved = std::mem::replace(&mut ctx.float_drops, vec![(path.clone(), off, d)]);
                        let again = table::layout_table(ctx, StoryRef::Body, t, &[block as u32], width, 1);
                        ctx.float_drops = saved;
                        again.rows.into_iter().nth(ri)
                    };
                    // First with the picture out of the paragraph's way, for the lines kept here;
                    // then where the paragraph's next part puts it.
                    let away = cur.height + 1.0 - pic.y;
                    let found = (|| {
                        let r1 = lay(ctx, away)?;
                        let limit = anchor_line_top(&r1, &path, off)? + 0.01;
                        let (_, b1) = table::split_row_before(&r1, room - margin, limit)?;
                        let (pic1, top1) = picture_and_text_top(&b1, &path, off)?;
                        // (The next page's part starts where its first line was, less the half
                        // point it keeps above that line: see `split_row`.)
                        let shift = pic.y + away - pic1.y;
                        // (From the part's first line rather than the half point above it, and a
                        // hair lower, so the wrap area its distance from the text puts there
                        // doesn't reach the last line kept above.)
                        let d = away + top1 + dy - pic1.y + 0.02;
                        let r2 = lay(ctx, d)?;
                        // The lines above the picture stay as they were, so the split does too.
                        let limit = shift + top1 + 0.01;
                        let (a2, b2) = table::split_row_before(&r2, room - margin, limit)?;
                        float_going_on(ctx, &a2, &b2)?;
                        Some((r2, limit))
                    })();
                    if let Some((r2, limit)) = found {
                        relaid = Some(r2);
                        relaid_limit = limit;
                        continue;
                    }
                }
                match split {
                    Some((a, b)) => {
                        let carried = drop_carry(pb, &mut carry, Some(ri));
                        notes(ctx, pb, &carried);
                        place_body(pb, &a);
                        notes(ctx, pb, &a.items);
                        // The part on the next page is at least the row's minimum height again
                        // (with the cells' margins, as for the whole row): zenodo-103's row [61]
                        // (1278 twips at least) goes on with two lines on page 11 but stands
                        // 63.9 pt tall there in Word's PDF.
                        let row_min = t
                            .rows
                            .get(ri)
                            .and_then(|r| match (r.props.height, r.props.height_rule) {
                                (Some(h), HeightRule::AtLeast) if h.is_finite() && h > 0.0 => {
                                    Some(h + table::row_top_margin(ctx, t, ri) + table::row_bottom_margin(ctx, t, ri))
                                }
                                _ => None,
                            })
                            .unwrap_or(0.0);
                        let row_min = if oversized || tall_rest {
                            tall_rest = true;
                            (whole_height - a.height).max(0.0)
                        } else {
                            row_min
                        };
                        rest = Some(if b.height < row_min { table::stretched(&b, row_min) } else { b });
                    }
                    // Like Word, a row that does not fit on an empty page, or under the header rows
                    // repeated there, is placed anyway and runs into the bottom margin.
                    None if at_start => break,
                    None => {}
                }
                let next = rest.as_ref().unwrap_or(row);
                fresh = !go_on(ctx, pb, (ri, next, 0.0), (ri + 1 < tl.rows.len(), true, false));
            }
            let last = rest.as_ref().or(relaid.as_ref()).unwrap_or(row);
            let carried = drop_carry(pb, &mut carry, Some(ri));
            notes(ctx, pb, &carried);
            place_body(pb, last);
            notes(ctx, pb, &last.items);
            if let Some(next) = pieces.get(pi + 1) {
                go_on(ctx, pb, (ri, next, 0.0), (ri + 1 < tl.rows.len(), true, true));
            }
        }
    }
    // Carried text whose rows all stayed on its page (it never should): under the table rather
    // than lost.
    if !carry.is_empty() {
        let carried = drop_carry(pb, &mut carry, None);
        notes(ctx, pb, &carried);
    }
    whole_page(pb);
    // Its own space below (ODT).
    pb.y += t.props.own_space().1;
}

/// Footnotes referenced in the cell lines of a placed table row (or part of one) go to the
/// bottom of the page, like those of body paragraphs; notes that don't fit there continue on
/// the next page (see [`PageBuilder::flush_notes`]).
fn table_notes(ctx: &mut Ctx, pb: &mut PageBuilder, items: &[Placed]) {
    if pb.web {
        return;
    }
    let mut ids: Vec<u32> = Vec::new();
    for it in items.iter().flat_map(hit::visible_items) {
        let Placed::Lines { story: StoryRef::Body, para, l0, l1, .. } = it else { continue };
        let (Some(a), Some(b)) = (para.lines.get(*l0), para.lines.get(l1.saturating_sub(1))) else { continue };
        for (ci, id) in &para.notes {
            if *ci >= a.c0 && *ci < b.c1 && !ids.contains(id) && !pb.notes.iter().any(|n| n.id == *id) {
                ids.push(*id);
            }
        }
    }
    let before = pb.notes_h();
    for id in ids {
        let Some(part) = ctx.doc.parts.get(&id).filter(|p| p.kind == doc4me_doc::PartKind::Footnote) else { continue };
        let blocks = part.blocks.clone();
        let BoxLayout { items, height: h, .. } = layout_box(ctx, StoryRef::Part(id), &blocks, &[], pb.sect.text_width(), None, 0, None);
        pb.notes.push(NoteBox::new(id, items, h, !ctx.doc.settings.add_para_spacing));
    }
    pb.bottom -= pb.notes_h() - before;
}

/// Place floating table `tl` (`w:tblpPr`): at its own position, which takes no room in the text
/// flow; the text after it wraps around it.
fn place_floating_table(ctx: &mut Ctx, pb: &mut PageBuilder, tl: &table::TableLayout, f: &TableFloat, legacy: f32, block: usize, body_top: f32) {
    let h: f32 = tl.rows.iter().map(|r| r.height).sum::<f32>().clamp(0.0, 100_000.0);
    let w = tl.width.clamp(1.0, 100_000.0);
    let [dl, dt, dr, db] = f.dist_from_text();
    for attempt in 0..2 {
        let s = pb.sect;
        let h_area = float_table_h_area(pb, f, ctx.doc.settings.mirror_margins);
        // The text a table anchored to it stands in: where the next paragraph starts.
        let v_area = match f.v_rel {
            Anchor::Page => (0.0, s.page_h),
            Anchor::Margin => (s.margin_top.abs(), s.text_height()),
            _ => (pb.y, 0.0),
        };
        let x = float_table_x(pb, w, f, legacy, ctx.doc.settings.mirror_margins);
        let mut others = pb.float_tables.clone();
        others.extend_from_slice(&page_wraps(ctx, pb).tables);
        let r = clear_of_float_tables(
            Rect::new(x, align_in(v_area, f.y, h, f.v_align), w, h),
            f,
            ctx.doc.settings.compat_mode >= 15,
            h_area.0 - legacy,
            &others,
        );
        // Like Word, a table that doesn't fit below the text before it moves to the next page with
        // its anchor: one placed relative to the paragraph when it would run off the page, one
        // placed on the page or margin when it would also cover the text already on the page.
        let moves = if f.v_rel == Anchor::Paragraph {
            r.bottom() > pb.bottom + 0.01
        } else {
            // (Text that is there: empty lines and the space beside a short line aren't covered.)
            pb.y + h > pb.bottom + 0.01
                && pb.pages.last().is_some_and(|pg| pg.items.iter().skip(pb.page_items_start).any(|it| placed_intersects(it, &r)))
        };
        if attempt == 0 && moves && !pb.at_top() {
            pb.advance(block, body_top);
            continue;
        }
        if let Some(pg) = pb.page() {
            let mut y = r.y;
            for row in &tl.rows {
                for it in &row.items {
                    let mut it = it.clone();
                    it.translate(r.x, y);
                    pg.items.push(it);
                }
                y += row.height;
            }
            pg.float_tables.push(Path::top(block));
        }
        let area = r.inset(-dl, -dt, -dr, -db);
        pb.excl.push((area, false, None, WrapText::BothSides, AreaKind::Table));
        pb.float_tables.push(area);
        return;
    }
}

/// Whether something shown of `item` lies in `rect`: its text's characters (not an empty line, nor
/// the room beside a short one), or its area.
fn placed_intersects(item: &Placed, rect: &Rect) -> bool {
    if let Some(bounds) = item.turned_bounds() {
        return bounds.intersects(rect);
    }
    match item {
        Placed::Lines { para, l0, l1, x, y, .. } => {
            let Some(lines) = para.lines.get(*l0..*l1) else { return false };
            let first = lines.first().map_or(0.0, |l| l.top);
            lines.iter().enumerate().any(|(k, l)| {
                let shown = |left: f32, right: f32| Rect::new(x + left, y + (l.top - first), right - left, l.height).intersects(rect);
                if para.label.is_some() && l0 + k == para.label_line() {
                    return shown(l.left, l.right);
                }
                para.clusters.get(l.c0..l.c1).is_some_and(|clusters| {
                    (l.c0..).zip(clusters).any(|(ci, c)| {
                        matches!(c.kind, para::ClKind::Text | para::ClKind::Space | para::ClKind::Tab | para::ClKind::Object(_))
                            && l.cl_left(ci).zip(l.cl_right(ci)).is_some_and(|(left, right)| shown(left, right))
                    })
                })
            })
        }
        Placed::Fill { rect: bounds, .. }
        | Placed::Image { rect: bounds, .. }
        | Placed::Shape { rect: bounds, .. }
        | Placed::Graphic { rect: bounds, .. }
        | Placed::Cell { rect: bounds, .. }
        | Placed::Object { rect: bounds, .. }
        | Placed::Clip { rect: bounds, .. } => bounds.intersects(rect),
        Placed::Rule { x0, y0, x1, y1, .. } => Rect::new(x0.min(*x1), y0.min(*y1), (x1 - x0).abs(), (y1 - y0).abs()).intersects(rect),
    }
}

/// The area a floating table's `x` is measured in: its start and width on the page.
fn float_table_h_area(pb: &PageBuilder, f: &TableFloat, mirror: bool) -> (f32, f32) {
    let s = pb.sect;
    match f.h_rel {
        // As laid out before an even page is mirrored (less the shift it then gets).
        Anchor::Page => (-page_frame(pb, mirror).sides().2, s.page_w),
        Anchor::Margin => (s.margin_left + s.gutter, s.text_width()),
        _ => (pb.col_x(), pb.col_w()),
    }
}

/// A floating table's left edge on the page (`legacy`: the first cell's left margin before Word
/// 2013 layout, when an offset places the cell's text).
fn float_table_x(pb: &PageBuilder, w: f32, f: &TableFloat, legacy: f32, mirror: bool) -> f32 {
    let h_align = PageFrame::h_align(Some(&page_frame(pb, mirror)), f.h_align);
    let x = align_in(float_table_h_area(pb, f, mirror), f.x, w, h_align);
    if f.h_align.is_none() { x - legacy } else { x }
}

/// Move `pb.y` below the floating objects in the way of something spanning `x0..x1` that
/// starts there (a table in the text flow doesn't wrap around them).
fn below_floats(pb: &mut PageBuilder, x0: f32, x1: f32) {
    pb.y = below(&pb.excl, pb.y, x0, x1);
}

/// `y`, moved below the wrap areas in `excl` in the way of something spanning `x0..x1` that
/// starts there.
fn below(excl: &[WrapArea], mut y: f32, x0: f32, x1: f32) -> f32 {
    for _ in 0..64 {
        let in_the_way = excl.iter().filter(|(r, ..)| r.y <= y + 0.01 && r.bottom() > y && r.x < x1 && r.right() > x0);
        let Some(bottom) = in_the_way.map(|(r, ..)| r.bottom()).reduce(f32::max) else { break };
        y = bottom;
    }
    y
}

/// [`below`] for something `h` tall: also below the wrap areas that start lower but within it.
fn below_span(excl: &[WrapArea], mut y: f32, h: f32, x0: f32, x1: f32) -> f32 {
    for _ in 0..64 {
        let in_the_way = excl.iter().filter(|(r, ..)| r.y < y + h - 0.01 && r.bottom() > y + 0.01 && r.x < x1 && r.right() > x0);
        let Some(bottom) = in_the_way.map(|(r, ..)| r.bottom()).reduce(f32::max) else { break };
        y = bottom;
    }
    y
}

/// Every section's headers (or footers, as `get` picks), with those it leaves out inherited from
/// the sections before it (Word's "link to previous"), resolved once in document order. Looking
/// back over the sections before it for every section and every page made a document of many
/// sections quadratic (WordCraft #3692, finding 13).
fn linked_all(sections: &[(usize, &SectionProps)], get: fn(&SectionProps) -> HeaderSet) -> Vec<HeaderSet> {
    let mut prev = HeaderSet::default();
    sections
        .iter()
        .map(|(_, s)| {
            let o = get(s);
            prev = HeaderSet { default: o.default.or(prev.default), first: o.first.or(prev.first), even: o.even.or(prev.even) };
            prev
        })
        .collect()
}

/// The section that names each part section `si` has in [`linked_all`] (default, first, even):
/// itself, or the one before it that part is inherited from (`usize::MAX`: no part).
fn named_by(sections: &[(usize, &SectionProps)], get: fn(&SectionProps) -> HeaderSet) -> Vec<[usize; 3]> {
    let mut prev = [usize::MAX; 3];
    let mut out = Vec::with_capacity(sections.len());
    for (si, (_, s)) in sections.iter().enumerate() {
        let own = get(s);
        for (from, part) in prev.iter_mut().zip([own.default, own.first, own.even]) {
            if part.is_some() {
                *from = si;
            }
        }
        out.push(prev);
    }
    out
}

/// Lay out header (or, `footer`, footer) `id` on a page of section `si` with `f`. A table's
/// percentage width in one the section inherits is of the text width of the section it comes
/// from, as Word has it: a full-width footer table of the portrait pages keeps its width on a
/// landscape page that goes on with their footer.
fn with_named<T>(ctx: &mut Ctx, footer: bool, si: usize, id: u32, f: impl FnOnce(&mut Ctx) -> T) -> T {
    let own = ctx.sections.get(si).map(|(_, s)| *s);
    let base = own.and_then(|own| {
        let set = if footer { own.footers } else { own.headers };
        if [set.default, set.first, set.even].contains(&Some(id)) {
            return None;
        }
        let from = ctx.named.get(usize::from(footer))?.get(si)?;
        from.iter().find_map(|&k| {
            let (_, s) = ctx.sections.get(k)?;
            let set = if footer { s.footers } else { s.headers };
            [set.default, set.first, set.even].contains(&Some(id)).then(|| s.text_width())
        })
    });
    // (A landscape page's turned onto the portrait sheet are laid out in that sheet's room.)
    let base = base.filter(|w| w.is_finite() && *w > 0.0).filter(|_| turned_sheet(ctx.doc, &ctx.sections, si).is_none());
    let before = std::mem::replace(&mut ctx.pct_base, base);
    let out = f(ctx);
    ctx.pct_base = before;
    out
}

/// Whether section `si` starts a page of its own, so that page is its first ("Different first
/// page"). A continuous section starts on the page of the section before: its first page is that
/// one, and the next page it runs onto takes its ordinary header, as in Word (zenodo-115's
/// two-column section, continuous from page 1, has page 2's running header in Word's PDF, not
/// its empty first-page one). (One turned the other way does start a page.)
fn starts_its_own_page(sections: &[(usize, &SectionProps)], si: usize) -> bool {
    let Some((_, sect)) = sections.get(si) else { return true };
    let turned = |i: usize| sections.get(i).is_some_and(|(_, s)| s.text_direction.is_turned());
    si == 0 || sect.start != SectionStart::Continuous || turned(si) != turned(si - 1)
}

fn headers_footers(ctx: &mut Ctx, pages: &mut [Page], sections: &[(usize, &SectionProps)]) {
    let total = pages.len() as u32;
    let totals = Totals::of(pages, sections);
    let even_odd = ctx.doc.settings.even_odd_headers;
    let (all_heads, all_feet) = (linked_all(sections, |s| s.headers), linked_all(sections, |s| s.footers));
    let styles = styleref::headers_use_styleref(ctx.doc).then(|| ctx.cache.style_index(ctx.doc));
    let mut first_of_section: HashSet<usize> = HashSet::new();
    let mut seen = HashSet::new();
    for (i, p) in pages.iter().enumerate() {
        if seen.insert(p.section) && starts_its_own_page(sections, p.section) {
            first_of_section.insert(i);
        }
    }
    for (i, page) in pages.iter_mut().enumerate() {
        if page.parity_filler {
            continue;
        }
        let Some((_, sect)) = sections.get(page.section) else { continue };
        // Inherit header/footer references from earlier sections (Word's "link to previous").
        let pick = |all: &[HeaderSet]| -> Option<u32> {
            let set = all.get(page.section).copied().unwrap_or_default();
            if sect.title_page && first_of_section.contains(&i) {
                return set.first;
            }
            if even_odd && page.number % 2 == 0 {
                return set.even.or(set.default);
            }
            set.default
        };
        let hid = pick(&all_heads);
        let fid = pick(&all_feet);
        page.hf_slot = if sect.title_page && first_of_section.contains(&i) {
            HfSlot::First
        } else if even_odd && page.number % 2 == 0 {
            HfSlot::Even
        } else {
            HfSlot::Default
        };
        ctx.fields.page = page.number;
        ctx.fields.page_format = sect.page_num_format;
        ctx.fields.pages = total;
        ctx.fields.section_pages = totals.section(page.section);
        ctx.fields.section = page.section as u32 + 1;
        // STYLEREF: the body paragraphs on this page.
        ctx.fields.styleref = styles.as_ref().map(|ix| {
            let paths = page.items.iter().filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Body, path, .. } => Some(path),
                _ => None,
            });
            (ix.clone(), ix.page_at(paths, page.first_block))
        });
        let sheet = turned_sheet(ctx.doc, sections, page.section);
        page.hf_turned = sheet.is_some();
        let gs = sheet.unwrap_or(sect);
        let sheet_h = if sheet.is_some() { sect.page_w } else { sect.page_h };
        let mut x = gs.margin_left + gs.gutter;
        if sheet.is_some() && ctx.doc.settings.mirror_margins && page.number % 2 == 0 {
            x += gs.margin_right - gs.margin_left - gs.gutter;
        }
        let w = gs.text_width();
        let turn = |items: &mut Vec<Placed>| {
            if sheet.is_some() {
                for it in items.iter_mut() {
                    it.turn(TextDirection::Down, sect.page_w, 0.0);
                }
            }
        };
        if let Some(id) = hid
            && let Some(part) = ctx.doc.parts.get(&id)
        {
            let blocks = part.blocks.clone();
            // What stands from the margin stands from the body as it is on this page.
            let area = sheet.is_none().then(|| (page.body.y, page.body.bottom()));
            let frame =
                PageFrame { sect: gs, margin_area: area, origin: (x, gs.header), number: ctx.fields.page, mirror: ctx.doc.settings.mirror_margins };
            let measured = measured_for_body(gs, all_heads.get(page.section).copied().unwrap_or_default(), page.hf_slot, id);
            let mut items = with_named(ctx, false, page.section, id, |ctx| {
                lay_header_box(ctx, frame, page.body.y, measured, |ctx, frame| {
                    layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, Some(frame))
                })
                .items
            });
            for it in &mut items {
                it.translate(x, gs.header);
            }
            turn(&mut items);
            page.header = items;
            page.header_story = Some(id);
        }
        if let Some(id) = fid
            && let Some(part) = ctx.doc.parts.get(&id)
        {
            let blocks = part.blocks.clone();
            // The footer's height fixes where it sits, which page-relative floats need.
            let h = with_named(ctx, true, page.section, id, |ctx| {
                uncounted(ctx, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, None)).height
            });
            let top = sheet_h - gs.footer - h;
            let frame = PageFrame { sect: gs, margin_area: None, origin: (x, top), number: ctx.fields.page, mirror: ctx.doc.settings.mirror_margins };
            let mut items =
                with_named(ctx, true, page.section, id, |ctx| layout_box(ctx, StoryRef::Part(id), &blocks, &[], w, None, 0, Some(frame)).items);
            for it in &mut items {
                it.translate(x, top);
            }
            turn(&mut items);
            page.footer = items;
            page.footer_story = Some(id);
        }
    }
    ctx.fields.styleref = None;
}

/// Mirrored margins: even pages have the inside margin (and gutter) on the right, so their
/// header, text, notes and footer move to start at the outside margin. Page borders, measured
/// from the page edge, stay.
fn mirror_even_pages(pages: &mut [Page], sections: &[(usize, &SectionProps)]) {
    for page in pages.iter_mut().filter(|p| p.number % 2 == 0) {
        let Some((_, s)) = sections.get(page.section) else { continue };
        let dx = s.margin_right - s.margin_left - s.gutter;
        if dx.abs() < 0.001 || !dx.is_finite() {
            continue;
        }
        let borders = page_border_rules(s).len();
        let (header, footer) = if page.hf_turned { (&mut [][..], &mut [][..]) } else { (&mut page.header[..], &mut page.footer[..]) };
        for it in page.items.iter_mut().skip(borders).chain(header.iter_mut()).chain(footer.iter_mut()) {
            it.translate(dx, 0.0);
        }
        page.body.x += dx;
    }
}

/// Is an object floating (not laid out inline)?
pub fn is_floating(o: &InlineObject) -> bool {
    o.is_floating()
}

/// Milliseconds since an arbitrary epoch (monotonic on native; the browser's clock on the web).
pub fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64() * 1000.0
    }
    // `Instant::now()` panics on wasm32-unknown-unknown, so ask the browser's clock.
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        if ms.is_finite() { ms } else { 0.0 }
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_autospace;
#[cfg(test)]
mod tests_beside;
#[cfg(test)]
mod tests_bidi;
#[cfg(test)]
mod tests_budget;
#[cfg(test)]
mod tests_cell_floats;
#[cfg(test)]
mod tests_cell_pictures;
#[cfg(test)]
mod tests_combining_marks;
#[cfg(test)]
mod tests_complex;
#[cfg(test)]
mod tests_footer_legacy_float;
#[cfg(test)]
mod tests_frames;
#[cfg(test)]
mod tests_grid;
#[cfg(test)]
mod tests_header_legacy_float;
#[cfg(test)]
mod tests_joined;
#[cfg(test)]
mod tests_keep_chain;
#[cfg(test)]
mod tests_keep_next_section;
#[cfg(test)]
mod tests_ligature;
#[cfg(test)]
mod tests_line_end_kern;
#[cfg(test)]
mod tests_linear;
#[cfg(test)]
mod tests_nbsp;
#[cfg(test)]
mod tests_numeral;
#[cfg(test)]
mod tests_odf;
#[cfg(test)]
mod tests_page_ends;
#[cfg(test)]
mod tests_page_fields;
#[cfg(test)]
mod tests_pages;
#[cfg(test)]
mod tests_placing;
#[cfg(test)]
mod tests_rows;
#[cfg(test)]
mod tests_script_fonts;
#[cfg(test)]
mod tests_small_rules;
#[cfg(test)]
mod tests_spacing;
#[cfg(test)]
mod tests_styleref;
#[cfg(test)]
mod tests_table_contact;
#[cfg(test)]
mod tests_table_first_line;
#[cfg(test)]
mod tests_table_floats;
#[cfg(test)]
mod tests_textbox;
#[cfg(test)]
mod tests_vertical;

#[cfg(test)]
mod tests_check_box_line;
#[cfg(test)]
mod tests_column_widths;
#[cfg(test)]
mod tests_comment_shading;
#[cfg(test)]
mod tests_flow;
#[cfg(test)]
mod tests_line_box;
#[cfg(test)]
mod tests_picture_underline;
#[cfg(test)]
mod tests_picture_wrapped_leading;

#[cfg(test)]
mod tests_word_rules;
