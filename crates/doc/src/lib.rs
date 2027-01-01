//! Doc4Me document model.
//!
//! A [`Document`] holds the main story (`body`) and secondary stories (`parts`: headers,
//! footers, notes, comments, text boxes). A story is a list of [`Block`]s: paragraphs and tables;
//! table cells hold block lists of their own. Blocks are `Arc`-shared, so cloning a document is
//! cheap (undo snapshots, handing a frozen copy to the renderer) and edits copy only what they
//! touch (`Arc::make_mut`).
//!
//! Positions ([`Pos`]) name a story, a [`Path`] to a paragraph and a byte offset in it. Paths
//! compare in document order.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod adopt;
pub mod bidi;
mod byte_store;
pub mod cfb_guard;
pub mod chart;
mod cjk_numbers;
mod clipboard;
pub mod cluster;
pub mod collate;
mod comment_copy;
mod compare_flags;
pub mod connector;
pub mod control;
pub mod edit;
pub mod effects;
pub mod encoding;
pub mod eq;
pub mod fields;
pub mod fill;
pub mod font_kind;
pub mod form;
pub mod freeform;
pub mod graphic;
pub mod kept;
pub mod link;
pub mod locale_number;
pub mod math;
pub mod math_edit;
pub mod math_latex;
pub mod math_linear;
pub mod math_symbols;
pub mod numbering;
pub mod para;
pub mod picfx;
pub mod preset;
pub mod props;
pub mod resolve;
pub mod section;
pub mod shrink;
pub mod smart_art;
pub mod styles;
pub mod symbol_fonts;
pub mod table;
pub mod table_part;
mod thai_words;
pub mod video;
pub mod wordart;
pub mod wrap;
pub mod zip_guard;

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

pub use compare_flags::CompareHfFlags;
pub use control::{ContentControl, ControlKind, ControlLock, ControlRange, ControlWrap};
pub use fields::FieldRange;
pub use numbering::{ListKind, Numbering};
pub use para::{InlineObject, Paragraph, Run};
pub use props::{Align, CharProps, ParaProps, Rgb, TextColor};
pub use section::SectionProps;
pub use styles::{Style, StyleKind, StyleSheet};
pub use table::{Cell, Row, Table};

#[derive(Debug, thiserror::Error, Clone, PartialEq)]
pub enum DocError {
    #[error("offset {0} is not a character boundary in the paragraph")]
    BadOffset(usize),
    #[error("no paragraph at {0}")]
    BadPath(String),
    #[error("no story {0:?}")]
    BadStory(StoryRef),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, DocError>;

/// A block in a story. (Blocks are always behind an `Arc`, so the size difference is fine.)
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Block {
    Para(Paragraph),
    Table(Table),
}

impl Block {
    pub fn as_para(&self) -> Option<&Paragraph> {
        match self {
            Block::Para(p) => Some(p),
            Block::Table(_) => None,
        }
    }
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Block::Table(t) => Some(t),
            Block::Para(_) => None,
        }
    }
}

pub type Blocks = Vec<Arc<Block>>;

/// Text boxes inside text boxes count (and show) this many levels deep.
pub const MAX_TEXT_BOX_DEPTH: usize = 4;

/// Bounds the work of expanding text boxes inside text boxes (layout, walks, saving), whatever a
/// document says: a box isn't expanded inside itself, nesting stops at [`MAX_TEXT_BOX_DEPTH`], and
/// an outermost box expands at most [`BoxBudget::MAX_NESTED`] boxes inside it. (A box whose
/// shapes all show that same box, or chains of boxes each showing the next many times, would
/// otherwise grow exponentially.) Outermost boxes aren't capped: their number is the document's
/// (or its pages', for headers), so the work stays linear and no box is left blank for budget.
#[derive(Debug, Default)]
pub struct BoxBudget {
    open: Vec<u32>,
    nested: usize,
    total: usize,
}

impl BoxBudget {
    /// Boxes expanded inside one outermost box.
    pub const MAX_NESTED: usize = 64;

    /// Start expanding text box story `id`; false if it mustn't be (pair a true with `leave`).
    pub fn enter(&mut self, id: u32) -> bool {
        if self.open.contains(&id) || self.open.len() >= MAX_TEXT_BOX_DEPTH {
            return false;
        }
        if self.open.is_empty() {
            self.nested = 0;
        } else if self.nested >= Self::MAX_NESTED {
            return false;
        } else {
            self.nested += 1;
        }
        self.total += 1;
        self.open.push(id);
        true
    }

    /// Done expanding the box last entered.
    pub fn leave(&mut self) {
        self.open.pop();
    }

    /// Whether a text box is being expanded now.
    pub fn inside(&self) -> bool {
        !self.open.is_empty()
    }

    /// Boxes expanded so far.
    pub fn total(&self) -> usize {
        self.total
    }
}

pub fn para_block(p: Paragraph) -> Arc<Block> {
    Arc::new(Block::Para(p))
}

/// Which story a position is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum StoryRef {
    #[default]
    Body,
    Part(u32),
}

/// Path to a paragraph: `[block]` in a story, `[block, row, cell, block]` inside a table cell,
/// three more indexes per nesting level. Lexicographic order = document order.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub struct Path(pub Vec<u32>);

impl Path {
    pub fn top(i: usize) -> Path {
        Path(vec![i as u32])
    }
    /// The block index within its container.
    pub fn last(&self) -> usize {
        self.0.last().copied().unwrap_or(0) as usize
    }
    pub fn with_last(&self, i: usize) -> Path {
        let mut p = self.clone();
        if let Some(l) = p.0.last_mut() {
            *l = i as u32;
        }
        p
    }
    /// The container prefix (everything but the last index).
    pub fn parent(&self) -> &[u32] {
        self.0.split_last().map(|(_, r)| r).unwrap_or(&[])
    }
    /// Nesting depth (0 = top-level story block).
    pub fn depth(&self) -> usize {
        self.0.len().saturating_sub(1) / 3
    }
    /// The enclosing table cell (table block path, row, cell) if any.
    pub fn cell(&self) -> Option<(Path, usize, usize)> {
        if self.0.len() < 4 {
            return None;
        }
        let n = self.0.len();
        let t = Path(self.0.get(..n - 3)?.to_vec());
        Some((t, *self.0.get(n - 3)? as usize, *self.0.get(n - 2)? as usize))
    }
}

impl std::fmt::Display for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s: Vec<String> = self.0.iter().map(|i| i.to_string()).collect();
        write!(f, "{}", s.join("/"))
    }
}

/// A position in a document.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, Default)]
pub struct Pos {
    pub story: StoryRef,
    pub path: Path,
    pub off: usize,
}

impl Pos {
    pub fn new(story: StoryRef, path: Path, off: usize) -> Pos {
        Pos { story, path, off }
    }
    pub fn body(block: usize, off: usize) -> Pos {
        Pos { story: StoryRef::Body, path: Path::top(block), off }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum PartKind {
    #[default]
    Header,
    Footer,
    Footnote,
    Endnote,
    Comment,
    TextBox,
}

/// A document's own separators and continuation notice for its footnotes or its endnotes
/// (ECMA-376 §17.11: the `w:footnote`/`w:endnote` entries of type `separator`,
/// `continuationSeparator` and `continuationNotice`). `None` = the default: a short line above
/// the notes, a line across the column above notes continued from the page before, no notice.
/// The lines themselves are [`InlineObject::note_separator`] objects in the paragraphs.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct NoteSeparators {
    /// Above the notes on a page.
    pub separator: Option<Blocks>,
    /// Above the rest of a note continued from the page before.
    pub continuation_separator: Option<Blocks>,
    /// Below the part of a note that continues on the next page.
    pub continuation_notice: Option<Blocks>,
}

impl NoteSeparators {
    /// No separator of the document's own: the defaults apply.
    pub fn is_empty(&self) -> bool {
        self.separator.is_none() && self.continuation_separator.is_none() && self.continuation_notice.is_none()
    }
}

/// How deep [`Document::para_paths`] goes into tables nested in cells.
pub(crate) const PARA_WALK_DEPTH: usize = 16;

/// An id none of `used` has, at least `first`: one past the largest, or, when a file already uses
/// `u32::MAX`, the lowest free one.
pub fn free_id(used: impl IntoIterator<Item = u32>, first: u32) -> u32 {
    let used: std::collections::BTreeSet<u32> = used.into_iter().collect();
    match used.last() {
        None => first,
        // At most `used.len()` candidates are taken, so one of the next ones is free.
        Some(max) => max.checked_add(1).map_or_else(|| (first..).find(|id| !used.contains(id)).unwrap_or(first), |id| id.max(first)),
    }
}

/// A secondary story.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct Part {
    pub kind: PartKind,
    pub blocks: Blocks,
    /// A text box's text direction, alignment and link (unused by other parts).
    #[serde(default, skip_serializing_if = "TextBody::is_default")]
    pub body: TextBody,
}

/// How a text box shows its text (Shape Format › Text): which way it runs, where it sits between
/// the box's top and bottom, and the box its overflow continues in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct TextBody {
    /// Grow the shape to accommodate its text (`a:spAutoFit`).
    pub auto_fit: bool,
    pub vert: props::TextVert,
    pub anchor: props::VAlign,
    /// Create Link: the text box (another `TextBox` part, shown by its own shape) the text
    /// continues in when it doesn't fit this one. The linked box shows the rest of this box's
    /// story; its own blocks are unused. See [`Document::text_box_chains`].
    pub next: Option<u32>,
    /// The margins between the box's edge and its text (Shape Format › Text Box › Left, Top,
    /// Right and Bottom margin; `wps:bodyPr` `lIns`, `tIns`, `rIns`, `bIns`), EMU: left, top,
    /// right, bottom. `None`: Word's 0.1" left and right and 0.05" top and bottom.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub insets: Option<[u32; 4]>,
    /// Don't wrap text in the shape (Shape Format › Text Box › Wrap text off; `wps:bodyPr`
    /// `wrap="none"`): each paragraph stays on its lines however wide, running past the box's
    /// right edge (zenodo-163's one-line footer box).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub no_wrap: bool,
    /// What automatic text colour is in the box: its shape style's (`wps:style/a:fontRef`, usually
    /// white on the accent fill). `None`: black or white by what is behind the text, as elsewhere.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auto_color: Option<props::Rgb>,
}

/// Word's text box margins, EMU: left, top, right, bottom (0.1", 0.05", 0.1", 0.05").
pub const DEFAULT_BOX_INSETS: [u32; 4] = [91_440, 45_720, 91_440, 45_720];

/// Widest text box margin kept, EMU (4": wider margins than any box of a page leave no text).
pub const MAX_BOX_INSET: u32 = 3_657_600;

impl TextBody {
    pub fn is_default(&self) -> bool {
        *self == TextBody::default()
    }

    /// The margins between the box's edge and its text, points: left, top, right, bottom.
    pub fn insets_pt(&self) -> [f32; 4] {
        self.insets.unwrap_or(DEFAULT_BOX_INSETS).map(|v| v.min(MAX_BOX_INSET) as f32 / 12_700.0)
    }
}

/// Most boxes one chain of linked text boxes runs through (hostile files).
pub const MAX_LINKED_BOXES: usize = 256;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Comment {
    pub author: String,
    pub initials: String,
    /// ISO 8601, as Word writes `w:date`: the author's local time (Word marks it `Z` all the
    /// same).
    pub date: String,
    /// The same moment in UTC (Word's `w16cex:dateUtc`), when known; empty otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date_utc: String,
    /// Word's stable `w16cid:durableId`, used to associate the comment with its UTC date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub durable_id: Option<String>,
    /// Reply to this comment id.
    pub parent: Option<u32>,
    pub resolved: bool,
    /// `Document::parts` id of the comment text.
    pub part: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum RevisionKind {
    #[default]
    Insert,
    Delete,
    Format,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Revision {
    pub kind: RevisionKind,
    pub author: String,
    /// As Word writes `w:date`: the author's local time (marked `Z` all the same).
    pub date: String,
    /// The same moment in UTC (Word's `w16du:dateUtc`), when known; empty otherwise.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub date_utc: String,
    /// A move (ECMA-376 §17.13.5.21–28): the name linking the source (an `Delete` revision,
    /// `w:moveFrom`) with the destination (an `Insert` revision, `w:moveTo`). `None` = a plain
    /// insertion or deletion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub move_name: Option<String>,
}

impl Revision {
    pub fn new(kind: RevisionKind, author: impl Into<String>, date: impl Into<String>) -> Revision {
        Revision { kind, author: author.into(), date: date.into(), date_utc: String::new(), move_name: None }
    }

    /// The moment the change was made, which changes are grouped by: its UTC time when known,
    /// else `date`. Local times repeat for an hour when daylight saving time ends.
    pub fn instant(&self) -> &str {
        if self.date_utc.is_empty() { &self.date } else { &self.date_utc }
    }
}

impl Document {
    /// The move name of revision `idx`, when it is one end of a move.
    pub fn move_name(&self, idx: Option<u32>) -> Option<&str> {
        idx.and_then(|i| self.revisions.get(i as usize)).and_then(|r| r.move_name.as_deref())
    }
}

/// A bibliography source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Source {
    /// Unique tag cited by CITATION fields.
    pub tag: String,
    /// book, bookSection, article (journal), periodical, conference, report, website, film, other
    pub kind: String,
    /// "Last, First; Last, First"
    pub author: String,
    /// A corporate author ("World Health Organization"): written as it is, never split into
    /// names, and in place of `author` when set (`b:Corporate`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub corporate: String,
    pub title: String,
    pub year: String,
    pub publisher: String,
    pub city: String,
    pub journal: String,
    pub volume: String,
    pub pages: String,
    pub url: String,
    /// More bibliography fields (Create Source › Show All Bibliography Fields).
    pub editor: String,
    /// A translated work's translators, written like `author` (`b:Translator`).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub translator: String,
    pub edition: String,
    pub issue: String,
    pub month: String,
    pub day: String,
    /// Date accessed (websites).
    pub accessed: String,
    pub doi: String,
}

/// A custom document property (File › Info › Properties › Custom). Citation managers keep
/// their per-document preferences here (Zotero: `ZOTERO_PREF_1`, `ZOTERO_PREF_2`…).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CustomProp {
    pub name: String,
    /// OOXML variant type: `lpwstr`, `i4`, `r8`, `bool`, `filetime`…, or `raw` when `value` is
    /// the property's XML content kept verbatim (vectors, blobs).
    pub kind: String,
    pub value: String,
    /// The bookmark this property is linked to (`linkTarget`), kept without evaluating it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link_target: Option<String>,
}

/// Document properties (File › Info).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CoreProps {
    pub title: String,
    pub subject: String,
    pub creator: String,
    pub keywords: String,
    pub description: String,
    pub category: String,
    pub last_modified_by: String,
    pub created: String,
    pub modified: String,
    pub revision: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Fonts the file's font table classes as roman (serif): one that isn't installed, has no
    /// alternate and isn't known by name is drawn in a serif face, as in Word.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub roman_fonts: Vec<String>,
    /// Fonts the font table classes as modern (fixed pitch), but not the East Asian ones: one that
    /// isn't installed, and whose alternate isn't either, is drawn in a serif face, as in Word.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub modern_fonts: Vec<String>,
    pub track_changes: bool,
    /// Record a tracked cut and paste as a move (off: `w:doNotTrackMoves`).
    pub track_moves: bool,
    /// Remove personal names from annotations and document properties when saving (`w:removePersonalInformation`).
    pub remove_personal_info: bool,
    /// Remove dates and times from annotations when saving (`w:removeDateAndTime`).
    pub remove_date_time: bool,
    /// Embed fonts used by the document when writing a Word file.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub embed_fonts: bool,
    /// Embed only used glyphs where the font licence permits subsetting.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub embed_subset: bool,
    /// Include common installed system fonts as well.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub embed_system_fonts: bool,
    /// The zoom the document was saved at (`w:zoom`), restored when it is opened; `None` for 100%
    /// without a fit mode.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zoom: Option<Zoom>,
    /// Default tab stop interval, points.
    pub default_tab: f32,
    pub even_odd_headers: bool,
    pub mirror_margins: bool,
    /// Page Setup › Multiple pages › Book fold; document pages are half of each landscape sheet.
    pub book_fold: bool,
    /// Sheets per booklet, with zero meaning all sheets in one booklet.
    pub book_fold_sheets: u32,
    /// The gutter is added to the top margin instead of the left one (`w:gutterAtTop`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub gutter_at_top: bool,
    /// This document shows no spelling squiggles (`w:hideSpellingErrors`), whoever opens it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_spelling_errors: bool,
    /// This document shows no grammar squiggles (`w:hideGrammaticalErrors`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub hide_grammar_errors: bool,
    /// `w:doNotExpandShiftReturn`: a justified line that ends in a manual line break keeps its
    /// natural spacing; by default Word stretches it to the margin like a wrapped line.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub do_not_expand_shift_return: bool,
    /// Keep the space between paragraphs of the same style inside table cells
    /// (`w:allowSpaceOfSameStyleInTable`). Word ignores it in compatibility mode 15.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub allow_space_of_same_style_in_table: bool,
    /// `w:doNotSuppressIndentation`: Word 2003's indent rules beside floating objects. An
    /// unnumbered paragraph's line starts right after a floating object before it on the line, its
    /// own indent ignored (ECMA-376 Part 4 §14.8.3.12). Compatibility mode 15 doesn't use it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub do_not_suppress_indentation: bool,
    pub auto_hyphenation: bool,
    /// Hyphenation zone (`w:hyphenationZone`), points: a line is hyphenated only when breaking
    /// it at a word boundary would leave more than this empty at its end.
    pub hyphenation_zone: f32,
    /// Words in capitals may be hyphenated (`w:doNotHyphenateCaps` turns it off).
    pub hyphenate_caps: bool,
    /// Most consecutive lines that may end with a hyphen (`w:consecutiveHyphenLimit`); 0 = no limit.
    pub consecutive_hyphen_limit: u32,
    pub page_color: Option<Rgb>,
    /// A picture or texture filling the page behind everything, over the page color
    /// (`v:background/v:fill`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_picture: Option<PagePicture>,
    pub watermark: Option<Watermark>,
    /// The secrecy and urgency classes of a Thai official document (Design › Secrecy and Urgency),
    /// stamped in red on every page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub official_marks: Option<OfficialMarks>,
    /// Theme fonts (major = headings, minor = body).
    pub major_font: String,
    pub minor_font: String,
    /// The theme's fonts for East Asian and complex-script (Thai, Arabic…) text.
    #[serde(skip_serializing_if = "props::ThemeScriptFonts::is_empty")]
    pub theme_script_fonts: props::ThemeScriptFonts,
    /// Theme colours: dk1 lt1 dk2 lt2 accent1..6 hlink folHlink.
    pub theme_colors: Vec<Rgb>,
    pub theme_name: String,
    pub footnote_format: section::NumFormat,
    pub endnote_format: section::NumFormat,
    /// The document's footnote and endnote placement, start and restart (`w:footnotePr` /
    /// `w:endnotePr` in the settings); sections may override them.
    #[serde(skip_serializing_if = "section::NoteProps::is_empty")]
    pub footnote_pr: section::NoteProps,
    #[serde(skip_serializing_if = "section::NoteProps::is_empty")]
    pub endnote_pr: section::NoteProps,
    /// Restrict Editing, when enforced: `readOnly`, `comments`, `trackedChanges`, `forms`, or
    /// `none` when only formatting is restricted (`w:documentProtection w:edit`).
    pub protection: Option<String>,
    /// Restrict Editing limits formatting to the styles that aren't locked, and forbids direct
    /// formatting (`w:formatting="1"`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub protect_formatting: bool,
    /// The protection password's hash, as the file's `w:documentProtection` attributes
    /// (`w:algorithmName`, `w:hashValue`, `w:saltValue`, `w:spinCount`, or the older
    /// `w:cryptAlgorithmSid`, `w:hash`, `w:salt`…). Empty: no password.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub protect_hash: Vec<(String, String)>,
    /// Word compatibility mode the document is laid out in (`compatibilityMode`): 15 for Word
    /// 2013 and later, which places a table's border at the margin rather than its text and lets
    /// justified lines shrink their spaces to fit more text.
    pub compat_mode: u32,
    /// Major version of the Word that last saved the file (`docProps/app.xml` `AppVersion`: 14
    /// for Word 2010, 15 for Word 2013, 16 for Word 2016 and later), when it says. Kept so a
    /// saved file lays out the same: Word 2013 and earlier give an empty header or footer its
    /// line, which can push the body (govuk-009, govuk-060); later versions don't (govuk-017,
    /// govuk-018).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_version: Option<u16>,
    /// Space after a paragraph and space before the next add up (`w:doNotUseHTMLParagraphAutoSpacing`,
    /// File › Options › Advanced › Layout options "Don't use HTML paragraph auto spacing"); without
    /// it Word, since 2007, puts the larger of the two between them.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub add_para_spacing: bool,
    /// The document was opened from ODF: the standard's rules that differ from Word's apply as it
    /// is laid out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub odf: Option<OdfLayout>,
    /// A page break that ends a paragraph sends the paragraph mark to the next page, as Word 2010
    /// and earlier did (`w:splitPgBreakAndParaMark`); otherwise the mark stays with the break, in
    /// Word 2010 documents (compatibility mode 14) too, as Word lays them out today.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub split_page_break_mark: bool,
    /// Text in table cells snaps to the document grid (`w:adjustLineHeightInTable`); otherwise a
    /// cell's lines keep their own height, as Word lays out such a document.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub adjust_line_height_in_table: bool,
    /// Drawing grid spacing in points, across and down (View › Gridlines); ECMA-376's default is 1/8 inch.
    pub grid_h: f32,
    pub grid_v: f32,
    /// Equation options (`m:mathPr`), when the document has them.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub math: Option<math::MathProps>,
    /// Citation and bibliography style (References › Style) by name, when the document
    /// records one (OOXML's `b:Sources/@StyleName`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bib_style: Option<String>,
    /// The template the document is attached to (Tools › Templates and Add-ins): the target of
    /// `w:attachedTemplate`'s relationship, a path or `file:` URL as the file gives it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attached_template: Option<String>,
    /// Update the document's styles from the attached template when it is opened (`w:linkStyles`).
    pub link_styles: bool,
    /// Character spacing control (File › Options › Typography; `w:characterSpacingControl`).
    #[serde(skip_serializing_if = "CharSpacing::is_default")]
    pub char_spacing: CharSpacing,
    /// First and last characters, the lines' kinsoku rules (File › Options › Typography).
    #[serde(skip_serializing_if = "Kinsoku::is_default")]
    pub kinsoku: Kinsoku,
    /// Web Options (`word/webSettings.xml`, ECMA-376 Part 1 §17.15.2): how the document is saved
    /// as a web page in Word, kept so a .docx saves them back.
    #[serde(skip_serializing_if = "WebOptions::is_default")]
    pub web: WebOptions,
    /// Legacy HTML frameset properties, retained for HTML import/export. These do not affect the
    /// layout of a normal word-processing document.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html_frameset: Option<HtmlFrameset>,
}

/// A document opened from ODF, for the layout: rules of the standard that differ from Word's (a
/// paragraph's padding takes room on a side without a border, XSL's box model) apply, and what
/// the file says about laying it out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OdfLayout {
    /// Default tab stops are measured from the paragraph's left indent (LibreOffice's
    /// `TabsRelativeToIndent` in the file; from the margin when it doesn't say). The document's
    /// own stops are held from the margin either way.
    pub tabs_from_indent: bool,
}

/// How an HTML frame scrolls (`<frame scrolling=...>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HtmlFrameScrolling {
    Auto,
    Yes,
    No,
}

impl HtmlFrameScrolling {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Yes => "yes",
            Self::No => "no",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "yes" => Some(Self::Yes),
            "no" => Some(Self::No),
            _ => None,
        }
    }
}

/// A frame in an imported/exported legacy HTML frameset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HtmlFrame {
    /// Safe relative, HTTP(S), or mail destination; script and local-file URLs are refused.
    pub src: String,
    pub name: Option<String>,
    pub scrolling: Option<HtmlFrameScrolling>,
    pub margin_width: Option<u16>,
    pub margin_height: Option<u16>,
    pub no_resize: bool,
}

/// Page-level properties and frame list for a legacy HTML frameset.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct HtmlFrameset {
    /// Comma-separated HTML frame tracks (pixels, percentages, or relative `*` sizes).
    pub rows: Option<String>,
    pub cols: Option<String>,
    /// Border width in pixels (`border`); clamped to 100.
    pub border: Option<u16>,
    /// Whether each frame has a visible border (`frameborder`).
    pub frame_border: Option<bool>,
    /// Spacing between frames in pixels (`framespacing`); clamped to 100.
    pub spacing: Option<u16>,
    pub border_color: Option<Rgb>,
    /// Up to [`MAX_HTML_FRAMES`] child frames.
    pub frames: Vec<HtmlFrame>,
}

pub const MAX_HTML_FRAMES: usize = 64;
pub const MAX_HTML_FRAME_TRACKS: usize = 16;

impl HtmlFrameset {
    /// Validate and canonicalize track lists from HTML/automation input.
    pub fn clean_tracks(s: &str) -> Option<String> {
        let s = s.trim();
        if s.is_empty() || s.len() > 256 || !s.is_ascii() {
            return None;
        }
        let tracks: Vec<String> = s
            .split(',')
            .map(|part| {
                let p = part.trim();
                let (digits, suffix) = if let Some(n) = p.strip_suffix('%') {
                    (n, "%")
                } else if let Some(n) = p.strip_suffix('*') {
                    (n, "*")
                } else {
                    (p, "")
                };
                let n = if digits.is_empty() && suffix == "*" { 1 } else { digits.parse::<u32>().ok()? };
                if n > 100_000 || (suffix == "*" && n == 0) {
                    return None;
                }
                Some(format!("{n}{suffix}"))
            })
            .take(MAX_HTML_FRAME_TRACKS + 1)
            .collect::<Option<Vec<_>>>()?;
        if tracks.is_empty() || tracks.len() > MAX_HTML_FRAME_TRACKS {
            return None;
        }
        Some(tracks.join(","))
    }

    /// Sanitize untrusted HTML/command values before storing or exporting them.
    pub fn sanitize(&mut self) {
        self.rows = self.rows.as_deref().and_then(Self::clean_tracks);
        self.cols = self.cols.as_deref().and_then(Self::clean_tracks);
        self.border = self.border.map(|n| n.min(100));
        self.spacing = self.spacing.map(|n| n.min(100));
        self.frames.truncate(MAX_HTML_FRAMES);
        self.frames.retain_mut(|frame| {
            let src = frame.src.trim();
            if src.len() > 2048 || !crate::link::is_safe_href(src) {
                return false;
            }
            frame.src = src.to_string();
            frame.name = frame.name.take().and_then(|name| {
                let name = name.trim();
                (!name.is_empty() && name.len() <= 128 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')))
                    .then(|| name.to_string())
            });
            frame.margin_width = frame.margin_width.filter(|n| *n <= 1000);
            frame.margin_height = frame.margin_height.filter(|n| *n <= 1000);
            true
        });
    }
}

/// Web Options (File › Options › Advanced › Web Options; `w:webSettings`). `present` keeps the part
/// of a file that had one even when every value is the default.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WebOptions {
    pub present: bool,
    /// `w:encoding`: the character set a web page is saved in (e.g. `utf-8`).
    pub encoding: Option<String>,
    /// `w:optimizeForBrowser`, with its `w:target` (a browser version), if any.
    pub optimize_for_browser: bool,
    pub browser_target: Option<String>,
    /// `w:relyOnVML`: graphics shown with VML in browsers.
    pub rely_on_vml: bool,
    /// `w:allowPNG`: PNG allowed as a graphics format.
    pub allow_png: bool,
    /// Not `w:doNotRelyOnCSS`: CSS used for font formatting.
    pub rely_on_css: bool,
    /// Not `w:doNotSaveAsSingleFile`.
    pub save_as_single_file: bool,
    /// Not `w:doNotOrganizeInFolder`: supporting files in a folder.
    pub organize_in_folder: bool,
    /// Not `w:doNotUseLongFileNames`.
    pub long_file_names: bool,
    /// `w:pixelsPerInch` (Word's default 96).
    pub pixels_per_inch: Option<u32>,
    /// `w:targetScreenSz` (e.g. `800x600`).
    pub target_screen: Option<String>,
}

impl Default for WebOptions {
    fn default() -> Self {
        WebOptions {
            present: false,
            encoding: None,
            optimize_for_browser: false,
            browser_target: None,
            rely_on_vml: false,
            allow_png: false,
            rely_on_css: true,
            save_as_single_file: true,
            organize_in_folder: true,
            long_file_names: true,
            pixels_per_inch: None,
            target_screen: None,
        }
    }
}

/// The screen sizes Web Options offers (`ST_TargetScreenSz`).
pub const TARGET_SCREENS: [&str; 11] =
    ["544x376", "640x480", "720x512", "800x600", "1024x768", "1152x882", "1152x900", "1280x1024", "1600x1200", "1800x1440", "1920x1200"];
/// The pixels per inch Web Options takes (Word offers 19, 72, 96 and 120).
pub const PIXELS_PER_INCH: std::ops::RangeInclusive<u32> = 19..=480;
/// Longest encoding name kept.
pub const MAX_ENCODING_NAME: usize = 64;

impl WebOptions {
    pub fn is_default(&self) -> bool {
        *self == WebOptions::default()
    }

    /// Should the .docx have a `webSettings` part?
    pub fn write_part(&self) -> bool {
        self.present || *self != WebOptions { present: self.present, ..WebOptions::default() }
    }
}

/// How East Asian punctuation is spaced (`w:characterSpacingControl`, ECMA-376 Part 1
/// §17.15.1.18).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum CharSpacing {
    /// Full-width punctuation keeps its full width (`doNotCompress`).
    #[default]
    DoNotCompress,
    /// Neighbouring full-width punctuation is compressed (`compressPunctuation`).
    CompressPunctuation,
    /// …and Japanese kana too (`compressPunctuationAndJapaneseKana`).
    CompressPunctuationAndJapaneseKana,
}

impl CharSpacing {
    pub fn is_default(&self) -> bool {
        *self == CharSpacing::DoNotCompress
    }
    pub fn ooxml(self) -> &'static str {
        match self {
            CharSpacing::DoNotCompress => "doNotCompress",
            CharSpacing::CompressPunctuation => "compressPunctuation",
            CharSpacing::CompressPunctuationAndJapaneseKana => "compressPunctuationAndJapaneseKana",
        }
    }
    pub fn from_ooxml(v: &str) -> Option<CharSpacing> {
        match v {
            "doNotCompress" => Some(CharSpacing::DoNotCompress),
            "compressPunctuation" => Some(CharSpacing::CompressPunctuation),
            "compressPunctuationAndJapaneseKana" => Some(CharSpacing::CompressPunctuationAndJapaneseKana),
            _ => None,
        }
    }
    /// Is punctuation compressed?
    pub fn compresses(self) -> bool {
        self != CharSpacing::DoNotCompress
    }
}

/// Most characters in a custom kinsoku list (Word's boxes take 100 or so; the schema none).
pub const MAX_KINSOKU_CHARS: usize = 255;

/// First and last characters (`w:strictFirstAndLastChars`, `w:noLineBreaksBefore`,
/// `w:noLineBreaksAfter`; ECMA-376 Part 1 §17.15.1.85, §17.15.1.62, §17.15.1.61): which
/// characters may not start or end a line in East Asian text.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Kinsoku {
    /// Strict rules: small kana and the prolonged sound mark may not start a line either.
    pub strict: bool,
    /// Custom: the characters no line may start with (`w:noLineBreaksBefore`), replacing the
    /// standard list.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_start: Option<String>,
    /// Custom: the characters no line may end with (`w:noLineBreaksAfter`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_end: Option<String>,
    /// The language the custom lists are for (`w:lang`, `ja-JP` by default).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lang: Option<String>,
}

impl Kinsoku {
    pub fn is_default(&self) -> bool {
        *self == Kinsoku::default()
    }
    /// A custom list as kept: its characters once each, in order, controls left out, at most
    /// [`MAX_KINSOKU_CHARS`]; none when empty.
    pub fn clean_list(s: &str) -> Option<String> {
        let mut seen = std::collections::HashSet::new();
        let t: String = s.chars().filter(|c| !c.is_control() && !c.is_whitespace() && seen.insert(*c)).take(MAX_KINSOKU_CHARS).collect();
        (!t.is_empty()).then_some(t)
    }
}

/// Word's compatibility mode for documents that don't state one.
pub const LEGACY_COMPAT_MODE: u32 = 12;

/// The compatibility mode of documents created by Word 2013 and later, and by Doc4Me.
pub const COMPAT_MODE_CURRENT: u32 = 15;

/// Word's hyphenation zone when a document doesn't set one (0.25"), points.
pub const DEFAULT_HYPHENATION_ZONE: f32 = 18.0;

/// ECMA-376 §17.15.1.44/45: 180 twentieths of a point when a document doesn't say.
pub const DEFAULT_GRID: f32 = 9.0;

/// A picture fill for the page background (`v:background/v:fill` with an image).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PagePicture {
    /// Key into `Document::media`.
    pub media: String,
    /// `v:fill/@type` (`tile`, `frame`…); tiled when `tile`, stretched to the page otherwise.
    pub fill_type: String,
    /// `o:title` of the fill (texture name), kept for round trip.
    pub title: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Watermark {
    pub text: String,
    pub font: String,
    pub color: Rgb,
    pub diagonal: bool,
    pub semitransparent: bool,
    /// The width and height (points) of the box a file stretches the text over; `None`: from the
    /// page and the text (see [`Watermark::frame`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f32; 2]>,
    /// A picture drawn instead of the text (Design › Watermark › Custom Watermark).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<WatermarkPicture>,
}

impl Watermark {
    /// Is there anything to draw: a picture, or text that isn't blank?
    pub fn is_visible(&self) -> bool {
        self.picture.as_ref().map_or_else(|| !self.text.trim().is_empty(), |p| !p.media.is_empty())
    }

    /// The box the text fills on a page `page_w` × `page_h` (points): its own size, else half the
    /// page diagonal across (half the page width when not diagonal), as high as the text's length
    /// makes it. Centred on the margins and, when diagonal, turned 45° counterclockwise (Word's
    /// `rotation:315`).
    pub fn frame(&self, page_w: f32, page_h: f32) -> [f32; 2] {
        if let Some([w, h]) = self.size.filter(|[w, h]| w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0) {
            return [w.min(4000.0), h.min(4000.0)];
        }
        let (pw, ph) = (doc4me_geom::finite(page_w).clamp(72.0, 4000.0), doc4me_geom::finite(page_h).clamp(72.0, 4000.0));
        let across = if self.diagonal { (pw * pw + ph * ph).sqrt() } else { pw };
        let width = (across * 0.5).clamp(36.0, 2000.0);
        [width, (width / text_ems(&self.text)).clamp(12.0, 400.0)]
    }
}

/// About how many ems wide `text` is, without font metrics. Thai vowel and tone marks above and
/// below take no width; Thai letters are narrower than Latin capitals.
pub fn text_ems(text: &str) -> f32 {
    let em = |c: char| match c {
        '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}' => 0.0,
        '\u{0E00}'..='\u{0E7F}' => 0.5,
        ' ' => 0.3,
        _ => 0.55,
    };
    text.chars().take(200).map(em).sum::<f32>().max(0.5)
}

/// The classes a Thai official document is stamped with, in red: the secrecy class (ลับ, ลับมาก,
/// ลับที่สุด) at the centre of the top and the bottom of every page, as the rules on keeping
/// official secrets ask, and the urgency class (ด่วน, ด่วนมาก, ด่วนที่สุด) at the top left, in red
/// type no smaller than 32 pt, as the rules on official correspondence ask. Empty is none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct OfficialMarks {
    pub secrecy: String,
    pub urgency: String,
}

/// Where an official mark is drawn on a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkPlace {
    /// Centred above the text area.
    TopCentre,
    /// Centred below the text area.
    BottomCentre,
    /// At the left margin above the text area.
    TopLeft,
}

impl OfficialMarks {
    /// The secrecy classes, least secret first.
    pub const SECRECY: [&'static str; 3] = ["ลับ", "ลับมาก", "ลับที่สุด"];
    /// The urgency classes, least urgent first.
    pub const URGENCY: [&'static str; 3] = ["ด่วน", "ด่วนมาก", "ด่วนที่สุด"];
    /// The stamps' type: bold, 32 pt, red, in the standard Thai document font.
    pub const SIZE: f32 = 32.0;
    pub const COLOR: Rgb = Rgb(0xFF, 0x00, 0x00);
    pub const FONT: &'static str = "TH Sarabun New";

    /// The marks to draw on a page and where: the secrecy class top and bottom, the urgency
    /// class top left. Blank classes draw nothing.
    pub fn marks(&self) -> Vec<(&str, MarkPlace)> {
        let mut out = Vec::new();
        let (sec, urg) = (self.secrecy.trim(), self.urgency.trim());
        if !urg.is_empty() {
            out.push((urg, MarkPlace::TopLeft));
        }
        if !sec.is_empty() {
            out.push((sec, MarkPlace::TopCentre));
            out.push((sec, MarkPlace::BottomCentre));
        }
        out
    }

    /// Is any class set?
    pub fn is_empty(&self) -> bool {
        self.secrecy.trim().is_empty() && self.urgency.trim().is_empty()
    }

    /// Where a mark `text_w` points wide goes on a page `page_h` tall whose text area is `body`
    /// (x, y, w, h): its left edge and baseline, the text vertically centred in the top or bottom
    /// margin (or just inside the page when the margin is narrower than the type).
    pub fn origin(place: MarkPlace, text_w: f32, page_h: f32, body: (f32, f32, f32, f32)) -> (f32, f32) {
        let fin = |v: f32| if v.is_finite() { v.clamp(-10_000.0, 10_000.0) } else { 0.0 };
        let (bx, by, bw, bh) = (fin(body.0), fin(body.1), fin(body.2).max(0.0), fin(body.3).max(0.0));
        let (tw, ph) = (fin(text_w).max(0.0), fin(page_h).max(1.0));
        // The baseline sits about a third of the type size below the band's middle.
        let drop = Self::SIZE * 0.3;
        let x = match place {
            MarkPlace::TopLeft => bx,
            MarkPlace::TopCentre | MarkPlace::BottomCentre => bx + (bw - tw) / 2.0,
        };
        let y = match place {
            MarkPlace::TopLeft | MarkPlace::TopCentre => (by / 2.0 + drop).max(Self::SIZE * 0.8),
            MarkPlace::BottomCentre => ((by + bh + ph) / 2.0 + drop).min(ph - Self::SIZE * 0.25),
        };
        (x, y)
    }
}

/// A picture drawn behind the text of every page, centred in the margins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WatermarkPicture {
    /// Key into [`Document::media`].
    pub media: String,
    /// The picture's own size in points (96 ppi for pixels, or as the file placed it).
    pub w: f32,
    pub h: f32,
    /// Scale of the own size (1.0 = 100%); None is Auto, which fits the picture in the margins.
    pub scale: Option<f32>,
    /// Washout: drawn pale, so the text over it stays readable.
    pub washout: bool,
}

impl WatermarkPicture {
    /// How opaque a washed-out picture is drawn over the paper.
    pub const WASHOUT_ALPHA: f32 = 0.3;
    /// The largest scale allowed (5000%).
    pub const MAX_SCALE: f32 = 50.0;

    /// The picture's drawn size in points inside a text area `body_w` by `body_h`: its own size
    /// times [`Self::scale`], or Auto, as large as fits the text area. Always finite and at
    /// least 1 pt, at most 4000 pt a side.
    pub fn size_in(&self, body_w: f32, body_h: f32) -> (f32, f32) {
        let fin = |v: f32, d: f32| if v.is_finite() && v > 0.0 { v.min(20_000.0) } else { d };
        let (w, h) = (fin(self.w, 72.0), fin(self.h, 72.0));
        let k = match self.scale.filter(|s| s.is_finite() && *s > 0.0) {
            Some(s) => s.clamp(0.01, Self::MAX_SCALE),
            None => (fin(body_w, 468.0) / w).min(fin(body_h, 648.0) / h),
        };
        ((w * k).clamp(1.0, 4000.0), (h * k).clamp(1.0, 4000.0))
    }

    /// How opaque the picture is drawn.
    pub fn alpha(&self) -> f32 {
        if self.washout { Self::WASHOUT_ALPHA } else { 1.0 }
    }
}

impl Default for Watermark {
    fn default() -> Self {
        Watermark {
            text: "DRAFT".into(),
            font: styles::BODY_FONT.into(),
            color: Rgb(0xC0, 0xC0, 0xC0),
            diagonal: true,
            semitransparent: true,
            size: None,
            picture: None,
        }
    }
}

/// Our default theme colours.
pub const THEME_COLORS: [Rgb; 12] = [
    Rgb(0x00, 0x00, 0x00),
    Rgb(0xFF, 0xFF, 0xFF),
    Rgb(0x0E, 0x28, 0x41),
    Rgb(0xE8, 0xE8, 0xE8),
    Rgb(0x15, 0x60, 0x82),
    Rgb(0xE9, 0x71, 0x32),
    Rgb(0x19, 0x6B, 0x24),
    Rgb(0x0F, 0x9E, 0xD5),
    Rgb(0xA0, 0x2B, 0x93),
    Rgb(0x4E, 0xA7, 0x2E),
    Rgb(0x46, 0x78, 0x86),
    Rgb(0x96, 0x60, 0x7D),
];

/// The most sheets Word allows in one booklet.
pub const MAX_BOOK_FOLD_SHEETS: u32 = 15;

/// A saved zoom: a percentage, or a fit mode (the percentage it last came to).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Zoom {
    /// 10–500.
    pub percent: u32,
    pub fit: Option<ZoomFit>,
}

/// View › Zoom's fit modes a document can be saved in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ZoomFit {
    OnePage,
    PageWidth,
    TextWidth,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            roman_fonts: Vec::new(),
            modern_fonts: Vec::new(),
            zoom: None,
            track_changes: false,
            track_moves: true,
            remove_personal_info: false,
            remove_date_time: false,
            embed_fonts: false,
            embed_subset: false,
            embed_system_fonts: false,
            default_tab: 36.0,
            even_odd_headers: false,
            mirror_margins: false,
            book_fold: false,
            book_fold_sheets: 0,
            auto_hyphenation: false,
            hyphenation_zone: DEFAULT_HYPHENATION_ZONE,
            hyphenate_caps: true,
            consecutive_hyphen_limit: 0,
            page_color: None,
            page_picture: None,
            gutter_at_top: false,
            hide_spelling_errors: false,
            hide_grammar_errors: false,
            do_not_expand_shift_return: false,
            do_not_suppress_indentation: false,
            allow_space_of_same_style_in_table: false,
            watermark: None,
            official_marks: None,
            major_font: styles::HEADING_FONT.into(),
            minor_font: styles::BODY_FONT.into(),
            theme_script_fonts: props::ThemeScriptFonts::default(),
            theme_colors: THEME_COLORS.to_vec(),
            theme_name: "Craft".into(),
            footnote_format: section::NumFormat::Decimal,
            endnote_format: section::NumFormat::LowerRoman,
            footnote_pr: section::NoteProps::default(),
            endnote_pr: section::NoteProps::default(),
            protection: None,
            protect_formatting: false,
            protect_hash: Vec::new(),
            compat_mode: COMPAT_MODE_CURRENT,
            app_version: None,
            add_para_spacing: false,
            odf: None,
            split_page_break_mark: false,
            adjust_line_height_in_table: false,
            grid_h: DEFAULT_GRID,
            grid_v: DEFAULT_GRID,
            math: None,
            bib_style: None,
            attached_template: None,
            link_styles: false,
            char_spacing: CharSpacing::DoNotCompress,
            kinsoku: Kinsoku::default(),
            web: WebOptions::default(),
            html_frameset: None,
        }
    }
}

/// A document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Document {
    pub body: Blocks,
    /// Properties of the last section (OOXML's body-level `w:sectPr`).
    pub last_section: SectionProps,
    pub parts: BTreeMap<u32, Part>,
    /// Shared, like the blocks: an undo step copies it only when a command changes it (a full
    /// copy is kilobytes a style, so typing into a document with hundreds of styles cost megabytes
    /// a step).
    pub styles: Arc<StyleSheet>,
    /// Shared like [`Document::styles`].
    pub numbering: Arc<Numbering>,
    pub comments: BTreeMap<u32, Comment>,
    pub revisions: Vec<Revision>,
    pub settings: Settings,
    /// DOCX font-table alternate names, keyed by the requested family name in lowercase. The
    /// original run font stays in `CharProps`; layout uses an alternate only when it is missing.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub font_aliases: BTreeMap<String, FontAlias>,
    /// Fonts the file embeds (Word › Options › Save › Embed fonts), as plain font files (the
    /// package's obfuscation undone): opening the document makes them available for its text,
    /// as Word does. Preserved in native JSON and recovery copies; not saved back to Word packages.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub embedded_fonts: Vec<EmbeddedFont>,
    /// The embedded fonts hold only the characters the document uses (`w:saveSubsetFonts`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub embedded_fonts_subset: bool,
    pub core: CoreProps,
    /// Bibliography sources (References › Manage Sources).
    pub sources: Vec<Source>,
    /// Custom document properties, in file order.
    pub custom_props: Vec<CustomProp>,
    /// The document's own footnote separators and continuation notice.
    #[serde(skip_serializing_if = "NoteSeparators::is_empty")]
    pub footnote_separators: NoteSeparators,
    /// The document's own endnote separators and continuation notice.
    #[serde(skip_serializing_if = "NoteSeparators::is_empty")]
    pub endnote_separators: NoteSeparators,
    /// Embedded media (images) by key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "byte_store")]
    pub media: BTreeMap<String, Arc<Vec<u8>>>,
    /// Lookup cache for [`Document::add_media`]; not part of the document (never saved, ignored
    /// by `==`).
    #[serde(skip)]
    media_index: MediaIndex,
    /// Source-format parts we keep verbatim for round-trip (e.g. custom XML), by part name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "byte_store")]
    pub passthrough: BTreeMap<String, Arc<Vec<u8>>>,
    /// The complex-script run properties (`w:cs`, `w:szCs`, `w:bCs`, `w:iCs`) are a file's own and
    /// inherit by Word's rules: set when a .docx is read, which then saves them back as they are.
    /// A document made here leaves them unset (they follow the Latin ones) and spells them out
    /// when saved ([`Document::make_complex_script_explicit`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub complex_script_from_file: bool,
    /// The file has right-to-left text in runs that don't say so (`w:rtl`), as some programs write
    /// it. Such a file is saved back unmarked; in any other, typed right-to-left text is marked.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unmarked_rtl_from_file: bool,
    /// What reading the file had to repair or leave out (Word's Show Repairs), in the order met.
    /// Empty for a document read without trouble or made here.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repairs: Vec<Repair>,
    /// Picture references the importer could not turn into document media.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing_pictures: Vec<MissingPicture>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub missing_pictures_truncated: bool,
    /// Distinct import diagnostics counted before the reader’s tracking limit.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub missing_pictures_total: usize,
    /// What Fit One Page has reduced so far, so repeating it can't shrink the text past its limits.
    /// Kept out of the custom properties people see.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_state: Option<shrink::FitState>,
    /// The header/footer selection flags as they were before Compare changed them (#5837). Not a
    /// user-visible property.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare_hf: Option<CompareHfFlags>,
    /// The markup of the file it was opened from, for writing back what wasn't edited as it was;
    /// not part of the document (see [`kept`]).
    #[serde(skip)]
    pub kept: kept::Kept,
}

fn same_blocks(a: &Blocks, b: &Blocks) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| Arc::ptr_eq(x, y) || same_block(x, y))
}

/// A table's cells compare their blocks by address first too: an edit in one cell copies the table.
fn same_block(a: &Block, b: &Block) -> bool {
    let (Block::Table(x), Block::Table(y)) = (a, b) else { return a == b };
    x.props == y.props
        && x.grid == y.grid
        && x.controls == y.controls
        && x.rows.len() == y.rows.len()
        && x.rows.iter().zip(&y.rows).all(|(r, q)| {
            r.props == q.props
                && r.controls == q.controls
                && r.cells.len() == q.cells.len()
                && r.cells.iter().zip(&q.cells).all(|(c, d)| c.props == d.props && c.controls == d.controls && same_blocks(&c.blocks, &d.blocks))
        })
}

fn same_bytes(a: &BTreeMap<String, Arc<Vec<u8>>>, b: &BTreeMap<String, Arc<Vec<u8>>>) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|((k, x), (l, y))| k == l && (Arc::ptr_eq(x, y) || x == y))
}

/// [`Document::media`] by content, so adding media is linear in the bytes added rather than a
/// scan of every earlier image (CWE-407). Rebuilt whenever `media` changed size behind its back;
/// a hit is always checked against `media`, so a stale entry can at worst miss a duplicate.
#[derive(Clone, Default)]
struct MediaIndex {
    by_bytes: std::collections::HashMap<Arc<Vec<u8>>, String>,
    /// `media.len()` when the index last matched it.
    len: usize,
    /// The number after the last generated `image{n}` key, so taken names are probed once.
    next: usize,
}

impl MediaIndex {
    fn rebuild(&mut self, media: &BTreeMap<String, Arc<Vec<u8>>>) {
        self.by_bytes.clear();
        // The first key (in key order) of equal bytes wins, as a scan would find it.
        for (k, v) in media.iter().rev() {
            self.by_bytes.insert(v.clone(), k.clone());
        }
        self.len = media.len();
        self.next = 0;
    }

    fn find(&self, media: &BTreeMap<String, Arc<Vec<u8>>>, bytes: &Vec<u8>) -> Option<String> {
        self.by_bytes.get(bytes).filter(|k| media.get(*k).is_some_and(|v| **v == *bytes)).cloned()
    }
}

impl PartialEq for MediaIndex {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl std::fmt::Debug for MediaIndex {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MediaIndex")
    }
}

/// A `w:font` name and its `w:altName`, retained for font substitution during layout and save.
/// A font the document embeds, by the name and style its font table gives it (Word renames the
/// font file's own family, `___WRD_EMBED_SUB_44`), as a plain font file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmbeddedFont {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub data: Arc<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FontAlias {
    pub font: String,
    pub alternate: String,
    /// The font table lists the font with the Macintosh character set (`w:charset="4D"`):
    /// Word for Windows draws such a font with its `w:altName` (zenodo-022 and zenodo-069 list
    /// Overpass so, with altName Calibri, and Word's PDFs draw Calibri; zenodo-067 lists it with
    /// charset 00 and Word's PDF embeds Overpass).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mac_charset: bool,
}

/// One thing reading a damaged file repaired: `message` is a fixed English sentence with `{what}`
/// standing for `what` (a part or entry name), so the front end can translate it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Repair {
    pub message: String,
    pub what: String,
}

fn is_zero_usize(n: &usize) -> bool {
    *n == 0
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MissingPicture {
    pub part: String,
    pub source_part: String,
    pub reason: MissingPictureReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingPictureReason {
    MissingPart,
    ExternalTarget,
    LinkOnly,
}

pub const MAX_MISSING_PICTURES: usize = 256;

/// At most this many repairs are listed for one file (a badly damaged one may have thousands).
pub const MAX_REPAIRS: usize = 200;

impl Document {
    /// Note a repair (past [`MAX_REPAIRS`], dropped).
    pub fn note_repair(&mut self, message: &str, what: impl Into<String>) {
        if self.repairs.len() < MAX_REPAIRS {
            self.repairs.push(Repair { message: message.to_string(), what: what.into() });
        }
    }
}

impl Settings {
    /// The font a theme font slot stands for here; `None` when the theme gives none (Word has one
    /// for complex-script text all the same).
    pub fn theme_font(&self, slot: props::ThemeFont) -> Option<&str> {
        use props::ThemeFont as T;
        let scripts = &self.theme_script_fonts;
        let (font, fallback) = match slot {
            T::MajorAscii | T::MajorHAnsi => (&self.major_font, None),
            T::MinorAscii | T::MinorHAnsi => (&self.minor_font, None),
            T::MajorEastAsia => (&scripts.major_ea, None),
            T::MinorEastAsia => (&scripts.minor_ea, None),
            T::MajorBidi => (&scripts.major_cs, Some(props::BIDI_THEME_FALLBACK_FONT)),
            T::MinorBidi => (&scripts.minor_cs, Some(props::BIDI_THEME_FALLBACK_FONT)),
        };
        Some(font.as_str()).filter(|f| !f.is_empty()).or(fallback)
    }
}

impl Default for Document {
    fn default() -> Self {
        Document::new()
    }
}

impl Document {
    /// Use the user's font and body size for a new blank document. Explicit fonts chosen by a
    /// style, such as a code face, are left alone.
    pub fn apply_user_default_font(&mut self, font: Option<&str>, size: Option<f32>) {
        let theme = [self.settings.major_font.clone(), self.settings.minor_font.clone()];
        let styles = Arc::make_mut(&mut self.styles);
        if let Some(font) = font {
            let ours = |name: &str| theme.iter().any(|face| face == name) || [styles::BODY_FONT, styles::HEADING_FONT].contains(&name);
            let swap = |c: &mut CharProps| {
                if c.font.as_deref().is_some_and(ours) {
                    c.font = Some(font.into());
                }
                if c.font_cs.as_deref().is_some_and(ours) {
                    c.font_cs = Some(font.into());
                }
            };
            swap(&mut styles.default_chr);
            for style in &mut styles.styles {
                swap(&mut style.chr);
            }
            styles.default_chr.font = Some(font.into());
            styles.default_chr.font_cs = Some(font.into());
            self.settings.major_font = font.into();
            self.settings.minor_font = font.into();
        }
        if let Some(size) = size {
            styles.default_chr.size = Some(size);
            styles.default_chr.size_cs = Some(size);
            if let Some(normal) = styles.get_mut("Normal")
                && normal.chr.size.is_some()
            {
                normal.chr.size = Some(size);
                normal.chr.size_cs = Some(size);
            }
        }
    }

    /// A blank document: one empty Normal paragraph, Letter, built-in styles.
    pub fn new() -> Self {
        Document {
            body: vec![para_block(Paragraph::new())],
            last_section: SectionProps::default(),
            parts: BTreeMap::new(),
            styles: Arc::new(StyleSheet::builtin()),
            numbering: Arc::default(),
            comments: BTreeMap::new(),
            revisions: Vec::new(),
            settings: Settings::default(),
            font_aliases: BTreeMap::new(),
            embedded_fonts: Vec::new(),
            embedded_fonts_subset: false,
            core: CoreProps::default(),
            sources: Vec::new(),
            custom_props: Vec::new(),
            footnote_separators: NoteSeparators::default(),
            endnote_separators: NoteSeparators::default(),
            media: BTreeMap::new(),
            media_index: MediaIndex::default(),
            passthrough: BTreeMap::new(),
            complex_script_from_file: false,
            unmarked_rtl_from_file: false,
            repairs: Vec::new(),
            missing_pictures: Vec::new(),
            missing_pictures_truncated: false,
            missing_pictures_total: 0,
            fit_state: None,
            compare_hf: None,
            kept: kept::Kept::default(),
        }
    }

    /// A document from plain text, one paragraph per line.
    pub fn from_text(text: &str) -> Self {
        let mut d = Document::new();
        d.body = text.split('\n').map(|l| para_block(Paragraph::with_text(l.trim_end_matches('\r'), CharProps::default()))).collect();
        d.ensure_nonempty();
        d
    }

    /// Every story must hold at least one paragraph, and every cell too.
    /// The same content as `other`. Asked after every command, so blocks, media, styles and lists
    /// are compared by address first: the document is copy-on-write, and what a command changed
    /// has another address. Only what was copied is compared by value.
    pub fn same_content(&self, other: &Document) -> bool {
        // Every field is listed, so a new one doesn't build until someone decides whether it counts.
        let Document {
            body,
            last_section,
            parts,
            styles,
            numbering,
            comments,
            revisions,
            settings,
            font_aliases,
            embedded_fonts,
            embedded_fonts_subset,
            core,
            sources,
            custom_props,
            footnote_separators,
            endnote_separators,
            media,
            media_index: _,
            passthrough,
            complex_script_from_file,
            unmarked_rtl_from_file,
            repairs,
            missing_pictures,
            missing_pictures_truncated,
            missing_pictures_total,
            fit_state,
            compare_hf,
            kept: _,
        } = self;
        same_blocks(body, &other.body)
            && parts.len() == other.parts.len()
            && parts
                .iter()
                .zip(&other.parts)
                .all(|((a, p), (b, q))| a == b && p.kind == q.kind && p.body == q.body && same_blocks(&p.blocks, &q.blocks))
            && *last_section == other.last_section
            && (Arc::ptr_eq(styles, &other.styles) || styles == &other.styles)
            && (Arc::ptr_eq(numbering, &other.numbering) || numbering == &other.numbering)
            && *comments == other.comments
            && *revisions == other.revisions
            && *settings == other.settings
            && *font_aliases == other.font_aliases
            && *embedded_fonts == other.embedded_fonts
            && *embedded_fonts_subset == other.embedded_fonts_subset
            && *core == other.core
            && *sources == other.sources
            && *custom_props == other.custom_props
            && *footnote_separators == other.footnote_separators
            && *endnote_separators == other.endnote_separators
            && same_bytes(media, &other.media)
            && same_bytes(passthrough, &other.passthrough)
            && *complex_script_from_file == other.complex_script_from_file
            && *unmarked_rtl_from_file == other.unmarked_rtl_from_file
            && *repairs == other.repairs
            && *missing_pictures == other.missing_pictures
            && *missing_pictures_truncated == other.missing_pictures_truncated
            && *missing_pictures_total == other.missing_pictures_total
            && *fit_state == other.fit_state
            && *compare_hf == other.compare_hf
    }

    pub fn ensure_nonempty(&mut self) {
        fn fix(bl: &mut Blocks) {
            if !bl.iter().any(|b| matches!(**b, Block::Para(_))) || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
                bl.push(para_block(Paragraph::new()));
            }
            for b in bl.iter_mut() {
                if let Block::Table(t) = &**b {
                    let needs = t
                        .rows
                        .iter()
                        .any(|r| r.cells.iter().any(|c| c.blocks.is_empty() || matches!(c.blocks.last().map(|b| &**b), Some(Block::Table(_)))));
                    if needs && let Block::Table(t) = Arc::make_mut(b) {
                        for r in &mut t.rows {
                            for c in &mut r.cells {
                                fix_cell(&mut c.blocks);
                            }
                        }
                    }
                }
            }
        }
        fn fix_cell(bl: &mut Blocks) {
            if bl.is_empty() || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
                bl.push(para_block(Paragraph::new()));
            }
        }
        fix(&mut self.body);
        for p in self.parts.values_mut() {
            if p.blocks.is_empty() {
                p.blocks.push(para_block(Paragraph::new()));
            }
        }
    }

    pub fn story(&self, s: StoryRef) -> Option<&Blocks> {
        match s {
            StoryRef::Body => Some(&self.body),
            StoryRef::Part(id) => self.parts.get(&id).map(|p| &p.blocks),
        }
    }
    /// Whether `s` exists and contains nothing visible that linking a text box into it would hide:
    /// every block is a paragraph with only zero-width markers and whitespace (no manual breaks).
    pub fn story_is_empty(&self, s: StoryRef) -> bool {
        self.story(s).is_some_and(|blocks| {
            blocks.iter().all(|block| {
                block.as_para().is_some_and(|para| {
                    para.objects.iter().all(InlineObject::is_marker)
                        && para.text.chars().all(|ch| {
                            !matches!(ch, crate::para::LINE_BREAK | crate::para::PAGE_BREAK | crate::para::COLUMN_BREAK)
                                && (ch.is_whitespace() || ch == crate::para::OBJ)
                        })
                })
            })
        })
    }

    pub fn story_mut(&mut self, s: StoryRef) -> Result<&mut Blocks> {
        match s {
            StoryRef::Body => Ok(&mut self.body),
            StoryRef::Part(id) => self.parts.get_mut(&id).map(|p| &mut p.blocks).ok_or(DocError::BadStory(s)),
        }
    }

    /// The block list that contains the block at `path`.
    pub fn container(&self, s: StoryRef, path: &Path) -> Option<&Blocks> {
        let mut bl = self.story(s)?;
        let parent = path.parent();
        if !parent.len().is_multiple_of(3) {
            return None;
        }
        for ch in parent.chunks(3) {
            let [b, r, c] = ch else { return None };
            let Block::Table(t) = &**bl.get(*b as usize)? else { return None };
            bl = &t.rows.get(*r as usize)?.cells.get(*c as usize)?.blocks;
        }
        Some(bl)
    }

    pub fn container_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Blocks> {
        let bad = || DocError::BadPath(path.to_string());
        let parent: Vec<u32> = path.parent().to_vec();
        if !parent.len().is_multiple_of(3) {
            return Err(bad());
        }
        let mut bl = self.story_mut(s)?;
        for ch in parent.chunks(3) {
            let [b, r, c] = ch else { return Err(bad()) };
            let blk = bl.get_mut(*b as usize).ok_or_else(bad)?;
            let Block::Table(t) = Arc::make_mut(blk) else { return Err(bad()) };
            bl = &mut t.rows.get_mut(*r as usize).ok_or_else(bad)?.cells.get_mut(*c as usize).ok_or_else(bad)?.blocks;
        }
        Ok(bl)
    }

    pub fn block(&self, s: StoryRef, path: &Path) -> Option<&Block> {
        self.container(s, path)?.get(path.last()).map(|b| &**b)
    }

    pub fn para(&self, s: StoryRef, path: &Path) -> Option<&Paragraph> {
        self.block(s, path)?.as_para()
    }
    pub fn para_at(&self, p: &Pos) -> Option<&Paragraph> {
        self.para(p.story, &p.path)
    }

    pub fn para_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Paragraph> {
        let i = path.last();
        let bl = self.container_mut(s, path)?;
        match bl.get_mut(i).map(Arc::make_mut) {
            Some(Block::Para(p)) => Ok(p),
            _ => Err(DocError::BadPath(path.to_string())),
        }
    }

    pub fn table(&self, s: StoryRef, path: &Path) -> Option<&Table> {
        self.block(s, path)?.as_table()
    }
    pub fn table_mut(&mut self, s: StoryRef, path: &Path) -> Result<&mut Table> {
        let i = path.last();
        let bl = self.container_mut(s, path)?;
        match bl.get_mut(i).map(Arc::make_mut) {
            Some(Block::Table(t)) => Ok(t),
            _ => Err(DocError::BadPath(path.to_string())),
        }
    }

    /// Paths of every paragraph in a story, in document order (tables descended, depth-limited).
    pub fn para_paths(&self, s: StoryRef) -> Vec<Path> {
        let mut out = Vec::new();
        if let Some(bl) = self.story(s) {
            walk(bl, &mut Vec::new(), &mut out, 0);
        }
        out
    }

    /// First and last positions of a story. A new session only needs the first
    /// paragraph for its initial caret, even in a long document (#12082).
    fn edge_path(&self, s: StoryRef, last: bool) -> Path {
        self.story(s).and_then(|blocks| story_edge(blocks, last)).unwrap_or_else(|| Path::top(0))
    }

    pub fn start_of(&self, s: StoryRef) -> Pos {
        let path = self.edge_path(s, false);
        Pos { story: s, path, off: 0 }
    }
    pub fn end_of(&self, s: StoryRef) -> Pos {
        let path = self.edge_path(s, true);
        let off = self.para(s, &path).map(|p| p.len()).unwrap_or(0);
        Pos { story: s, path, off }
    }

    /// The position just after the shape that owns text box story `part` (body first, then the
    /// other parts), for leaving the text box.
    pub fn text_box_anchor(&self, part: u32) -> Option<Pos> {
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().filter(|k| **k != part).map(|k| StoryRef::Part(*k)));
        for story in stories {
            for path in self.para_paths(story) {
                let Some(p) = self.para(story, &path) else { continue };
                for (off, o) in p.objects_with_offsets() {
                    if o.text_boxes().contains(&part) {
                        return Some(Pos { story, path, off: off + para::OBJ.len_utf8() });
                    }
                }
            }
        }
        None
    }

    /// The next / previous paragraph path in document order.
    pub fn next_para(&self, s: StoryRef, path: &Path) -> Option<Path> {
        let all = self.para_paths(s);
        let i = all.binary_search(path).ok()?;
        all.get(i + 1).cloned()
    }
    pub fn prev_para(&self, s: StoryRef, path: &Path) -> Option<Path> {
        let all = self.para_paths(s);
        let i = all.binary_search(path).ok()?;
        i.checked_sub(1).and_then(|j| all.get(j).cloned())
    }

    /// Clamp a position into the document (valid path, char boundary).
    pub fn clamp(&self, p: &Pos) -> Pos {
        if let Some(para) = self.para_at(p) {
            return Pos { story: p.story, path: p.path.clone(), off: para.clamp(p.off) };
        }
        let story = if self.story(p.story).is_some() { p.story } else { StoryRef::Body };
        let all = self.para_paths(story);
        let path = all.iter().rev().find(|q| **q <= p.path).or(all.first()).cloned().unwrap_or_else(|| Path::top(0));
        let off = self.para(story, &path).map(|q| q.clamp(p.off)).unwrap_or(0);
        Pos { story, path, off }
    }

    /// The whole text of a story, paragraphs separated by `\n` (tables: cells by `\t`).
    pub fn plain_text(&self, s: StoryRef) -> String {
        let mut out = String::new();
        if let Some(bl) = self.story(s) {
            text_of(bl, &mut out, 0, false);
        }
        if out.ends_with('\n') {
            out.pop();
        }
        out
    }

    /// [`Self::plain_text`] without the text tracked as deleted. A deleted paragraph mark still
    /// yields `\n`.
    pub fn final_text(&self, s: StoryRef) -> String {
        let mut out = String::new();
        if let Some(bl) = self.story(s) {
            text_of(bl, &mut out, 0, true);
        }
        if out.ends_with('\n') {
            out.pop();
        }
        out
    }

    /// [`Self::shown_text`] without the text tracked as deleted.
    pub fn shown_final_text(&self, s: StoryRef) -> String {
        let mut out = String::new();
        if let Some(bl) = self.story(s) {
            story_text_of(bl, &mut out, 0, &Paragraph::shown_final_text);
        }
        if out.ends_with('\n') {
            out.pop();
        }
        out
    }

    /// Visit each paragraph of `b`, giving the character formatting its table's style adds in its cell.
    fn each_para_in_table_style(&self, b: &Block, chr: Option<&CharProps>, depth: usize, f: &mut dyn FnMut(&Paragraph, Option<&CharProps>)) {
        match b {
            Block::Para(p) => f(p, chr),
            Block::Table(t) if depth < 16 => {
                let style = t.props.style.as_deref().and_then(|id| self.styles.table_style(id));
                let ncols = t.cols();
                for (ri, row) in t.rows.iter().enumerate() {
                    for (ci, cell) in row.cells.iter().enumerate() {
                        // A cell merged into the one above shows nothing of its own.
                        if cell.props.vmerge == props::VMerge::Continue {
                            continue;
                        }
                        let chr = style
                            .as_ref()
                            .map(|st| styles::region_chr(st, styles::region_of(t, Some(st), ri, t.grid_col(ri, ci), cell.span(), ncols)));
                        for b in &cell.blocks {
                            self.each_para_in_table_style(b, chr.as_ref(), depth.saturating_add(1), f);
                        }
                    }
                }
            }
            Block::Table(_) => {}
        }
    }

    /// The headers and footers some page shows, in reading order, each with the text box stories it
    /// shows (nested ones too, a linked chain as its first box, which holds the whole text). Boxes
    /// that are hidden or tracked as deleted are left out, and every story comes once.
    pub fn header_footer_stories_with_visible_text_boxes(&self) -> Vec<(StoryRef, Vec<StoryRef>)> {
        use std::collections::{BTreeMap, BTreeSet};
        let mut heads = BTreeMap::new();
        for chain in self.text_box_chains() {
            if let Some((&head, linked)) = chain.split_first() {
                heads.extend(linked.iter().map(|&id| (id, head)));
            }
        }
        let mut roots = Vec::new();
        let (mut headers, mut footers) = (section::HeaderSet::default(), section::HeaderSet::default());
        for (_, sec) in self.sections() {
            // A version a section leaves out is the section before's.
            for (set, own) in [(&mut headers, &sec.headers), (&mut footers, &sec.footers)] {
                set.default = own.default.or(set.default);
                set.first = own.first.or(set.first);
                set.even = own.even.or(set.even);
                let first = set.first.filter(|_| sec.title_page);
                let even = set.even.filter(|_| self.settings.even_odd_headers);
                // By the first page each shows on: page 1, then page 2 (even), then page 3.
                let order = if sec.title_page { [first, even, set.default] } else { [set.default, even, None] };
                for id in order.into_iter().flatten() {
                    let head = self.parts.get(&id).is_some_and(|p| matches!(p.kind, PartKind::Header | PartKind::Footer));
                    if head && !roots.contains(&id) {
                        roots.push(id);
                    }
                }
            }
        }
        let mut seen: BTreeSet<u32> = BTreeSet::new();
        roots
            .into_iter()
            .map(|root| {
                let mut stories = vec![StoryRef::Part(root)];
                let mut i = 0usize;
                while let Some(story) = stories.get(i).copied() {
                    i = i.saturating_add(1);
                    for b in self.story(story).into_iter().flatten() {
                        self.each_para_in_table_style(b, None, 0, &mut |p, table_chr| {
                            for (at, o) in p.objects_with_offsets() {
                                let props = p.props_of_char(at);
                                let hidden = || self.styles.resolve_char_in(p.props.style.as_deref(), table_chr, props).hidden;
                                if props.del.is_some() || hidden() {
                                    continue;
                                }
                                for id in o.visible_text_boxes() {
                                    let id = heads.get(&id).copied().unwrap_or(id);
                                    if self.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox) && seen.insert(id) {
                                        stories.push(StoryRef::Part(id));
                                    }
                                }
                            }
                        });
                    }
                }
                (StoryRef::Part(root), stories.split_off(1))
            })
            .collect()
    }

    /// The story's text as shown on screen, mapping proprietary symbol-font codes to Unicode
    /// for plain-text output while leaving the document's stored text unchanged.
    pub fn shown_text(&self, s: StoryRef) -> String {
        let mut out = String::new();
        if let Some(bl) = self.story(s) {
            story_text_of(bl, &mut out, 0, &Paragraph::shown_text);
        }
        if out.ends_with('\n') {
            out.pop();
        }
        out
    }

    /// Enable booklet imposition by storing each half-sheet as the document page. Layout remains
    /// ordinary portrait page layout. PDF export combines pairs of these pages onto landscape sheets.
    pub fn set_book_fold(&mut self, on: bool, sheets: u32) {
        if on != self.settings.book_fold {
            let ends: Vec<usize> = self.sections().iter().map(|(end, _)| *end).collect();
            for end in ends {
                let section = self.section_mut(end);
                let (width, height) = (section.page_w, section.page_h);
                if on {
                    (section.page_w, section.page_h) = (width.max(height) / 2.0, width.min(height));
                } else {
                    let sheet_width = width * 2.0;
                    (section.page_w, section.page_h) = (sheet_width.min(height), sheet_width.max(height));
                }
                section.landscape = false;
            }
        }
        self.settings.book_fold = on;
        self.settings.book_fold_sheets = if on { sheets.min(MAX_BOOK_FOLD_SHEETS) } else { 0 };
        if on {
            self.settings.mirror_margins = true;
        }
    }

    /// Convert section dimensions read from a DOCX booklet sheet into the half-sheet page model.
    pub fn halve_book_fold_sheets(&mut self) {
        if !self.settings.book_fold {
            return;
        }
        let ends: Vec<usize> = self.sections().iter().map(|(end, _)| *end).collect();
        for end in ends {
            let section = self.section_mut(end);
            if section.page_w >= section.page_h {
                section.page_w /= 2.0;
            }
            section.landscape = false;
        }
    }

    /// Section properties in effect for each top-level body block (index → section number), and
    /// the list of sections.
    pub fn sections(&self) -> Vec<(usize, &SectionProps)> {
        let mut v = Vec::new();
        for (i, b) in self.body.iter().enumerate() {
            if let Block::Para(p) = &**b
                && let Some(s) = &p.section
            {
                v.push((i, &**s));
            }
        }
        v.push((self.body.len().saturating_sub(1), &self.last_section));
        v
    }

    /// [`Self::sections`] as they are laid out: with the gutter at the top (`gutter_at_top`) each
    /// section's gutter is part of its top margin. `None` when they are laid out as they stand.
    pub fn top_gutter_sections(&self) -> Option<Vec<(usize, SectionProps)>> {
        let on = |s: &SectionProps| s.gutter.is_finite() && s.gutter > 0.0;
        if !self.settings.gutter_at_top || !self.sections().iter().any(|(_, s)| on(s)) {
            return None;
        }
        Some(self.sections().into_iter().map(|(end, s)| (end, s.with_gutter_at_top())).collect())
    }

    /// The footnote (`endnote` false) or endnote options in effect in section `sect`: its own,
    /// else the document's, else Word's defaults (footnotes at the page bottom in 1, 2, 3;
    /// endnotes at the end of the document in i, ii, iii; numbered on through the document).
    /// Placements that don't apply to the kind fall back to its default.
    pub fn note_options(&self, sect: &SectionProps, endnote: bool) -> section::NoteOptions {
        use section::NotePos;
        let (own, doc, fmt) = if endnote {
            (&sect.endnote_pr, &self.settings.endnote_pr, self.settings.endnote_format)
        } else {
            (&sect.footnote_pr, &self.settings.footnote_pr, self.settings.footnote_format)
        };
        let pos = own.pos.or(doc.pos);
        let pos = if endnote {
            pos.filter(|p| matches!(p, NotePos::SectEnd | NotePos::DocEnd)).unwrap_or(NotePos::DocEnd)
        } else {
            pos.filter(|p| matches!(p, NotePos::PageBottom | NotePos::BeneathText)).unwrap_or(NotePos::PageBottom)
        };
        section::NoteOptions {
            pos,
            num_fmt: own.num_fmt.unwrap_or(fmt),
            num_start: own.num_start.or(doc.num_start).unwrap_or(1).clamp(1, section::MAX_NOTE_START),
            num_restart: own.num_restart.or(doc.num_restart).unwrap_or_default(),
        }
    }

    /// The section that contains top-level body block `block` (index into `sections()`).
    pub fn section_index_of(&self, block: usize) -> usize {
        self.sections().iter().position(|(end, _)| block <= *end).unwrap_or(0)
    }

    /// Mutable section properties for the section containing body block `block`.
    pub fn section_mut(&mut self, block: usize) -> &mut SectionProps {
        let ends: Vec<usize> = self.sections().iter().map(|(e, _)| *e).collect();
        let idx = ends.iter().position(|e| block <= *e).unwrap_or(ends.len().saturating_sub(1));
        if idx + 1 < ends.len()
            && let Some(e) = ends.get(idx)
            && let Some(Block::Para(p)) = self.body.get_mut(*e).map(Arc::make_mut)
            && let Some(s) = p.section.as_mut()
        {
            return s;
        }
        &mut self.last_section
    }

    /// Remove the section break on the mark of top-level body paragraph `block`: its section
    /// joins the following one ([`SectionProps::absorb`]). False when there is no break there.
    pub fn remove_section_break(&mut self, block: usize) -> bool {
        if !matches!(self.body.get(block).map(|b| &**b), Some(Block::Para(p)) if p.section.is_some()) {
            return false;
        }
        let Some(Block::Para(p)) = self.body.get_mut(block).map(Arc::make_mut) else { return false };
        let Some(before) = p.section.take() else { return false };
        p.touch();
        self.section_mut(block).absorb(&before);
        if before.compare_title_page.0.is_some() || self.has_live_compare_title_page() {
            self.sync_compare_hf_title_page();
        }
        true
    }

    /// Allocate a new part id and insert the part.
    pub fn add_part(&mut self, kind: PartKind, blocks: Blocks) -> u32 {
        let id = self.parts.keys().next_back().and_then(|k| k.checked_add(1)).unwrap_or_else(|| {
            // JSON may supply u32::MAX as an existing story id. Find a gap without wrapping
            // over a live story; at most len + 1 candidates can be occupied.
            (1..).take(self.parts.len().saturating_add(1)).find(|id| !self.parts.contains_key(id)).unwrap_or(0)
        });
        let mut part = Part { kind, blocks, body: TextBody::default() };
        if part.blocks.is_empty() {
            part.blocks.push(para_block(Paragraph::new()));
        }
        self.parts.insert(id, part);
        id
    }

    /// Count words like Word's status bar (whitespace-separated tokens containing a letter or digit).
    pub fn word_count(&self) -> usize {
        self.story_word_count(StoryRef::Body)
    }

    /// Word's default count: the body plus its text boxes, footnotes and endnotes.
    pub fn word_count_including_notes(&self) -> usize {
        self.counted_stories().iter().map(|s| self.story_word_count(*s)).sum()
    }

    /// Word count of one story, with the numbers its numbered lists show, as Word counts them
    /// (a list number is a word but not characters; a bullet is neither).
    pub fn story_word_count(&self, s: StoryRef) -> usize {
        let Some(bl) = self.story(s) else { return 0 };
        let mut counters = numbering::Counters::default();
        story_word_count_of(bl, &self.numbering, &self.styles, &mut counters, 0)
    }

    /// The body, then the text boxes, footnotes and endnotes it shows (nested ones too), in
    /// document order. Headers, footers, comments and stories nothing points at aren't included.
    pub fn counted_stories(&self) -> Vec<StoryRef> {
        self.reachable(vec![StoryRef::Body], &|o| match o {
            InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
            o => o.text_boxes().into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
        })
    }

    /// Every story a reader sees, in reading order: the main text with its text boxes, footnotes
    /// and endnotes, then the headers and footers the sections use with their text boxes. Comments
    /// and stories nothing points at aren't included; each story comes once.
    pub fn shown_stories(&self) -> Vec<StoryRef> {
        self.shown_stories_with_text_boxes(&InlineObject::text_boxes)
    }

    /// [`Document::shown_stories`], following only the text boxes `text_boxes` lists for each
    /// object met.
    pub fn shown_stories_with_text_boxes(&self, text_boxes: &dyn Fn(&InlineObject) -> Vec<u32>) -> Vec<StoryRef> {
        let follow = |o: &InlineObject| -> Vec<(u32, &'static [PartKind])> {
            match o {
                InlineObject::NoteRef { id, .. } => vec![(*id, &[PartKind::Footnote, PartKind::Endnote][..])],
                o => text_boxes(o).into_iter().map(|id| (id, &[PartKind::TextBox][..])).collect(),
            }
        };
        let mut roots = Vec::new();
        for (_, sect) in self.sections() {
            for set in [&sect.headers, &sect.footers] {
                // A first-page or even-page header the settings don't show stays out.
                let first = set.first.filter(|_| sect.title_page);
                let even = set.even.filter(|_| self.settings.even_odd_headers);
                for id in [first, set.default, even].into_iter().flatten() {
                    let story = StoryRef::Part(id);
                    if self.parts.contains_key(&id) && !roots.contains(&story) {
                        roots.push(story);
                    }
                }
            }
        }
        let mut out = self.reachable(vec![StoryRef::Body], &follow);
        let mut seen: std::collections::BTreeSet<StoryRef> = out.iter().copied().collect();
        for story in self.reachable(roots, &follow) {
            if seen.insert(story) {
                out.push(story);
            }
        }
        out
    }

    /// The text boxes shown somewhere in the document (the body, headers and footers, notes, or
    /// other shown boxes), hidden links aside.
    pub fn shown_text_boxes(&self) -> std::collections::BTreeSet<u32> {
        self.shown_text_boxes_in(false)
    }

    /// [`Document::shown_text_boxes`] with every tracked change accepted: a box whose anchor is
    /// only in a tracked deletion isn't counted.
    pub fn accepted_text_boxes(&self) -> std::collections::BTreeSet<u32> {
        self.shown_text_boxes_in(true)
    }

    fn shown_text_boxes_in(&self, accepted: bool) -> std::collections::BTreeSet<u32> {
        let mut queue: Vec<StoryRef> = std::iter::once(StoryRef::Body)
            .chain(self.parts.iter().filter(|(_, p)| p.kind != PartKind::TextBox).map(|(id, _)| StoryRef::Part(*id)))
            .collect();
        let mut live = std::collections::BTreeSet::new();
        let mut i = 0usize;
        while let Some(s) = queue.get(i).copied() {
            i = i.saturating_add(1);
            for b in self.story(s).into_iter().flatten() {
                edit::each_para(b, 0, &mut |p| {
                    for (at, o) in p.objects_with_offsets() {
                        if accepted && p.props_of_char(at).del.is_some() {
                            continue;
                        }
                        for id in o.text_boxes() {
                            if self.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox) && live.insert(id) {
                                queue.push(StoryRef::Part(id));
                            }
                        }
                    }
                });
            }
        }
        live
    }

    /// Drop the text box stories no box shows or links to any more (a deleted or cut box's text),
    /// nested and chained ones too. Undo snapshots and the clipboard keep their own copies. Free
    /// for a document without text boxes; otherwise one pass over its paragraphs. Returns how many
    /// went.
    pub fn prune_text_boxes(&mut self) -> usize {
        if !self.parts.values().any(|p| p.kind == PartKind::TextBox) {
            return 0;
        }
        let mut queue: Vec<StoryRef> = std::iter::once(StoryRef::Body)
            .chain(self.parts.iter().filter(|(_, p)| p.kind != PartKind::TextBox).map(|(id, _)| StoryRef::Part(*id)))
            .collect();
        let mut live: std::collections::BTreeSet<u32> = std::collections::BTreeSet::new();
        for sep in [&self.footnote_separators, &self.endnote_separators] {
            for blocks in [&sep.separator, &sep.continuation_separator, &sep.continuation_notice].into_iter().flatten() {
                for b in blocks {
                    edit::each_para(b, 0, &mut |p| {
                        for o in &p.objects {
                            for id in o.text_boxes() {
                                if self.parts.get(&id).is_some_and(|part| part.kind == PartKind::TextBox) && live.insert(id) {
                                    queue.push(StoryRef::Part(id));
                                }
                            }
                        }
                    });
                }
            }
        }
        let mut i = 0;
        while let Some(s) = queue.get(i).copied() {
            i += 1;
            let mut found = Vec::new();
            for b in self.story(s).into_iter().flatten() {
                edit::each_para(b, 0, &mut |p| {
                    for o in &p.objects {
                        found.extend(o.text_boxes());
                    }
                });
            }
            if let StoryRef::Part(id) = s
                && let Some(part) = self.parts.get(&id).filter(|p| p.kind == PartKind::TextBox)
                && let Some(next) = part.body.next
            {
                found.push(next);
            }
            for id in found {
                if self.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox) && live.insert(id) {
                    queue.push(StoryRef::Part(id));
                }
            }
        }
        let before = self.parts.len();
        self.parts.retain(|id, p| p.kind != PartKind::TextBox || live.contains(id));
        let gone = before - self.parts.len();
        if gone > 0 {
            // A link to a box that went ends the chain there (its id may be reused).
            let ids: std::collections::BTreeSet<u32> = self.parts.keys().copied().collect();
            for p in self.parts.values_mut() {
                if p.body.next.is_some_and(|n| !ids.contains(&n)) {
                    p.body.next = None;
                }
            }
        }
        gone
    }

    /// The chains of linked text boxes (Create Link), each in order from the box holding the
    /// text: every chain has two or more boxes. A link to a part that isn't a text box, a box
    /// already linked from another, or links running in a circle are ignored (those boxes show
    /// their own text); a chain stops after [`MAX_LINKED_BOXES`].
    pub fn text_box_chains(&self) -> Vec<Vec<u32>> {
        let is_box = |id: u32| self.parts.get(&id).is_some_and(|p| p.kind == PartKind::TextBox);
        // Who links to whom: the first box (by id) to link to a box wins.
        let mut prev: BTreeMap<u32, u32> = BTreeMap::new();
        for (id, p) in &self.parts {
            if p.kind != PartKind::TextBox {
                continue;
            }
            if let Some(n) = p.body.next.filter(|n| *n != *id && is_box(*n)) {
                prev.entry(n).or_insert(*id);
            }
        }
        let next = |id: u32| self.parts.get(&id).and_then(|p| p.body.next).filter(|n| prev.get(n) == Some(&id));
        let mut out = Vec::new();
        for (id, p) in &self.parts {
            if p.kind != PartKind::TextBox || prev.contains_key(id) || next(*id).is_none() {
                continue;
            }
            let mut chain = vec![*id];
            let mut at = *id;
            while let Some(n) = next(at) {
                if chain.len() >= MAX_LINKED_BOXES || chain.contains(&n) {
                    break;
                }
                chain.push(n);
                at = n;
            }
            out.push(chain);
        }
        out
    }

    /// The chain (see [`Document::text_box_chains`]) text box `part` belongs to, if linked.
    pub fn text_box_chain(&self, part: u32) -> Option<Vec<u32>> {
        self.text_box_chains().into_iter().find(|c| c.contains(&part))
    }

    /// The size (width, height) of the shapes showing text boxes `ids`, in any story (a group
    /// member's as the group stretches it).
    pub fn text_box_sizes(&self, ids: &std::collections::BTreeSet<u32>) -> BTreeMap<u32, (f32, f32)> {
        let mut out = BTreeMap::new();
        let stories = std::iter::once(&self.body).chain(self.parts.values().map(|p| &p.blocks));
        for blocks in stories {
            for b in blocks {
                edit::each_para(b, 0, &mut |p| {
                    for o in &p.objects {
                        match o {
                            InlineObject::Shape { story: Some(id), w, h, .. } if ids.contains(id) => {
                                out.entry(*id).or_insert((*w, *h));
                            }
                            InlineObject::Group { w, h, .. } => {
                                for (r, c) in o.group_rects(0.0, 0.0, *w, *h) {
                                    if let Some(id) = c.text_box().filter(|id| ids.contains(id)) {
                                        out.entry(id).or_insert((r[2], r[3]));
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                });
            }
        }
        out
    }

    /// Every inline object in reading order: the body's, with each text box's objects where the
    /// box is (nested boxes too, within a [`BoxBudget`]).
    pub fn objects_in_reading_order(&self, f: &mut dyn FnMut(&InlineObject)) {
        self.walk_objects(&self.body, &mut BoxBudget::default(), &mut |p, k| {
            if let Some(o) = p.objects.get(k) {
                f(o);
            }
            true
        });
    }

    /// Like [`Document::objects_in_reading_order`], with each object's paragraph and index;
    /// `f` returns whether to go into the object's text box (false: the box is left out).
    pub fn objects_in_reading_order_at(&self, f: &mut dyn FnMut(&Paragraph, usize) -> bool) {
        self.walk_objects(&self.body, &mut BoxBudget::default(), f);
    }

    /// Like [`Document::objects_in_reading_order_at`], also giving the top-level body block each
    /// object is in (for objects in text boxes, the block of the box's anchor).
    pub fn objects_in_reading_order_by_block(&self, f: &mut dyn FnMut(usize, &Paragraph, usize) -> bool) {
        let mut budget = BoxBudget::default();
        for (i, b) in self.body.iter().enumerate() {
            self.walk_objects(std::slice::from_ref(b), &mut budget, &mut |p, k| f(i, p, k));
        }
    }

    /// The footnotes and endnotes referenced inside text box story `part` (nested boxes too), in
    /// reading order.
    pub fn notes_in_text_box(&self, part: u32) -> Vec<u32> {
        let mut out = Vec::new();
        let mut budget = BoxBudget::default();
        if let Some(p) = self.parts.get(&part).filter(|p| p.kind == PartKind::TextBox)
            && budget.enter(part)
        {
            self.walk_objects(&p.blocks, &mut budget, &mut |p, k| {
                if let Some(InlineObject::NoteRef { id, .. }) = p.objects.get(k) {
                    out.push(*id);
                }
                true
            });
            budget.leave();
        }
        out
    }

    fn walk_objects(&self, blocks: &[Arc<Block>], budget: &mut BoxBudget, f: &mut dyn FnMut(&Paragraph, usize) -> bool) {
        for b in blocks {
            edit::each_para(b, 0, &mut |p| {
                for (k, o) in p.objects.iter().enumerate() {
                    if !f(p, k) {
                        continue;
                    }
                    for id in o.text_boxes() {
                        if let Some(part) = self.parts.get(&id).filter(|p| p.kind == PartKind::TextBox)
                            && budget.enter(id)
                        {
                            self.walk_objects(&part.blocks, budget, f);
                            budget.leave();
                        }
                    }
                }
            });
        }
    }

    /// `roots`, then every story their objects lead to (`follow`: an object's story id and the
    /// part kinds that count), transitively, in the order found.
    fn reachable(&self, roots: Vec<StoryRef>, follow: &dyn Fn(&InlineObject) -> Vec<(u32, &'static [PartKind])>) -> Vec<StoryRef> {
        let mut out = roots;
        let mut seen: std::collections::BTreeSet<StoryRef> = out.iter().copied().collect();
        let mut i = 0;
        while let Some(s) = out.get(i).copied() {
            i += 1;
            let mut found = Vec::new();
            for b in self.story(s).into_iter().flatten() {
                edit::each_para(b, 0, &mut |p| {
                    found.extend(p.objects.iter().flat_map(follow));
                });
            }
            for (id, kinds) in found {
                if self.parts.get(&id).is_some_and(|p| kinds.contains(&p.kind)) && seen.insert(StoryRef::Part(id)) {
                    out.push(StoryRef::Part(id));
                }
            }
        }
        out
    }

    /// A drawing id no shape uses yet (for gluing a connector to a shape that has none).
    pub fn next_shape_id(&self) -> u32 {
        let mut used = std::collections::BTreeSet::new();
        let mut see = |o: &InlineObject| {
            let mut todo = vec![o];
            while let Some(o) = todo.pop() {
                match o {
                    InlineObject::Shape { extra, .. } => _ = used.insert(extra.id),
                    InlineObject::Group { children, .. } => todo.extend(children.iter().map(|c| &c.obj)),
                    _ => {}
                }
            }
        };
        let separators = [&self.footnote_separators, &self.endnote_separators]
            .into_iter()
            .flat_map(|s| [&s.separator, &s.continuation_separator, &s.continuation_notice])
            .flatten();
        for blocks in std::iter::once(&self.body).chain(self.parts.values().map(|p| &p.blocks)).chain(separators) {
            for b in blocks {
                edit::each_para(b, 0, &mut |p| p.objects.iter().for_each(&mut see));
            }
        }
        // After the highest, or with that one taken, the first number free.
        let next = used.last().copied().unwrap_or(0).checked_add(1);
        next.or_else(|| (1..u32::MAX).find(|id| !used.contains(id))).unwrap_or(u32::MAX)
    }

    /// Change every inline object in every story (paragraphs inside tables too), copying only
    /// the blocks whose paragraphs `wants` says have objects to change.
    pub fn objects_mut(&mut self, wants: &dyn Fn(&InlineObject) -> bool, f: &mut dyn FnMut(&mut InlineObject)) {
        let mut stories: Vec<&mut Blocks> = vec![&mut self.body];
        stories.extend(self.parts.values_mut().map(|p| &mut p.blocks));
        for blocks in stories {
            for b in blocks.iter_mut() {
                let mut any = false;
                edit::each_para(b, 0, &mut |p| any |= p.objects.iter().any(wants));
                if any {
                    edit::each_para_mut(Arc::make_mut(b), 0, &mut |p| {
                        if p.objects.iter().any(wants) {
                            p.objects.iter_mut().filter(|o| wants(o)).for_each(&mut *f);
                            p.touch();
                        }
                    });
                }
            }
        }
    }

    /// In a document made here (not read from a .docx), does a complex-script property
    /// (`font_cs`, `size_cs`, `bold_cs`, `italic_cs`) fall back to its Latin value throughout: set
    /// by no style and not in the document defaults?
    pub fn complex_script_falls_back(&self) -> bool {
        !self.complex_script_from_file && complex_script_fallbacks(&self.styles).iter().any(|f| *f)
    }

    /// Word draws Thai, Arabic and the other complex scripts with the complex-script properties,
    /// which inherit on their own (`w:cs`, `w:szCs`, `w:bCs`, `w:iCs`); here an unset one falls
    /// back to the Latin value. For each one that falls back throughout
    /// ([`complex_script_falls_back`](Self::complex_script_falls_back)), copy the Latin value in
    /// wherever it is set (defaults, styles, list levels, runs, paragraph marks), so Word shows
    /// that text as it is laid out here. Properties some style sets are left alone.
    pub fn make_complex_script_explicit(&mut self) {
        if self.complex_script_from_file {
            return;
        }
        let [font, size, bold, italic] = complex_script_fallbacks(&self.styles);
        if !(font || size || bold || italic) {
            return;
        }
        let fill = |c: &mut CharProps| {
            if font && c.font_cs.is_none() {
                c.font_cs.clone_from(&c.font);
            }
            if size && c.size_cs.is_none() {
                c.size_cs = c.size;
            }
            if bold && c.bold_cs.is_none() {
                c.bold_cs = c.bold;
            }
            if italic && c.italic_cs.is_none() {
                c.italic_cs = c.italic;
            }
        };
        let styles = Arc::make_mut(&mut self.styles);
        fill(&mut styles.default_chr);
        for st in &mut styles.styles {
            fill(&mut st.chr);
            if let Some(t) = st.table.as_mut() {
                for c in t.chrs_mut() {
                    fill(c);
                }
            }
        }
        for a in &mut Arc::make_mut(&mut self.numbering).abstracts {
            for l in &mut a.levels {
                fill(&mut l.chr);
            }
        }
        let mut stories: Vec<&mut Blocks> = vec![&mut self.body];
        stories.extend(self.parts.values_mut().map(|p| &mut p.blocks));
        for blocks in stories {
            for b in blocks.iter_mut() {
                edit::each_para_mut(Arc::make_mut(b), 0, &mut |p| {
                    for r in &mut p.runs {
                        fill(&mut r.props);
                    }
                    fill(&mut p.mark);
                });
            }
        }
    }

    /// Repair every paragraph's runs (see [`Paragraph::normalize`]); for models from untrusted
    /// JSON, whose run lengths may overflow, fall short or split a character.
    pub fn normalize_runs(&mut self) {
        let mut stories: Vec<&mut Blocks> = vec![&mut self.body];
        stories.extend(self.parts.values_mut().map(|p| &mut p.blocks));
        for blocks in stories {
            for b in blocks.iter_mut() {
                edit::each_para_mut(Arc::make_mut(b), 0, &mut Paragraph::normalize);
            }
        }
    }

    /// Number of paragraphs in the body (all depths).
    pub fn paragraph_count(&self) -> usize {
        self.para_paths(StoryRef::Body).len()
    }

    /// Add a media item; returns its key (deduplicated by content).
    pub fn add_media(&mut self, bytes: Vec<u8>, ext: &str) -> String {
        let ix = &mut self.media_index;
        if ix.len != self.media.len() {
            ix.rebuild(&self.media);
        }
        if let Some(k) = ix.find(&self.media, &bytes) {
            return k;
        }
        if ix.by_bytes.contains_key(&bytes) {
            // Stale (`media` was edited directly without changing its size): look again.
            ix.rebuild(&self.media);
            if let Some(k) = ix.find(&self.media, &bytes) {
                return k;
            }
        }
        let n = self.media.len().saturating_add(1);
        let mut i = n.max(ix.next);
        let mut key = format!("image{i}.{ext}");
        while self.media.contains_key(&key) {
            i = i.saturating_add(1);
            key = format!("image{i}.{ext}");
        }
        let bytes = Arc::new(bytes);
        self.media.insert(key.clone(), bytes.clone());
        ix.by_bytes.entry(bytes).or_insert_with(|| key.clone());
        ix.len = self.media.len();
        ix.next = i.saturating_add(1);
        key
    }

    /// The value of a custom property (names compare case-insensitively, as in Word).
    pub fn custom_prop(&self, name: &str) -> Option<&str> {
        self.custom_props.iter().find(|p| p.name.eq_ignore_ascii_case(name)).map(|p| p.value.as_str())
    }

    /// Set a custom text property, replacing one of the same name in place.
    pub fn set_custom_prop(&mut self, name: &str, value: &str) {
        match self.custom_props.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
            Some(p) => {
                p.kind = "lpwstr".into();
                p.value = value.to_string();
            }
            None => self.custom_props.push(CustomProp { name: name.to_string(), kind: "lpwstr".into(), value: value.to_string(), link_target: None }),
        }
    }

    /// Remove a custom property. Returns whether it existed.
    pub fn remove_custom_prop(&mut self, name: &str) -> bool {
        let n = self.custom_props.len();
        self.custom_props.retain(|p| !p.name.eq_ignore_ascii_case(name));
        self.custom_props.len() != n
    }

    /// Ranges that stay editable while the document is protected (Restrict Editing exceptions),
    /// in document order across every story: the [`InlineObject::PermStart`]'s id, group and
    /// editor, its start (just after the marker) and its end (at the matching
    /// [`InlineObject::PermEnd`], or the end of the story when it has none).
    pub fn perm_ranges(&self) -> Vec<PermRange> {
        let mut out: Vec<PermRange> = Vec::new();
        let stories = std::iter::once(StoryRef::Body).chain(self.parts.keys().map(|k| StoryRef::Part(*k)));
        for story in stories {
            // Open ranges by id, latest last (an end closes the latest open range of its id).
            let mut open: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for path in self.para_paths(story) {
                let Some(p) = self.para(story, &path) else { continue };
                for (off, o) in p.objects_with_offsets() {
                    match o {
                        InlineObject::PermStart { id, group, editor } => {
                            let start = Pos { story, path: path.clone(), off: off + para::OBJ.len_utf8() };
                            open.entry(*id).or_default().push(out.len());
                            out.push(PermRange { id: *id, group: group.clone(), editor: editor.clone(), start: start.clone(), end: start });
                        }
                        InlineObject::PermEnd { id } => {
                            if let Some(i) = open.get_mut(id).and_then(Vec::pop)
                                && let Some(r) = out.get_mut(i)
                            {
                                r.end = Pos { story, path: path.clone(), off };
                            }
                        }
                        _ => {}
                    }
                }
            }
            // A range left open runs to the end of its story.
            let end = self.end_of(story);
            for i in open.into_values().flatten() {
                if let Some(r) = out.get_mut(i) {
                    r.end = end.clone();
                }
            }
        }
        out
    }

    /// Bookmark names in the body, in order.
    pub fn bookmarks(&self) -> Vec<(String, Pos)> {
        let mut out = Vec::new();
        for path in self.para_paths(StoryRef::Body) {
            if let Some(p) = self.para(StoryRef::Body, &path) {
                for (off, o) in p.objects_with_offsets() {
                    if let InlineObject::BookmarkStart { name } = o {
                        out.push((name.clone(), Pos { story: StoryRef::Body, path: path.clone(), off }));
                    }
                }
            }
        }
        out
    }
}

/// A range that stays editable while the document is protected; see [`Document::perm_ranges`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PermRange {
    pub id: u32,
    /// Editing group (`everyone`, `editors`…); empty when the range names an editor.
    pub group: String,
    /// The one editor the range is for; empty for a group.
    pub editor: String,
    pub start: Pos,
    pub end: Pos,
}

impl PermRange {
    /// Can everyone edit it (rather than one person or group)?
    pub fn everyone(&self) -> bool {
        self.group.eq_ignore_ascii_case("everyone")
    }
}

/// Which complex-script properties (font, size, bold, italic) no style and no document default
/// sets.
fn complex_script_fallbacks(styles: &styles::StyleSheet) -> [bool; 4] {
    let unset = |set: &dyn Fn(&CharProps) -> bool| !set(&styles.default_chr) && !styles.styles.iter().any(|s| set(&s.chr));
    [unset(&|c| c.font_cs.is_some()), unset(&|c| c.size_cs.is_some()), unset(&|c| c.bold_cs.is_some()), unset(&|c| c.italic_cs.is_some())]
}

/// Words in a generated list label: whitespace- or em/en-dash-separated tokens holding a letter
/// or digit, so a CJK label such as 第十二章 stays one word (how Word counts those is unverified).
fn count_label_words(s: &str) -> usize {
    s.split(|c: char| c.is_whitespace() || matches!(c, '\u{2014}' | '\u{2013}')).filter(|w| w.chars().any(char::is_alphanumeric)).count()
}

fn story_word_count_of(bl: &Blocks, numbering: &Numbering, styles: &styles::StyleSheet, counters: &mut numbering::Counters, depth: usize) -> usize {
    if depth > 16 {
        return 0;
    }
    let mut total = 0usize;
    for b in bl {
        match &**b {
            Block::Para(p) => {
                let n = p.props.numbering.or_else(|| styles.resolve_para(&p.props).numbering).filter(|n| n.num != 0);
                if let Some(n) = n
                    && let Some((label, def)) = counters.next_label(numbering, n.num, n.level)
                    && !matches!(def.format, section::NumFormat::Bullet | section::NumFormat::None)
                {
                    total = total.saturating_add(count_label_words(&label));
                }
                total = total.saturating_add(count_words(&p.plain_text()));
                if p.section.is_some() {
                    counters.section_break(numbering);
                }
            }
            Block::Table(t) => {
                for row in &t.rows {
                    for c in &row.cells {
                        total = total.saturating_add(story_word_count_of(&c.blocks, numbering, styles, counters, depth + 1));
                    }
                }
            }
        }
    }
    total
}

/// Words in `s`, as Word counts them: tokens separated by whitespace or an em or en dash
/// ("stopped—then" and "pages 10–12" are two and three words) that hold a letter or digit; each
/// Han ideograph and kana is a word of its own, and Thai, Lao and Khmer count by dictionary.
pub fn count_words(s: &str) -> usize {
    // The half-width voiced sound marks belong to the kana before them, not a word of their own.
    let word_char = |c: char| c.is_alphanumeric() && !matches!(c, '\u{FF9E}' | '\u{FF9F}');
    let tokens: usize = s
        // A column break (U+000E) separates like the other breaks, but isn't whitespace to Unicode.
        .split(|c: char| c.is_whitespace() || matches!(c, '\u{2014}' | '\u{2013}' | para::COLUMN_BREAK) || c == para::OBJ || is_cjk_word(c))
        .filter(|w| w.chars().any(word_char))
        .map(dictionary_words)
        .sum();
    tokens.saturating_add(s.chars().filter(|c| is_cjk_word(*c)).count())
}

/// A Han ideograph or kana letter (not CJK punctuation), which Word counts as one word.
fn is_cjk_word(c: char) -> bool {
    matches!(c,
        '\u{3005}'..='\u{3007}' // 々 〆 〇
        | '\u{3031}'..='\u{3035}' | '\u{303B}' // vertical kana repeat marks, 〻
        | '\u{3040}'..='\u{30FF}' // hiragana, katakana
        | '\u{31F0}'..='\u{31FF}' // katakana phonetic extensions
        | '\u{3400}'..='\u{4DBF}' // extension A
        | '\u{4E00}'..='\u{9FFF}' // unified ideographs
        | '\u{F900}'..='\u{FAFF}' // compatibility ideographs
        | '\u{FF66}'..='\u{FF9D}' // half-width katakana
        | '\u{1B000}'..='\u{1B16F}' // kana supplement and extended
        | '\u{20000}'..='\u{3FFFF}' // extensions B and later
    ) && c.is_alphanumeric()
}

/// Words in one whitespace-separated token: 1, or for Thai, Lao and Khmer (written without
/// spaces) the dictionary words in it, as Word counts them.
fn dictionary_words(token: &str) -> usize {
    if !token.chars().any(cluster::is_dictionary_script) {
        return 1;
    }
    // The status bar recounts the whole document on every edit, and segmenting is the slow part:
    // remember each token's count. Two generations, each bounded: when the current one is full
    // it becomes the old one (dropping the previous old one), and a hit in the old one moves
    // back, so the counts of a document that fits stay remembered as it is edited.
    #[derive(Default)]
    struct Memo {
        new: std::collections::HashMap<String, usize>,
        old: std::collections::HashMap<String, usize>,
        bytes: usize,
    }
    impl Memo {
        fn insert(&mut self, token: &str, n: usize) {
            // Bytes an entry costs: its text plus the string, count and table slot around it.
            let cost = token.len().saturating_add(64);
            if cost > GENERATION_BYTES {
                return;
            }
            if self.bytes.saturating_add(cost) > GENERATION_BYTES {
                self.old = std::mem::take(&mut self.new);
                self.bytes = 0;
            }
            self.bytes += cost;
            self.new.insert(token.to_string(), n);
        }
    }
    static MEMO: std::sync::OnceLock<std::sync::Mutex<Memo>> = std::sync::OnceLock::new();
    const GENERATION_BYTES: usize = 4 << 20;
    let memo = MEMO.get_or_init(|| std::sync::Mutex::new(Memo::default()));
    {
        let mut m = memo.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.new.get(token) {
            return *n;
        }
        if let Some(n) = m.old.remove(token) {
            m.insert(token, n);
            return n;
        }
    }
    let n = if token.chars().any(thai_words::is_thai) {
        thai_words::count(token)
    } else {
        let breaks = cluster::dictionary_breaks(token);
        let mut start = 0;
        let mut n = 0;
        for end in breaks.into_iter().chain(std::iter::once(token.len())) {
            if token.get(start..end).is_some_and(|w| w.chars().any(char::is_alphanumeric)) {
                n += 1;
            }
            start = end;
        }
        n.max(1)
    };
    memo.lock().unwrap_or_else(|e| e.into_inner()).insert(token, n);
    n
}

/// The first or last paragraph of a story, without collecting the paths of all of them.
fn story_edge(blocks: &Blocks, last: bool) -> Option<Path> {
    /// `f` over `slice` from its first item, or from its last when `last`.
    fn find<T>(slice: &[T], last: bool, mut f: impl FnMut(usize, &T) -> Option<Path>) -> Option<Path> {
        if last { slice.iter().enumerate().rev().find_map(|(i, x)| f(i, x)) } else { slice.iter().enumerate().find_map(|(i, x)| f(i, x)) }
    }
    fn edge(b: &Block, prefix: &mut Vec<u32>, depth: usize, last: bool) -> Option<Path> {
        if depth > PARA_WALK_DEPTH {
            return None;
        }
        match b {
            Block::Para(_) => Some(Path(prefix.clone())),
            Block::Table(t) => find(&t.rows, last, |r, row| {
                find(&row.cells, last, |c, cell| {
                    find(&cell.blocks, last, |i, b| {
                        let len = prefix.len();
                        prefix.extend([r as u32, c as u32, i as u32]);
                        let found = edge(b, prefix, depth + 1, last);
                        prefix.truncate(len);
                        found
                    })
                })
            }),
        }
    }
    find(blocks, last, |i, b| edge(b, &mut vec![i as u32], 0, last))
}

fn walk(bl: &Blocks, prefix: &mut Vec<u32>, out: &mut Vec<Path>, depth: usize) {
    if depth > PARA_WALK_DEPTH {
        return;
    }
    for (i, b) in bl.iter().enumerate() {
        prefix.push(i as u32);
        match &**b {
            Block::Para(_) => out.push(Path(prefix.clone())),
            Block::Table(t) => {
                for (r, row) in t.rows.iter().enumerate() {
                    for (c, cell) in row.cells.iter().enumerate() {
                        prefix.push(r as u32);
                        prefix.push(c as u32);
                        walk(&cell.blocks, prefix, out, depth + 1);
                        prefix.pop();
                        prefix.pop();
                    }
                }
            }
        }
        prefix.pop();
    }
}

fn text_of(bl: &Blocks, out: &mut String, depth: usize, final_only: bool) {
    if depth > 16 {
        return;
    }
    for b in bl {
        match &**b {
            Block::Para(p) => {
                out.push_str(&if final_only { p.final_text() } else { p.plain_text() });
                out.push('\n');
            }
            Block::Table(t) => {
                for row in &t.rows {
                    let mut cells = Vec::new();
                    for c in &row.cells {
                        let mut s = String::new();
                        text_of(&c.blocks, &mut s, depth + 1, final_only);
                        cells.push(s.trim_end_matches('\n').replace('\n', " "));
                    }
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
        }
    }
}

fn story_text_of(bl: &Blocks, out: &mut String, depth: usize, read: &dyn Fn(&Paragraph) -> String) {
    if depth > 16 {
        return;
    }
    for block in bl {
        match &**block {
            Block::Para(para) => {
                out.push_str(&read(para));
                out.push('\n');
            }
            Block::Table(table) => {
                for row in &table.rows {
                    let cells: Vec<_> = row
                        .cells
                        .iter()
                        .map(|cell| {
                            let mut text = String::new();
                            story_text_of(&cell.blocks, &mut text, depth + 1, read);
                            text.trim_end_matches('\n').replace('\n', " ")
                        })
                        .collect();
                    out.push_str(&cells.join("\t"));
                    out.push('\n');
                }
            }
        }
    }
}

#[cfg(test)]
mod word_count_tests {
    use super::*;

    #[test]
    fn words_split_at_dashes_and_each_ideograph_counts() {
        assert_eq!(count_words("stopped\u{2014}then"), 2);
        assert_eq!(count_words("pages 10\u{2013}12"), 3);
        assert_eq!(count_words("well-known don't"), 2);
        assert_eq!(count_words("漢字かな"), 4);
        assert_eq!(count_words("Word 文書 2"), 4);
        // Thai still counts by dictionary words.
        assert_eq!(count_words("ภาษาไทย"), count_words("ภาษา ไทย"));
    }

    #[test]
    fn a_new_shape_number_clears_shapes_in_nested_groups() {
        let mut d = Document::new();
        assert_eq!(d.next_shape_id(), 1);
        let extra = connector::ShapeExtra { id: u32::MAX, ..Default::default() };
        let shape = InlineObject::Shape {
            kind: para::ShapeKind::Rectangle,
            w: 10.0,
            h: 10.0,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float: Default::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra,
        };
        d.insert_object(&Pos::body(0, 0), shape, &CharProps::default()).unwrap();
        assert_eq!(d.next_shape_id(), 1, "past the last number the first free one is used");
    }
}

#[cfg(test)]
mod tests;
