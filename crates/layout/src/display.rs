//! Page → draw items, shared by the raster renderer, the PDF exporter and thumbnails.

use std::collections::HashMap;

use doc4me_doc::connector::{ArrowKind, ArrowStyle, LineCap};
use doc4me_doc::graphic::{Graphic, GraphicItem, GraphicKind, PathSeg, TextAlign};
use doc4me_doc::para::{InlineObject, Paragraph, ShapeKind};
use doc4me_doc::props::{Border, BorderStyle, Rgb, TextColor, TextDirection, Underline};
use doc4me_doc::section::SectionStart;
use doc4me_doc::{Block, Document, Path, StoryRef};
use doc4me_fonts::{BezPath, FaceRef};
use doc4me_geom::{Rect, Spin};

use crate::math::MItem;
use crate::para::{ClKind, LineEnd, ParaLayout};
use crate::{Page, Placed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stroke {
    Solid,
    Dotted,
    Dashed,
    Double,
    /// Three thin lines side by side (a `triple` border).
    Triple,
    Wave,
    /// Word's border patterns, tighter than the underlines': dots one width on, one off; dashes
    /// three on, one off; dash and dot.
    BorderDotted,
    BorderDashed,
    BorderDotDash,
    /// Underline patterns: long dashes, dash and dot, dash and two dots.
    LongDashed,
    DotDash,
    DotDotDash,
}

impl Stroke {
    /// Dash and gap lengths, alternately, in line widths; `None` for the strokes that aren't
    /// dashed.
    pub fn dashes(self) -> Option<&'static [f32]> {
        match self {
            Stroke::Dotted => Some(&[1.0, 2.0]),
            Stroke::Dashed => Some(&[4.0, 2.0]),
            Stroke::BorderDotted => Some(&[1.0, 1.0]),
            Stroke::BorderDashed => Some(&[3.0, 1.0]),
            Stroke::BorderDotDash => Some(&[3.0, 1.0, 1.0, 1.0]),
            Stroke::LongDashed => Some(&[8.0, 3.0]),
            Stroke::DotDash => Some(&[4.0, 2.0, 1.0, 2.0]),
            Stroke::DotDotDash => Some(&[4.0, 2.0, 1.0, 2.0, 1.0, 2.0]),
            Stroke::Solid | Stroke::Double | Stroke::Triple | Stroke::Wave => None,
        }
    }
}

/// Opacity, gradient and dash applied to a drawing's fill and outline.
#[derive(Clone, Debug, PartialEq)]
pub struct ShapeLook {
    pub fill_alpha: f32,
    pub stroke_alpha: f32,
    pub dash: doc4me_doc::connector::LineDash,
    pub cap: doc4me_doc::connector::LineCap,
    /// Painted instead of the fill's colour, where there is a fill.
    pub gradient: Option<std::sync::Arc<crate::paint::Paint>>,
    /// A standard shape's adjust values.
    pub adjust: Vec<doc4me_doc::preset::Adjust>,
}

impl Default for ShapeLook {
    fn default() -> Self {
        ShapeLook { fill_alpha: 1.0, stroke_alpha: 1.0, dash: Default::default(), cap: Default::default(), gradient: None, adjust: Vec::new() }
    }
}

impl ShapeLook {
    pub fn of(extra: &doc4me_doc::connector::ShapeExtra) -> ShapeLook {
        let alpha = |transparency: f32| if transparency.is_finite() { 1.0 - transparency.clamp(0.0, 100.0) / 100.0 } else { 1.0 };
        ShapeLook {
            fill_alpha: alpha(extra.fill_transparency),
            stroke_alpha: alpha(extra.line_transparency),
            dash: extra.dash.clone(),
            cap: extra.cap,
            gradient: None,
            adjust: extra.adjust.clone(),
        }
    }

    /// The outline's form, for a shape with this `corner`.
    pub fn form(&self, corner: Option<u32>) -> doc4me_doc::preset::Form<'_> {
        doc4me_doc::preset::Form { corner, adjust: &self.adjust }
    }

    /// [`ShapeLook::of`] for a shape filled within `frame`, with its gradient.
    pub fn filled(extra: &doc4me_doc::connector::ShapeExtra, frame: Rect) -> ShapeLook {
        let gradient = extra.gradient.as_ref().and_then(|g| crate::paint::gradient_paint(g, frame)).map(std::sync::Arc::new);
        ShapeLook { gradient, ..ShapeLook::of(extra) }
    }

    /// What paints the inside of a drawing whose fill colour is `fill`.
    pub fn fill_paint(&self, fill: Rgb) -> crate::paint::Paint {
        match &self.gradient {
            Some(g) => g.as_ref().clone(),
            None => crate::paint::Paint::Solid(fill, self.fill_alpha),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Draw {
    Glyphs {
        face: FaceRef,
        size: f32,
        /// Glyph id, x, baseline y (page coordinates).
        glyphs: Vec<(u32, f32, f32)>,
        color: Rgb,
        alpha: f32,
        synth_bold: bool,
        synth_italic: bool,
        /// The text these glyphs show (for PDF text extraction), and the hyperlink.
        text: String,
        link: Option<String>,
        /// Byte range of `text` each glyph shows (one per glyph; a ligature's range covers all
        /// its characters). Empty when unknown: the PDF writer then guesses from the font.
        ranges: Vec<std::ops::Range<usize>>,
        /// Font metrics were fitted without intentional tracking; PDF may preserve positioned words.
        preserve_words: bool,
        /// Horizontal scale of the letters (`w:w`, 1 = 100 %): each glyph is stretched across from
        /// its pen position. The positions already have the scaled advances.
        x_scale: f32,
        /// The highlight or character shading the text is drawn on, if any: a dark page dims it
        /// and keeps the text readable on it.
        text_bg: Option<Rgb>,
    },
    Fill {
        rect: Rect,
        color: Rgb,
        alpha: f32,
        /// A highlight or character shading behind text.
        text_bg: bool,
    },
    Line {
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: Rgb,
        stroke: Stroke,
        alpha: f32,
        /// As for [`Draw::Glyphs`], for a line that is the text's own (its underline).
        text_bg: Option<Rgb>,
    },
    Image {
        rect: Rect,
        media: String,
        crop: [f32; 4],
        alpha: f32,
        /// Brightness and contrast; the transparency is already in `alpha`.
        fx: doc4me_doc::picfx::PicFx,
        /// The picture's alt text, and whether it is marked decorative (an artifact in tagged PDF,
        /// which screen readers skip). Not for a floating or diagram picture, which tag themselves.
        alt: String,
        decorative: bool,
        /// The hyperlink of a picture placed in the text or floating beside it.
        link: Option<String>,
    },
    Shape {
        rect: Rect,
        kind: ShapeKind,
        fill: Option<Rgb>,
        stroke: Option<Rgb>,
        stroke_width: f32,
        /// Rounded rectangle adjustment, in 100000ths of the shorter side.
        corner: Option<u32>,
        /// Shadow, glow and soft edges (drawn with [`doc4me_doc::effects::bands`]).
        effects: doc4me_doc::effects::ShapeEffects,
        look: ShapeLook,
    },
    /// An ink stroke: a line through `pts` (page points) with round ends and joins, `width`
    /// wide, in `color` at opacity `alpha`.
    Ink { pts: Vec<(f32, f32)>, color: Rgb, width: f32, alpha: f32 },
    /// A vector path (a chart's or diagram's polygons, slices, lines): filled, then stroked.
    Path { segs: Vec<PathSeg>, fill: Option<Rgb>, stroke: Option<Rgb>, stroke_width: f32, look: ShapeLook },
    /// An inline chart or diagram's draws, as one figure with its alt text (for tagged PDF).
    Figure { alt: String, kind: GraphicKind, draws: Vec<Draw> },
    /// A formatting mark (¶ · → ↵) in the UI's mark colour, or in `color` (a tracked
    /// paragraph mark in its reviser's colour).
    /// `font`: what to draw it in (the ¶ in its paragraph mark's font, as in Word); `None` is the
    /// marks' own face.
    Mark { x: f32, baseline: f32, size: f32, ch: char, color: Option<Rgb>, font: Option<MarkFont> },
    /// Turned text (a table cell's text direction): `items` are drawn in a frame turned `turn`
    /// whose origin is page point (`x`, `y`) (see [`crate::turn_point`]).
    Turned { x: f32, y: f32, turn: TextDirection, items: Vec<Draw> },
    /// A rotated or flipped picture, shape, chart, group or Drawing Canvas: `items` drawn
    /// turned by `spin` about page point (`cx`, `cy`) (see [`Spin::matrix`]).
    Rotated { cx: f32, cy: f32, spin: Spin, items: Vec<Draw> },
    /// `items` clipped to `rect` (a Drawing Canvas's members to its frame). Inside a
    /// [`Draw::Rotated`], `rect` is in the turned frame's (unturned) coordinates.
    Clip { rect: Rect, items: Vec<Draw> },
    /// Text drawn from its outlines with WordArt effects (and bent, in a warped text box):
    /// `path` in page coordinates, painted as [`crate::wordart::art_layers`] says. `color` is the
    /// run's own colour, the fill when the effects set none.
    Art { path: BezPath, fx: Box<doc4me_doc::wordart::TextEffects>, color: Rgb, alpha: f32 },
    /// A formatting-mark label (a section break's name) in the UI's mark colour, left edge at
    /// `x`, drawn with the same face as [`Draw::Mark`]. Screen only, like every mark.
    MarkText { x: f32, baseline: f32, size: f32, text: String },
}

/// The font a [`Draw::Mark`] is drawn in: a face, with the synthetic bold and italic it needs
/// where the family has none of its own.
#[derive(Clone, Copy, Debug)]
pub struct MarkFont {
    pub face: FaceRef,
    pub synth_bold: bool,
    pub synth_italic: bool,
}

impl Draw {
    /// The affine map (a, b, c, d, e, f: x' = a·x + c·y + e, y' = b·x + d·y + f) from a frame
    /// turned `turn` with its origin at page point (`x`, `y`) to the page.
    pub fn turn_matrix(turn: TextDirection, x: f32, y: f32) -> [f32; 6] {
        match turn {
            TextDirection::Horizontal => [1.0, 0.0, 0.0, 1.0, x, y],
            TextDirection::Down => [0.0, 1.0, -1.0, 0.0, x, y],
            TextDirection::Up => [0.0, -1.0, 1.0, 0.0, x, y],
        }
    }
}

/// Formatting marks shown even while Show/Hide ¶ is off (File › Options › Display, "Always show
/// these formatting marks"). Show/Hide ¶ on shows them all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FormattingMarks {
    /// Tab characters (→).
    pub tabs: bool,
    /// Spaces (·).
    pub spaces: bool,
    /// Paragraph marks (¶), line breaks, page, column and section breaks.
    pub paragraphs: bool,
    /// Hidden text (shown with its dotted underline instead of left out).
    pub hidden: bool,
}

impl FormattingMarks {
    pub const ALL: FormattingMarks = FormattingMarks { tabs: true, spaces: true, paragraphs: true, hidden: true };

    /// The marks on screen: all of them with Show/Hide ¶ on, else the chosen ones.
    pub fn shown(self, show_all: bool) -> FormattingMarks {
        if show_all { FormattingMarks::ALL } else { self }
    }

    pub fn any(self) -> bool {
        self.tabs || self.spaces || self.paragraphs || self.hidden
    }
}

#[derive(Clone, Debug)]
pub struct DisplayOptions {
    /// Show formatting marks (¶): Show/Hide ¶, every mark.
    pub marks: bool,
    /// Marks shown while `marks` is off (File › Options › Display).
    pub always: FormattingMarks,
    /// Dim headers/footers (editing the body) or the body (editing a header/footer).
    pub dim_header: bool,
    pub dim_body: bool,
    /// Hide the body text while editing a header or footer.
    pub hide_body: bool,
    /// Show tracked changes as markup (coloured, underlined/struck).
    pub markup: bool,
    /// Show on-screen-only marks: equation placeholders and prompts (never in print or PDF).
    pub placeholders: bool,
    /// Review › Hide Ink: leave ink strokes out (they stay in the document).
    pub hide_ink: bool,
    /// How tracked changes and comments are marked when `markup` is on (Track Changes Options).
    pub revisions: MarkupOptions,
}

impl Default for DisplayOptions {
    fn default() -> Self {
        DisplayOptions {
            marks: false,
            always: FormattingMarks::default(),
            dim_header: true,
            dim_body: false,
            hide_body: false,
            markup: true,
            placeholders: false,
            hide_ink: false,
            revisions: MarkupOptions::default(),
        }
    }
}

/// An option list with stable names for commands and saved preferences.
macro_rules! named {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $v:ident = $s:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        pub enum $name { $($(#[$vm])* $v),+ }
        impl $name {
            /// Every choice with its name, in menu order.
            pub const ALL: &'static [($name, &'static str)] = &[$(($name::$v, $s)),+];
            pub fn name(self) -> &'static str {
                Self::ALL.iter().find(|(v, _)| *v == self).map(|(_, s)| *s).unwrap_or("")
            }
            pub fn parse(s: &str) -> Option<Self> {
                Self::ALL.iter().find(|(_, n)| *n == s).map(|(v, _)| *v)
            }
        }
    };
}

named! {
    /// How inserted text is marked.
    InsertMark {
        #[default]
        Underline = "underline",
        DoubleUnderline = "doubleUnderline",
        Bold = "bold",
        Italic = "italic",
        Strikethrough = "strikethrough",
        ColorOnly = "colorOnly",
        None = "none",
    }
}

named! {
    /// How deleted text is marked.
    DeleteMark {
        #[default]
        Strikethrough = "strikethrough",
        DoubleStrikethrough = "doubleStrikethrough",
        Hidden = "hidden",
        Caret = "caret",
        Hash = "hash",
        Underline = "underline",
        ColorOnly = "colorOnly",
        None = "none",
        Bold = "bold",
        Italic = "italic",
        DoubleUnderline = "doubleUnderline",
    }
}

named! {
    /// Where the bar beside changed lines goes.
    ChangeBar {
        #[default]
        Outside = "outside",
        Left = "left",
        Right = "right",
        None = "none",
    }
}

named! {
    /// What the markup area beside the page shows.
    BalloonMode {
        /// Deletions, formatting and comments in balloons; insertions stay inline. Where the
        /// editor shows balloons, deleted body text leaves the layout (`deletions_in_balloons`)
        /// and the editor draws a "Deleted: …" balloon at its place; elsewhere (no markup area,
        /// PDF, and headers, footers, notes and text boxes, which get no balloons) it is drawn
        /// inline as in `CommentsAndFormatting`.
        Revisions = "revisions",
        /// Everything inline, no markup area.
        Inline = "inline",
        #[default]
        CommentsAndFormatting = "commentsAndFormatting",
    }
}

named! {
    /// Which comments show in the margin beside the page.
    CommentDisplay {
        /// Every comment.
        #[default]
        Margin = "margin",
        /// Only those at the caret or in the selection.
        Selected = "selected",
    }
}

/// Track Changes Options: what markup shows and how revisions are drawn. A per-user preference,
/// as in Word (saved with the interface settings, not the document).
#[derive(Clone, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MarkupOptions {
    pub comments: bool,
    pub ink: bool,
    pub insertions_deletions: bool,
    pub formatting: bool,
    pub balloons: BalloonMode,
    pub comment_display: CommentDisplay,
    pub insert_mark: InsertMark,
    /// `None` = by author.
    pub insert_color: Option<Rgb>,
    pub delete_mark: DeleteMark,
    /// `None` = by author.
    pub delete_color: Option<Rgb>,
    pub changed_lines: ChangeBar,
    /// `None` = automatic (dark grey).
    pub changed_lines_color: Option<Rgb>,
    /// Record formatting changes while tracking.
    pub track_formatting: bool,
    /// How text a tracked move took away is marked.
    pub move_from_mark: DeleteMark,
    /// `None` = by author.
    pub move_from_color: Option<Rgb>,
    /// How moved text is marked where it went.
    pub move_to_mark: InsertMark,
    /// `None` = by author.
    pub move_to_color: Option<Rgb>,
}

impl Default for MarkupOptions {
    fn default() -> Self {
        MarkupOptions {
            comments: true,
            ink: true,
            insertions_deletions: true,
            formatting: true,
            balloons: BalloonMode::default(),
            comment_display: CommentDisplay::default(),
            insert_mark: InsertMark::default(),
            insert_color: None,
            delete_mark: DeleteMark::default(),
            delete_color: None,
            changed_lines: ChangeBar::default(),
            changed_lines_color: None,
            track_formatting: true,
            move_from_mark: DeleteMark::DoubleStrikethrough,
            move_from_color: Some(MOVE_COLOR),
            move_to_mark: InsertMark::DoubleUnderline,
            move_to_color: Some(MOVE_COLOR),
        }
    }
}

impl MarkupOptions {
    /// Do tracked deletions (or, `moved_from`, the text a move took away) take no room: hidden,
    /// or insertions and deletions not shown?
    pub fn hides_deletion(&self, moved_from: bool) -> bool {
        let mark = if moved_from { self.move_from_mark } else { self.delete_mark };
        !self.insertions_deletions || mark == DeleteMark::Hidden
    }

    /// The tracked deletions these options leave out of the layout.
    pub fn hidden_deletions(&self) -> crate::HideDeleted {
        crate::HideDeleted { plain: self.hides_deletion(false), moved_from: self.hides_deletion(true) }
    }
}

/// Default colour of moved text (both ends of a tracked move).
pub const MOVE_COLOR: Rgb = Rgb(0x1A, 0x7F, 0x37);

/// Colour for revisions by author index.
pub fn revision_color(i: u32) -> Rgb {
    const C: [Rgb; 6] =
        [Rgb(0xB0, 0x1E, 0x8F), Rgb(0x1E, 0x6E, 0xB0), Rgb(0x2E, 0x8B, 0x3E), Rgb(0xC0, 0x5A, 0x10), Rgb(0x70, 0x3C, 0xB0), Rgb(0x0E, 0x7C, 0x86)];
    C.get(i as usize % C.len()).copied().unwrap_or(C[0])
}

fn stroke_of(u: Underline) -> Stroke {
    match u {
        Underline::Dotted | Underline::DottedHeavy => Stroke::Dotted,
        Underline::Dash | Underline::DashHeavy => Stroke::Dashed,
        Underline::LongDash | Underline::LongDashHeavy => Stroke::LongDashed,
        Underline::DotDash | Underline::DotDashHeavy => Stroke::DotDash,
        Underline::DotDotDash | Underline::DotDotDashHeavy => Stroke::DotDotDash,
        Underline::Double => Stroke::Double,
        Underline::Wave | Underline::DoubleWave | Underline::WaveHeavy => Stroke::Wave,
        _ => Stroke::Solid,
    }
}

/// The opacity of a page's headers and footers and of its body.
fn dimming(opts: &DisplayOptions) -> (f32, f32) {
    let a = |dim: bool| if dim { 0.45 } else { 1.0 };
    (a(opts.dim_header), a(opts.dim_body))
}

/// Draw items for a page.
pub fn page_display(doc: &Document, page: &Page, opts: &DisplayOptions) -> Vec<Draw> {
    let (ha, ba) = dimming(opts);
    let [mut out, body] = display_at(doc, page, opts, (ha, ba));
    out.extend(body);
    out
}

/// A page's draw items as two layers, its headers and footers then its body, each at full
/// strength with the opacity to draw it at. A dimmed layer is faded as one picture, as Word dims
/// it: where its lines or fills overlap (a table's borders meeting) they don't darken each other.
pub fn page_layers(doc: &Document, page: &Page, opts: &DisplayOptions) -> [(f32, Vec<Draw>); 2] {
    let (ha, ba) = dimming(opts);
    let [header, body] = display_at(doc, page, opts, (1.0, 1.0));
    [(ha, header), (ba, body)]
}

/// Draw items for a page's headers and footers and for its body, each item faded by its part's
/// opacity.
fn display_at(doc: &Document, page: &Page, opts: &DisplayOptions, (ha, ba): (f32, f32)) -> [Vec<Draw>; 2] {
    let (mut header, mut out) = (Vec::new(), Vec::new());
    let body: &[Placed] = if opts.hide_body { &[] } else { &page.items };
    for (items, a) in [(&page.header[..], ha), (&page.footer[..], ha)] {
        items_display(doc, items, opts, a, &mut header);
    }
    items_display(doc, body, opts, ba, &mut out);
    if opts.markup && (opts.revisions.insertions_deletions || opts.revisions.formatting) && opts.revisions.changed_lines != ChangeBar::None {
        change_bars(doc, page, &opts.revisions, ba, &mut out);
    }
    [header, out]
}

/// Draw items for the placed `items` of a page's body, header or footer, faded by `a`.
fn items_display(doc: &Document, items: &[Placed], opts: &DisplayOptions, a: f32, out: &mut Vec<Draw>) {
    let warps = warped_boxes(doc, items);
    let frames = text_frames(items);
    let clips = exact_cells(doc, items);
    let mut done: Vec<u32> = Vec::new();
    let mut turned: Vec<usize> = Vec::new();
    for it in items.iter() {
        match it {
            Placed::Lines { story: StoryRef::Part(id), .. } if warps.iter().any(|(w, ..)| w == id) => {
                // A warped text box's lines are drawn together, bent, where its first one is.
                if done.contains(id) {
                    continue;
                }
                done.push(*id);
                if let Some((_, rect, warp)) = warps.iter().find(|(w, ..)| w == id) {
                    let lines: Vec<&Placed> =
                        items.iter().filter(|i| matches!(i, Placed::Lines { story: StoryRef::Part(s), .. } if s == id)).collect();
                    let mut inner = Vec::new();
                    warped_text(doc, &lines, *rect, warp, opts, a, &mut inner);
                    let spin = turned_frame(&frames, it).and_then(|k| frames.get(k)).map_or(Spin::default(), |f| f.2);
                    spun(spin, *rect, inner, out);
                }
            }
            _ => match turned_frame(&frames, it) {
                // A turned text box's lines are drawn together, turned with it about its
                // centre, where its first one is. Linked boxes show one story: each line goes
                // with the box it was laid out in.
                Some(k) => {
                    if turned.contains(&k) {
                        continue;
                    }
                    turned.push(k);
                    if let Some((_, rect, spin)) = frames.get(k) {
                        let mut inner = Vec::new();
                        for line in items.iter().filter(|i| turned_frame(&frames, i) == Some(k)) {
                            item(doc, line, opts, a, &mut inner);
                        }
                        spun(*spin, *rect, inner, out);
                    }
                }
                None => match cell_clip(&clips, it) {
                    Some(rect) => {
                        let mut inner = Vec::new();
                        item(doc, it, opts, a, &mut inner);
                        out.push(Draw::Clip { rect, items: inner });
                    }
                    None => item(doc, it, opts, a, out),
                },
            },
        }
    }
}

/// A page's draw items one placed item at a time, for a caller that draws and tags each item on its
/// own (the PDF export): each as [`page_display`] draws it there, so a text box's line is turned or
/// bent with its box (bent text is drawn whole with its first line). What the page's items share, its
/// text boxes' frames and the cells cut off at their edge, is worked out once for the page, not once
/// for every item.
pub struct ItemDisplay<'a> {
    doc: &'a Document,
    page: &'a Page,
    /// The body, the header and the footer.
    parts: [PartDisplay<'a>; 3],
}

/// What the items of a page's body, header or footer share ([`ItemDisplay`]).
struct PartDisplay<'a> {
    items: &'a [Placed],
    frames: Vec<(u32, Rect, Spin)>,
    clips: ExactCells,
    /// The warped text boxes by the story each shows: frame, warp and lines, in order.
    warps: HashMap<u32, (Rect, doc4me_doc::wordart::TextWarp, Vec<&'a Placed>)>,
}

impl<'a> PartDisplay<'a> {
    fn new(doc: &Document, items: &'a [Placed]) -> Self {
        let mut warps = HashMap::new();
        for (id, rect, warp) in warped_boxes(doc, items) {
            warps.entry(id).or_insert((rect, warp, Vec::new()));
        }
        if !warps.is_empty() {
            for it in items {
                if let Placed::Lines { story: StoryRef::Part(id), .. } = it
                    && let Some(w) = warps.get_mut(id)
                {
                    w.2.push(it);
                }
            }
        }
        PartDisplay { items, frames: text_frames(items), clips: exact_cells(doc, items), warps }
    }
}

impl<'a> ItemDisplay<'a> {
    pub fn new(doc: &'a Document, page: &'a Page) -> Self {
        ItemDisplay { doc, page, parts: [&page.items, &page.header, &page.footer].map(|items| PartDisplay::new(doc, items)) }
    }

    /// What `it`, one of the page's items, draws.
    pub fn draws(&self, it: &Placed, opts: &DisplayOptions) -> Vec<Draw> {
        let (doc, page) = (self.doc, self.page);
        let one =
            Page { w: page.w, h: page.h, section: page.section, number: page.number, body: page.body, items: vec![it.clone()], ..Default::default() };
        if let Placed::Lines { story: StoryRef::Part(id), .. } = it
            && let Some(part) = self.parts.iter().find(|p| p.warps.contains_key(id) || p.frames.iter().any(|(f, ..)| f == id))
        {
            let spin = turned_frame(&part.frames, it).and_then(|k| part.frames.get(k)).copied();
            let ours = part.items.as_ptr_range().contains(&std::ptr::from_ref(it));
            if let Some((rect, warp, lines)) = part.warps.get(id).filter(|_| ours) {
                let mut out = Vec::new();
                if lines.first().is_some_and(|l| std::ptr::eq(*l, it)) {
                    let mut inner = Vec::new();
                    warped_text(doc, lines, *rect, warp, opts, 1.0, &mut inner);
                    spun(spin.map_or(Spin::default(), |s| s.2), *rect, inner, &mut out);
                }
                return out;
            }
            if let Some((_, rect, spin)) = spin {
                let mut out = Vec::new();
                spun(spin, rect, page_display(doc, &one, opts), &mut out);
                return out;
            }
        }
        if matches!(it, Placed::Lines { .. })
            && let Some(rect) = self.parts.iter().find_map(|p| cell_clip(&p.clips, it))
        {
            return vec![Draw::Clip { rect, items: page_display(doc, &one, opts) }];
        }
        page_display(doc, &one, opts)
    }
}

/// The cells among `items` that cut their text off at their edges, as in Word, rather than let it
/// run over the cells beside or below, by story and the path of their content (table, row, cell):
/// those of rows of exact height, for text too tall for them, and (marked) those of a fixed table
/// too narrow for any text, whose lines are laid out 4 pt wide.
type ExactCells = std::collections::HashMap<(StoryRef, Vec<u32>), (Rect, bool)>;

fn exact_cells(doc: &Document, items: &[Placed]) -> ExactCells {
    let mut out = ExactCells::new();
    // The last table looked up: a page's cells come table by table.
    // (With its cells' margins, when it is a fixed one.)
    let mut last: Option<(StoryRef, &Path, Option<&doc4me_doc::Table>, Option<[f32; 4]>)> = None;
    for it in items {
        let Placed::Cell { rect, table, row, cell, story, covered: false } = it else { continue };
        let (t, margins) = match last {
            Some((s, p, t, m)) if s == *story && p == table => (t, m),
            _ => {
                let t = doc.table(*story, table);
                let m = t.filter(|t| t.props.fixed).map(|t| crate::table::table_margins(doc, t));
                last = Some((*story, table, t, m));
                (t, m)
            }
        };
        let exact = |r: &doc4me_doc::Row| r.props.height_rule == doc4me_doc::props::HeightRule::Exact && r.props.height.is_some_and(|h| h > 0.0);
        let of_row = t.and_then(|t| t.rows.get(*row));
        let narrow = margins.is_some_and(|m| {
            let m = of_row.and_then(|r| r.cells.get(*cell)).map_or(m, |c| c.props.resolved_margins(m));
            rect.w - m[1] - m[3] < 4.0
        });
        if (narrow || of_row.is_some_and(exact))
            && let (Ok(r), Ok(c)) = (u32::try_from(*row), u32::try_from(*cell))
        {
            let mut path = table.0.clone();
            path.extend([r, c]);
            out.entry((*story, path)).or_insert((*rect, narrow));
        }
    }
    out
}

/// The area the line `it` is cut off at: its cell's, when it runs more than a point past the
/// bottom of a cell in a row of exact height, or the cell is too narrow for text.
fn cell_clip(cells: &ExactCells, it: &Placed) -> Option<Rect> {
    if cells.is_empty() {
        return None;
    }
    let Placed::Lines { story, path, .. } = it else { return None };
    let bottom = it.content_bottom()?;
    (1..path.0.len())
        .filter_map(|n| cells.get(&(*story, path.0.get(..n)?.to_vec())))
        .find(|(r, narrow)| *narrow || bottom > r.bottom() + 1.0)
        .map(|c| c.0)
}

/// The text boxes among `items`: the story each shows, its frame (unturned) and how its text turns
/// with it (not at all for most). As in Word, the text turns with the box but isn't mirrored: a box
/// flipped top to bottom turns its text upside down, one flipped side to side leaves it readable.
/// Linked boxes all show the first box's story, so a story can have several frames.
pub(crate) fn text_frames(items: &[Placed]) -> Vec<(u32, Rect, Spin)> {
    items
        .iter()
        .filter_map(|it| {
            let Placed::Object { rect, spin, text_box: Some(id), .. } = it else { return None };
            Some((*id, *rect, Spin::new(spin.deg + if spin.flip_v { 180.0 } else { 0.0 }, false, false)))
        })
        .collect()
}

/// The stories of `page`'s text boxes whose text is drawn turned.
pub fn turned_boxes(page: &Page) -> Vec<u32> {
    [&page.items, &page.header, &page.footer].into_iter().flat_map(|i| text_frames(i)).filter(|f| !f.2.is_identity()).map(|f| f.0).collect()
}

/// Which of `frames` the text box line `it` was laid out in, if that frame is turned.
fn turned_frame(frames: &[(u32, Rect, Spin)], it: &Placed) -> Option<usize> {
    let Placed::Lines { story: StoryRef::Part(id), x, y, .. } = it else { return None };
    let k = frame_near(frames, *id, *x, *y)?;
    frames.get(k).is_some_and(|(.., spin)| !spin.is_identity()).then_some(k)
}

/// Of the frames showing story `id`, the one (`x`, `y`) is in, or the nearest.
pub(crate) fn frame_near(frames: &[(u32, Rect, Spin)], id: u32, x: f32, y: f32) -> Option<usize> {
    let away = |r: &Rect| {
        let dx = (r.x - x).max(x - r.right()).max(0.0);
        let dy = (r.y - y).max(y - r.bottom()).max(0.0);
        dx * dx + dy * dy
    };
    frames.iter().enumerate().filter(|(_, (s, ..))| *s == id).min_by(|(_, (_, a, _)), (_, (_, b, _))| away(a).total_cmp(&away(b))).map(|(k, _)| k)
}

/// The text boxes among `items` whose text is warped (Text Effects › Transform, drawn bent), those in
/// groups too: the story each shows, its frame and its warp. The paragraphs holding the items'
/// objects are walked once each.
fn warped_boxes(doc: &Document, items: &[Placed]) -> Vec<(u32, Rect, doc4me_doc::wordart::TextWarp)> {
    // The objects that show text, by paragraph: a page may hold many from one long paragraph.
    let mut objects: HashMap<(StoryRef, &Path), HashMap<usize, Option<&InlineObject>>> = HashMap::new();
    for it in items {
        if let Placed::Object { story, path, off, text_box, group_boxes, .. } = it
            && (text_box.is_some() || !group_boxes.is_empty())
        {
            objects.entry((*story, path)).or_default().insert(*off, None);
        }
    }
    for ((story, path), wanted) in &mut objects {
        let Some(last) = wanted.keys().max().copied() else { continue };
        let Some(p) = doc.para(*story, path) else { continue };
        for (off, o) in p.objects_with_offsets().take_while(|(off, _)| *off <= last) {
            if let Some(slot) = wanted.get_mut(&off) {
                *slot = Some(o);
            }
        }
    }
    let bent = |o: &InlineObject| match o {
        InlineObject::Shape { extra, .. } => extra.warp.clone().filter(|w| !w.is_plain()),
        _ => None,
    };
    let mut out = Vec::new();
    for it in items {
        let Placed::Object { rect, story, path, off, text_box, group_boxes, .. } = it else { continue };
        let Some(o) = objects.get(&(*story, path)).and_then(|m| m.get(off)).copied().flatten() else { continue };
        if let Some(id) = text_box {
            out.extend(bent(o).map(|w| (*id, *rect, w)));
        }
        // A group's text boxes, each where the group carries it, as its text is laid out.
        for ((r, id), member) in group_boxes.iter().zip(crate::group_text_boxes(doc, o, *rect)) {
            out.extend(bent(member.1).map(|w| (*id, Rect::new(rect.x + r.x, rect.y + r.y, r.w, r.h), w)));
        }
    }
    out
}

/// The text of a warped text box at `rect`: its lines' letters as outlines bent by `warp`, the
/// box's text stretched over the frame inside its margins (as WordArt is). Underlines, marks and
/// other decorations are left out; a warp that is drawn flat leaves the text as it is.
fn warped_text(
    doc: &Document,
    lines: &[&Placed],
    rect: Rect,
    warp: &doc4me_doc::wordart::TextWarp,
    opts: &DisplayOptions,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    let mut raw = Vec::new();
    for it in lines {
        item(doc, it, opts, alpha, &mut raw);
    }
    // The letters: runs with effects as they are, plain runs from their glyphs.
    let mut arts: Vec<(BezPath, Box<doc4me_doc::wordart::TextEffects>, Rgb, f32)> = Vec::new();
    let mut hidden = Vec::new();
    for d in &raw {
        match d {
            Draw::Art { path, fx, color, alpha } => arts.push((path.clone(), fx.clone(), *color, *alpha)),
            Draw::Glyphs { face, size, glyphs, color, alpha, synth_italic, x_scale, .. } => {
                if *alpha > 0.0 {
                    arts.push((crate::wordart::glyph_path(face, *size, *x_scale, glyphs, *synth_italic), Box::default(), *color, *alpha));
                }
                let mut g = d.clone();
                if let Draw::Glyphs { alpha, .. } = &mut g {
                    *alpha = 0.0;
                }
                hidden.push(g);
            }
            _ => {}
        }
    }
    let src = arts.iter().filter_map(|(p, ..)| crate::wordart::path_box(p)).reduce(|a, b| a.union(b));
    let inset = Rect::new(rect.x + 7.2, rect.y + 3.6, (rect.w - 14.4).max(1.0), (rect.h - 7.2).max(1.0));
    let fitted = src.and_then(|b| crate::wordart::Warp::new(warp, inset, (b.height() / b.width().max(1e-3)) as f32).map(|w| (b, w)));
    let Some((src, w)) = fitted else {
        out.extend(raw);
        return;
    };
    for (path, fx, color, alpha) in arts {
        out.push(Draw::Art { path: crate::wordart::warp_path(&path, src, &w), fx, color, alpha });
    }
    out.extend(hidden);
}

/// The automatic colour of the bars beside changed lines.
pub const CHANGE_BAR: Rgb = Rgb(0x50, 0x50, 0x50);

/// Bars in the margin beside body lines with tracked insertions or deletions, or (when shown)
/// tracked formatting changes of their text, paragraph or paragraph mark.
fn change_bars(doc: &Document, page: &Page, m: &MarkupOptions, alpha: f32, out: &mut Vec<Draw>) {
    // Outside: the left margin, or the outer one of a right-hand page with mirrored margins.
    let right = match m.changed_lines {
        ChangeBar::Right => true,
        ChangeBar::Outside => doc.settings.mirror_margins && page.number % 2 == 1,
        _ => false,
    };
    let bx = if right { page.body.right() + 9.0 } else { page.body.x - 9.0 };
    let color = m.changed_lines_color.unwrap_or(CHANGE_BAR);
    for it in &page.items {
        let Placed::Lines { story, path, para: pl, l0, l1, y, turn, .. } = it else { continue };
        if turn.is_turned() {
            continue;
        }
        let Some(first) = pl.lines.get(*l0) else { continue };
        let (text, fmt) = (m.insertions_deletions, m.formatting);
        let para = doc.para(*story, path);
        let mark_rev = para.is_some_and(|p| (text && (p.mark.ins.is_some() || p.mark.del.is_some())) || (fmt && p.mark.fmt_change.is_some()));
        // A paragraph whose own formatting changed is marked on every line.
        let para_fmt = fmt && para.is_some_and(|p| p.props.fmt_change.is_some());
        // The changes of its own text: one in a style's definition doesn't mark the lines using it.
        let own_fmt: Option<Vec<u32>> =
            para.filter(|_| fmt).map(|p| p.runs.iter().filter_map(|r| r.props.fmt_change.as_ref().map(|f| f.rev)).collect());
        for li in *l0..*l1 {
            let Some(line) = pl.lines.get(li) else { continue };
            let changed = para_fmt
                || (line.c0..line.c1).filter_map(|k| pl.clusters.get(k).and_then(|c| pl.styles.get(c.style as usize))).any(|st| {
                    (text && (st.rc.ins.is_some() || st.rc.del.is_some()))
                        || (fmt && own_fmt.as_ref().is_some_and(|p| st.rc.fmt.is_some_and(|f| p.contains(&f))))
                })
                || (mark_rev && line.end == LineEnd::Para);
            if changed {
                let top = y + (line.top - first.top);
                out.push(Draw::Line {
                    x0: bx,
                    y0: top,
                    x1: bx,
                    y1: top + line.height,
                    width: 0.75,
                    color,
                    stroke: Stroke::Solid,
                    alpha,
                    text_bg: None,
                });
            }
        }
    }
}

fn border_stroke(s: BorderStyle) -> Stroke {
    match s {
        BorderStyle::Dotted => Stroke::BorderDotted,
        BorderStyle::Dashed => Stroke::BorderDashed,
        BorderStyle::DotDash => Stroke::BorderDotDash,
        BorderStyle::Double => Stroke::Double,
        BorderStyle::Triple => Stroke::Triple,
        BorderStyle::Wave => Stroke::Wave,
        _ => Stroke::Solid,
    }
}

/// How wide a border line is drawn.
pub(crate) fn rule_width(b: &Border) -> f32 {
    if b.style == BorderStyle::Thick { b.width.max(1.5) } else { b.width.max(0.25) }
}

/// A border line from `(x0, y0)` to `(x1, y1)` (paragraph rules and character borders).
fn rule(x0: f32, y0: f32, x1: f32, y1: f32, b: &Border, alpha: f32) -> Draw {
    Draw::Line { x0, y0, x1, y1, width: rule_width(b), color: b.color.unwrap_or(Rgb::BLACK), stroke: border_stroke(b.style), alpha, text_bg: None }
}

/// Whether `c` is an inline picture (or other drawing) with room on its line, not an equation, a
/// check box or a field.
fn is_inline_picture(c: &crate::para::Cluster, para: Option<&Paragraph>) -> bool {
    matches!(c.kind, ClKind::Object(o) if c.adv > 0.0 && para.and_then(|p| p.objects.get(o)).is_some_and(InlineObject::is_drawing))
}

/// The clusters of a run each underline spans, with how far above the baseline it is drawn from.
///
/// An inline picture stays on its run's baseline, raised or lowered only by its position, not by
/// superscript or subscript: its underline goes below the picture. So in such a run the pictures
/// are underlined apart from the text, whatever the kind of underline.
fn underline_parts(
    pl: &ParaLayout,
    para: Option<&Paragraph>,
    (k0, k1): (usize, usize),
    st: &crate::para::StyleRun,
    underlined: bool,
) -> Vec<(usize, usize, f32)> {
    let rc = &st.rc;
    let is_picture = |k: usize| pl.clusters.get(k).is_some_and(|c| is_inline_picture(c, para));
    let mut parts: Vec<(usize, usize, f32)> = Vec::new();
    if underlined && rc.vert_align != doc4me_doc::props::VertAlign::Baseline && (k0..k1).any(is_picture) {
        let picture_shift = if rc.position.is_finite() { rc.position.clamp(-1584.0, 1584.0) } else { 0.0 };
        for k in (k0..k1).filter(|k| pl.clusters.get(*k).is_some_and(|c| c.kind != ClKind::Marker)) {
            let shift = if is_picture(k) { picture_shift } else { st.shift };
            match parts.last_mut() {
                Some(part) if part.2 == shift => part.1 = k + 1,
                _ => parts.push((k, k + 1, shift)),
            }
        }
    }
    if parts.is_empty() {
        parts.push((k0, k1, st.shift));
    }
    parts
}

/// The byte ranges of `para` that comments are on, in order and merged where they touch or overlap.
///
/// Each start marker is paired with the end marker of the same comment (#11673): ranges nest when a
/// phrase inside a commented sentence has a comment of its own, and a reply can carry a range over
/// its parent's words. A range that began in an earlier paragraph runs from this one's start, and
/// one that ends in a later paragraph runs to this one's end. An end marker ahead of its own start
/// marker is a broken pair, which shades nothing: every such end is dropped, and that start shades
/// only if an end marker of its own follows it in this paragraph.
fn comment_ranges(para: &Paragraph) -> Vec<(usize, usize)> {
    // Open starts by comment: where, and whether an end of the same comment came ahead of it.
    let mut open: HashMap<u32, (usize, bool)> = HashMap::new();
    // Ends with no start before them, by comment, as their places in `ranges`.
    let mut lone_ends: HashMap<u32, Vec<usize>> = HashMap::new();
    let mut ranges: Vec<Option<(usize, usize)>> = Vec::new();
    for off in para.object_offsets() {
        match para.object_at(off) {
            Some(InlineObject::CommentStart { id }) => {
                let broken = lone_ends.remove(id);
                for at in broken.iter().flatten() {
                    if let Some(range) = ranges.get_mut(*at) {
                        *range = None;
                    }
                }
                open.entry(*id).or_insert((off, broken.is_some()));
            }
            Some(InlineObject::CommentEnd { id }) => match open.remove(id) {
                Some((start, _)) => ranges.push(Some((start, off))),
                None => {
                    lone_ends.entry(*id).or_default().push(ranges.len());
                    ranges.push(Some((0, off)));
                }
            },
            _ => {}
        }
    }
    ranges.extend(open.into_values().filter(|(_, broken)| !broken).map(|(start, _)| Some((start, para.len()))));
    let mut ranges: Vec<(usize, usize)> = ranges.into_iter().flatten().collect();
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// The words among clusters `k0..k1` that lie inside `(x0, x1)`, as their left and right edges:
/// a Words underline draws one line per word, since flat-ended lines per letter would show seams
/// where they meet.
fn word_spans(
    pl: &ParaLayout,
    para: Option<&Paragraph>,
    line: &crate::para::Line,
    (k0, k1): (usize, usize),
    x: f32,
    (x0, x1): (f32, f32),
) -> Vec<(f32, f32)> {
    let mut words: Vec<(f32, f32)> = Vec::new();
    // A space ends a word even when condensed spacing leaves it no width.
    let mut apart = true;
    for k in k0..k1 {
        let Some(c) = pl.clusters.get(k) else { continue };
        // A bookmark or comment anchor inside a word takes no room and doesn't part it.
        if c.kind == ClKind::Marker {
            continue;
        }
        // An inline picture is part of a word (Word underlines it under Words underline, too).
        if c.kind != ClKind::Text && !is_inline_picture(c, para) {
            apart = true;
            continue;
        }
        let a = x + line.cl_left(k).unwrap_or(0.0);
        let b = x + line.cl_right(k).unwrap_or(a - x);
        if a < x0 - 0.01 || b > x1 + 0.01 {
            apart = true;
            continue; // drawn with its own span
        }
        match words.last_mut() {
            Some(w) if !apart && a <= w.1 + 0.01 && b >= w.0 - 0.01 => *w = (w.0.min(a), w.1.max(b)),
            _ => words.push((a, b)),
        }
        apart = false;
    }
    words
}

/// Highlight and character shading, one fill per run of touching letters with the same colour: a
/// fill per letter left hairline seams where their anti-aliased edges met between pixels. Letters
/// join in screen order, not reading order: in mixed-direction text a run's letters are not laid
/// out in the order they are read. Unshaded text leaves a gap, which no fill stretches across.
fn character_fills(pl: &ParaLayout, line: &crate::para::Line, x: f32, top: f32, alpha: f32, out: &mut Vec<Draw>) {
    // Points: letter edges that meet can differ by rounding.
    const TOUCH: f32 = 0.01;
    let mut spans: Vec<(Rgb, f32, f32)> = Vec::new();
    for k in line.c0..line.c1 {
        let (Some(c), Some(left), Some(right)) = (pl.clusters.get(k), line.cl_left(k), line.cl_right(k)) else { continue };
        let Some(st) = pl.styles.get(c.style as usize) else { continue };
        // A letter with no width paints nothing, and mustn't split the fill around it.
        if c.kind != ClKind::Marker
            && right > left
            && let Some(color) = st.rc.highlight.or(st.rc.shading)
        {
            spans.push((color, x + left, x + right));
        }
    }
    spans.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut runs: Vec<(Rgb, f32, f32)> = Vec::new();
    for (color, left, right) in spans {
        match runs.last_mut() {
            Some((c, _, end)) if *c == color && left <= *end + TOUCH => *end = end.max(right),
            _ => runs.push((color, left, right)),
        }
    }
    out.extend(runs.into_iter().map(|(color, x0, x1)| Draw::Fill {
        rect: Rect::new(x0, top, (x1 - x0).max(0.0), line.height),
        color,
        alpha,
        text_bg: true,
    }));
}

/// Closed box around one line segment of a character-border group, widened by `space`.
// Note: border drawn outside text advance, reserve width in line breaking if overlap shows.
fn char_box(b: &Border, x0: f32, x1: f32, top: f32, bottom: f32, alpha: f32, out: &mut Vec<Draw>) {
    let (l, r) = (x0 - b.space, x1 + b.space);
    // The top and bottom lines run on over half the side lines, closing the corners.
    let half = rule_width(b) / 2.0;
    out.push(rule(l - half, top, r + half, top, b, alpha));
    out.push(rule(l - half, bottom, r + half, bottom, b, alpha));
    out.push(rule(l, top, l, bottom, b, alpha));
    out.push(rule(r, top, r, bottom, b, alpha));
}

fn item(doc: &Document, it: &Placed, opts: &DisplayOptions, alpha: f32, out: &mut Vec<Draw>) {
    item_in(doc, it, opts, alpha, Spin::default(), out)
}

/// [`item`] drawn inside the turn `outer` (a turned Drawing Canvas's members): a shape's
/// effects follow all the turns it is drawn inside.
fn item_in(doc: &Document, it: &Placed, opts: &DisplayOptions, alpha: f32, outer: Spin, out: &mut Vec<Draw>) {
    match it {
        Placed::Fill { rect, color } => out.push(Draw::Fill { rect: *rect, color: *color, alpha, text_bg: false }),
        Placed::Rule { x0, y0, x1, y1, border } => out.push(rule(*x0, *y0, *x1, *y1, border, alpha)),
        Placed::Image { rect, media, crop, spin, story, path, off, .. } => {
            // A floating picture has its anchor character's link, as an inline one has its run's; a
            // group's members (anchored at the group) have none.
            let (link, fx) = doc
                .para(*story, path)
                .and_then(|p| {
                    let Some(InlineObject::Image { float, .. }) = p.object_at(*off) else { return None };
                    Some((p.props_of_char(*off).link.as_ref().filter(|l| !l.is_empty()).cloned(), float.pic_fx))
                })
                .unwrap_or_default();
            let alpha = alpha * fx.opacity();
            let items = vec![Draw::Image { rect: *rect, media: media.clone(), crop: *crop, alpha, fx, alt: String::new(), decorative: false, link }];
            spun(*spin, *rect, items, out)
        }
        Placed::Shape { rect, kind, fill, stroke, stroke_width, effects, freeform, spin, extra } => {
            let mut items = Vec::new();
            let fx = effects_in(*effects, spin.within(outer));
            shape_draws(*rect, *kind, *fill, *stroke, *stroke_width, fx, freeform.as_deref(), extra, opts, &mut items);
            spun(*spin, *rect, items, out)
        }
        Placed::Graphic { rect, graphic, spin, .. } => spun(*spin, *rect, graphic_draws(doc, graphic, *rect, alpha), out),
        Placed::Clip { rect, spin, items } => {
            let mut inner = Vec::new();
            for it in items {
                item_in(doc, it, opts, alpha, spin.within(outer), &mut inner);
            }
            spun(*spin, *rect, vec![Draw::Clip { rect: *rect, items: inner }], out)
        }
        Placed::Cell { .. } | Placed::Object { .. } => {}
        Placed::Lines { story, path, para, l0, l1, x, y, turn } if turn.is_turned() => {
            let mut items = Vec::new();
            lines(doc, *story, path, para, *l0, *l1, 0.0, 0.0, *turn == TextDirection::Down, opts, alpha, &mut items);
            if *turn == TextDirection::Down {
                items = upright_east_asian(items);
            }
            out.push(Draw::Turned { x: *x, y: *y, turn: *turn, items });
        }
        Placed::Lines { story, path, para, l0, l1, x, y, .. } => lines(doc, *story, path, para, *l0, *l1, *x, *y, false, opts, alpha, out),
    }
}

/// The list number or bullet of a paragraph, on the baseline `base` of a line starting at `x`.
///
/// A list number goes with its paragraph mark: when the item is deleted whole (its text and its
/// mark) by a tracked deletion, the number is drawn as deleted text is, in the deletion's colour
/// and with its mark, and not at all where deletions aren't shown. A deleted mark alone joins the
/// item to the next one, and its text and number stay as they are.
fn draw_label(
    doc: &Document,
    para: Option<&doc4me_doc::Paragraph>,
    pl: &ParaLayout,
    (x, base): (f32, f32),
    opts: &DisplayOptions,
    (alpha, auto): (f32, Option<Rgb>),
    out: &mut Vec<Draw>,
) {
    let Some(lab) = &pl.label else { return };
    let m = &opts.revisions;
    let whole = para.is_some_and(|p| p.runs.iter().all(|r| r.len == 0 || r.props.del.is_some()));
    let mark_del = para.filter(|_| whole).and_then(|p| p.mark.del);
    let moved = mark_del.is_some() && doc.move_name(mark_del).is_some();
    if mark_del.is_some() && (!opts.markup || m.hides_deletion(moved)) {
        return;
    }
    let deleted = mark_del.filter(|_| opts.markup && m.insertions_deletions);
    let del_mark = deleted.map(|_| if moved { m.move_from_mark } else { m.delete_mark });
    // Moved-away text marked (none) is plain text, and so is its number.
    let plain_move = moved && del_mark == Some(DeleteMark::None);
    let del_color = deleted.filter(|_| !plain_move).map(|r| {
        let author = || revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0));
        if moved { m.move_from_color } else { m.delete_color }.unwrap_or_else(author)
    });
    let gx = x + lab.x;
    let first = lab.runs.first().and_then(|r| pl.styles.get(r.style as usize));
    if let (Some(DeleteMark::Caret), Some(color), Some(st)) = (del_mark, del_color, first) {
        // A caret where the number was, instead of the number.
        let (h, width, y) = (st.size * 0.3, (st.size / 18.0).max(0.6), base + 1.0);
        for (x0, y0, x1, y1) in [(gx - h * 0.6, y, gx, y - h), (gx, y - h, gx + h * 0.6, y)] {
            out.push(Draw::Line { x0, y0, x1, y1, width, color, stroke: Stroke::Solid, alpha, text_bg: None });
        }
        return;
    }
    // One draw per font run: a glyph id only means something in its own face.
    for run in &lab.runs {
        let Some(st) = pl.styles.get(run.style as usize) else { continue };
        // Each deleted character shows as #.
        let hash = (del_mark == Some(DeleteMark::Hash)).then(|| st.face.glyph_for('#'));
        let glyphs: Vec<(u32, f32, f32)> =
            lab.glyphs.get(run.glyphs.clone()).into_iter().flatten().map(|g| (hash.unwrap_or(g.gid), gx + g.dx, base - st.shift - g.dy)).collect();
        // One glyph per character (digits and punctuation): give the PDF its text map, so a
        // label set on a stand-in font's widths ("12." in Verdana widths drawn with Inter)
        // keeps its word whole for text extraction (zenodo-147: "1 3.").
        let chars: Vec<std::ops::Range<usize>> = run.text.char_indices().map(|(i, c)| i..i + c.len_utf8()).collect();
        let ranges = if chars.len() == glyphs.len() { chars } else { Vec::new() };
        out.push(Draw::Glyphs {
            face: st.face,
            size: st.glyph_size(),
            glyphs,
            color: del_color.unwrap_or_else(|| auto_text_color(auto, &st.rc.color, None)),
            alpha,
            synth_bold: st.synth_bold || del_mark == Some(DeleteMark::Bold),
            synth_italic: st.synth_italic || del_mark == Some(DeleteMark::Italic),
            text: run.text.clone(),
            link: None,
            ranges,
            preserve_words: st.fit.is_some() && st.rc.spacing == 0.0,
            x_scale: st.rc.scale / 100.0,
            text_bg: None,
        });
    }
    // Struck through or underlined once, across the whole number, in its first run's size.
    if let (Some(color), Some(mark), Some(st)) = (del_color, del_mark, first) {
        let (strike, under) = (base - st.shift - st.size * 0.28, base - st.shift + st.size * 0.12);
        let line = match mark {
            DeleteMark::Strikethrough => Some((strike, Stroke::Solid)),
            DeleteMark::DoubleStrikethrough => Some((strike, Stroke::Double)),
            DeleteMark::Underline => Some((under, Stroke::Solid)),
            DeleteMark::DoubleUnderline => Some((under, stroke_of(Underline::Double))),
            _ => None,
        };
        if let Some((y, stroke)) = line {
            out.push(Draw::Line { x0: gx, y0: y, x1: gx + lab.width, y1: y, width: (st.size / 18.0).max(0.5), color, stroke, alpha, text_bg: None });
        }
    }
}

fn lines(
    doc: &Document,
    story: StoryRef,
    path: &Path,
    pl: &ParaLayout,
    l0: usize,
    l1: usize,
    x: f32,
    y: f32,
    down: bool,
    opts: &DisplayOptions,
    alpha: f32,
    out: &mut Vec<Draw>,
) {
    let Some(first) = pl.lines.get(l0) else { return };
    let para = doc.para(story, path);
    // Inside a text box whose shape style gives its text a colour, that is what automatic means.
    let auto = match story {
        StoryRef::Part(id) => doc.parts.get(&id).and_then(|p| p.body.auto_color),
        StoryRef::Body => None,
    };
    for li in l0..l1 {
        let Some(line) = pl.lines.get(li) else { continue };
        let top = y + (line.top - first.top);
        let base = top + (line.baseline - line.top);
        let bottom = top + line.height;
        // Commented text gets a soft shade (comment anchors are object markers).
        if opts.markup
            && opts.revisions.comments
            && let Some(p) = para
        {
            for (a, b) in comment_ranges(p) {
                if b <= line.start || a >= line.stop {
                    continue;
                }
                for (x0, x1) in pl.x_spans(li, a.max(line.start), b.min(line.stop)) {
                    if x1 > x0 {
                        out.push(Draw::Fill {
                            rect: Rect::new(x + x0, top, x1 - x0, line.height),
                            color: Rgb(0xEF, 0xE3, 0xF7),
                            alpha,
                            text_bg: false,
                        });
                    }
                }
            }
        }
        // Backgrounds first: highlight and character shading; character borders group equal adjacent borders.
        character_fills(pl, line, x, top, alpha, out);
        let mut open: Option<(Border, f32, f32)> = None;
        for k in line.c0..line.c1 {
            let (Some(c), Some(cx), Some(nx)) = (pl.clusters.get(k), line.cl_left(k), line.cl_right(k)) else { continue };
            let Some(st) = pl.styles.get(c.style as usize) else { continue };
            if c.kind == ClKind::Marker {
                continue;
            }
            let b = st.rc.border;
            if let Some((ob, x0, x1)) = open.as_mut()
                && Some(*ob) == b
            {
                // Right-to-left text grows leftwards.
                *x0 = x0.min(x + cx);
                *x1 = x1.max(x + nx);
                continue;
            }
            if let Some((ob, x0, x1)) = open.take() {
                char_box(&ob, x0, x1, top, bottom, alpha, out);
            }
            open = b.map(|b| (b, x + cx, x + nx));
        }
        if let Some((ob, x0, x1)) = open {
            char_box(&ob, x0, x1, top, bottom, alpha, out);
        }
        // With formatting marks on, show the paragraph's pagination constraint in the margin.
        if li == 0 && opts.always.shown(opts.marks).paragraphs && (pl.rp.keep_next || pl.rp.keep_lines || pl.rp.page_break_before) {
            let size = pl.styles.first().map(|style| style.size).unwrap_or(11.0);
            let side = (size * 0.28).clamp(2.5, 6.0);
            let sx = if line.rtl { x + line.right + 4.0 } else { x - 4.0 - side };
            let sy = base - size * 0.3 - side / 2.0;
            out.push(Draw::Fill { rect: Rect::new(sx, sy, side, side), color: KEEP_MARK, alpha, text_bg: false });
        }
        if li == pl.label_line() {
            draw_label(doc, para, pl, (x, base), opts, (alpha, auto), out);
        }
        // Hyphen at a hyphenated line end.
        if let Some((si, gid, adv)) = line.hyphen
            && let Some(st) = pl.styles.get(si as usize)
        {
            let hx = x + line.hyphen_x(adv);
            out.push(Draw::Glyphs {
                face: st.face,
                size: st.glyph_size(),
                glyphs: vec![(gid, hx, base - st.shift)],
                color: auto_text_color(auto, &st.rc.color, None),
                alpha,
                synth_bold: st.synth_bold,
                synth_italic: st.synth_italic,
                text: "-".into(),
                link: None,
                ranges: Vec::new(),
                preserve_words: st.fit.is_some() && st.rc.spacing == 0.0,
                x_scale: st.rc.scale / 100.0,
                text_bg: None,
            });
        }
        // Glyph runs grouped by style.
        let mut k = line.c0;
        while k < line.c1 {
            let Some(c) = pl.clusters.get(k) else { break };
            let si = c.style;
            let Some(st) = pl.styles.get(si as usize) else {
                k += 1;
                continue;
            };
            let mut glyphs = Vec::new();
            let mut text = String::new();
            let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
            let run_start = k;
            // On a bidirectional line a run also ends where the direction does, so each piece reads
            // one way.
            let level = |k: usize| k.checked_sub(line.c0).and_then(|i| line.vis.get(i)).map(|v| v.level);
            while k < line.c1 {
                let Some(c) = pl.clusters.get(k) else { break };
                if c.style != si || level(k) != level(run_start) {
                    break;
                }
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                if c.kind == ClKind::Tab {
                    text.push('\t');
                }
                if matches!(c.kind, ClKind::Text | ClKind::Space) {
                    let a = text.len();
                    // An object's cluster (a field, a note number) stands for the text it shows.
                    let mut shown = None;
                    if let Ok(i) = pl.shown.binary_search_by_key(&k, |(i, _, _)| *i)
                        && let Some((_, s, r)) = pl.shown.get(i)
                    {
                        // All Caps field results read as the capitals drawn. `r` holds byte ranges
                        // into `s`, so a character whose capital has another length keeps its form.
                        text.extend(s.chars().map(|ch| {
                            let up = crate::para::caps_char(&st.rc, ch);
                            if up.len_utf8() == ch.len_utf8() { up } else { ch }
                        }));
                        shown = Some(r);
                    } else if let Some(p) = para {
                        let value = p.text.get(c.start..c.end).unwrap_or("");
                        if doc4me_doc::symbol_fonts::is_symbol_font(&st.rc.font) {
                            text.push_str(&doc4me_doc::symbol_fonts::map_text(&st.rc.font, value));
                        } else {
                            // All Caps and Small Caps read as the capitals drawn.
                            for ch in value.chars() {
                                crate::para::push_caps(&st.rc, ch, &mut text);
                            }
                        }
                    }
                    let b = text.len();
                    let cg = pl.glyphs.get(c.g0 as usize..c.g1 as usize).unwrap_or(&[]);
                    if let Some(shown) = shown
                        && cg.len() > 1
                    {
                        // A whole field result is one cluster of many glyphs: each glyph gets the
                        // text it was shaped from (a ligature its letters), not the whole text as
                        // one ligature. Without that, a character each (the last takes any remainder).
                        let bounds: Vec<usize> = text.get(a..b).unwrap_or("").char_indices().map(|(i, _)| a + i).collect();
                        let known = shown.len() == cg.len();
                        for (n, g) in cg.iter().enumerate() {
                            let r = match shown.get(n).filter(|_| known) {
                                Some(r) => (a + r.start).min(b)..(a + r.end).min(b),
                                None => {
                                    let from = bounds.get(n).or(bounds.last()).copied().unwrap_or(a);
                                    let to = if n + 1 == cg.len() { b } else { bounds.get(n + 1).copied().unwrap_or(b) };
                                    from..to
                                }
                            };
                            glyphs.push((g.gid, cx + g.dx, base - st.shift - g.dy));
                            ranges.push(r.start..r.end.max(r.start));
                        }
                        k += 1;
                        continue;
                    }
                    if cg.is_empty() {
                        // No glyph of its own (the second letter of a ligature such as لا): its
                        // text belongs to the glyphs before it.
                        let from = ranges.last().map(|r| r.start);
                        for r in ranges.iter_mut().rev().take_while(|r| Some(r.start) == from) {
                            r.end = b;
                        }
                    }
                    for g in cg {
                        glyphs.push((g.gid, cx + g.dx, base - st.shift - g.dy));
                        ranges.push(a..b);
                    }
                }
                k += 1;
            }
            let run_end = k;
            let rc = &st.rc;
            let m = &opts.revisions;
            // Without markup a deletion is never drawn as ordinary text, even in a layout that
            // kept it; nor when deletions are hidden.
            if rc.del.is_some() && (!opts.markup || m.hides_deletion(doc.move_name(rc.del).is_some())) {
                continue;
            }
            let shown = opts.markup && m.insertions_deletions;
            let del = rc.del.filter(|_| shown);
            let ins = rc.ins.filter(|_| shown && del.is_none());
            let author = |r: u32| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0));
            // Moved text: the Moves marks and colours (by default green, double strikethrough where
            // it was, double underline where it went).
            let moved_to = doc.move_name(ins).is_some();
            let moved_from = del.is_some() && doc.move_name(del).is_some();
            // Moved text marked (none) is plain text, its colour setting aside.
            let plain_move = (moved_from && m.move_from_mark == DeleteMark::None) || (moved_to && m.move_to_mark == InsertMark::None);
            let color = match (ins, del) {
                _ if plain_move => auto_text_color(auto, &rc.color, rc.shading.or(rc.highlight)),
                (_, Some(r)) if moved_from => m.move_from_color.unwrap_or_else(|| author(r)),
                (Some(r), _) if moved_to => m.move_to_color.unwrap_or_else(|| author(r)),
                (Some(r), _) => m.insert_color.unwrap_or_else(|| author(r)),
                (None, Some(r)) => m.delete_color.unwrap_or_else(|| author(r)),
                _ => auto_text_color(auto, &rc.color, rc.shading.or(rc.highlight)),
            };
            let ins_mark = ins.map(|_| if moved_to { m.move_to_mark } else { m.insert_mark });
            let del_mark = del.map(|_| if moved_from { m.move_from_mark } else { m.delete_mark });
            if del_mark == Some(DeleteMark::Caret) {
                // A caret where the text was, instead of the text.
                if let Some(cx) = line.cl_left(run_start).map(|c| x + c) {
                    let h = st.size * 0.3;
                    let w = (st.size / 18.0).max(0.6);
                    out.push(Draw::Line {
                        x0: cx - h * 0.6,
                        y0: base + 1.0,
                        x1: cx,
                        y1: base + 1.0 - h,
                        width: w,
                        color,
                        stroke: Stroke::Solid,
                        alpha,
                        text_bg: None,
                    });
                    out.push(Draw::Line {
                        x0: cx,
                        y0: base + 1.0 - h,
                        x1: cx + h * 0.6,
                        y1: base + 1.0,
                        width: w,
                        color,
                        stroke: Stroke::Solid,
                        alpha,
                        text_bg: None,
                    });
                }
                continue;
            }
            if del_mark == Some(DeleteMark::Hash) {
                // Each deleted character shows as #.
                let gid = st.face.glyph_for('#');
                for g in &mut glyphs {
                    g.0 = gid;
                }
            }
            let text_bg = rc.highlight.or(rc.shading);
            let synth_bold = st.synth_bold || ins_mark == Some(InsertMark::Bold) || del_mark == Some(DeleteMark::Bold);
            let synth_italic = st.synth_italic || ins_mark == Some(InsertMark::Italic) || del_mark == Some(DeleteMark::Italic);
            // Text effects draw the letters from their outlines; the glyphs stay, invisible, for
            // the PDF's text. Not for colour glyphs (no outlines), upright characters of
            // top-to-bottom text (theirs would lie on their side) or `#` deletion marks. Text in
            // revision colours keeps only the legacy effects, not WordArt's.
            let upright = down && text.chars().any(upright_in_vertical);
            let art = (!upright && !glyphs.is_empty() && del_mark != Some(DeleteMark::Hash) && !st.face.has_color_glyphs())
                .then(|| crate::wordart::run_effects(rc, color, ins.is_none() && del.is_none()))
                .flatten();
            let has_art = art.is_some();
            if let Some(mut fx) = art {
                if synth_bold {
                    crate::wordart::embolden(&mut fx, color, st.size);
                }
                let path = crate::wordart::glyph_path(&st.face, st.glyph_size(), rc.scale / 100.0, &glyphs, synth_italic);
                out.push(Draw::Art { path, fx: Box::new(fx), color, alpha });
            }
            if !glyphs.is_empty() {
                out.push(Draw::Glyphs {
                    face: st.face,
                    size: st.glyph_size(),
                    glyphs,
                    color,
                    alpha: if has_art { 0.0 } else { alpha },
                    synth_bold,
                    synth_italic,
                    text,
                    link: rc.link.clone(),
                    ranges,
                    preserve_words: st.fit.is_some() && st.rc.spacing == 0.0,
                    x_scale: st.rc.scale / 100.0,
                    text_bg,
                });
            }
            // Decorations across the run (underline skips trailing spaces of the line). Right-to-left
            // text inside a run can split it into several visual spans.
            let mut end_k = run_end;
            while end_k > run_start
                && pl.clusters.get(end_k - 1).is_some_and(|c| matches!(c.kind, ClKind::Space | ClKind::Marker | ClKind::LineBreak))
                && end_k == line.c1
            {
                end_k -= 1;
            }
            let thick = (st.size / 18.0).max(0.5);
            let underline = match (ins_mark, del_mark) {
                (Some(InsertMark::Underline), _) | (_, Some(DeleteMark::Underline)) => Underline::Single,
                (Some(InsertMark::DoubleUnderline), _) | (_, Some(DeleteMark::DoubleUnderline)) => Underline::Double,
                _ => rc.underline,
            };
            let double = rc.double_strike || del_mark == Some(DeleteMark::DoubleStrikethrough);
            let struck = rc.strike || double || ins_mark == Some(InsertMark::Strikethrough) || del_mark == Some(DeleteMark::Strikethrough);
            for (k0, k1, ushift) in underline_parts(pl, para, (run_start, end_k), st, underline != Underline::None) {
                let spans = if underline != Underline::None || struck { line.spans(k0, k1) } else { Vec::new() };
                for (x0, x1) in spans.into_iter().map(|(a, b)| (x + a, x + b)).filter(|(a, b)| b > a) {
                    if underline != Underline::None {
                        let uy = base - ushift + st.size * 0.12;
                        let ucolor = rc.underline_color.unwrap_or(color);
                        if underline == Underline::Words {
                            for (a, b) in word_spans(pl, para, line, (k0, k1), x, (x0, x1)) {
                                out.push(Draw::Line {
                                    x0: a,
                                    y0: uy,
                                    x1: b,
                                    y1: uy,
                                    width: thick,
                                    color: ucolor,
                                    stroke: Stroke::Solid,
                                    alpha,
                                    text_bg,
                                });
                            }
                        } else {
                            let w = if underline.is_heavy() { thick * 2.0 } else { thick };
                            out.push(Draw::Line { x0, y0: uy, x1, y1: uy, width: w, color: ucolor, stroke: stroke_of(underline), alpha, text_bg });
                            if underline == Underline::DoubleWave {
                                let y = uy + thick * 3.0;
                                out.push(Draw::Line { x0, y0: y, x1, y1: y, width: w, color: ucolor, stroke: Stroke::Wave, alpha, text_bg });
                            }
                        }
                    }
                    if struck {
                        let sy = base - st.shift - st.size * 0.28;
                        let stroke = if double { Stroke::Double } else { Stroke::Solid };
                        out.push(Draw::Line { x0, y0: sy, x1, y1: sy, width: thick, color, stroke, alpha, text_bg });
                    }
                }
            }
            use doc4me_doc::props::EmphasisMark as E;
            if rc.emphasis != E::None {
                for kk in run_start..end_k {
                    if pl.clusters.get(kk).is_none_or(|c| c.kind != ClKind::Text) {
                        continue;
                    }
                    let (Some(left), Some(right)) = (line.cl_left(kk), line.cl_right(kk)) else { continue };
                    let cx = x + (left + right) * 0.5;
                    let cy = base - st.shift + st.size * if rc.emphasis == E::UnderDot { 0.32 } else { -1.2 };
                    let r = st.size * 0.07;
                    if rc.emphasis == E::Comma {
                        out.push(Draw::Line {
                            x0: cx + r * 0.4,
                            y0: cy - r,
                            x1: cx - r * 0.4,
                            y1: cy + r,
                            width: r,
                            color,
                            stroke: Stroke::Solid,
                            alpha,
                            text_bg: None,
                        });
                    } else {
                        let hollow = rc.emphasis == E::Circle;
                        out.push(Draw::Shape {
                            rect: Rect::new(cx - r, cy - r, r * 2.0, r * 2.0),
                            kind: ShapeKind::Ellipse,
                            fill: (!hollow).then_some(color),
                            stroke: hollow.then_some(color),
                            stroke_width: r * 0.4,
                            corner: None,
                            effects: Default::default(),
                            look: ShapeLook::default(),
                        });
                    }
                }
            }
        }
        // Proofing squiggles, under spaces hanging past the right margin only up to where the
        // caret stops.
        let limit = pl.caret_limit(li);
        for (a, b, grammar) in &pl.issues {
            if *b <= line.start || *a >= line.stop {
                continue;
            }
            for (x0, x1) in pl.x_spans(li, (*a).max(line.start), (*b).min(line.stop)) {
                let (x0, x1) = limit.map_or((x0, x1), |m| (x0.min(m), x1.min(m)));
                if x1 - x0 < 1.0 {
                    continue;
                }
                let y = base + 2.5;
                let color = if *grammar { Rgb(0x2B, 0x57, 0xC0) } else { Rgb(0xE0, 0x24, 0x24) };
                out.push(Draw::Line {
                    x0: x + x0,
                    y0: y,
                    x1: x + x1,
                    y1: y,
                    width: 0.8,
                    color,
                    stroke: if *grammar { Stroke::Double } else { Stroke::Wave },
                    alpha,
                    text_bg: None,
                });
            }
        }
        // Tab leaders.
        for (k, leader) in &line.leaders {
            let (Some(c), Some(a), Some(b)) = (pl.clusters.get(*k), line.cl_left(*k), line.cl_right(*k)) else { continue };
            let Some(st) = pl.styles.get(c.style as usize) else { continue };
            let Some(ch) = leader.char() else { continue };
            let gid = st.face.glyph_for(ch);
            let pitch = leader_pitch(st.face.advance(gid) as f32, st.face.upem as f32, st.glyph_size());
            let glyphs = leader_xs(x + a, x + b, pitch).into_iter().map(|gx| (gid, gx, base)).collect();
            out.push(Draw::Glyphs {
                face: st.face,
                size: st.glyph_size(),
                glyphs,
                color: auto_text_color(auto, &st.rc.color, None),
                alpha,
                synth_bold: false,
                synth_italic: false,
                text: String::new(),
                link: None,
                ranges: Vec::new(),
                preserve_words: false,
                x_scale: 1.0,
                text_bg: None,
            });
        }
        // Inline objects.
        let modern = doc.settings.compat_mode >= doc4me_doc::COMPAT_MODE_CURRENT;
        for k in line.c0..line.c1 {
            let Some(c) = pl.clusters.get(k) else { continue };
            let ClKind::Object(oi) = c.kind else { continue };
            if c.obj_h <= 0.0 {
                continue;
            }
            let cx = x + line.cl_left(k).unwrap_or(0.0);
            let obj = para.and_then(|p| p.objects.get(oi));
            let rect = inline_rect(obj, cx, c.object_base(base), c.adv, c.obj_h, pl.rule_room(line, k), modern);
            let spin = obj.and_then(InlineObject::frame).map(|(_, _, f)| f.spin()).unwrap_or_default();
            match obj {
                Some(o @ (InlineObject::Image { .. } | InlineObject::Shape { .. } | InlineObject::Group { .. })) => {
                    let link = pl.styles.get(c.style as usize).and_then(|st| st.rc.link.as_ref()).filter(|l| !l.is_empty());
                    // A turn its line keeps no room for overhangs it: Word cuts the object at the
                    // line's top and bottom, not at its sides.
                    if o.frame().is_some_and(|(w, h, f)| f.is_bare_turn() && f.spin_pad(w, h).1 > f.bare_pad(w, h, modern).1 + 0.01) {
                        let mut items = Vec::new();
                        object_draws(doc, o, rect, Spin::default(), alpha, opts, link, &mut items);
                        let band = Rect::new(rect.x - 4000.0, top, rect.w + 8000.0, line.height.max(0.0));
                        out.push(Draw::Clip { rect: band, items });
                    } else {
                        object_draws(doc, o, rect, Spin::default(), alpha, opts, link, out)
                    }
                }
                Some(InlineObject::Graphic { graphic, alt, .. }) => {
                    let mut draws = Vec::new();
                    spun(spin, rect, graphic_draws(doc, graphic, rect, alpha), &mut draws);
                    out.push(Draw::Figure { alt: alt.clone(), kind: graphic.kind, draws })
                }
                Some(InlineObject::Equation { .. }) => {
                    if let Some((_, ml)) = pl.maths.iter().find(|(k, _)| *k == oi) {
                        equation(&ml.items, cx, base, alpha, opts.placeholders, out);
                    }
                }
                _ => {}
            }
        }
        // Enclosed characters' shapes, in the text's colour.
        for (k, e) in &pl.enclosures {
            if *k < line.c0 || *k >= line.c1 {
                continue;
            }
            let (Some(c), Some(left)) = (pl.clusters.get(*k), line.cl_left(*k)) else { continue };
            let Some(st) = pl.styles.get(c.style as usize) else { continue };
            let rect = Rect::new(x + left + e.x, base - st.shift - e.top, e.w, e.h);
            let color = auto_text_color(auto, &st.rc.color, None);
            out.push(Draw::Shape {
                rect,
                kind: e.kind,
                fill: None,
                stroke: Some(color),
                stroke_width: e.stroke,
                corner: None,
                effects: Default::default(),
                look: ShapeLook::default(),
            });
            if e.cross {
                for (y0, y1) in [(rect.y, rect.bottom()), (rect.bottom(), rect.y)] {
                    out.push(Draw::Line {
                        x0: rect.x,
                        y0,
                        x1: rect.right(),
                        y1,
                        width: e.stroke,
                        color,
                        stroke: Stroke::Solid,
                        alpha,
                        text_bg: None,
                    });
                }
            }
        }
        // Ruby (Phonetic Guide) text over its base text, in runs of one style.
        for r in pl.rubies.iter().filter(|r| (line.c0..line.c1).contains(&r.cluster)) {
            let Some(bst) = pl.clusters.get(r.cluster).and_then(|c| pl.styles.get(c.style as usize)) else { continue };
            if bst.rc.del.is_some() && !opts.markup {
                continue;
            }
            let cx = x + line.cl_left(r.cluster).unwrap_or(0.0);
            let y = base - bst.shift - r.raise;
            let mut i = 0;
            while let Some(&(style, _)) = r.glyphs.get(i) {
                let n = r.glyphs.get(i..).map_or(0, |g| g.iter().take_while(|(s, _)| *s == style).count()).max(1);
                let run = r.glyphs.get(i..i + n).unwrap_or(&[]);
                let ranges = r.ranges.get(i..i + n).map(<[_]>::to_vec).unwrap_or_default();
                i += n;
                let Some(st) = pl.styles.get(style as usize) else { continue };
                out.push(Draw::Glyphs {
                    face: st.face,
                    size: st.glyph_size(),
                    glyphs: run.iter().map(|(_, g)| (g.gid, cx + g.dx, y - g.dy)).collect(),
                    color: auto_text_color(auto, &st.rc.color, st.rc.shading.or(st.rc.highlight)),
                    alpha,
                    synth_bold: st.synth_bold,
                    synth_italic: st.synth_italic,
                    text: r.text.clone(),
                    link: None,
                    ranges,
                    preserve_words: st.fit.is_some() && st.rc.spacing == 0.0,
                    x_scale: st.rc.scale / 100.0,
                    text_bg: st.rc.highlight.or(st.rc.shading),
                });
            }
        }
        // Formatting marks.
        let marks = opts.always.shown(opts.marks);
        if marks.any() {
            let msize = pl.styles.first().map(|s| s.size).unwrap_or(11.0);
            for k in line.c0..line.c1 {
                let Some(c) = pl.clusters.get(k) else { continue };
                let cx = x + line.cl_left(k).unwrap_or(0.0);
                let nx = x + line.cl_right(k).unwrap_or(cx - x);
                let size = pl.styles.get(c.style as usize).map(|s| s.size).unwrap_or(msize);
                let arrow = if line.rtl { '←' } else { '→' };
                match c.kind {
                    ClKind::Space if marks.spaces => out.push(Draw::Mark {
                        x: (cx + nx) / 2.0 - size * 0.12,
                        baseline: base - size * 0.08,
                        size,
                        ch: '·',
                        color: None,
                        font: None,
                    }),
                    ClKind::Tab if marks.tabs => out.push(Draw::Mark {
                        x: cx + ((nx - cx) / 2.0 - size * 0.3).max(0.0),
                        baseline: base,
                        size,
                        ch: arrow,
                        color: None,
                        font: None,
                    }),
                    ClKind::LineBreak if marks.paragraphs => {
                        out.push(Draw::Mark { x: cx + 1.0, baseline: base, size, ch: '↵', color: None, font: None })
                    }
                    ClKind::PageBreak | ClKind::ColumnBreak if marks.paragraphs => {
                        let label = if c.kind == ClKind::PageBreak { '⤓' } else { '⇥' };
                        out.push(Draw::Line {
                            x0: cx + 2.0,
                            y0: base - size * 0.3,
                            x1: x + line.right,
                            y1: base - size * 0.3,
                            width: 0.5,
                            color: Rgb(0x60, 0x60, 0x60),
                            stroke: Stroke::Dotted,
                            alpha,
                            text_bg: None,
                        });
                        out.push(Draw::Mark { x: cx + 1.0, baseline: base, size, ch: label, color: None, font: None });
                    }
                    _ => {}
                }
            }
            if line.end == LineEnd::Para && marks.paragraphs {
                // The mark follows the line's visual end, past every glyph, even where the
                // logically last text runs against the paragraph's direction.
                let ex = x + line.visual_end_x();
                let size = pl.lines.first().map(|_| msize).unwrap_or(msize);
                // A right-to-left paragraph's mark sits at its end, on the left.
                let mx = if line.rtl { ex - 1.0 - size * 0.6 } else { ex + 1.0 };
                // A tracked (inserted or deleted) paragraph mark is drawn in its author's colour.
                let m = &opts.revisions;
                let color = para.filter(|_| opts.markup && m.insertions_deletions).and_then(|p| match (p.mark.ins, p.mark.del) {
                    (_, Some(r)) if doc.move_name(Some(r)).is_some() => Some(
                        m.move_from_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    (Some(r), None) if doc.move_name(Some(r)).is_some() => Some(
                        m.move_to_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    (_, Some(r)) => Some(
                        m.delete_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    (Some(r), None) => Some(
                        m.insert_color
                            .unwrap_or_else(|| revision_color(doc.revisions.get(r as usize).map(|v| author_index(doc, &v.author)).unwrap_or(0))),
                    ),
                    _ => None,
                });
                // The last paragraph of a section ends in a section break instead of a plain ¶.
                if let Some(start) = section_break_after(doc, story, path) {
                    let (x0, x1) = if line.rtl { (x + line.left, ex - 2.0) } else { (ex + 2.0, x + line.right) };
                    section_break_mark(start, x0, x1, base, size, alpha, out);
                } else {
                    let own = pl.styles.get(pl.mark_style as usize).filter(|s| s.face.glyph_for('¶') != 0);
                    let font = own.map(|s| MarkFont { face: s.face, synth_bold: s.synth_bold, synth_italic: s.synth_italic });
                    out.push(Draw::Mark { x: mx, baseline: base, size, ch: '¶', color, font });
                }
            }
        }
        let _ = bottom;
    }
}

/// The kind of section break that ends at body paragraph `path`: the start type of the section
/// that follows it. `None` for any other paragraph, and for the document's last section.
fn section_break_after(doc: &Document, story: StoryRef, path: &Path) -> Option<SectionStart> {
    if story != StoryRef::Body || path.0.len() != 1 {
        return None;
    }
    let i = *path.0.first()? as usize;
    match doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) if p.section.is_some() => {}
        _ => return None,
    }
    let secs = doc.sections();
    let k = secs.iter().position(|(end, _)| *end == i)?;
    secs.get(k + 1).map(|(_, s)| s.start)
}

/// The square beside a paragraph with pagination constraints (formatting marks on).
const KEEP_MARK: Rgb = Rgb(0x20, 0x20, 0x20);

/// On-screen name of a section break.
pub fn section_break_label(start: SectionStart) -> &'static str {
    match start {
        SectionStart::NextPage => "Section Break (Next Page)",
        SectionStart::Continuous => "Section Break (Continuous)",
        SectionStart::EvenPage => "Section Break (Even Page)",
        SectionStart::OddPage => "Section Break (Odd Page)",
        SectionStart::NextColumn => "Section Break (Next Column)",
    }
}

/// Width of a [`Draw::MarkText`] label.
pub fn mark_text_width(text: &str, size: f32) -> f32 {
    let face = doc4me_fonts::word::resolve("Source Sans 3", false, false).face;
    let k = size / face.upem.max(1.0) as f32;
    text.chars().map(|c| face.advance(face.glyph_for(c)) as f32 * k).sum()
}

/// A section break mark between `x0` and `x1`: a dotted double rule with the break's name centred
/// in it (just the name when there is no room for the rule).
fn section_break_mark(start: SectionStart, x0: f32, x1: f32, base: f32, size: f32, alpha: f32, out: &mut Vec<Draw>) {
    let text = section_break_label(start);
    let lsize = (size * 0.8).clamp(6.0, 11.0);
    let w = mark_text_width(text, lsize);
    let gap = lsize * 0.4;
    let mid = base - size * 0.3;
    let color = Rgb(0x60, 0x60, 0x60);
    if x1 - x0 <= w + 4.0 * gap {
        out.push(Draw::MarkText { x: x0, baseline: base, size: lsize, text: text.into() });
        return;
    }
    let tx = (x0 + x1 - w) / 2.0;
    for (a, b) in [(x0, tx - gap), (tx + w + gap, x1)] {
        for y in [mid - 1.2, mid + 1.2] {
            out.push(Draw::Line { x0: a, y0: y, x1: b, y1: y, width: 0.5, color, stroke: Stroke::Dotted, alpha, text_bg: None });
        }
    }
    out.push(Draw::MarkText { x: tx, baseline: mid + lsize * 0.33, size: lsize, text: text.into() });
}

/// An equation's glyphs and rules with its origin at (`x`, `base`).
fn equation(items: &[MItem], x: f32, base: f32, alpha: f32, screen: bool, out: &mut Vec<Draw>) {
    for it in items {
        match it {
            MItem::Glyphs { face, size, color, synth_bold, synth_italic, glyphs, text } => out.push(Draw::Glyphs {
                face: *face,
                size: *size,
                glyphs: glyphs.iter().map(|(g, gx, gy)| (*g, x + gx, base - gy)).collect(),
                color: *color,
                alpha,
                synth_bold: *synth_bold,
                synth_italic: *synth_italic,
                text: text.clone(),
                link: None,
                // Equation text maps back through the font (no per-glyph ranges from the math layout).
                ranges: Vec::new(),
                preserve_words: false,
                x_scale: 1.0,
                text_bg: None,
            }),
            MItem::Rect { x: rx, y, w, h, color } => {
                out.push(Draw::Fill { rect: Rect::new(x + rx, base - y - h, *w, *h), color: *color, alpha, text_bg: false })
            }
            MItem::Line { x0, y0, x1, y1, width, color, dotted } => out.push(Draw::Line {
                x0: x + x0,
                y0: base - y0,
                x1: x + x1,
                y1: base - y1,
                width: *width,
                color: *color,
                stroke: if *dotted { Stroke::Dotted } else { Stroke::Solid },
                alpha,
                text_bg: None,
            }),
            MItem::ScreenOnly(inner) => {
                if screen {
                    equation(std::slice::from_ref(inner), x, base, alpha, screen, out);
                }
            }
        }
    }
}

/// The draws of a chart or diagram's items inside `rect` (page coordinates). The items were built
/// for the size `g.w` × `g.h` (0: `rect`'s own size), so they are scaled to `rect`; strokes and text
/// by the mean of the two scales.
pub fn graphic_draws(doc: &Document, g: &Graphic, rect: Rect, alpha: f32) -> Vec<Draw> {
    let (sx, sy) = (scale_of(rect.w, g.w), scale_of(rect.h, g.h));
    let k = (sx + sy) / 2.0;
    let inside = |r: &[f32; 4]| Rect::new(rect.x + r[0] * sx, rect.y + r[1] * sy, r[2] * sx, r[3] * sy);
    let mut out = Vec::with_capacity(g.items.len());
    for it in &g.items {
        match it {
            GraphicItem::Shape { rect: r, kind, fill, stroke, stroke_width } => out.push(Draw::Shape {
                rect: inside(r),
                kind: *kind,
                fill: *fill,
                stroke: *stroke,
                stroke_width: stroke_width * k,
                corner: None,
                effects: Default::default(),
                look: ShapeLook::default(),
            }),
            GraphicItem::Path { segs, fill, stroke, stroke_width } => {
                let segs = page_segs(segs, |x, y| (rect.x + x * sx, rect.y + y * sy));
                out.push(Draw::Path { segs, fill: *fill, stroke: *stroke, stroke_width: stroke_width * k, look: ShapeLook::default() })
            }
            GraphicItem::Text { rect: r, angle, .. } if angle.is_finite() && angle.rem_euclid(360.0) != 0.0 => {
                // Laid out level in its box turned the same way, then turned about the box's centre.
                let at = inside(r);
                let (cx, cy) = (at.x + at.w / 2.0, at.y + at.h / 2.0);
                let quarter = (angle.rem_euclid(180.0) / 90.0).round() as i32 == 1;
                let level = if quarter { Rect::new(cx - at.h / 2.0, cy - at.w / 2.0, at.h, at.w) } else { at };
                let items = text_glyphs(doc, level, it, alpha, k);
                if !items.is_empty() {
                    out.push(Draw::Rotated { cx, cy, spin: Spin::new(*angle, false, false), items });
                }
            }
            GraphicItem::Text { rect: r, .. } => out.extend(text_glyphs(doc, inside(r), it, alpha, k)),
            GraphicItem::Image { rect: r, media } => out.push(Draw::Image {
                rect: inside(r),
                media: media.clone(),
                crop: [0.0; 4],
                alpha,
                fx: Default::default(),
                alt: String::new(),
                decorative: false,
                link: None,
            }),
        }
    }
    out
}

/// Scale from the size `built` points a graphic's items were made for to `len` points; 1 when
/// the built size is unknown (0).
fn scale_of(len: f32, built: f32) -> f32 {
    if built.is_finite() && built > 0.0 && len.is_finite() { (len / built).max(0.0) } else { 1.0 }
}

/// Path segments mapped to page coordinates by `map`, cleaned for the rasterizer and PDF: a segment
/// with a non-finite number is dropped, and so is anything before a move (or after a broken one).
fn page_segs(segs: &[PathSeg], map: impl Fn(f32, f32) -> (f32, f32)) -> Vec<PathSeg> {
    let fin = |p: (f32, f32)| p.0.is_finite() && p.1.is_finite();
    let mut out = Vec::with_capacity(segs.len());
    let mut open = false;
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => {
                let p = map(x, y);
                open = fin(p);
                if open {
                    out.push(PathSeg::Move(p.0, p.1));
                }
            }
            PathSeg::Line(x, y) => {
                let p = map(x, y);
                if open && fin(p) {
                    out.push(PathSeg::Line(p.0, p.1));
                }
            }
            PathSeg::Cubic(a, b, c, d, e, f) => {
                let (p1, p2, p3) = (map(a, b), map(c, d), map(e, f));
                if open && fin(p1) && fin(p2) && fin(p3) {
                    out.push(PathSeg::Cubic(p1.0, p1.1, p2.0, p2.1, p3.0, p3.1));
                }
            }
            PathSeg::Close => {
                if open {
                    out.push(PathSeg::Close);
                }
                open = false;
            }
        }
    }
    out
}

/// A path of clean segments (see [`page_segs`]) as a kurbo path, for the rasteriser and PDF.
/// The draws of a shape at `rect`: a preset outline, or a freeform's paths (an ink stroke left out
/// under Review › Hide Ink).
#[allow(clippy::too_many_arguments)]
fn shape_draws(
    rect: Rect,
    kind: ShapeKind,
    fill: Option<Rgb>,
    stroke: Option<Rgb>,
    stroke_width: f32,
    effects: doc4me_doc::effects::ShapeEffects,
    freeform: Option<&doc4me_doc::freeform::Freeform>,
    extra: &doc4me_doc::connector::ShapeExtra,
    opts: &DisplayOptions,
    out: &mut Vec<Draw>,
) {
    if kind.is_open() {
        line_draws(rect, kind, stroke, stroke_width, effects, extra, out);
        return;
    }
    let Some(f) = freeform.filter(|_| kind == ShapeKind::Freeform) else {
        out.push(Draw::Shape { rect, kind, fill, stroke, stroke_width, corner: extra.corner, effects, look: ShapeLook::filled(extra, rect) });
        return;
    };
    if f.is_ink() && opts.hide_ink {
        return;
    }
    let width = if stroke_width.is_finite() { stroke_width.clamp(0.0, 200.0) } else { 0.75 };
    for (pts, closed) in f.placed(rect.x, rect.y, rect.w, rect.h) {
        if f.is_ink() || (!closed && fill.is_none()) {
            if let Some(color) = stroke {
                let mut pts: Vec<(f32, f32)> = pts.iter().map(|[x, y]| (*x, *y)).collect();
                if closed && let Some(first) = pts.first().copied() {
                    pts.push(first);
                }
                if !closed
                    && extra.arrow_end
                    && let Some(arrow) = path_arrowhead(&pts, color, width, extra.end_style, ShapeLook::of(extra).stroke_alpha)
                {
                    out.push(arrow);
                }
                out.push(Draw::Ink { pts, color, width: width.max(0.25), alpha: f.alpha * ShapeLook::of(extra).stroke_alpha });
            }
            continue;
        }
        let mut segs: Vec<PathSeg> = Vec::with_capacity(pts.len() + 1);
        for (i, [x, y]) in pts.iter().enumerate() {
            segs.push(if i == 0 { PathSeg::Move(*x, *y) } else { PathSeg::Line(*x, *y) });
        }
        if closed {
            segs.push(PathSeg::Close);
        }
        out.push(Draw::Path { segs, fill: if closed { fill } else { None }, stroke, stroke_width: width, look: ShapeLook::filled(extra, rect) });
        if !closed
            && extra.arrow_end
            && let Some(color) = stroke
        {
            let points: Vec<(f32, f32)> = pts.iter().map(|[x, y]| (*x, *y)).collect();
            if let Some(arrow) = path_arrowhead(&points, color, width, extra.end_style, ShapeLook::of(extra).stroke_alpha) {
                out.push(arrow);
            }
        }
    }
}

/// An arrowhead at the last point, in the points' coordinate space. The last distinct segment
/// supplies its direction; `style` and the stroke width set its size. `None` if there is no usable
/// final segment.
fn path_arrowhead(points: &[(f32, f32)], color: Rgb, stroke_width: f32, style: ArrowStyle, alpha: f32) -> Option<Draw> {
    let tip = *points.last()?;
    let (previous_x, previous_y) = points.iter().rev().skip(1).copied().find(|point| *point != tip)?;
    let (dx, dy) = (tip.0 - previous_x, tip.1 - previous_y);
    let length = dx.hypot(dy);
    if !length.is_finite() || length <= f32::EPSILON {
        return None;
    }
    Some(arrowhead(tip, (dx / length, dy / length), stroke_width, style, color, alpha))
}

/// An arrowhead with its tip at `tip`, pointing along unit vector `dir`: as long and as wide as
/// `style` makes it for a `stroke_width` line ([`ArrowStyle::dims`]). A diamond or an oval sits
/// centred on the tip; an open arrow is two strokes.
fn arrowhead(tip: (f32, f32), (dx, dy): (f32, f32), stroke_width: f32, style: ArrowStyle, color: Rgb, alpha: f32) -> Draw {
    let (len, wide) = style.dims(stroke_width);
    // `along` runs back from the tip, `across` to its side.
    let at = |along: f32, across: f32| (tip.0 - dx * along - dy * across, tip.1 - dy * along + dx * across);
    let mv = |(x, y): (f32, f32)| PathSeg::Move(x, y);
    let ln = |(x, y): (f32, f32)| PathSeg::Line(x, y);
    let half = wide / 2.0;
    let segs = match style.kind {
        ArrowKind::Triangle => vec![mv(tip), ln(at(len, half)), ln(at(len, -half)), PathSeg::Close],
        ArrowKind::Stealth => vec![mv(tip), ln(at(len, half)), ln(at(len * 0.6, 0.0)), ln(at(len, -half)), PathSeg::Close],
        ArrowKind::Diamond => vec![mv(at(-len / 2.0, 0.0)), ln(at(0.0, half)), ln(at(len / 2.0, 0.0)), ln(at(0.0, -half)), PathSeg::Close],
        ArrowKind::Oval => {
            // Four quarter ellipses (the usual cubic circle constant).
            const K: f32 = 0.552_284_8;
            let (a, b) = (len / 2.0, half);
            let cubic = |p: (f32, f32), q: (f32, f32), r: (f32, f32)| {
                let (p, q, r) = (at(p.0, p.1), at(q.0, q.1), at(r.0, r.1));
                PathSeg::Cubic(p.0, p.1, q.0, q.1, r.0, r.1)
            };
            vec![
                mv(at(-a, 0.0)),
                cubic((-a, b * K), (-a * K, b), (0.0, b)),
                cubic((a * K, b), (a, b * K), (a, 0.0)),
                cubic((a, -b * K), (a * K, -b), (0.0, -b)),
                cubic((-a * K, -b), (-a, -b * K), (-a, 0.0)),
                PathSeg::Close,
            ]
        }
        ArrowKind::Arrow => {
            let segs = vec![mv(at(len, half)), ln(tip), ln(at(len, -half))];
            let width = path_stroke_width(stroke_width);
            let look = ShapeLook { stroke_alpha: alpha, ..ShapeLook::default() };
            return Draw::Path { segs, fill: None, stroke: Some(color), stroke_width: width, look };
        }
    };
    Draw::Path { segs, fill: Some(color), stroke: None, stroke_width: 0.0, look: ShapeLook { fill_alpha: alpha, ..ShapeLook::default() } }
}

/// The stroke width both path painters use.
fn path_stroke_width(width: f32) -> f32 {
    if width.is_finite() && width > 0.0 { width.clamp(0.25, 200.0) } else { 0.75 }
}

/// A line or connector at `rect` (its unflipped frame: flips are the frame's turn), with its
/// arrowheads.
fn line_draws(
    rect: Rect,
    kind: ShapeKind,
    stroke: Option<Rgb>,
    stroke_width: f32,
    effects: doc4me_doc::effects::ShapeEffects,
    extra: &doc4me_doc::connector::ShapeExtra,
    out: &mut Vec<Draw>,
) {
    use doc4me_doc::connector::{connector_segs, end_direction};
    let start_dir = end_direction(kind, rect.w, rect.h, false);
    let end_dir = end_direction(kind, rect.w, rect.h, true);
    // An arrowed end stops inside its head, which the stroke would otherwise stick out of.
    let inset = |on: bool, style| if on && stroke.is_some() { arrow_inset(stroke_width, style, extra.cap) } else { 0.0 };
    let ends = [(inset(extra.arrow_start, extra.start_style), start_dir), (inset(extra.arrow_end, extra.end_style), end_dir)];
    match connector_segs(kind, rect.w, rect.h) {
        Some(segs) => {
            let mut segs: Vec<PathSeg> = segs
                .into_iter()
                .map(|s| match s {
                    PathSeg::Move(x, y) => PathSeg::Move(rect.x + x, rect.y + y),
                    PathSeg::Line(x, y) => PathSeg::Line(rect.x + x, rect.y + y),
                    PathSeg::Cubic(a, b, c, d, e, f) => PathSeg::Cubic(rect.x + a, rect.y + b, rect.x + c, rect.y + d, rect.x + e, rect.y + f),
                    PathSeg::Close => PathSeg::Close,
                })
                .collect();
            shorten_ends(&mut segs, ends);
            let width = path_stroke_width(stroke_width);
            out.push(Draw::Path { segs, fill: None, stroke, stroke_width: width, look: ShapeLook::of(extra) });
        }
        None => {
            // A line's frame is its diagonal, top left to bottom right: shortened, it stays one.
            let mut segs = [PathSeg::Move(rect.x, rect.y), PathSeg::Line(rect.right(), rect.bottom())];
            shorten_ends(&mut segs, ends);
            let line = match segs {
                [PathSeg::Move(x0, y0), PathSeg::Line(x1, y1)] => Rect::new(x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs()),
                _ => rect,
            };
            out.push(Draw::Shape { rect: line, kind, fill: None, stroke, stroke_width, effects, corner: None, look: ShapeLook::of(extra) });
        }
    }
    let Some(color) = stroke else { return };
    // A line runs from the top-left corner to the bottom-right, as it is drawn (DrawingML's
    // `line`), and so do connectors; flips are the frame's turn.
    let (start, end) = ((rect.x, rect.y), (rect.right(), rect.bottom()));
    for (on, tip, dir, style) in [(extra.arrow_start, start, start_dir, extra.start_style), (extra.arrow_end, end, end_dir, extra.end_style)] {
        if on {
            out.push(arrowhead(tip, dir, stroke_width, style, color, ShapeLook::of(extra).stroke_alpha));
        }
    }
}

/// How far short of an arrowhead's tip a line `stroke_width` wide with `cap` ends stops, so that
/// none of its stroke shows outside the head: where the head is as wide as the stroke,
/// plus what the cap reaches past the end. A head is at least twice as wide as its line, so this
/// is inside the head; never past its base.
fn arrow_inset(stroke_width: f32, style: ArrowStyle, cap: LineCap) -> f32 {
    let width = path_stroke_width(stroke_width);
    let (len, wide) = style.dims(stroke_width);
    // Heads centred on the tip cover the line's end; an open arrow's strokes start at its tip.
    if matches!(style.kind, ArrowKind::Diamond | ArrowKind::Oval) {
        return 0.0;
    }
    let reach = if cap == LineCap::Flat { 0.0 } else { width / 2.0 };
    (len * width / wide.max(f32::EPSILON) + reach).clamp(0.0, len)
}

/// Draw the path `segs` (a line's or connector's, from its start to its end) short of its ends:
/// each end by its distance, back against its unit direction (where its arrowhead points). An end
/// moves at most half way to its neighbouring point, so the path keeps its shape, and a curve its
/// direction at the end. The two ends of a single straight segment share its length in proportion
/// to their distances instead, so an end without an arrowhead leaves its share to the other.
fn shorten_ends(segs: &mut [PathSeg], [(start, start_dir), (end, end_dir)]: [(f32, (f32, f32)); 2]) {
    let distance = |by: f32| if by.is_finite() { by.max(0.0) } else { 0.0 };
    let (start, end) = (distance(start), distance(end));
    let share = |by: f32| match segs {
        [PathSeg::Move(..), PathSeg::Line(..)] => by / (start + end).max(f32::EPSILON),
        _ => 0.5,
    };
    let (start_share, end_share) = (share(start), share(end));
    let pull = |(x, y): (f32, f32), toward: Option<(f32, f32)>, by: f32, share: f32, (dx, dy): (f32, f32)| {
        let room = toward.map_or(0.0, |(tx, ty)| (tx - x).hypot(ty - y) * share);
        let by = if room.is_finite() { by.min(room) } else { 0.0 };
        (x - dx * by, y - dy * by)
    };
    // The points next to each end, before either moves.
    let after_first = match segs.get(1) {
        Some(PathSeg::Line(x, y) | PathSeg::Cubic(x, y, ..)) => Some((*x, *y)),
        _ => None,
    };
    let before_last = match segs.len().checked_sub(1).map(|i| segs.split_at(i)) {
        Some((_, [PathSeg::Cubic(_, _, x, y, ..)])) => Some((*x, *y)),
        Some((head, [PathSeg::Line(..)])) => match head.last() {
            Some(PathSeg::Move(x, y) | PathSeg::Line(x, y) | PathSeg::Cubic(.., x, y)) => Some((*x, *y)),
            _ => None,
        },
        _ => None,
    };
    if let Some(PathSeg::Move(x, y)) = segs.first_mut() {
        (*x, *y) = pull((*x, *y), after_first, start, start_share, start_dir);
    }
    if let Some(PathSeg::Line(x, y) | PathSeg::Cubic(.., x, y)) = segs.last_mut() {
        (*x, *y) = pull((*x, *y), before_last, end, end_share, end_dir);
    }
}

pub fn seg_path(segs: &[PathSeg]) -> BezPath {
    let mut p = BezPath::new();
    for s in segs {
        match *s {
            PathSeg::Move(x, y) => p.move_to((x as f64, y as f64)),
            PathSeg::Line(x, y) => p.line_to((x as f64, y as f64)),
            PathSeg::Cubic(a, b, c, d, e, f) => p.curve_to((a as f64, b as f64), (c as f64, d as f64), (e as f64, f as f64)),
            PathSeg::Close => p.close_path(),
        }
    }
    p
}

/// One line of a `GraphicItem::Text` in `r`, shaped in its font (the document's body font when
/// unset) and aligned horizontally, centred vertically, at its size times `k`. `None` when there is
/// nothing to draw, or the item's rectangle or size isn't a finite number (a degenerate scale:
/// `r` itself is always finite, as [`Rect::new`] makes it).
pub(crate) fn text_glyphs(doc: &Document, r: Rect, it: &GraphicItem, alpha: f32, k: f32) -> Vec<Draw> {
    let GraphicItem::Text { rect, text, size, color, bold, align, font, .. } = it else { return Vec::new() };
    let size = *size * k;
    if !rect.iter().chain([&size]).all(|v| v.is_finite()) {
        return Vec::new();
    }
    let requested_family = font.as_deref().filter(|f| !f.is_empty()).unwrap_or(&doc.settings.minor_font);
    let family = if crate::para::thai_stand_in(doc, requested_family, (*bold, false), text) {
        std::borrow::Cow::Borrowed(requested_family)
    } else {
        crate::para::font_for_document(doc, requested_family)
    };
    let size = size.clamp(1.0, 400.0);
    let resolved = doc4me_fonts::word::resolve(&family, *bold, false);
    let face = resolved.face.get();
    // TH Sarabun New and its kin, drawn with Sarabun: Thai and Latin letters are scaled apart and
    // every cluster is set on the original font's width, as in a paragraph (`Builder::shape_with`).
    let fit = doc4me_fonts::word::metric_fit(&family, *bold, false);
    let is_thai = |c: char| ('\u{0E00}'..='\u{0E7F}').contains(&c);
    let runs = graphic_text_runs(text, resolved.face, *bold, fit.is_some().then_some(&is_thai as &dyn Fn(char) -> bool));
    // (run text, size, glyphs with x counted from the run's start, width)
    let mut pieces = Vec::new();
    for (run, th, run_face) in runs {
        // The fit is the document font's: letters another face draws keep that face's own widths.
        let fit = fit.filter(|_| run_face.id() == face.id());
        let run_size = size * fit.map_or(1.0, |f| f.scale(th));
        let shaped = doc4me_fonts::shape(run_face.get(), run, &[], |c| c);
        if shaped.is_empty() {
            continue;
        }
        let kk = run_size / run_face.upem.max(1.0) as f32;
        let ranges = glyph_ranges(&shaped, run.len());
        let bounds = doc4me_doc::cluster::cluster_starts(run);
        let (mut glyphs, mut pen, mut gi) = (Vec::with_capacity(shaped.len()), 0.0f32, 0usize);
        for (bi, &gs) in bounds.iter().enumerate() {
            let ge = bounds.get(bi + 1).copied().unwrap_or(run.len());
            let first = glyphs.len();
            let mut adv = 0.0f32;
            while let Some(g) = shaped.get(gi) {
                if g.cluster >= ge {
                    break;
                }
                glyphs.push((g.gid, pen + adv + g.x_offset as f32 * kk, -(g.y_offset as f32) * kk));
                adv += g.x_advance as f32 * kk;
                gi += 1;
            }
            if let Some(f) = fit
                && let Some(w) = run.get(gs..ge).unwrap_or("").chars().map(|c| f.advance(c)).sum::<Option<f32>>()
            {
                let w = w * size;
                let shift = (w - adv) / 2.0;
                for g in glyphs.iter_mut().skip(first) {
                    g.1 += shift;
                }
                adv = w;
            }
            pen += adv;
        }
        // (Glyphs left over, of clusters in right-to-left order, would lose their characters.)
        let ranges = if ranges.len() == glyphs.len() { ranges } else { Vec::new() };
        pieces.push((run, run_size, glyphs, pen, run_face, ranges));
    }
    if pieces.is_empty() {
        return Vec::new();
    }
    let width: f32 = pieces.iter().map(|p| p.3).sum();
    let half_line = match fit {
        Some(f) => {
            let (a, d) = f.line();
            (a - d) as f32 * size / 2.0
        }
        None => {
            let (ascent, descent) = doc4me_fonts::word::line_metrics(face);
            (ascent - descent) as f32 * (size / face.upem.max(1.0) as f32) / 2.0
        }
    };
    let baseline = r.y + r.h / 2.0 + half_line;
    let mut pen = match align {
        TextAlign::Left => r.x,
        TextAlign::Center => r.x + (r.w - width) / 2.0,
        TextAlign::Right => r.x + r.w - width,
    };
    let mut out = Vec::with_capacity(pieces.len());
    for (run, run_size, glyphs, w, run_face, ranges) in pieces {
        // A fallback face is emboldened when it has no bold of its own, as in body text.
        let synth_bold = if run_face.id() == face.id() { resolved.synth_bold } else { *bold && run_face.weight < 600.0 };
        out.push(Draw::Glyphs {
            face: run_face,
            size: run_size,
            glyphs: glyphs.into_iter().map(|(gid, x, y)| (gid, pen + x, baseline + y)).collect(),
            color: *color,
            alpha,
            synth_bold,
            synth_italic: false,
            text: run.to_string(),
            link: None,
            ranges,
            preserve_words: false,
            x_scale: 1.0,
            text_bg: None,
        });
        pen += w;
    }
    out
}

/// `text` cut into the runs a chart or diagram label is drawn in, each with the face that draws it
/// and whether it is of the letters `split` tells apart (Thai, for a font fitted to another one's
/// widths): `primary` where it has the characters, else a fallback face, as in body text, so that
/// a Thai or Chinese label in a Latin font shows its letters and not boxes. A run `primary` lacks
/// takes one face covering all of it when there is one, else each character its own. A letter and
/// its marks are drawn in one face, and spaces stay with the text before them.
fn graphic_text_runs<'a>(text: &'a str, primary: FaceRef, bold: bool, split: Option<&dyn Fn(char) -> bool>) -> Vec<(&'a str, bool, FaceRef)> {
    // Characters that show nothing need no glyph: joiners, variation selectors, soft hyphens.
    let shows = |c: char| !(c.is_whitespace() || matches!(c, '\u{AD}' | '\u{200B}'..='\u{200F}' | '\u{2060}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}'));
    let starts = doc4me_doc::cluster::cluster_starts(text);
    // (start, end, told apart by `split`, drawn by `primary`)
    let mut spans: Vec<(usize, usize, bool, bool)> = Vec::new();
    for (k, &i) in starts.iter().enumerate() {
        let end = starts.get(k + 1).copied().unwrap_or(text.len());
        let Some(s) = text.get(i..end) else { continue };
        let th = split.is_some_and(|f| s.chars().next().is_some_and(f));
        let own = s.chars().filter(|c| shows(*c)).all(|c| primary.covers(c));
        match spans.last_mut() {
            Some(last) if last.2 == th && (last.3 == own || !s.chars().any(shows)) => last.1 = end,
            _ => spans.push((i, end, th, own)),
        }
    }
    let db = doc4me_fonts::FontDb::global();
    let mut out: Vec<(&str, bool, FaceRef)> = Vec::with_capacity(spans.len());
    for (start, end, th, own) in spans {
        let Some(s) = text.get(start..end) else { continue };
        if own {
            out.push((s, th, primary));
            continue;
        }
        let covering = |s: &str| {
            let chars: Vec<char> = s.chars().filter(|c| shows(*c)).collect();
            db.fallback_for_run(&chars, primary.id(), bold, false).map(|f| FaceRef::of(&f))
        };
        if let Some(f) = covering(s) {
            out.push((s, th, f));
            continue;
        }
        let mut run: Option<(FaceRef, usize)> = None;
        let starts = doc4me_doc::cluster::cluster_starts(s);
        for (k, &i) in starts.iter().enumerate() {
            let Some(cl) = s.get(i..starts.get(k + 1).copied().unwrap_or(s.len())) else { continue };
            if run.is_some() && !cl.chars().any(shows) {
                continue;
            }
            // A face with the whole cluster, else one with its first character.
            let first = || cl.chars().next().and_then(|c| db.fallback_styled(c, primary.id(), bold, false)).map(|f| FaceRef::of(&f));
            let f = covering(cl).or_else(first).unwrap_or(primary);
            match run {
                Some((cur, _)) if cur.id() == f.id() => {}
                Some((cur, from)) => {
                    out.extend(s.get(from..i).map(|t| (t, th, cur)));
                    run = Some((f, i));
                }
                None => run = Some((f, i)),
            }
        }
        if let Some((cur, from)) = run {
            out.extend(s.get(from..).map(|t| (t, th, cur)));
        }
    }
    out
}

/// The characters each of `shaped`'s glyphs stands for, in a run `len` bytes long: from its
/// cluster to the next one in the text, whichever way the run goes.
fn glyph_ranges(shaped: &[doc4me_fonts::ShapedGlyph], len: usize) -> Vec<std::ops::Range<usize>> {
    let mut starts: Vec<usize> = shaped.iter().map(|g| g.cluster).collect();
    starts.sort_unstable();
    starts.dedup();
    let end = |c: usize| starts.get(starts.partition_point(|s| *s <= c)).copied().unwrap_or(len);
    shaped.iter().map(|g| g.cluster.min(len)..end(g.cluster).min(len)).collect()
}

/// The revision authors in order of first appearance (for their colours): `author`'s place.
fn author_index(doc: &Document, author: &str) -> u32 {
    author_rank(doc.revisions.iter().map(|r| r.author.as_str()), author)
}

/// Authors ranked by first appearance, remembered for the list they were ranked from. Ranking
/// the whole list again for every tracked run, paragraph mark or comment drawn was quadratic in
/// the revisions or comments (WordCraft #3706, finding 30). The list is recognised by its length
/// and the addresses of its first and last authors' text, which change whenever the list does.
pub(crate) fn author_rank<'a>(authors: impl ExactSizeIterator<Item = &'a str> + Clone, author: &str) -> u32 {
    type Key = (usize, usize, usize);
    thread_local! {
        static RANKS: std::cell::RefCell<(Option<Key>, std::collections::HashMap<String, u32>)> = Default::default();
    }
    let len = authors.len();
    let first = authors.clone().next().map_or(0, |a| a.as_ptr() as usize);
    let last = authors.clone().last().map_or(0, |a| a.as_ptr() as usize);
    let key = (len, first, last);
    RANKS.with(|cell| {
        let mut cell = cell.borrow_mut();
        if cell.0 != Some(key) {
            let mut order = std::collections::HashMap::new();
            for a in authors {
                let n = order.len() as u32;
                order.entry(a.to_string()).or_insert(n);
            }
            *cell = (Some(key), order);
        }
        cell.1.get(author).copied().unwrap_or(0)
    })
}

/// Automatic colour is black, or white on a dark background.
pub fn text_color(c: &TextColor, background: Option<Rgb>) -> Rgb {
    match c {
        TextColor::Rgb(r) => *r,
        TextColor::Auto => {
            if background.is_some_and(|b| b.luma() < 100.0) {
                Rgb::WHITE
            } else {
                Rgb::BLACK
            }
        }
    }
}

/// [`text_color`], with `auto` for automatic text where the box it is in sets one.
fn auto_text_color(auto: Option<Rgb>, c: &TextColor, background: Option<Rgb>) -> Rgb {
    match (c, auto) {
        (TextColor::Auto, Some(rgb)) => rgb,
        _ => text_color(c, background),
    }
}

/// `items` turned by `spin` about the centre of `rect` (as they are, unturned).
fn spun(spin: Spin, rect: Rect, items: Vec<Draw>, out: &mut Vec<Draw>) {
    if spin.is_identity() {
        out.extend(items);
    } else {
        out.push(Draw::Rotated { cx: rect.x + rect.w / 2.0, cy: rect.y + rect.h / 2.0, spin, items });
    }
}

/// A picture, shape or group drawn in `rect` (its unturned frame), turned by its own spin about
/// the rect's centre; a group's members are turned inside it. `outer` is the spin it is already
/// drawn inside (its group's). Nothing for anything else.
#[allow(clippy::too_many_arguments)]
fn object_draws(
    doc: &Document,
    o: &InlineObject,
    rect: Rect,
    outer: Spin,
    alpha: f32,
    opts: &DisplayOptions,
    link: Option<&String>,
    out: &mut Vec<Draw>,
) {
    let own = o.frame().map(|(_, _, f)| f.spin()).unwrap_or_default();
    match o {
        InlineObject::Image { media, crop, alt, float, .. } => {
            let alpha = alpha * float.pic_fx.opacity();
            let items = vec![Draw::Image {
                rect,
                media: media.clone(),
                crop: *crop,
                alpha,
                fx: float.pic_fx,
                alt: alt.clone(),
                decorative: o.is_decorative(),
                link: link.cloned(),
            }];
            spun(own, rect, items, out)
        }
        InlineObject::Shape { kind, fill, stroke, stroke_width, effects, freeform, extra, .. } => {
            let effects = effects_in(*effects, own.within(outer));
            let mut items = Vec::new();
            shape_draws(rect, *kind, *fill, *stroke, *stroke_width, effects, freeform.as_deref(), extra, opts, &mut items);
            spun(own, rect, items, out)
        }
        InlineObject::Group { .. } => {
            let mut members = Vec::new();
            for ([x, y, w, h], c) in o.group_rects(rect.x, rect.y, rect.w, rect.h) {
                if c.is_hidden() {
                    continue;
                }
                object_draws(doc, c, Rect::new(x, y, w, h), own.within(outer), alpha, opts, None, &mut members);
            }
            match o.canvas_style() {
                // A Drawing Canvas: its background and outline, then its members clipped to its
                // frame, all inside its turn.
                Some(c) => spun(own, rect, vec![canvas_background(rect, c), Draw::Clip { rect, items: members }], out),
                None => spun(own, rect, members, out),
            }
        }
        // Native ink in a group or canvas, as its fallback picture.
        InlineObject::Graphic { graphic, .. } => spun(own, rect, graphic_draws(doc, graphic, rect, alpha), out),
        _ => {}
    }
}

/// A shape's `effects` as drawn turned by `spin` (all the turns it is drawn inside): glows and
/// soft edges turn with the shape, and so does a shadow's offset when it rotates with the shape
/// (`rotWithShape`); one that doesn't keeps its direction on the page, so its angle is turned back.
pub(crate) fn effects_in(effects: doc4me_doc::effects::ShapeEffects, spin: Spin) -> doc4me_doc::effects::ShapeEffects {
    let mut e = effects;
    if let Some(s) = e.shadow.as_mut().filter(|s| !s.rot_with_shape && !spin.is_identity()) {
        let a = s.angle.to_radians();
        let (dx, dy) = spin.unapply(0.0, 0.0, a.cos(), a.sin());
        s.angle = doc4me_geom::normalize_degrees(dy.atan2(dx).to_degrees());
    }
    e
}

/// How far apart a tab leader's characters stand, as in Word: the character's advance (`units` of
/// the font's `upem`) at the font size in whole 600 dpi pixels, rounded to a whole pixel. (WordCraft
/// measured it: a Tahoma dot at 22 pt, 55.4 pixels wide at 183 to the em, stands every 6.6 pt, a
/// TH SarabunPSK one at 16 pt every 2.64 pt rather than 2.59.) At least 1 pt.
pub(crate) fn leader_pitch(units: f32, upem: f32, size: f32) -> f32 {
    const PX: f32 = 600.0 / 72.0;
    let em = (size * PX).round();
    ((units * em / upem.max(1.0)).round() / PX).max(1.0)
}

/// Where a tab leader's characters go between the text before the tab (`left`, on the page) and
/// the text after it (`right`): at whole steps of `pitch` from the page's edge, so those of lines
/// below each other line up, from the first after `left` to the last that ends before `right`.
/// (Each worked out from its step: adding `pitch` up along a long leader would lose the last.)
pub(crate) fn leader_xs(left: f32, right: f32, pitch: f32) -> Vec<f32> {
    const SLACK: f32 = 0.001;
    if !(left.is_finite() && right.is_finite() && pitch.is_finite() && pitch > 0.0) {
        return Vec::new();
    }
    let first = (left / pitch - SLACK).ceil() as i64;
    (first..first.saturating_add(2000)).map(|k| k as f32 * pitch).take_while(|x| x + pitch <= right + SLACK).collect()
}

/// Where inline object `obj` is drawn, given its cluster's box (`adv` × `obj_h` standing on
/// `base` at `cx`, see [`crate::para::Cluster::object_base`]): inside the room kept for its effects.
/// A rotated one's unrotated frame, centred in that room.
pub(crate) fn inline_rect(obj: Option<&InlineObject>, cx: f32, base: f32, adv: f32, obj_h: f32, line: f32, modern: bool) -> Rect {
    // The line's box less the effect extent, which holds a rotated object's overhang as Word's
    // does: the object's own (unrotated) frame, which is drawn turned about its centre.
    let frame = obj.and_then(InlineObject::frame);
    let [l, t, r, b] = frame.map_or([0.0; 4], |(_, _, float)| float.effect_extent());
    let room = Rect::new(cx + l, base - obj_h + t, (adv - l - r).max(0.0), (obj_h - t - b).max(0.0));
    // A horizontal rule is as wide as its share of the paragraph, whatever narrows its line, and
    // is placed by its alignment in what the line has left (`line`): beside a floating object or
    // a first-line indent it runs past the margin, as in Word (see `ParaLayout::rule_room`).
    if let Some(InlineObject::Shape { w, extra, .. }) = obj
        && let Some(hr) = extra.hr
    {
        let rw = hr.width(room.w, *w);
        return Rect::new(hr.left(room.x, line, rw), room.y, rw, room.h);
    }
    // A turned object whose file keeps no room for the turn: the line may have kept the frame with
    // its width and height exchanged (`Float::bare_pad`). The frame itself, centred in that room.
    if let Some((w, h, float)) = frame {
        let (px, py) = float.bare_pad(w, h, modern);
        if (px, py) != (0.0, 0.0) {
            let (w, h) = (doc4me_geom::finite(w).clamp(1.0, 4000.0), doc4me_geom::finite(h).clamp(1.0, 4000.0));
            // The line's box is that room, perhaps scaled down to fit the line.
            let k = room.w / h;
            let (fw, fh) = (w * k, h * k);
            return Rect::new(room.x + (room.w - fw) / 2.0, room.y + (room.h - fh) / 2.0, fw, fh);
        }
    }
    room
}

/// A Drawing Canvas's background and outline over its frame `rect`.
fn canvas_background(rect: Rect, c: &doc4me_doc::para::CanvasStyle) -> Draw {
    Draw::Shape {
        rect,
        kind: ShapeKind::Rectangle,
        fill: c.fill,
        stroke: c.stroke,
        stroke_width: c.stroke_width,
        corner: None,
        effects: Default::default(),
        look: ShapeLook::default(),
    }
}

/// The characters that stand upright in top-to-bottom text, as sorted, disjoint, inclusive ranges
/// of code points: those whose Unicode vertical orientation (UAX #50, `VerticalOrientation.txt` of
/// Unicode 18.0.0) is `U`, upright, or `Tu`, a vertical form where the font has one and otherwise
/// upright (no vertical forms are substituted here, so they stand as they are). `R` and `Tr`
/// characters (Latin, digits, arrows, brackets, dashes, the prolonged sound mark) turn with the line.
/// Two groups the property marks `U` are left out and turn with the line:
/// - the Latin-1 signs § © ® ± ¼ ½ ¾ × ÷: in mixed text they are usually set in the Latin font,
///   where upright they look small and out of place among the turned letters around them;
/// - private use (U+E000–F8FF and planes 15 and 16): a document's private-use characters are
///   mostly symbol-font codes (U+F020–F0FF), whose glyphs differ from one font to the next.
const UPRIGHT: [(u32, u32); 93] = [
    (0x02EA, 0x02EB),   // Spacing Modifier Letters
    (0x1100, 0x11FF),   // Hangul Jamo
    (0x1401, 0x167F),   // Unified Canadian Aboriginal Syllabics
    (0x18B0, 0x18FF),   // Unified Canadian Aboriginal Syllabics Extended
    (0x2016, 0x2016),   // General Punctuation
    (0x2020, 0x2021),   // General Punctuation
    (0x2030, 0x2031),   // General Punctuation
    (0x203B, 0x203C),   // General Punctuation
    (0x2042, 0x2042),   // General Punctuation
    (0x2047, 0x2049),   // General Punctuation
    (0x2051, 0x2051),   // General Punctuation
    (0x2065, 0x2065),   // General Punctuation
    (0x20DD, 0x20E0),   // Combining Diacritical Marks for Symbols
    (0x20E2, 0x20E4),   // Combining Diacritical Marks for Symbols
    (0x2100, 0x2101),   // Letterlike Symbols
    (0x2103, 0x2109),   // Letterlike Symbols
    (0x210F, 0x210F),   // Letterlike Symbols
    (0x2113, 0x2114),   // Letterlike Symbols
    (0x2116, 0x2117),   // Letterlike Symbols
    (0x211E, 0x2123),   // Letterlike Symbols
    (0x2125, 0x2125),   // Letterlike Symbols
    (0x2127, 0x2127),   // Letterlike Symbols
    (0x2129, 0x2129),   // Letterlike Symbols
    (0x212E, 0x212E),   // Letterlike Symbols
    (0x2135, 0x213F),   // Letterlike Symbols
    (0x2145, 0x214A),   // Letterlike Symbols
    (0x214C, 0x214D),   // Letterlike Symbols
    (0x214F, 0x2189),   // Letterlike Symbols to Number Forms
    (0x218C, 0x218F),   // Number Forms
    (0x221E, 0x221E),   // Mathematical Operators
    (0x2234, 0x2235),   // Mathematical Operators
    (0x2300, 0x2307),   // Miscellaneous Technical
    (0x230C, 0x231F),   // Miscellaneous Technical
    (0x2324, 0x2328),   // Miscellaneous Technical
    (0x232B, 0x232B),   // Miscellaneous Technical
    (0x237D, 0x239A),   // Miscellaneous Technical
    (0x23BE, 0x23CD),   // Miscellaneous Technical
    (0x23CF, 0x23CF),   // Miscellaneous Technical
    (0x23D1, 0x23DB),   // Miscellaneous Technical
    (0x23E2, 0x2422),   // Miscellaneous Technical to Control Pictures
    (0x2424, 0x24FF),   // Control Pictures to Enclosed Alphanumerics
    (0x25A0, 0x2619),   // Geometric Shapes to Miscellaneous Symbols
    (0x2620, 0x2767),   // Miscellaneous Symbols to Dingbats
    (0x2776, 0x2793),   // Dingbats
    (0x2B12, 0x2B2F),   // Miscellaneous Symbols and Arrows
    (0x2B50, 0x2B59),   // Miscellaneous Symbols and Arrows
    (0x2B97, 0x2B97),   // Miscellaneous Symbols and Arrows
    (0x2BB8, 0x2BD1),   // Miscellaneous Symbols and Arrows
    (0x2BD3, 0x2BEB),   // Miscellaneous Symbols and Arrows
    (0x2BF0, 0x2BFF),   // Miscellaneous Symbols and Arrows
    (0x2E50, 0x2E51),   // Supplemental Punctuation
    (0x2E80, 0x3007),   // CJK Radicals Supplement to CJK Symbols and Punctuation
    (0x3012, 0x3013),   // CJK Symbols and Punctuation
    (0x3020, 0x302F),   // CJK Symbols and Punctuation
    (0x3031, 0x309F),   // CJK Symbols and Punctuation to Hiragana
    (0x30A1, 0x30FB),   // Katakana
    (0x30FD, 0xA4CF),   // Katakana to Yi Radicals
    (0xA960, 0xA97F),   // Hangul Jamo Extended-A
    (0xAC00, 0xD7FF),   // Hangul Syllables to Hangul Jamo Extended-B
    (0xF900, 0xFAFF),   // CJK Compatibility Ideographs
    (0xFE10, 0xFE1F),   // Vertical Forms
    (0xFE30, 0xFE48),   // CJK Compatibility Forms
    (0xFE50, 0xFE57),   // Small Form Variants
    (0xFE5F, 0xFE62),   // Small Form Variants
    (0xFE67, 0xFE6F),   // Small Form Variants
    (0xFF01, 0xFF07),   // Halfwidth and Fullwidth Forms
    (0xFF0A, 0xFF0C),   // Halfwidth and Fullwidth Forms
    (0xFF0E, 0xFF19),   // Halfwidth and Fullwidth Forms
    (0xFF1F, 0xFF3A),   // Halfwidth and Fullwidth Forms
    (0xFF3C, 0xFF3C),   // Halfwidth and Fullwidth Forms
    (0xFF3E, 0xFF3E),   // Halfwidth and Fullwidth Forms
    (0xFF40, 0xFF5A),   // Halfwidth and Fullwidth Forms
    (0xFFE0, 0xFFE2),   // Halfwidth and Fullwidth Forms
    (0xFFE4, 0xFFE7),   // Halfwidth and Fullwidth Forms
    (0xFFF0, 0xFFF8),   // Specials
    (0xFFFC, 0xFFFD),   // Specials
    (0x10980, 0x1099F), // Meroitic Hieroglyphs
    (0x11580, 0x115FF), // Siddham
    (0x11A00, 0x11ABF), // Zanabazar Square to Unified Canadian Aboriginal Syllabics Extended-A
    (0x13000, 0x1467F), // Egyptian Hieroglyphs to Anatolian Hieroglyphs
    (0x16FE0, 0x191DF), // Ideographic Symbols and Punctuation to Jurchen Radicals
    (0x1AFF0, 0x1B2FF), // Kana Extended-B to Nushu
    (0x1CEC0, 0x1CEDC), // Miscellaneous Symbols Supplement
    (0x1CEE0, 0x1CEF0), // Miscellaneous Symbols Supplement
    (0x1CEFE, 0x1CFCF), // Miscellaneous Symbols Supplement to Znamenny Musical Notation
    (0x1D000, 0x1D1FF), // Byzantine Musical Symbols to Musical Symbols
    (0x1D250, 0x1D281), // Musical Symbols Supplement
    (0x1D2E0, 0x1D37F), // Mayan Numerals to Counting Rod Numerals
    (0x1D800, 0x1DAAF), // Sutton SignWriting
    (0x1F000, 0x1F7FF), // Mahjong Tiles to Geometric Shapes Extended
    (0x1F900, 0x1FAFF), // Supplemental Symbols and Pictographs to Symbols and Pictographs Extended-A
    (0x20000, 0x2FFFD), // Supplementary Ideographic Plane
    (0x30000, 0x3FFFD), // Tertiary Ideographic Plane
];

/// Whether `c` stands upright in top-to-bottom East Asian text (`tbRl`) rather than turning with
/// the line: ideographs, kana, Hangul, full-width letters and digits, the ideographic comma and
/// full stop, and symbols such as ▲ ★ ※ ① Ⅳ ℃ (the table `UPRIGHT`).
pub fn upright_in_vertical(c: char) -> bool {
    let c = u32::from(c);
    let i = UPRIGHT.partition_point(|&(_, last)| last < c);
    UPRIGHT.get(i).is_some_and(|&(first, _)| first <= c)
}

/// Top-to-bottom text drawn turned 90° clockwise, with its East Asian characters turned back
/// upright, each about the centre of its em square (`tbRl`: ideographs stand, Latin lies).
/// Glyph runs are split where uprightness changes, so the text keeps its order.
fn upright_east_asian(items: Vec<Draw>) -> Vec<Draw> {
    let mut out = Vec::with_capacity(items.len());
    for d in items {
        let Draw::Glyphs { face, size, glyphs, color, alpha, synth_bold, synth_italic, text, link, ranges, preserve_words, x_scale, text_bg } = d
        else {
            out.push(d);
            continue;
        };
        let up = |k: usize| ranges.get(k).and_then(|r| text.get(r.clone())).and_then(|t| t.chars().next()).is_some_and(upright_in_vertical);
        if ranges.len() != glyphs.len() || !(0..glyphs.len()).any(up) {
            out.push(Draw::Glyphs {
                face,
                size,
                glyphs,
                color,
                alpha,
                synth_bold,
                synth_italic,
                text,
                link,
                ranges,
                preserve_words,
                x_scale,
                text_bg,
            });
            continue;
        }
        let piece = |k0: usize, k1: usize| -> Draw {
            let gs = glyphs.get(k0..k1).unwrap_or(&[]).to_vec();
            let rs = ranges.get(k0..k1).unwrap_or(&[]);
            let (b0, b1) = (rs.iter().map(|r| r.start).min().unwrap_or(0), rs.iter().map(|r| r.end).max().unwrap_or(0));
            let t = text.get(b0..b1).unwrap_or("").to_string();
            let rs = rs.iter().map(|r| r.start.saturating_sub(b0)..r.end.saturating_sub(b0)).collect();
            Draw::Glyphs {
                face,
                size,
                glyphs: gs,
                color,
                alpha,
                synth_bold,
                synth_italic,
                text: t,
                link: link.clone(),
                ranges: rs,
                preserve_words,
                x_scale,
                text_bg: None,
            }
        };
        let mut k0 = 0;
        while k0 < glyphs.len() {
            let u = up(k0);
            let k1 = (k0 + 1..glyphs.len()).find(|&k| up(k) != u).unwrap_or(glyphs.len());
            if !u {
                out.push(piece(k0, k1));
            } else {
                for k in k0..k1 {
                    let Some(&(gid, gx, base)) = glyphs.get(k) else { continue };
                    let fits = |a: &f32| *a > 0.0 && *a < size * 2.0;
                    // The glyph's own advance: a proportional font's comma or full stop is
                    // narrower than an em.
                    let own = || Some(face.advance(gid) as f32 * size / face.upem.max(1.0) as f32 * x_scale).filter(fits);
                    // The em square: one em along the line (the advance to the next glyph when
                    // known), from about 0.88 em above the baseline to 0.12 em below it.
                    let adv = glyphs.get(k + 1).map(|g| g.1 - gx).filter(fits).or_else(own).unwrap_or(size);
                    let (cx, cy) = (gx + adv / 2.0, base - size * 0.38);
                    let mut g = piece(k, k + 1);
                    // The ideographic comma and full stop sit in the upper right of their square in
                    // vertical text (lower left in horizontal): moved there before standing up.
                    if let Draw::Glyphs { text, glyphs, .. } = &mut g
                        && matches!(text.chars().next(), Some('\u{3001}' | '\u{3002}' | '\u{FF0C}' | '\u{FF0E}'))
                    {
                        // Half its advance and 0.05 em: a narrow one stays inside its own square.
                        let shift = size * 0.05 + own().unwrap_or(size) / 2.0;
                        for (_, x, y) in glyphs.iter_mut() {
                            *x += shift;
                            *y -= shift;
                        }
                    }
                    out.push(Draw::Rotated { cx, cy, spin: Spin::new(-90.0, false, false), items: vec![g] });
                }
            }
            k0 = k1;
        }
    }
    out
}
