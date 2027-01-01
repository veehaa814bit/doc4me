//! The editing session: document, selection, undo/redo, layout, view state.

use std::sync::{Arc, OnceLock};

/// The system locale (BCP 47 tag) the shell found at startup, for Numeral › System.
static SYSTEM_LOCALE: OnceLock<String> = OnceLock::new();

/// Tell the engine the system locale (the shell calls this once at startup; layout never reads
/// the environment). Headless sessions without it show Western digits for Numeral › System.
pub fn set_system_locale(tag: &str) {
    let _ = SYSTEM_LOCALE.set(tag.to_string());
}

pub(crate) fn system_locale() -> Option<&'static str> {
    SYSTEM_LOCALE.get().map(String::as_str)
}

use doc4me_doc::edit::Fragment;
use doc4me_doc::props::CharProps;
use doc4me_doc::{Document, Path, Pos, StoryRef};
use doc4me_layout::{DocLayout, LayoutCache, LayoutOptions, NumeralMode, ViewMode};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{CmdError, Registry};

/// A selection: anchor (where it started) and focus (where the caret is).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Selection {
    pub anchor: Pos,
    pub focus: Pos,
}

impl Selection {
    pub fn caret(p: Pos) -> Self {
        Selection { anchor: p.clone(), focus: p }
    }
    pub fn is_collapsed(&self) -> bool {
        self.anchor == self.focus
    }
    /// (start, end) in document order.
    pub fn ordered(&self) -> (Pos, Pos) {
        if self.anchor <= self.focus { (self.anchor.clone(), self.focus.clone()) } else { (self.focus.clone(), self.anchor.clone()) }
    }
}

/// A table's explicitly selected cells. The stream endpoints alone cannot represent an empty
/// cell or a column without including the intervening cells in other columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableSelection {
    pub sel: Selection,
    pub story: StoryRef,
    pub table: Path,
    pub cells: std::collections::BTreeSet<(usize, usize)>,
    pub whole_table: bool,
}

/// A column (block) selection: the same x range on every line between two corners.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnBlock {
    /// The stream selection the block was made with (its corners). The block is current only
    /// while `Session::sel` still equals it, so any ordinary caret move or selection drops it.
    pub sel: Selection,
    /// Page x of the anchor and focus corners (points); the block spans the range between.
    pub anchor_x: f32,
    pub focus_x: f32,
    /// One `(start, end)` per line, in document order, each inside one paragraph.
    pub segments: Vec<(Pos, Pos)>,
}

/// Read Mode › Page Color: the paper behind the pages. Session-only (never saved).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadPageColor {
    #[default]
    None,
    Sepia,
    Inverse,
}

/// Read Mode › Layout: whole pages side by side, or one page fitted to the window's height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReadLayout {
    #[default]
    Columns,
    OnePage,
}

fn default_web_width() -> f32 {
    800.0
}

fn styles_dock_or_right<S: serde::Serializer>(dock: &Option<String>, out: S) -> Result<S::Ok, S::Error> {
    out.serialize_str(dock.as_deref().unwrap_or("right"))
}

/// View state that commands can change (ribbon View tab, status bar).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewState {
    pub zoom: f32,
    pub mode: ViewMode,
    pub read_mode: bool,
    pub focus_mode: bool,
    #[serde(default)]
    pub full_screen_view: bool,
    pub marks: bool,
    pub ruler: bool,
    /// Which rulers show while `ruler` is on; both unless one was turned off on its own.
    #[serde(default = "on")]
    pub ruler_horizontal: bool,
    #[serde(default = "on")]
    pub ruler_vertical: bool,
    /// View › Show › Gridlines: the drawing grid over the page's text area (on screen only).
    pub gridlines: bool,
    /// View › Show › Text Boundaries: outline the text area inside the page margins (screen only).
    #[serde(default)]
    pub text_boundaries: bool,
    /// Table Layout › View Gridlines: outlines of table cells (on screen only); on by default, as in Word.
    #[serde(default = "on")]
    pub table_gridlines: bool,
    pub nav_pane: bool,
    pub styles_pane: bool,
    /// Where the Styles pane sits: `right` (the default), `left` or `float`.
    #[serde(default, serialize_with = "styles_dock_or_right")]
    pub styles_pane_dock: Option<String>,
    /// View › Show › Formatting Pane (session UI preference).
    #[serde(default)]
    pub format_pane: bool,
    /// View › Show › Table Pane (session UI preference).
    #[serde(default)]
    pub table_pane: bool,
    /// View › Show › Object Pane (session UI preference).
    #[serde(default)]
    pub object_pane: bool,
    /// Style Inspector pane (Home › Styles).
    #[serde(default)]
    pub style_inspector: bool,
    pub comments_pane: bool,
    /// The Clipboard pane (Home › Clipboard): items collected by Copy and Cut.
    #[serde(default)]
    pub clipboard_pane: bool,
    /// SmartArt Design › Text Pane: the selected SmartArt graphic's items as an editable outline.
    #[serde(default)]
    pub smart_art_pane: bool,
    /// The Accessibility pane (Review › Check Accessibility): the checker's findings.
    #[serde(default)]
    pub accessibility_pane: bool,
    /// The Alt Text pane (Picture/Shape Format › Alt Text): the selected object's or table's alt text.
    #[serde(default)]
    pub alt_text_pane: bool,
    pub multi_page: bool,
    /// Multiple Pages laid out like an open book: the cover alone on the right, then facing pairs.
    #[serde(default)]
    pub book_pages: bool,
    /// One Page or Page Width was chosen last: keep one page per row when a typed or wheel zoom replaces the fit mode.
    #[serde(default)]
    pub single_column: bool,
    /// Zoom to fit: "pageWidth", "onePage", "multiplePages", or empty.
    pub fit: String,
    #[serde(skip, default = "default_web_width")]
    pub web_width: f32,
    /// Transient viewport metrics for reading pagination; never saved in a document or preferences.
    #[serde(skip, default = "default_read_width")]
    pub read_width: f32,
    #[serde(skip, default = "default_read_height")]
    pub read_height: f32,
    /// Reader-only layout controls; they are neither document formatting nor saved UI prefs.
    /// `None` chooses responsive column width and keeps the document's line spacing.
    #[serde(skip)]
    pub read_column_width: Option<f32>,
    #[serde(skip, default = "default_read_zoom")]
    pub read_zoom: f32,
    #[serde(skip)]
    pub read_line_spacing: Option<f32>,
    #[serde(skip)]
    pub read_page_color: ReadPageColor,
    #[serde(skip)]
    pub read_layout: ReadLayout,
    pub dark_mode: bool,
    pub show_markup: bool,
    pub track_changes_pane: bool,
    /// Check spelling and grammar as you type.
    pub proofing: bool,
    /// How digits look on screen (Word › File › Options › Advanced › Numeral).
    #[serde(default)]
    pub numeral: NumeralMode,
    /// Review › Hide Ink: ink strokes aren't shown on screen (they stay in the document).
    #[serde(default)]
    pub hide_ink: bool,
    /// Draw tab: the tool dragging on the page uses, and each pen's colour and thickness.
    #[serde(default)]
    pub draw: crate::cmd::draw::DrawState,
    /// Show field codes instead of their results (`view.fieldCodes`, Alt+F9).
    #[serde(default)]
    pub field_codes: bool,
    /// Grey behind legacy form fields on screen (Developer › Legacy Tools › Form Field Shading;
    /// on by default, as in Word).
    #[serde(default = "on")]
    pub form_shading: bool,
    /// Print Layout › Hide White Space: pages run together, the top and bottom margins (with
    /// headers and footers) between pages collapse to a thin line. On screen only; the layout
    /// and page count are unchanged.
    #[serde(default)]
    pub hide_white_space: bool,
    /// Outline view: collapsed headings, Show Level, first lines, text formatting.
    #[serde(default)]
    pub outline: crate::cmd::outline::OutlineState,
    /// Developer › Design Mode: every content control shows its frame and title.
    #[serde(default)]
    pub design_mode: bool,
    /// View › Window › Full Screen (F11): the front end carries this to the window.
    #[serde(default)]
    pub full_screen: bool,
    /// Header & Footer › Show Document Text. Session-only display preference.
    #[serde(default = "on")]
    pub hf_document_text: bool,
}

fn on() -> bool {
    true
}

fn default_read_width() -> f32 {
    300.0
}

fn default_read_height() -> f32 {
    500.0
}

fn default_read_zoom() -> f32 {
    1.0
}

impl ViewState {
    /// Whether the window fills the screen: Full Screen, Focus or Full Screen View.
    pub fn fills_screen(&self) -> bool {
        self.full_screen || self.focus_mode || self.full_screen_view
    }
}

impl Default for ViewState {
    fn default() -> Self {
        ViewState {
            zoom: 1.0,
            mode: ViewMode::Print,
            read_mode: false,
            focus_mode: false,
            full_screen_view: false,
            marks: false,
            ruler: true,
            ruler_horizontal: true,
            ruler_vertical: true,
            gridlines: false,
            text_boundaries: false,
            table_gridlines: true,
            nav_pane: false,
            styles_pane: false,
            styles_pane_dock: None,
            format_pane: false,
            table_pane: false,
            object_pane: false,
            style_inspector: false,
            comments_pane: false,
            clipboard_pane: false,
            smart_art_pane: false,
            accessibility_pane: false,
            alt_text_pane: false,
            multi_page: false,
            book_pages: false,
            single_column: false,
            fit: String::new(),
            web_width: default_web_width(),
            read_width: default_read_width(),
            read_height: default_read_height(),
            read_column_width: None,
            read_zoom: default_read_zoom(),
            read_line_spacing: None,
            read_page_color: ReadPageColor::None,
            read_layout: ReadLayout::Columns,
            dark_mode: false,
            show_markup: true,
            track_changes_pane: false,
            proofing: true,
            numeral: NumeralMode::default(),
            hide_ink: false,
            draw: Default::default(),
            field_codes: false,
            form_shading: true,
            hide_white_space: false,
            outline: Default::default(),
            design_mode: false,
            full_screen: false,
            hf_document_text: true,
        }
    }
}

/// Find/replace state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct FindState {
    pub query: String,
    pub replace: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
    /// Word's "Use wildcards" (#543).
    pub wildcards: bool,
    /// Take Find what literally: no `^` codes (`special: false`).
    pub literal: bool,
    pub match_prefix: bool,
    pub match_suffix: bool,
    pub ignore_punct: bool,
    pub ignore_space: bool,
    /// Exception words: a match inside one of them is skipped.
    pub except: Vec<String>,
    /// Whole words with Thai in them end where the dictionary word breaker says.
    pub thai_words: bool,
    /// Sounds like (Japanese) and its options.
    pub fuzzy: crate::cmd::find_pattern::Fuzzy,
    /// Matches from the last search: (start, end). [`Session::find_results`] gives them for the
    /// document as it is now.
    #[serde(skip)]
    pub results: Vec<(Pos, Pos)>,
    /// What `results` were found in.
    #[serde(skip)]
    pub found_in: Option<find_results::FoundIn>,
    pub current: usize,
    /// Reading Highlight: mark every match of `query` in the body.
    pub highlight: bool,
    /// Highlighted matches, for the document revision they were found in.
    #[serde(skip)]
    pub highlights: Option<(u64, Vec<(Pos, Pos)>)>,
}

/// Whether `before` in `bare` and `after` in `inked`, the same document with one more pen stroke,
/// are the same place in the text.
fn same_place_after_stroke(bare: &Document, inked: &Document, before: &Pos, after: &Pos) -> bool {
    if before.story != after.story || before.path != after.path {
        return false;
    }
    if before.story != StoryRef::Body {
        return before.off == after.off;
    }
    let (Some(p), Some(q)) = (bare.para_at(before), inked.para_at(after)) else { return false };
    if p.text == q.text && p.objects == q.objects {
        return before.off == after.off;
    }
    // The stroke is in this paragraph: a place behind it moved along by its character.
    let Some(at) = stroke_offset(p, q) else { return false };
    let shift = if before.off > at { doc4me_doc::para::OBJ.len_utf8() } else { 0 };
    before.off.saturating_add(shift) == after.off
}

/// Where in `inked` the one drawing is that `bare`, otherwise the same paragraph, does not have.
fn stroke_offset(bare: &doc4me_doc::Paragraph, inked: &doc4me_doc::Paragraph) -> Option<usize> {
    let index = bare.objects.iter().zip(&inked.objects).position(|(a, b)| a != b).unwrap_or(bare.objects.len());
    let mut rest = inked.objects.iter();
    let head: Vec<_> = rest.by_ref().take(index).collect();
    let stroke = rest.next()?;
    // The same drawing twice in a row: which of them is new can't be told.
    if !matches!(stroke, doc4me_doc::para::InlineObject::Shape { .. }) || head.last() == Some(&stroke) || !rest.eq(bare.objects.iter().skip(index)) {
        return None;
    }
    let at = inked.text.match_indices(doc4me_doc::para::OBJ).nth(index).map(|(at, _)| at)?;
    let (before, after) = (bare.text.split_at_checked(at)?, inked.text.split_at_checked(at)?);
    (before.0 == after.0 && after.1.strip_prefix(doc4me_doc::para::OBJ) == Some(before.1)).then_some(at)
}

#[derive(Clone)]
struct Undo {
    label: String,
    doc: Document,
    sel: Selection,
    table_selection: Option<Arc<TableSelection>>,
    /// Formatting waiting at the caret (Bold with nothing selected), so Undo takes it back too.
    pending: Option<CharProps>,
    /// [`Session::pending_at`] then.
    pending_at: Option<Pos>,
    /// Bold waiting at the math caret of the equation there ([`MathEdit::bold`]).
    math_bold: Option<(Pos, bool)>,
}

/// A footnote or endnote number is raised by its character style; text typed after it is body text.
fn without_note_style(mut props: CharProps) -> CharProps {
    if matches!(props.style.as_deref(), Some("FootnoteReference" | "EndnoteReference")) {
        props.style = None;
    }
    props
}

/// Whether two cell selections are one and the same (or both none): no command chose cells since.
fn same_cells(a: &Option<Arc<TableSelection>>, b: &Option<Arc<TableSelection>>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => Arc::ptr_eq(a, b),
        (None, None) => true,
        _ => false,
    }
}

/// A selection widened to whole cells or rows (`cmd::table::extend_selection`), and where it
/// really runs.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Widened {
    /// The selection it became; this is current while `Session::sel` still equals it.
    pub sel: Selection,
    /// Where it was really extended from and to: extending it again goes on from here.
    pub ends: Selection,
}

/// What [`Session::restore`] needs to take commands back exactly: the document, the selection,
/// the undo and redo stacks (also the oldest undo steps the undo limit pushes out meanwhile), the
/// open typing group, a pending [`Session::join_next_undo`] and the dirty flag. See
/// [`Session::edit_snapshot`].
pub struct EditSnapshot {
    doc: Document,
    sel: Selection,
    table_selection: Option<Arc<TableSelection>>,
    history_len: usize,
    /// `Session::undo_evicted` when the snapshot was taken.
    evicted: u64,
    /// The oldest undo steps, kept only when the stack is near its limit (the commands that
    /// follow may push them out); at most [`SNAPSHOT_HEAD`].
    head: Vec<Arc<Undo>>,
    redo: Vec<Arc<Undo>>,
    typing_open: bool,
    join_next: bool,
    joinable: bool,
    dirty: bool,
    /// The formatting waiting for the next typed text, and where Backspace carried it over.
    pending: Option<CharProps>,
    pending_at: Option<Pos>,
}

/// Undo steps that the commands run between [`Session::edit_snapshot`] and [`Session::restore`]
/// may push out of a full stack and still come back.
const SNAPSHOT_HEAD: usize = 4;

impl EditSnapshot {
    /// The document when the snapshot was taken.
    pub fn doc(&self) -> &Document {
        &self.doc
    }
    /// The dirty flag then.
    pub fn dirty(&self) -> bool {
        self.dirty
    }
    /// The number of undo steps then.
    pub fn undo_depth(&self) -> usize {
        self.history_len
    }
}

/// Most bytes of text the queued front-end requests hold together (the newest is always kept).
const MAX_UI_REQUEST_BYTES: usize = 2 << 20;

/// About how many bytes `v` holds: its strings, and a few for every other value.
fn value_bytes(v: &Value) -> usize {
    match v {
        Value::String(s) => s.len(),
        Value::Array(a) => 8 + a.iter().map(value_bytes).sum::<usize>(),
        Value::Object(o) => 8 + o.iter().map(|(k, v)| k.len() + value_bytes(v)).sum::<usize>(),
        _ => 8,
    }
}

#[path = "session/documents.rs"]
mod documents;
mod find_results;
pub use find_results::FindKey;
mod follow;
mod views;
pub use documents::{DocInfo, DocState, MAX_DOCUMENTS};
pub use views::{Preview, WindowView};

/// Most pending front-end requests a session keeps.
pub const MAX_UI_REQUESTS: usize = 64;

/// The layout kept with what it was made from.
type LaidOut = Option<(
    u64,
    f32,
    f32,
    ViewMode,
    Option<u32>,
    Arc<DocLayout>,
    bool,
    Option<doc4me_layout::outline::OutlineView>,
    (bool, bool),
    (NumeralMode, Option<doc4me_layout::TypingWord>, Option<(Arc<str>, Arc<str>)>),
)>;

/// An editing session.
pub struct Session {
    pub doc: Document,
    pub sel: Selection,
    pub member: Option<crate::cmd::canvas::CanvasMember>,
    pub view: ViewState,
    /// Session-only Editing menu mode that refuses document edits without changing protection.
    pub view_only: bool,
    /// Formatting picked with a collapsed caret, applied to the next typed text.
    pub pending: Option<CharProps>,
    /// Where `pending` applies, when Backspace carried it over from the character it deleted: text
    /// typed there takes that formatting, as in Word. `None` for formatting set at the caret.
    pub(crate) pending_at: Option<Pos>,
    /// Most recent text highlight palette color in this session.
    pub last_highlight: doc4me_doc::props::Highlight,
    pub path: Option<std::path::PathBuf>,
    /// How the document's own file looked when it was opened or last saved here, so AutoSave can
    /// tell that another program changed it ([`crate::io::file_stamp`]).
    pub disk_stamp: Option<crate::io::FileStamp>,
    /// Name chosen for a document not saved yet; a file name, not document metadata or undo state.
    pub file_name: Option<String>,
    pub dirty: bool,
    pub clipboard: Option<Fragment>,
    /// The document the clipboard's content was copied from ([`Session::document_id`]).
    pub clipboard_doc: Option<u64>,
    /// AutoFormat and review each change: what Review AutoFormat Changes can reject.
    pub autoformat_review: Option<crate::cmd::autoformat::AutoFormatReview>,
    /// A tracked cut the next paste can turn into a move (see `cmd::moves`).
    pub pending_move: Option<crate::cmd::moves::PendingMove>,
    /// F2 / Shift+F2 (Move Text / Copy Text): the text Enter moves or copies to the caret.
    pub move_text: Option<crate::cmd::edit::MoveText>,
    /// Ctrl+Alt+5: floating shape navigation, where Tab goes from shape to shape.
    pub shape_nav: bool,
    /// Plain text mirror of the clipboard (for the system clipboard).
    pub clipboard_text: String,
    /// The token of the last copy handed to the system clipboard ([`crate::clip_transfer`]):
    /// clipboard HTML carrying it is this session's own copy.
    pub clipboard_token: Option<String>,
    /// Items collected by Copy and Cut this session, for the Clipboard pane.
    pub clip_history: crate::cmd::edit::ClipHistory,
    pub find: FindState,
    /// Page x the caret tries to keep on Up/Down.
    pub goal_x: Option<f32>,
    /// Page the caret was last on (headers/footers repeat on many pages).
    pub page_hint: usize,
    /// Header/footer stories created during this session; empty ones can be discarded on close.
    pub(crate) new_header_parts: Vec<u32>,
    /// The body selection a header or footer was entered from, where Close Header and Footer returns.
    pub(crate) hf_return: Option<Selection>,
    /// View › Markdown Source: its text, while it is open.
    pub md_source: Option<crate::cmd::md_source::MdSource>,
    /// A Markdown file's own text, so Save can write it unchanged.
    pub md_file: crate::cmd::md_source::FileText,
    /// The table change Next / Previous Change selected ([`crate::cmd::review::ReviewTarget`]).
    pub(crate) review_target: Option<crate::cmd::review::ReviewTarget>,
    pub registry: Arc<Registry>,
    /// Author name for comments and tracked changes.
    pub author: String,
    /// Initials for comments (File › Options › General); empty = the name's initials.
    pub initials: String,
    /// Format painter: copied formatting waiting to be applied (and whether it stays on).
    pub painter: Option<(CharProps, Option<doc4me_doc::props::ParaProps>, bool)>,
    /// What Copy Formatting (or the brush) last picked up, for Paste Formatting: it stays until
    /// something else is copied. No paragraph formatting when only part of a paragraph was picked.
    pub copied_format: Option<(CharProps, Option<doc4me_doc::props::ParaProps>)>,
    /// Last message for the status bar / agents.
    pub status: String,
    /// Undo and redo steps. Shared so `run` can snapshot both stacks cheaply (a pointer per
    /// step) and put them back exactly when a command fails.
    history: Vec<Arc<Undo>>,
    /// Undo steps dropped so far because of the undo limit.
    undo_evicted: u64,
    /// The newest automatic capital, whose undo makes an AutoCorrect exception.
    pub(crate) autocap: Option<crate::cmd::tools::AutoCap>,
    redo: Vec<Arc<Undo>>,
    /// Typing is coalesced into one undo step until something else happens.
    typing_open: bool,
    /// The word being typed ([`LayoutOptions::typing_word`]).
    typing: Option<TypedWord>,
    /// Whether the running command left an equation: an arrow key then moves on past it.
    pub(crate) math_left: bool,
    /// The next mutating command joins the previous undo step (later frames of a drag).
    /// Whether the last edit left an undo step a joined one can merge into: one that changed
    /// nothing leaves none.
    joinable: bool,
    /// A command that is an undo step is running: the commands it runs belong to that step.
    in_step: bool,
    join_next: bool,
    /// The command running now only read its settings ([`Session::only_read`]).
    only_read: bool,
    rev: u64,
    /// Which document this is: changes when [`Session::set_document`] replaces it (open, new,
    /// mail merge, recover), never on an edit.
    document_id: u64,
    cache: LayoutCache,
    /// (revision, width, read height, view, read line spacing, layout, proofing, outline,
    /// (deletions left out, body deletions in balloons), numeral display).
    layout: LaidOut,
    /// Picture edits: edited media key → original media key (Reset Picture).
    pub originals: std::collections::HashMap<String, String>,
    protect_exceptions: std::sync::Mutex<Option<((u64, u64, String), bool)>>,
    /// The effect, style and border drawn on pictures, by the media key of the result.
    pub picture_looks: std::collections::HashMap<String, crate::cmd::objects::PictureLook>,
    /// Last mutating command (Repeat).
    pub last_command: Option<(String, Value)>,
    /// Macro being recorded: (name, steps).
    pub recording: Option<(String, Vec<(String, Value)>)>,
    pub macros: std::collections::BTreeMap<String, Vec<(String, Value)>>,
    /// Saved versions: (label, date, document).
    pub versions: Vec<(String, String, Document)>,
    /// Quick Parts / AutoText entries.
    pub building_blocks: std::collections::BTreeMap<String, Fragment>,
    pub autosave: bool,
    /// Citation style: APA, MLA, Chicago, IEEE.
    pub bib_style: String,
    /// Mail merge data source and preview.
    pub merge: crate::cmd::mailings::MergeState,
    /// Requests from commands to the UI (open a dialog, scroll…), drained by the front end.
    pub ui_requests: Vec<Value>,
    /// The front end has windows to arrange (the app). Headless, the commands that need them are
    /// refused rather than doing nothing.
    pub has_windows: bool,
    /// Read Aloud player (Review › Speech).
    pub read_aloud: crate::speech::ReadAloud,
    /// Preferences the front end saves between runs.
    pub prefs: Prefs,
    /// Where the Normal template (the saved formatting of new documents) is kept. None without a
    /// front end that has a place for it: the defaults then live in `prefs`, for this session.
    pub normal_store: Option<Arc<dyn crate::normal_template::NormalStore>>,
    /// The template last read and the bytes it was in.
    pub(crate) template_read: std::cell::RefCell<Option<(Vec<u8>, Document)>>,
    /// Changes to the Normal template asked for by the command running now.
    pub(crate) pending_template: Vec<crate::cmd::defaults::TemplateEdit>,
    /// How many commands are running, one inside the other.
    run_depth: usize,
    /// The platform's region. `Prefs::region` overrides this.
    pub system_region: doc4me_geom::Region,
    /// Custom keyboard shortcuts (`tools.customizeKeyboard`); the front end saves them too.
    pub keymap: crate::KeyMap,
    /// Custom ribbon and Quick Access Toolbar (`tools.customizeRibbon`); the front end saves it too.
    pub ribbon: crate::RibbonLayout,
    /// The language new blank documents (and opened plain text) are written in, a BCP 47 tag;
    /// `None` is Doc4Me's default, US English. The front end sets it from the interface
    /// language with [`Session::set_editing_language`] (a Polish interface writes Polish).
    pub editing_lang: Option<String>,
    /// Editing inside an equation: which one and the caret in it.
    pub math: Option<MathEdit>,
    /// Equations are typed in LaTeX rather than the linear format.
    pub math_latex: bool,
    /// Text typed into equations is normal (non-math) text.
    pub math_normal_text: bool,
    /// The password Word documents are saved with (File › Info › Protect Document › Encrypt with
    /// Password, `file.encrypt`); `None` saves them unencrypted. Kept from a password-protected
    /// file that was opened, cleared when the document is replaced.
    pub password: Option<crate::io::Password>,
    /// Desktop recovery store; the browser never writes files implicitly.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) recovery: Option<crate::recovery::Recovery>,
    /// More pictures and shapes selected along with the one the selection holds (Shift+click),
    /// for Group. Cleared by any edit or selection change other than adding to it.
    pub also_selected: Vec<Pos>,
    /// Column (block) selection, if one was made (see [`Session::column_segments`]).
    pub column: Option<ColumnBlock>,
    /// Cell selection made by Table Layout › Select, valid while its endpoints still match.
    pub table_selection: Option<Arc<TableSelection>>,
    /// A selection widened to whole cells or rows, and where it really runs ([`Session::sel_ends`]).
    pub(crate) widened: Option<Widened>,
    /// Column selection mode (Ctrl+Shift+F8): caret movement extends the block.
    pub column_mode: bool,
    /// Extend mode (F8): caret movement and clicks extend the selection until Esc or an edit.
    pub extend_mode: bool,
    /// Where followed hyperlinks left from, latest last (Back, Alt+Left), and where Back left
    /// from (Forward, Alt+Right); at most [`LINK_HISTORY`] each.
    link_back: Vec<Pos>,
    link_forward: Vec<Pos>,
    /// Where the last edits happened, oldest first (at most [`EDIT_MARKS`]), for Go Back
    /// (Shift+F5). Positions aren't mapped through later edits; they're clamped when used.
    edit_marks: Vec<Pos>,
    /// How many Go Back presses since the last edit (which place comes next).
    go_back_step: usize,
    /// The number in an untitled document's name (`Document2`); 0 for one opened from a file.
    untitled: u32,
    /// The revision the document was made at: a blank one still there is untouched.
    made_rev: u64,
    /// The document's own recovery copy.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) recovery_slot: crate::recovery::Slot,
    /// The open documents that aren't the active one (see [`documents`]).
    others: Vec<DocState>,
    /// Every open document's id, in the order they were opened.
    order: Vec<u64>,
    /// Untitled documents made so far.
    untitled_count: u32,
    /// A dialog's own document, swapped in to draw (Modify Style › Format…): the host doesn't take
    /// it for a switch to another open document.
    pub stand_in: bool,
}

/// The number of edit locations Go Back cycles through (Word: four).
const EDIT_MARKS: usize = 4;

/// How many hyperlink jumps Back and Forward remember.
const LINK_HISTORY: usize = 32;

/// A document's theme as Design › Set as Default saves it for new documents.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DefaultTheme {
    pub name: String,
    pub major_font: String,
    pub minor_font: String,
    pub colors: Vec<doc4me_doc::Rgb>,
}

impl DefaultTheme {
    pub(crate) fn of(s: &doc4me_doc::Settings) -> DefaultTheme {
        DefaultTheme {
            name: s.theme_name.clone(),
            major_font: s.major_font.clone(),
            minor_font: s.minor_font.clone(),
            colors: s.theme_colors.clone(),
        }
    }

    /// Gives `s` this theme. Settings files can be edited by hand: a blank font or a colour list
    /// of the wrong length keeps the built-in one.
    pub(crate) fn apply(&self, s: &mut doc4me_doc::Settings) {
        let usable = |v: &str| !v.trim().is_empty() && v.len() <= 255 && !v.chars().any(char::is_control);
        for (to, from) in [(&mut s.theme_name, &self.name), (&mut s.major_font, &self.major_font), (&mut s.minor_font, &self.minor_font)] {
            if usable(from) {
                to.clone_from(from);
            }
        }
        if self.colors.len() == s.theme_colors.len() {
            s.theme_colors.clone_from(&self.colors);
        }
    }
}

/// Word's hidden bookmark at the last edit, written on save: Shift+F5 right after opening goes
/// there.
pub const GO_BACK_MARK: &str = "_GoBack";

/// Ignore a malformed saved language tag without discarding the other preferences.
fn lenient_language<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(value.as_str().and_then(doc4me_proof::lang::normalize_tag))
}

/// The equation being edited.
#[derive(Clone, Debug, PartialEq)]
pub struct MathEdit {
    /// The equation object (its U+FFFC).
    pub at: Pos,
    /// The caret inside it.
    pub pos: doc4me_doc::math_edit::MathPos,
    /// Bold chosen at the caret for what is typed next; `None` follows the text before it.
    pub bold: Option<bool>,
}

/// Editing preferences that persist between runs (the front end saves and restores them).
/// File › Options sets most of them (`file.options`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    /// Word Count includes text boxes, footnotes and endnotes (Word's default).
    pub count_notes: bool,
    /// Track Changes Options: what markup shows and how revisions are drawn (per user, as in
    /// Word).
    pub markup: doc4me_layout::display::MarkupOptions,
    /// File › Print / Export: Print Markup. PDFs, prints and page images show comments in
    /// balloons beside each page and tracked changes as marked up; HTML, Markdown and text
    /// copies end with the comments (`file.printMarkup`).
    pub print_markup: bool,
    /// Language › Detect language automatically (per user, as in Word).
    pub detect_language: bool,
    /// Typing over a selection replaces it; off, the typed text goes in front of it.
    pub typing_replaces_selection: bool,
    /// The Insert key switches overtype on and off.
    pub insert_key_overtype: bool,
    /// Overtype: typed characters replace the ones after the caret.
    pub overtype: bool,
    /// The unit rulers and dialogs show lengths in.
    pub units: doc4me_geom::Unit,
    /// Follow the region for measurement units instead of the explicit `units` value, as until a
    /// unit is chosen.
    pub units_auto: bool,
    /// A user-selected region; `None` follows the system region.
    pub region: Option<String>,
    /// A folder searched for Hunspell dictionaries before the system locations; `None` searches
    /// only the system locations.
    pub dictionaries_folder: Option<String>,
    /// The text file that keeps the user dictionary (one word per line), when one is chosen.
    pub custom_dictionary: Option<String>,
    /// Words pasted right after a sentence get the space it is missing.
    pub paste_adjusts_spacing: bool,
    /// Formatting marks shown even while Show/Hide ¶ is off.
    pub marks: doc4me_layout::display::FormattingMarks,
    /// Mark grammar errors as you type (with Check spelling as you type on).
    pub mark_grammar: bool,
    pub ignore_uppercase: bool,
    /// Numbering and Bullets leave blank paragraphs between text unnumbered.
    pub skip_blank_list_paragraphs: bool,
    /// Preferred zoom for new and opened documents; absent keeps the view's.
    #[serde(deserialize_with = "lenient_default_zoom")]
    pub default_zoom: Option<doc4me_doc::Zoom>,
    /// Prefer `default_zoom` even when the document records a zoom of its own.
    pub override_document_zoom: bool,
    pub ignore_numbers: bool,
    pub ignore_internet: bool,
    /// AutoCorrect Options: replacements, capitalization and AutoFormat As You Type (per user, as
    /// in Word). A damaged saved value reads as the defaults.
    #[serde(deserialize_with = "crate::cmd::tools::lenient_autocorrect")]
    pub autocorrect: crate::cmd::tools::AutoCorrectPrefs,
    /// Insert Caption › AutoCaption: captions added as tables and pictures are inserted (per user,
    /// as in Word).
    #[serde(deserialize_with = "crate::cmd::references::lenient_auto_caption")]
    pub auto_caption: Vec<crate::cmd::references::AutoCaption>,
    /// Equation Options › Recognized Functions: the names set upright as functions when an
    /// equation builds up (per user, as in Word); `None`, the built-in list.
    pub math_functions: Option<Vec<String>>,
    /// Table of Authorities › Category…: the names of categories 1–16 the user changed (per
    /// user, as Word keeps them in Normal); empty or blank entries are Word's names.
    pub toa_categories: Vec<String>,
    /// Writing Style › Settings (Grammar Settings): the grammar rules turned off, by name
    /// (`capitalization`, `repeated`, `wordForms`, `punctuation`, `spacing`; see
    /// [`crate::cmd::options::GRAMMAR_RULES`]).
    pub grammar_off: Vec<String>,
    /// File › Options › Advanced › Cut, copy, and paste: what Paste keeps when the content comes
    /// from this document, from another document, or from another program.
    pub paste_same: PasteMode,
    pub paste_between: PasteMode,
    pub paste_other: PasteMode,
    /// File › Options › Advanced › Bidirectional text › Cursor movement: Logical (the arrow keys
    /// move through the text in reading order, Left going on in right-to-left paragraphs);
    /// off, Visual (one place to the left or right on the screen).
    pub logical_cursor: bool,
    /// Bidirectional text › Default direction: new blank documents read right to left.
    pub rtl_default: bool,
    /// File › Options › Advanced › File Locations › Documents: the folder Open and Save As start
    /// in (Save As starts beside a document that has a file); `None`, the system's choice.
    pub documents_dir: Option<String>,
    /// File Locations › Pictures: the folder Insert Picture starts in.
    pub pictures_dir: Option<String>,
    /// File Locations › User Templates: the personal template folder listed in File › New.
    pub user_templates_folder: Option<String>,
    /// Custom XML editor: show namespace URIs beside element and schema names.
    pub xml_show_namespaces: bool,
    /// Custom XML editor: ask before removing a schema reference from a document.
    pub xml_confirm_schema_removal: bool,
    /// AutoFormat (the title bar's switch beside AutoSave, `file.autoFormat`): typed Arabic
    /// digits become Thai digits, and turning it on converts the document's digits once.
    pub auto_thai_digits: bool,
    /// Font and body size used for new blank documents; None keeps Doc4Me's defaults.
    pub default_font: Option<String>,
    pub default_font_size: Option<f32>,
    /// Formatting saved from the Font and Paragraph dialogs for future blank documents.
    pub default_char: Option<doc4me_doc::props::CharProps>,
    pub default_para: Option<doc4me_doc::props::ParaProps>,
    /// Page layout and style sheet saved for future blank documents.
    pub default_section: Option<doc4me_doc::section::SectionProps>,
    pub default_styles: Option<doc4me_doc::styles::StyleSheet>,
    pub default_numbering: Option<doc4me_doc::numbering::Numbering>,
    pub default_mirror_margins: Option<bool>,
    pub default_even_odd_headers: Option<bool>,
    /// Proofing language to use in new blank documents.
    #[serde(deserialize_with = "lenient_language")]
    pub default_language: Option<String>,
    /// The theme (Design › Set as Default) of new blank documents.
    pub default_theme: Option<DefaultTheme>,
    pub screen_paper: Option<String>,
    pub screen_text_smoothing: Option<String>,
    pub proof_packs: std::collections::BTreeMap<String, String>,
    /// Insert › Text › Stamp: the unit name, where stamps go and their ink (`stamp.options`), and
    /// the person's own stamps.
    pub stamp_unit: Option<String>,
    pub stamp_place: Option<String>,
    pub stamp_ink: Option<String>,
    #[serde(deserialize_with = "crate::cmd::stamps::lenient_stamps")]
    pub user_stamps: Vec<crate::cmd::stamps::UserStamp>,
}

pub const MAX_DEFAULT_FONT_CHARS: usize = 255;

pub fn default_font_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= MAX_DEFAULT_FONT_CHARS && !name.chars().any(char::is_control)).then_some(name)
}

pub fn default_font_size(size: f64) -> Option<f32> {
    (1.0..=1638.0).contains(&size).then(|| ((size * 2.0).round() / 2.0) as f32)
}

/// What Paste keeps of the copied content's formatting (Word's Paste Options).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteMode {
    /// Keep Source Formatting.
    #[default]
    Keep,
    /// Merge Formatting: the text takes the formatting where it lands (as Keep Text Only, here).
    Merge,
    /// Keep Text Only.
    Text,
}

/// A damaged saved zoom must not discard the other saved settings.
fn lenient_default_zoom<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<doc4me_doc::Zoom>, D::Error> {
    use serde::Deserialize as _;
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value::<doc4me_doc::Zoom>(value).ok().filter(|z| (10..=500).contains(&z.percent)))
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            count_notes: true,
            markup: Default::default(),
            print_markup: false,
            typing_replaces_selection: true,
            insert_key_overtype: false,
            overtype: false,
            units: Default::default(),
            units_auto: true,
            region: None,
            dictionaries_folder: None,
            custom_dictionary: None,
            paste_adjusts_spacing: true,
            marks: Default::default(),
            mark_grammar: true,
            ignore_uppercase: true,
            skip_blank_list_paragraphs: true,
            default_zoom: None,
            override_document_zoom: false,
            ignore_numbers: true,
            ignore_internet: true,
            detect_language: true,
            autocorrect: Default::default(),
            auto_caption: Vec::new(),
            math_functions: None,
            toa_categories: Vec::new(),
            grammar_off: Vec::new(),
            paste_same: PasteMode::Keep,
            paste_between: PasteMode::Keep,
            paste_other: PasteMode::Keep,
            logical_cursor: false,
            rtl_default: false,
            documents_dir: None,
            pictures_dir: None,
            user_templates_folder: None,
            xml_show_namespaces: false,
            xml_confirm_schema_removal: true,
            auto_thai_digits: false,
            default_font: None,
            default_font_size: None,
            default_char: None,
            default_para: None,
            default_section: None,
            default_styles: None,
            default_numbering: None,
            default_mirror_margins: None,
            default_even_odd_headers: None,
            default_language: None,
            default_theme: None,
            screen_paper: None,
            screen_text_smoothing: None,
            proof_packs: Default::default(),
            stamp_unit: None,
            stamp_place: None,
            stamp_ink: None,
            user_stamps: Vec::new(),
        }
    }
}

impl Prefs {
    pub fn user_default_font(&self) -> (Option<&str>, Option<f32>) {
        (self.default_font.as_deref().and_then(default_font_name), self.default_font_size.and_then(|v| default_font_size(f64::from(v))))
    }

    /// What the spelling check skips.
    pub fn spelling(&self) -> doc4me_proof::Options {
        let off = |r: &str| self.grammar_off.iter().any(|x| x == r);
        doc4me_proof::Options {
            ignore_uppercase: self.ignore_uppercase,
            ignore_numbers: self.ignore_numbers,
            ignore_internet: self.ignore_internet,
            grammar: doc4me_proof::GrammarRules {
                capitalization: !off("capitalization"),
                repeated: !off("repeated"),
                word_forms: !off("wordForms"),
                punctuation: !off("punctuation"),
                spacing: !off("spacing"),
            },
        }
    }
}

/// A blank document on `region`'s default paper.
pub fn blank_document(region: &doc4me_geom::Region) -> Document {
    let mut doc = Document::new();
    let (_, width, height) = region.paper();
    doc.last_section.page_w = width;
    doc.last_section.page_h = height;
    doc
}

/// The citation style a document records (References › Style), APA when it records none or
/// one we don't know.
fn doc_bib_style(doc: &Document) -> String {
    doc.settings.bib_style.as_deref().and_then(crate::cmd::citations::find_style).map_or("APA", |st| st.name).to_string()
}

/// Maximum undo depth.
const MAX_UNDO: usize = 500;
/// How many recent labels the Undo list shows.
pub const UNDO_LIST_MAX: usize = 100;

/// Commands that don't work on the equation being edited but on the text around it: they leave the
/// equation, and what they put in goes after it.
fn leaves_equation(id: &str) -> bool {
    let (group, name) = id.split_once('.').unwrap_or((id, ""));
    match group {
        "text" | "caret" | "select" => true,
        "edit" => name.starts_with("paste") && name != "pasteFormat",
        "insert" => matches!(
            name,
            "pageBreak"
                | "blankPage"
                | "table"
                | "picture"
                | "screenshot"
                | "onlinePicture"
                | "model3d"
                | "video"
                | "icon"
                | "shape"
                | "textBox"
                | "dateTime"
                | "field"
                | "number"
                | "listNumField"
                | "dateField"
                | "timeField"
                | "pageField"
                | "textFromFile"
                | "database"
                | "crossReference"
                | "smartArt"
                | "chart"
                | "canvas"
                | "wordArt"
                | "quickParts"
                | "autoText"
                | "docProperty"
                | "signatureLine"
                | "object"
                | "spreadsheet"
                | "stamp"
        ),
        "references" => matches!(name, "footnote" | "endnote" | "citation" | "placeholder" | "markEntry" | "markCitation" | "markTocEntry"),
        "mailings" => matches!(name, "insertField" | "addressBlock" | "greetingLine" | "rules"),
        "layout" => name == "break",
        _ => false,
    }
}

/// What [`Session::run`] puts back beside the document when an edit fails: positions and names
/// that belong to the document as it was.
struct Around {
    also_selected: Vec<Pos>,
    member: Option<crate::cmd::canvas::CanvasMember>,
    widened: Option<Widened>,
    typing: Option<TypedWord>,
    edit_marks: Vec<Pos>,
    go_back_step: usize,
    goal_x: Option<f32>,
    page_hint: usize,
    new_header_parts: Vec<u32>,
    collapsed: Vec<(usize, u64)>,
    lasso: Option<crate::cmd::draw::LassoSelection>,
    bib_style: String,
    merge: (usize, bool),
    /// The results of a search limited to a selection: it follows each edit.
    found: Option<(Vec<(Pos, Pos)>, Option<find_results::FoundIn>)>,
}

impl Around {
    fn of(s: &Session) -> Self {
        Around {
            also_selected: s.also_selected.clone(),
            member: s.member.clone(),
            widened: s.widened.clone(),
            typing: s.typing.clone(),
            edit_marks: s.edit_marks.clone(),
            go_back_step: s.go_back_step,
            goal_x: s.goal_x,
            page_hint: s.page_hint,
            new_header_parts: s.new_header_parts.clone(),
            collapsed: s.view.outline.collapsed.clone(),
            lasso: s.view.draw.lasso.clone(),
            bib_style: s.bib_style.clone(),
            merge: (s.merge.record, s.merge.preview),
            found: s.scoped_find(),
        }
    }

    fn put_back(self, s: &mut Session) {
        s.also_selected = self.also_selected;
        s.member = self.member;
        s.widened = self.widened;
        s.typing = self.typing;
        s.edit_marks = self.edit_marks;
        s.go_back_step = self.go_back_step;
        s.goal_x = self.goal_x;
        s.page_hint = self.page_hint;
        s.new_header_parts = self.new_header_parts;
        s.view.outline.collapsed = self.collapsed;
        s.view.draw.lasso = self.lasso;
        s.bib_style = self.bib_style;
        (s.merge.record, s.merge.preview) = self.merge;
        if let Some(found) = self.found {
            s.keep_find_scope(found);
        }
    }
}

/// The error a panic caught in command `id` becomes.
fn panicked(id: &str, p: &(dyn std::any::Any + Send)) -> CmdError {
    let msg = p.downcast_ref::<&str>().map(ToString::to_string).or_else(|| p.downcast_ref::<String>().cloned()).unwrap_or_default();
    CmdError::Failed(format!("{id} panicked: {msg}"))
}

#[cfg(test)]
thread_local! {
    /// Tests: the next command that does its work panics at the end of what comes after it.
    pub(crate) static PANIC_AFTER_COMMAND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
fn injected_panic() {
    if PANIC_AFTER_COMMAND.with(|f| f.replace(false)) {
        panic!("injected panic");
    }
}

impl Session {
    /// A new session with a blank document on the current system region's paper.
    pub fn new_blank() -> Self {
        let region = doc4me_geom::Region::from_locale_vars(|k| std::env::var(k).ok(), || None);
        Self::new_blank_in(region)
    }

    /// A new session with a blank document on the supplied region's paper.
    pub fn new_blank_in(region: doc4me_geom::Region) -> Self {
        let mut session = Session::new(blank_document(&region));
        session.system_region = region;
        session
    }

    pub fn new(doc: Document) -> Self {
        let start = doc.start_of(StoryRef::Body);
        let bib_style = doc_bib_style(&doc);
        let document_id = documents::next_document_id();
        let rev = documents::first_revision(document_id);
        Session {
            doc,
            sel: Selection::caret(start),
            member: None,
            view: ViewState::default(),
            view_only: false,
            pending: None,
            pending_at: None,
            last_highlight: doc4me_doc::props::Highlight::Yellow,
            path: None,
            disk_stamp: None,
            file_name: None,
            dirty: false,
            clipboard: None,
            clipboard_doc: None,
            autoformat_review: None,
            pending_move: None,
            move_text: None,
            shape_nav: false,
            clipboard_text: String::new(),
            clipboard_token: None,
            clip_history: Default::default(),
            find: FindState::default(),
            goal_x: None,
            page_hint: 0,
            new_header_parts: Vec::new(),
            hf_return: None,
            md_source: None,
            md_file: Default::default(),
            review_target: None,
            registry: Arc::new(crate::cmd::registry()),
            author: "Doc4Me User".into(),
            initials: String::new(),
            painter: None,
            copied_format: None,
            status: String::new(),
            history: Vec::new(),
            undo_evicted: 0,
            autocap: None,
            redo: Vec::new(),
            typing_open: false,
            typing: None,
            math_left: false,
            joinable: false,
            in_step: false,
            join_next: false,
            only_read: false,
            rev,
            document_id,
            cache: LayoutCache::new(),
            layout: None,
            originals: Default::default(),
            protect_exceptions: Default::default(),
            picture_looks: Default::default(),
            last_command: None,
            recording: None,
            macros: Default::default(),
            versions: Vec::new(),
            building_blocks: Default::default(),
            autosave: true,
            bib_style,
            merge: Default::default(),
            ui_requests: Vec::new(),
            has_windows: false,
            math: None,
            math_latex: false,
            math_normal_text: false,
            also_selected: Vec::new(),
            table_selection: None,
            widened: None,
            prefs: Prefs::default(),
            normal_store: None,
            template_read: Default::default(),
            pending_template: Vec::new(),
            run_depth: 0,
            system_region: doc4me_geom::Region::from_locale_vars(|k| std::env::var(k).ok(), || None),
            keymap: crate::KeyMap::default(),
            ribbon: crate::RibbonLayout::default(),
            editing_lang: None,
            read_aloud: Default::default(),
            password: None,
            #[cfg(not(target_arch = "wasm32"))]
            recovery: None,
            column: None,
            column_mode: false,
            extend_mode: false,
            link_back: Vec::new(),
            link_forward: Vec::new(),
            edit_marks: Vec::new(),
            go_back_step: 0,
            untitled: 1,
            made_rev: rev,
            #[cfg(not(target_arch = "wasm32"))]
            recovery_slot: Default::default(),
            others: Vec::new(),
            order: vec![document_id],
            untitled_count: 1,
            stand_in: false,
        }
    }

    /// The region in effect: the user's choice, else the system's.
    pub fn region(&self) -> doc4me_geom::Region {
        self.prefs.region.as_deref().map(doc4me_geom::Region::from_tag).unwrap_or_else(|| self.system_region.clone())
    }

    /// The unit lengths are shown in: an explicit choice, or the region's default.
    pub fn units(&self) -> doc4me_geom::Unit {
        if self.prefs.units_auto { self.region().units() } else { self.prefs.units }
    }

    /// Format a length in the user's unit and decimal separator.
    pub fn format_length(&self, pt: f32) -> String {
        self.region().format(self.units(), pt)
    }

    /// A blank document on the current region's paper.
    pub fn blank_document(&self) -> Document {
        let mut doc = blank_document(&self.region());
        if let Err(e) = crate::cmd::defaults::apply_new(self, &mut doc) {
            log::warn!("the Normal template wasn't used: {e}");
        }
        doc
    }

    /// Apply preferences restored after the initial empty session was created.
    pub fn apply_default_font_to_blank(&mut self) {
        let (font, size) = self.prefs.user_default_font();
        if (font.is_some()
            || size.is_some()
            || self.prefs.default_char.is_some()
            || self.prefs.default_para.is_some()
            || self.prefs.default_section.is_some()
            || self.prefs.default_styles.is_some()
            || self.prefs.default_numbering.is_some()
            || self.prefs.default_mirror_margins.is_some()
            || self.prefs.default_even_odd_headers.is_some()
            || self.prefs.default_language.is_some()
            || self.prefs.default_theme.is_some())
            && self.path.is_none()
            && !self.dirty
            && self.history.is_empty()
            && self.redo.is_empty()
            && self.doc.plain_text(StoryRef::Body).trim().is_empty()
            && self.doc.paragraph_count() <= 1
        {
            crate::cmd::defaults::apply(&mut self.doc, &self.prefs);
            self.rev = self.rev.wrapping_add(1);
            self.made_rev = self.rev;
            self.relayout();
        }
    }

    /// Remember the caret as the place of an edit, for Go Back. Edits in the same paragraph as
    /// the last one (typing on) update that place rather than adding one.
    fn note_edit(&mut self) {
        let at = self.sel.focus.clone();
        match self.edit_marks.last_mut() {
            Some(last) if last.story == at.story && last.path == at.path => *last = at,
            _ => {
                self.edit_marks.push(at);
                if self.edit_marks.len() > EDIT_MARKS {
                    self.edit_marks.remove(0);
                }
            }
        }
        self.go_back_step = 0;
    }

    /// Go Back (Shift+F5): the next of the last edit places, most recent first, cycling; a place
    /// the caret is already at is skipped. `None` before any edit.
    pub fn go_back(&mut self) -> Option<Pos> {
        let n = self.edit_marks.len();
        // Nothing edited since the document opened: where it was last edited before it was saved.
        if n == 0 {
            return self.doc.bookmarks().into_iter().find(|(name, _)| name == GO_BACK_MARK).map(|(_, p)| self.doc.clamp(&p));
        }
        for _ in 0..n {
            let i = n - 1 - self.go_back_step % n;
            self.go_back_step = self.go_back_step.wrapping_add(1);
            let Some(p) = self.edit_marks.get(i) else { continue };
            let p = self.doc.clamp(p);
            if p != self.sel.focus || n == 1 {
                return Some(p);
            }
        }
        self.edit_marks.last().map(|p| self.doc.clamp(p))
    }

    /// Whether the caret is in a header or footer.
    pub fn in_header_footer(&self) -> bool {
        let StoryRef::Part(id) = self.sel.focus.story else { return false };
        self.doc.parts.get(&id).is_some_and(|p| matches!(p.kind, doc4me_doc::PartKind::Header | doc4me_doc::PartKind::Footer))
    }

    /// The document as Save writes it: with Word's hidden `_GoBack` bookmark at the last edit in
    /// the body (in place of an older one), so Shift+F5 right after opening the file goes back
    /// there, here and in Word. A header or footer just made and still empty isn't written. The
    /// open document itself doesn't change.
    pub fn doc_to_save(&self) -> std::borrow::Cow<'_, Document> {
        let base = match crate::cmd::insert::saved_copy(self) {
            Some(doc) => std::borrow::Cow::Owned(doc),
            None => std::borrow::Cow::Borrowed(&self.doc),
        };
        let Some(last) = self.edit_marks.last().filter(|p| p.story == StoryRef::Body) else { return base };
        let at = self.doc.clamp(last);
        let mut doc = base.clone().into_owned();
        let width = doc4me_doc::para::OBJ.len_utf8();
        for path in doc.para_paths(StoryRef::Body) {
            let Ok(para) = doc.para_mut(StoryRef::Body, &path) else { continue };
            let marks: Vec<usize> = para
                .object_offsets()
                .into_iter()
                .filter(|off| {
                    matches!(para.object_at(*off), Some(doc4me_doc::InlineObject::BookmarkStart { name } | doc4me_doc::InlineObject::BookmarkEnd { name }) if name == GO_BACK_MARK)
                })
                .collect();
            for off in marks.into_iter().rev() {
                let _ = para.delete(off, off + width);
            }
        }
        let at = doc.clamp(&at);
        let props = CharProps::default();
        if doc.insert_object(&at, doc4me_doc::InlineObject::BookmarkEnd { name: GO_BACK_MARK.into() }, &props).is_err()
            || doc.insert_object(&at, doc4me_doc::InlineObject::BookmarkStart { name: GO_BACK_MARK.into() }, &props).is_err()
        {
            return base;
        }
        std::borrow::Cow::Owned(doc)
    }

    /// Follow a hyperlink to `to` in this document: the caret goes there, and Back (Alt+Left)
    /// returns to where it was.
    pub fn follow_to(&mut self, to: Pos) {
        self.link_back.push(self.sel.focus.clone());
        if self.link_back.len() > LINK_HISTORY {
            self.link_back.remove(0);
        }
        self.link_forward.clear();
        self.sel = Selection::caret(to);
        self.goal_x = None;
    }

    /// Back (`true`) or Forward through followed hyperlinks: where the caret goes, if anywhere.
    pub fn link_step(&mut self, back: bool) -> Option<Pos> {
        let (from, to) = if back { (&mut self.link_back, &mut self.link_forward) } else { (&mut self.link_forward, &mut self.link_back) };
        let p = from.pop()?;
        to.push(self.sel.focus.clone());
        if to.len() > LINK_HISTORY {
            to.remove(0);
        }
        let p = self.doc.clamp(&p);
        self.sel = Selection::caret(p.clone());
        self.goal_x = None;
        Some(p)
    }

    /// The line pieces of the current column selection, if there is one (the selection hasn't
    /// moved since the block was made).
    pub fn column_segments(&self) -> Option<&[(Pos, Pos)]> {
        self.column.as_ref().filter(|c| c.sel == self.sel).map(|c| c.segments.as_slice())
    }

    /// Where the selection really runs: around tables it's shown widened to whole cells or rows
    /// (`cmd::table::extend_selection`), while the caret stays where the pointer or the arrow keys
    /// took it. [`Session::sel`] itself otherwise.
    pub fn sel_ends(&self) -> &Selection {
        self.widened.as_ref().filter(|w| w.sel == self.sel).map_or(&self.sel, |w| &w.ends)
    }

    /// Explicit cells selected in the current table, including empty cells.
    pub fn selected_table_cells(&self) -> Option<&TableSelection> {
        self.table_selection.as_deref().filter(|t| t.sel == self.sel && self.doc.table(t.story, &t.table).is_some())
    }

    /// Complete paragraph ranges inside explicitly selected cells, also for an empty cell.
    pub(crate) fn table_text_ranges(&self) -> Option<Vec<(Pos, Pos)>> {
        let sel = self.selected_table_cells()?;
        let prefix = sel.table.0.len();
        Some(
            self.doc
                .para_paths(sel.story)
                .into_iter()
                .filter_map(|path| {
                    if !path.0.starts_with(&sel.table.0) {
                        return None;
                    }
                    let (Some(r), Some(c)) = (path.0.get(prefix), path.0.get(prefix + 1)) else { return None };
                    if !sel.cells.contains(&(*r as usize, *c as usize)) {
                        return None;
                    }
                    let len = self.doc.para(sel.story, &path)?.len();
                    let a = Pos { story: sel.story, path, off: 0 };
                    Some((a.clone(), Pos { off: len, ..a }))
                })
                .collect(),
        )
    }

    /// The paragraphs inside the cell at `cell` (its path), each whole, in order.
    pub(crate) fn table_text_ranges_in(&self, story: StoryRef, cell: &[u32]) -> Option<Vec<(Pos, Pos)>> {
        let paths = self.doc.para_paths(story).into_iter().filter(|path| path.0.starts_with(cell));
        paths
            .map(|path| {
                let len = self.doc.para(story, &path)?.len();
                let a = Pos { story, path, off: 0 };
                Some((a.clone(), Pos { off: len, ..a }))
            })
            .collect()
    }

    /// The stretches of text selected: the text of each selected cell, each row of a column block, or else the one
    /// stretch between the selection's ends. The cells of a column have the cells beside them between them.
    pub fn selected_pieces(&self) -> Vec<(Pos, Pos)> {
        crate::cmd::table::selected_cell_texts(self).or_else(|| crate::cmd::format::column_rows(self)).unwrap_or_else(|| vec![self.sel.ordered()])
    }

    pub fn selected_paragraph_paths(&self) -> Vec<Path> {
        if let Some(ranges) = self.table_text_ranges() {
            return ranges.into_iter().map(|(a, _)| a.path).collect();
        }
        let (a, b) = self.sel.ordered();
        self.doc.para_paths_in(&a, &b)
    }

    /// Document revision (bumped by every change).
    pub fn rev(&self) -> u64 {
        self.rev
    }
    /// Which document is open (see `document_id`): lets a caller tell an edit from a replacement.
    /// Pasted radio groups copied from another document become groups of their own: their forms
    /// get numbers no other form has here, in an undo step or in what is copied from this document.
    pub(crate) fn separate_radio_forms(&self, f: &mut Fragment) -> doc4me_doc::Result<()> {
        if f.radio_source.is_none_or(|source| source == self.document_id) || f.radio_forms().is_empty() {
            return Ok(());
        }
        let docs = std::iter::once(&self.doc).chain(self.history.iter().chain(&self.redo).map(|entry| &entry.doc));
        let mut used = doc4me_doc::edit::document_radio_forms(docs);
        let copies = self.clipboard.iter().chain(self.clip_history.items().iter().map(|item| &item.fragment)).chain(self.building_blocks.values());
        for copy in copies.filter(|c| c.radio_source.is_none_or(|source| source == self.document_id)) {
            used.extend(copy.radio_forms());
        }
        used.append(&mut f.radio_reserved);
        f.renumber_radio_forms(used)
    }

    pub fn document_id(&self) -> u64 {
        self.document_id
    }
    pub fn touch(&mut self) {
        self.rev = self.rev.wrapping_add(1);
        self.dirty = true;
    }

    /// Reading Highlight ranges for the current document (searched again after edits); empty when it's off.
    pub fn find_highlights(&mut self) -> &[(Pos, Pos)] {
        if !self.find.highlight {
            return &[];
        }
        if self.find.highlights.as_ref().is_none_or(|(r, _)| *r != self.rev) {
            let found = crate::cmd::edit::search(self, StoryRef::Body).unwrap_or_default();
            self.find.highlights = Some((self.rev, found));
        }
        self.find.highlights.as_ref().map(|(_, v)| v.as_slice()).unwrap_or(&[])
    }

    /// Whether the markup area beside the page can show balloons: markup shown in Print Layout
    /// (not Read Mode or pages side by side), comments not listed in the Comments pane instead,
    /// and Track Changes Options not set to show every revision inline.
    pub fn balloons_shown(&self) -> bool {
        let v = &self.view;
        v.show_markup
            && !v.comments_pane
            && !v.read_mode
            && !v.multi_page
            && v.mode == ViewMode::Print
            && self.prefs.markup.balloons != doc4me_layout::display::BalloonMode::Inline
    }

    /// How digits look, with the system setting resolved.
    pub(crate) fn resolved_numeral(&self) -> doc4me_layout::NumeralMode {
        self.view.numeral.resolve(SYSTEM_LOCALE.get().map(String::as_str))
    }

    /// Show revisions in balloons, with the balloons on screen: tracked deletions in the body leave
    /// the text for balloons in the markup area. Where no balloons can be shown they stay inline,
    /// as in Word; so do deletions in headers, footers, notes and text boxes, which get no balloons.
    pub fn revisions_in_balloons(&self) -> bool {
        let m = &self.prefs.markup;
        self.balloons_shown() && m.balloons == doc4me_layout::display::BalloonMode::Revisions && m.insertions_deletions
    }

    /// Initials for new comments: the ones set in File › Options, else the user name's.
    pub fn user_initials(&self) -> String {
        let set = self.initials.trim();
        if set.is_empty() { self.author.split_whitespace().filter_map(|w| w.chars().next()).collect() } else { set.to_string() }
    }

    /// The document's file name and full path, for `FILENAME` fields. A document never saved has the
    /// name it would be saved under.
    pub fn resolved_filenames(&self) -> (String, String) {
        if let Some(path) = &self.path {
            let full = path.to_string_lossy().to_string();
            return (path.file_name().map_or_else(|| full.clone(), |n| n.to_string_lossy().to_string()), full);
        }
        let name = self.file_name.clone().unwrap_or_else(|| format!("Document{}", self.untitled.max(1)));
        (name.clone(), name)
    }

    /// [`Session::resolved_filenames`] as the layout takes them.
    pub(crate) fn layout_names(&self) -> Option<(Arc<str>, Arc<str>)> {
        let (name, path) = self.resolved_filenames();
        Some((name.into(), path.into()))
    }

    /// Which tracked deletions the editor leaves out of this story.
    pub(crate) fn layout_hides_deleted(&self, story: StoryRef) -> doc4me_layout::HideDeleted {
        LayoutOptions {
            hide_deleted: !self.view.show_markup,
            hide_marked: self.prefs.markup.hidden_deletions(),
            deletions_in_balloons: self.revisions_in_balloons(),
            ..LayoutOptions::default()
        }
        .hides_deleted(story)
    }

    /// The recorded word while the caret and the word are as typing left them; else drops it.
    fn typing_word(&mut self) -> Option<doc4me_layout::TypingWord> {
        let t = self.typing.as_ref()?;
        let p = if self.sel.is_collapsed() && self.sel.focus == t.at { self.doc.para_at(&t.at) } else { None };
        match p {
            Some(p) if typed_range(&p.text, t.at.off) == Some((t.start, t.end)) => {
                Some(doc4me_layout::TypingWord { rev: p.rev, start: t.start, end: t.end })
            }
            _ => {
                self.typing = None;
                None
            }
        }
    }

    /// After a successful command: a `text.*` edit at the caret records the word being typed;
    /// any other caret move ends it.
    fn note_typing(&mut self, id: &str, before: Option<&Document>, sel_before: &Selection) {
        let at = &self.sel.focus;
        let edited = || before.is_some_and(|d| d.para_at(at).map(|p| &p.text) != self.doc.para_at(at).map(|p| &p.text));
        if id.starts_with("text.") && edited() {
            self.typing = self.word_being_typed();
        } else if self.sel != *sel_before {
            self.typing = None;
        }
    }

    /// The word the collapsed caret ends or sits in, as [`TypedWord`].
    fn word_being_typed(&self) -> Option<TypedWord> {
        if !self.sel.is_collapsed() {
            return None;
        }
        let at = self.sel.focus.clone();
        let (start, end) = typed_range(&self.doc.para_at(&at)?.text, at.off)?;
        Some(TypedWord { at, start, end })
    }

    /// The current layout (recomputed when the document or view changed).
    pub fn layout(&mut self) -> Arc<DocLayout> {
        let typing = self.typing_word();
        let mode = if self.view.read_mode { ViewMode::Read } else { self.view.mode };
        // Only Web Layout follows the window: Draft and Outline keep their column.
        let width = match mode {
            ViewMode::Read => self.view.read_width,
            ViewMode::Web => self.view.web_width,
            _ => crate::ViewState::default().web_width,
        };
        let height = if self.view.read_mode { self.view.read_height } else { 0.0 };
        let spacing = if self.view.read_mode { self.view.read_line_spacing.map(f32::to_bits) } else { None };
        // Deletions in balloons depend on the view (the Comments pane, Read Mode, side by side), so
        // a view change that moves them in or out of the text lays it out again.
        let hide_deleted = !self.view.show_markup;
        let hide_marked = self.prefs.markup.hidden_deletions();
        let deleted = (hide_deleted, self.revisions_in_balloons());
        let outline = (mode == ViewMode::Outline).then(|| self.view.outline.view());
        let file_names = self.layout_names();
        if let Some((r, w, h, m, sp, l, pf, o, hd, (n, ty, names))) = &self.layout
            && *r == self.rev
            && (*w == width || mode == ViewMode::Print)
            && *h == height
            && *m == mode
            && *sp == spacing
            && *pf == self.view.proofing
            && *n == self.view.numeral
            && *ty == typing
            && *names == file_names
            && *hd == deleted
            && *o == outline
        {
            return l.clone();
        }
        let opts = LayoutOptions {
            view: mode,
            web_width: width,
            read_height: height,
            read_line_spacing: spacing.map(f32::from_bits),
            show_hidden: self.view.marks || self.prefs.marks.hidden,
            hide_deleted,
            hide_marked,
            deletions_in_balloons: deleted.1,
            proofing: self.view.proofing,
            numeral: self.resolved_numeral(),
            comment_balloons: false,
            field_codes: self.view.field_codes,
            form_shading: self.view.form_shading,
            outline: outline.clone(),
            proof: doc4me_layout::ProofOptions { grammar: self.prefs.mark_grammar, spelling: self.prefs.spelling() },
            typing_word: typing,
            file_names: file_names.clone(),
        };
        let l = Arc::new(doc4me_layout::layout(&self.doc, &mut self.cache, &opts));
        self.layout =
            Some((self.rev, width, height, mode, spacing, l.clone(), self.view.proofing, outline, deleted, (self.view.numeral, typing, file_names)));
        l
    }
    /// [`Session::layout`] as Print Layout lays the document out, whatever view is showing: where
    /// page numbers stored in the document come from, since Web Layout, Draft and Outline have one
    /// continuous page. The view's own layout stays cached.
    pub(crate) fn page_layout(&mut self) -> Arc<DocLayout> {
        let view = (self.view.mode, self.view.read_mode);
        // Showing hidden text or field codes is a display choice too.
        if view == (ViewMode::Print, false) && !self.view.marks && !self.prefs.marks.hidden && !self.view.field_codes {
            return self.layout();
        }
        (self.view.mode, self.view.read_mode) = (ViewMode::Print, false);
        let shown = self.layout.take();
        let marks = (self.view.marks, self.prefs.marks.hidden, self.view.field_codes);
        (self.view.marks, self.prefs.marks.hidden, self.view.field_codes) = (false, false, false);
        let l = self.layout();
        (self.view.marks, self.prefs.marks.hidden, self.view.field_codes) = marks;
        (self.view.mode, self.view.read_mode) = view;
        self.layout = shown;
        l
    }

    /// A layout for output (PDF, images, print): no proofing marks, print view.
    pub fn export_layout(&self) -> Arc<DocLayout> {
        self.export_layout_with(false)
    }

    /// [`Session::export_layout`]; with `markup` (Print Markup) each page also has the markup
    /// area with the comments in balloons. Fields Word fills in for output show their fresh results
    /// ([`Session::output_doc`]).
    pub fn export_layout_with(&self, markup: bool) -> Arc<DocLayout> {
        self.export_layout_of(&self.output_doc(), markup)
    }

    /// The document as it prints and exports ([`crate::cmd::references::output_fields`]).
    pub fn output_doc(&self) -> std::borrow::Cow<'_, Document> {
        crate::cmd::references::output_fields(&self.doc).map_or(std::borrow::Cow::Borrowed(&self.doc), std::borrow::Cow::Owned)
    }

    /// [`Session::export_layout_with`] of `doc`, this document as it is output.
    pub(crate) fn export_layout_of(&self, doc: &Document, markup: bool) -> Arc<DocLayout> {
        self.output_layout_of(doc, markup, false)
    }

    /// The layout a print job draws ([`Session::print_pdf`]): with `markup` as
    /// [`Session::export_layout_with`]; without it the final text, as Word's "No Markup", so
    /// tracked deletions, which the job doesn't draw, take no space either.
    pub fn print_layout(&self, markup: bool) -> Arc<DocLayout> {
        self.output_layout_of(&self.output_doc(), markup, !markup)
    }

    /// The print-view layout of `doc`, this document as it is output; `final_text` leaves tracked
    /// deletions out.
    pub(crate) fn output_layout_of(&self, doc: &Document, markup: bool, final_text: bool) -> Arc<DocLayout> {
        let opts = LayoutOptions {
            view: ViewMode::Print,
            hide_deleted: final_text,
            // Deletions Track Changes Options mark Hidden take no space, as on screen.
            hide_marked: self.prefs.markup.hidden_deletions(),
            comment_balloons: markup && self.prefs.markup.comments,
            numeral: self.resolved_numeral(),
            file_names: self.layout_names(),
            ..Default::default()
        };
        Arc::new(doc4me_layout::layout(doc, &mut LayoutCache::new(), &opts))
    }

    /// Invalidate the cached layout (fonts changed etc.).
    pub fn relayout(&mut self) {
        self.layout = None;
        self.cache.clear();
    }

    /// Set the language new documents are written in ([`Session::editing_lang`]; `None` or a
    /// malformed tag: US English). A document nobody has touched yet — untitled, unchanged, no
    /// undo steps, no text — switches too, so the blank document a session starts with follows
    /// the interface language. Nothing else changes and no undo step is added.
    pub fn set_editing_language(&mut self, tag: Option<&str>) {
        let tag = tag.and_then(doc4me_proof::lang::normalize_tag);
        if self.editing_lang == tag {
            return;
        }
        self.editing_lang = tag;
        let untouched = self.path.is_none() && !self.dirty && self.history.is_empty() && self.redo.is_empty();
        if untouched && self.doc.plain_text(StoryRef::Body).trim().is_empty() && self.doc.paragraph_count() <= 1 {
            std::sync::Arc::make_mut(&mut self.doc.styles).default_chr.lang =
                Some(self.prefs.default_language.clone().or_else(|| self.editing_lang.clone()).unwrap_or_else(|| "en-US".into()));
            self.rev = self.rev.wrapping_add(1);
            self.made_rev = self.rev;
            self.relayout();
        }
    }

    /// Snapshot for undo before a change.
    pub fn checkpoint(&mut self, label: &str) {
        if label == "Typing" && self.typing_open {
            return;
        }
        self.typing_open = label == "Typing";
        self.history.push(Arc::new(Undo {
            label: label.to_string(),
            doc: self.doc.clone(),
            sel: self.sel.clone(),
            table_selection: self.table_selection.clone(),
            pending: self.pending.clone(),
            pending_at: self.pending_at.clone(),
            math_bold: self.math.as_ref().and_then(|m| Some((m.at.clone(), m.bold?))),
        }));
        if self.history.len() > MAX_UNDO {
            self.history.remove(0);
            self.undo_evicted += 1;
        }
        self.redo.clear();
    }
    /// Record `doc`/`sel` as their own undo step after the fact and close the typing group, so
    /// Undo right after an automatic change (AutoFormat, AutoCorrect) reverts only that change.
    pub fn push_undo(&mut self, label: &str, doc: Document, sel: Selection) {
        self.history.push(Arc::new(Undo {
            label: label.to_string(),
            doc,
            sel,
            table_selection: None,
            pending: self.pending.clone(),
            pending_at: self.pending_at.clone(),
            math_bold: self.math.as_ref().and_then(|m| Some((m.at.clone(), m.bold?))),
        }));
        if self.history.len() > MAX_UNDO {
            self.history.remove(0);
            self.undo_evicted += 1;
        }
        self.typing_open = false;
    }
    /// Make the next mutating command part of the previous undo step instead of a new one, so a
    /// drag that runs a command every frame is a single Undo. Call it on every frame of the drag
    /// except the first; it is consumed by the next `run`.
    pub fn join_next_undo(&mut self) {
        self.join_next = true;
    }
    /// Whether typed text joins the last undo step.
    pub fn typing_open(&self) -> bool {
        self.typing_open
    }
    /// Go on with the last typing step: text that corrected it belongs to it.
    pub fn continue_typing(&mut self) {
        if self.undo_label() == Some("Typing") {
            self.typing_open = true;
        }
    }
    /// Called by a mutating command asked only for its settings (a dialog opening with them):
    /// its run leaves no undo step, keeps Redo and Repeat, and doesn't mark the document changed.
    pub fn only_read(&mut self) {
        self.only_read = true;
    }
    /// Stamp the document's save metadata (modified time, last modified by, revision; created
    /// when it has none) the way Word does on every save. `file.save` calls it, and so does any
    /// front end that writes the bytes itself (the web build's download, #262).
    pub fn stamp_save(&mut self) {
        // Like Word, the document also keeps the zoom it is shown at.
        self.doc.settings.zoom = crate::cmd::view::saved_zoom(&self.view);
        let core = &mut self.doc.core;
        core.modified = crate::cmd::saved_iso();
        if core.created.is_empty() {
            core.created = core.modified.clone();
        }
        core.last_modified_by = self.author.clone();
        core.revision = core.revision.saturating_add(1);
    }
    /// Close an open typing group (caret moved, other command).
    pub fn close_typing(&mut self) {
        self.typing_open = false;
    }
    /// Undo steps recorded so far, those the limit pushed out included.
    pub(crate) fn undo_steps_so_far(&self) -> u64 {
        self.undo_evicted.saturating_add(self.history.len() as u64)
    }
    pub fn can_undo(&self) -> bool {
        !self.history.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.history.last().map(|u| u.label.as_str())
    }
    /// Whether the next Undo (or Redo) takes back (or brings back) one pen stroke and leaves the
    /// selection where it is in the text: a stroke can put its own character in front of it.
    pub fn stroke_step_keeps_selection(&self, redo: bool) -> bool {
        let steps = if redo { &self.redo } else { &self.history };
        let (Some(step), Some(stroke)) = (steps.last(), self.registry.get("draw.stroke")) else { return false };
        if step.label != stroke.label {
            return false;
        }
        // Without the stroke, then with it, whichever way the step goes.
        let ((bare, before), (inked, after)) =
            if redo { ((&self.doc, &self.sel), (&step.doc, &step.sel)) } else { ((&step.doc, &step.sel), (&self.doc, &self.sel)) };
        let same = |a: &Pos, b: &Pos| same_place_after_stroke(bare, inked, a, b);
        same(&before.anchor, &after.anchor) && ((before.is_collapsed() && after.is_collapsed()) || same(&before.focus, &after.focus))
    }
    /// Whether the selection runs from the start to the end of the story the caret is in.
    pub fn selects_whole_story(&self) -> bool {
        let story = self.sel.focus.story;
        let (a, b) = self.sel.ordered();
        a == self.doc.start_of(story) && b == self.doc.end_of(story)
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|u| u.label.as_str())
    }
    /// The number of undo steps.
    pub fn undo_depth(&self) -> usize {
        self.history.len()
    }
    pub fn undo_labels(&self) -> Vec<String> {
        self.history.iter().rev().map(|u| u.label.clone()).collect()
    }
    /// Recent undo labels in the order shown by the Quick Access Toolbar.
    pub fn undo_history(&self) -> Vec<&str> {
        self.history.iter().rev().take(UNDO_LIST_MAX).map(|u| u.label.as_str()).collect()
    }
    /// Undo the newest `count` steps. A step that would lift protection is never applied.
    pub fn undo_steps(&mut self, count: usize) -> usize {
        let mut done = 0;
        while done < count && !self.step_lifts_protection(false) && self.undo() {
            done += 1;
        }
        done
    }
    /// Move the caret or select text without a command, as a front end does for a click into the
    /// text, a header or a balloon. What waits for the next key where the caret was (formatting
    /// Backspace carried over, an automatic "I" it can restore) stays only if the caret is still
    /// there: once it has been anywhere else, coming back does not bring it back. Assigning
    /// [`Self::sel`] directly skips this.
    pub fn set_selection(&mut self, sel: Selection) {
        // A click elsewhere ends the change Next / Previous Change selected, as a caret command does.
        if sel != self.sel {
            self.review_target = None;
        }
        self.sel = sel;
        self.drop_stale_carried();
        self.drop_stale_pronoun();
    }

    /// Drop formatting Backspace carried over, wherever the caret is: it is for typing, and a
    /// paste is not typing, so pasted text takes the formatting where it lands.
    pub(crate) fn forget_carried(&mut self) {
        if self.pending_at.take().is_some() {
            self.pending = None;
        }
    }

    /// Forget the automatic "I" a Backspace could restore once the caret has moved on.
    fn drop_stale_pronoun(&mut self) {
        if let Some(c) = self.autocap.as_mut() {
            c.drop_stale_pronoun(&self.sel);
            if c.is_empty() {
                self.autocap = None;
            }
        }
    }

    pub fn undo(&mut self) -> bool {
        self.typing_open = false;
        // Undoing an automatic capital right after it makes it an exception.
        let steps = self.undo_steps_so_far();
        if let Some(c) = self.autocap.take().filter(|c| c.depth == steps) {
            c.add_exceptions(&mut self.prefs.autocorrect);
        }
        let Some(u) = self.history.pop().map(Arc::unwrap_or_clone) else { return false };
        let cur = Undo {
            label: u.label.clone(),
            doc: std::mem::replace(&mut self.doc, u.doc),
            sel: std::mem::replace(&mut self.sel, u.sel),
            table_selection: std::mem::replace(&mut self.table_selection, u.table_selection),
            pending: std::mem::replace(&mut self.pending, u.pending),
            pending_at: std::mem::replace(&mut self.pending_at, u.pending_at),
            math_bold: self.swap_math_bold(u.math_bold),
        };
        self.redo.push(Arc::new(cur));
        self.touch();
        true
    }
    /// Put back the bold waiting at the math caret from an undo step, returning the one it
    /// replaces for the step the other way. One of another equation does not carry over.
    fn swap_math_bold(&mut self, bold: Option<(Pos, bool)>) -> Option<(Pos, bool)> {
        let m = self.math.as_mut()?;
        let bold = bold.filter(|(at, _)| *at == m.at).map(|(_, b)| b);
        Some((m.at.clone(), std::mem::replace(&mut m.bold, bold)?))
    }
    /// Would Undo (or Redo) take the document's protection away? Only Stop Protection lifts it.
    pub fn step_lifts_protection(&self, redo: bool) -> bool {
        let next = if redo { self.redo.last() } else { self.history.last() };
        next.is_some_and(|u| crate::cmd::protect::protection_lifted(&self.doc, &u.doc))
    }
    pub fn redo(&mut self) -> bool {
        self.typing_open = false;
        let Some(u) = self.redo.pop().map(Arc::unwrap_or_clone) else { return false };
        let cur = Undo {
            label: u.label.clone(),
            doc: std::mem::replace(&mut self.doc, u.doc),
            sel: std::mem::replace(&mut self.sel, u.sel),
            table_selection: std::mem::replace(&mut self.table_selection, u.table_selection),
            pending: std::mem::replace(&mut self.pending, u.pending),
            pending_at: std::mem::replace(&mut self.pending_at, u.pending_at),
            math_bold: self.swap_math_bold(u.math_bold),
        };
        self.history.push(Arc::new(cur));
        self.touch();
        true
    }
    /// Drop history (after open / new).
    pub fn reset_history(&mut self) {
        self.history.clear();
        self.redo.clear();
        self.typing_open = false;
        self.autocap = None;
    }

    /// Replace the document (open/new).
    pub fn set_document(&mut self, doc: Document) {
        self.member = None;
        let old = std::mem::replace(&mut self.document_id, documents::next_document_id());
        match self.order.iter_mut().find(|d| **d == old) {
            Some(d) => *d = self.document_id,
            None => self.order.push(self.document_id),
        }
        self.rev = documents::first_revision(self.document_id);
        self.stop_reading_elsewhere();
        #[cfg(not(target_arch = "wasm32"))]
        self.forget_recovery_copy();
        self.bib_style = doc_bib_style(&doc);
        self.doc = doc;
        self.new_header_parts.clear();
        self.md_source = None;
        self.md_file = Default::default();
        self.hf_return = None;
        self.review_target = None;
        // A saved version belongs to the document it was taken from.
        self.versions.clear();
        self.doc.ensure_nonempty();
        self.password = None;
        self.disk_stamp = None;
        self.file_name = None;
        self.sel = Selection::caret(self.doc.start_of(StoryRef::Body));
        self.pending = None;
        self.also_selected.clear();
        self.column = None;
        self.table_selection = None;
        self.column_mode = false;
        self.extend_mode = false;
        self.link_back.clear();
        self.link_forward.clear();
        self.edit_marks.clear();
        self.go_back_step = 0;
        self.view.outline.collapsed.clear();
        self.reset_history();
        self.touch();
        self.dirty = false;
        self.made_rev = self.rev;
        self.relayout();
    }

    /// Restore a document's saved zoom, or the user's default. Hosts also call this after
    /// loading preferences for the first document; it changes only presentation, not the file.
    /// Returns whether an explicit saved or preferred zoom was applied.
    pub fn apply_document_zoom(&mut self) -> bool {
        let preferred = self.prefs.default_zoom.filter(|z| (10..=500).contains(&z.percent));
        let saved = self.doc.settings.zoom;
        let zoom = if self.prefs.override_document_zoom { preferred.or(saved) } else { saved.or(preferred) };
        let Some(zoom) = zoom else { return false };
        crate::cmd::view::restore_zoom(self, zoom);
        true
    }

    /// A snapshot to put back with [`Session::restore`], for a caller that runs a command and
    /// may want to take it back without a trace (cheap: the document's blocks are shared).
    ///
    /// Covered: `doc`, `sel`, the undo stack (its length, and its oldest steps when it is near
    /// the limit), `redo`, the open typing group, a pending `join_next_undo` and `dirty`. `rev`,
    /// `cache` and `layout` are derived (`restore` bumps `rev`). The other fields are not
    /// covered: a caller that lets the command change them (the view, the find state, the
    /// clipboard, macros, the file path…) saves and puts them back itself.
    ///
    /// `restore` is exact when the commands in between only add undo steps (every mutating
    /// command adds at most one; up to [`SNAPSHOT_HEAD`] may push old steps out of a full
    /// stack). Taking steps off the stack (`edit.undo`) or clearing it (`file.new`,
    /// `file.open`) in between is not covered.
    ///
    /// The destructuring lists every field, so a new field does not build until someone decides
    /// whether a snapshot must cover it.
    pub fn edit_snapshot(&self) -> EditSnapshot {
        let Session {
            doc,
            sel,
            member: _,
            view: _,
            view_only: _,
            pending,
            pending_at,
            last_highlight: _,
            path: _,
            disk_stamp: _,
            file_name: _,
            dirty,
            clipboard: _,
            clipboard_doc: _,
            // Checked against the document before each use.
            autoformat_review: _,
            // Like the clipboard: what the next paste can make a move of.
            pending_move: _,
            move_text: _,
            shape_nav: _,
            clipboard_text: _,
            clipboard_token: _,
            clip_history: _,
            find: _,
            goal_x: _,
            page_hint: _,
            new_header_parts: _,
            hf_return: _,
            md_source: _,
            md_file: _,
            review_target: _,
            registry: _,
            author: _,
            initials: _,
            painter: _,
            copied_format: _,
            status: _,
            history,
            undo_evicted,
            // Only decides what an Undo adds to the AutoCorrect exceptions.
            autocap: _,
            redo,
            typing_open,
            // Checked against the caret and the text before each use.
            typing: _,
            math_left: _,
            join_next,
            joinable,
            in_step: _,
            only_read: _,
            rev: _,
            cache: _,
            layout: _,
            originals: _,
            protect_exceptions: _,
            picture_looks: _,
            last_command: _,
            recording: _,
            macros: _,
            versions: _,
            building_blocks: _,
            autosave: _,
            bib_style: _,
            merge: _,
            ui_requests: _,
            has_windows: _,
            document_id: _,
            read_aloud: _,
            prefs: _,
            normal_store: _,
            template_read: _,
            pending_template: _,
            run_depth: _,
            keymap: _,
            ribbon: _,
            // A preference for new documents, like `prefs`: not part of this document.
            editing_lang: _,
            // Equation editing mode, like `view`: not part of the document or its history.
            math: _,
            math_latex: _,
            math_normal_text: _,
            // The save password, like the file path: not an edit to the document.
            password: _,
            #[cfg(not(target_arch = "wasm32"))]
                recovery: _,
            also_selected: _,
            // Column selection, like `sel`'s shape: valid only while `sel` matches it.
            column: _,
            table_selection,
            widened: _,
            column_mode: _,
            extend_mode: _,
            // Hyperlink history, like the caret history: not part of the document.
            link_back: _,
            link_forward: _,
            // Go Back's places, like the caret history: not part of the document.
            edit_marks: _,
            go_back_step: _,
            // Host locale used for new documents and automatic region preferences.
            system_region: _,
            // Which documents are open, and this one's name and recovery copy: no edit changes them.
            untitled: _,
            made_rev: _,
            #[cfg(not(target_arch = "wasm32"))]
                recovery_slot: _,
            others: _,
            order: _,
            untitled_count: _,
            stand_in: _,
        } = self;
        let head = if history.len() + SNAPSHOT_HEAD > MAX_UNDO { history.iter().take(SNAPSHOT_HEAD).cloned().collect() } else { Vec::new() };
        EditSnapshot {
            doc: doc.clone(),
            sel: sel.clone(),
            table_selection: table_selection.clone(),
            history_len: history.len(),
            evicted: *undo_evicted,
            head,
            redo: redo.clone(),
            typing_open: *typing_open,
            join_next: *join_next,
            joinable: *joinable,
            dirty: *dirty,
            pending: pending.clone(),
            pending_at: pending_at.clone(),
        }
    }

    /// Put a snapshot back: the commands run since leave no trace in the document, the
    /// selection or undo/redo (undo steps the limit pushed out meanwhile come back). The layout
    /// is recomputed.
    pub fn restore(&mut self, snap: EditSnapshot) {
        let EditSnapshot {
            doc,
            sel,
            table_selection,
            history_len,
            evicted,
            head,
            redo,
            typing_open,
            join_next,
            joinable,
            dirty,
            pending,
            pending_at,
        } = snap;
        let gone = usize::try_from(self.undo_evicted.saturating_sub(evicted)).unwrap_or(usize::MAX);
        if gone > 0 {
            let back = gone.min(head.len());
            self.history.splice(0..0, head.into_iter().take(back));
        }
        self.undo_evicted = evicted;
        self.doc = doc;
        self.sel = sel;
        self.also_selected.clear();
        self.table_selection = table_selection;
        self.history.truncate(history_len);
        self.redo = redo;
        self.typing_open = typing_open;
        self.typing = None;
        self.join_next = join_next;
        self.joinable = joinable;
        self.touch();
        self.dirty = dirty;
        self.pending = pending;
        self.pending_at = pending_at;
    }

    /// Make the selection valid for the current document.
    pub fn clamp_selection(&mut self) {
        self.sel.anchor = self.doc.clamp(&self.sel.anchor);
        self.sel.focus = self.doc.clamp(&self.sel.focus);
        // The equation being edited must still be there (undo, edits elsewhere).
        if let Some(m) = &self.math {
            let eq = self.doc.para_at(&m.at).and_then(|p| match p.object_at(m.at.off) {
                Some(doc4me_doc::InlineObject::Equation { math, .. }) => Some(doc4me_doc::math_edit::clamp(&math.nodes, &m.pos)),
                _ => None,
            });
            match eq {
                Some(pos) => {
                    if let Some(m) = self.math.as_mut() {
                        m.pos = pos;
                    }
                }
                None => self.math = None,
            }
        }
    }

    /// Does view-only mode refuse command `id`? Document edits, undo, redo and repeat are
    /// blocked; file commands and commands that only read or move the caret still run.
    pub fn view_blocks(&self, id: &str, mutates: bool) -> bool {
        let edits = mutates || matches!(id, "edit.undo" | "edit.redo" | "edit.repeat");
        self.view_only && edits && !id.starts_with("file.")
    }

    /// Run a command by id with JSON params (the single entry point for the UI, CLI, MCP and
    /// control channel). Mutating commands are undoable; a failed command leaves the document as
    /// it was; a panic inside a command becomes an error.
    /// Queue a request for the front end. A headless session (CLI, MCP) never drains the queue,
    /// so only the newest [`MAX_UI_REQUESTS`] are kept (WordCraft #3997), and of the Paste Special
    /// requests only the newest, which holds what it was asked to paste.
    pub fn push_ui_request(&mut self, req: Value) {
        if req["open"] == "pasteSpecial" {
            self.ui_requests.retain(|r| r["open"] != "pasteSpecial");
        }
        if self.ui_requests.len() >= MAX_UI_REQUESTS {
            self.ui_requests.remove(0);
        }
        self.ui_requests.push(req);
        // Requests can carry text (Paste Special's preview): the oldest go once they add up.
        let mut size: usize = self.ui_requests.iter().map(value_bytes).sum();
        while size > MAX_UI_REQUEST_BYTES && self.ui_requests.len() > 1 {
            size -= value_bytes(&self.ui_requests.remove(0));
        }
    }

    /// Why command `id` can't run now, for greying it out: its own `enabled` check, then what an open
    /// Markdown Source view refuses. `None` when it can run (or doesn't exist).
    pub fn why_disabled(&self, id: &str) -> Option<&'static str> {
        let spec = self.registry.get(id)?;
        self.cannot_start(spec)
            .or_else(|| crate::cmd::md_source::refusal(self, id, spec.mutates))
            .or_else(|| if spec.mutates { crate::cmd::protect::greyed_out(self, id, || self.protect_exceptions()) } else { None })
    }

    /// [`crate::cmd::protect::has_exceptions`] for the document as it is now: it walks the whole
    /// document, and the ribbon asks for every button, so the answer is kept per revision.
    fn protect_exceptions(&self) -> bool {
        let key = (self.document_id, self.rev, self.author.clone());
        let mut kept = self.protect_exceptions.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((k, yes)) = kept.as_ref()
            && *k == key
        {
            return *yes;
        }
        let yes = crate::cmd::protect::has_exceptions(self);
        *kept = Some((key, yes));
        yes
    }

    /// `spec`'s own check, which one of several selected objects can satisfy.
    fn cannot_start(&self, spec: &crate::CommandSpec) -> Option<&'static str> {
        let why = (spec.enabled)(self);
        match spec.objects {
            Some(targets) => crate::cmd::objects::why_no_target(self, targets, why),
            None => why,
        }
    }

    /// Whether [`Session::run`] would start command `id` here: it is known and enabled, and neither
    /// a view-only session, a locked object nor the document's protection refuses it.
    pub fn accepts(&self, id: &str) -> bool {
        self.registry.get(id).is_some_and(|spec| {
            self.why_disabled(id).is_none()
                && !self.view_blocks(id, spec.mutates)
                && !(spec.mutates
                    && (crate::cmd::objects::object_lock_refuses(self, id) || crate::cmd::protect::check_before(self, id, &Value::Null).is_err()))
        })
    }

    /// The formatting waiting for the next typed text, unless Backspace carried it over at a place
    /// the caret has since left, or a selection stands there.
    pub fn waiting(&self) -> Option<&CharProps> {
        let p = self.pending.as_ref()?;
        match &self.pending_at {
            Some(at) if !self.sel.is_collapsed() || self.sel.focus != *at => None,
            _ => Some(p),
        }
    }

    /// Forget formatting Backspace carried over once it no longer applies: whatever moved the
    /// caret (a click, Find, a paste) leaves the next typed text the formatting of where it lands.
    pub(crate) fn drop_stale_carried(&mut self) {
        if self.waiting().is_none() {
            if self.pending_at.is_some() {
                self.pending = None;
            }
            self.pending_at = None;
        }
    }

    /// Run a command by id with JSON params (the single entry point for the UI, CLI, MCP and
    /// control channel). A failed command leaves the document as it was; a panic inside a command,
    /// or in the checks before it and the work after it, becomes an error.
    pub fn run(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        // Panics in the command and in the work after it are caught further in, where the document
        // is put back; this catches the rest, such as the checks before a command.
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.run_checked(id, params))).unwrap_or_else(|p| {
            let e = panicked(id, &*p);
            self.status = e.to_string();
            Err(e)
        })
    }

    fn run_checked(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        if self.md_source.is_some()
            && let Some(mutates) = self.registry.get(id).map(|spec| spec.mutates)
        {
            crate::cmd::md_source::before_command(self, id, mutates)?;
        }
        self.drop_stale_carried();
        let document = self.document_id;
        let before = (self.pending.clone(), self.pending_at.clone());
        // A command that edits or moves the selection ends the change Next / Previous Change
        // selected, unless it is that navigation or the Accept or Reject that follows it.
        let review = matches!(
            id,
            "review.nextChange" | "review.previousChange" | "review.accept" | "review.reject" | "review.acceptAndNext" | "review.rejectAndNext"
        );
        let moves = id.starts_with("caret.") || id.starts_with("select.") || self.registry.get(id).is_some_and(|spec| spec.mutates);
        if !review && moves {
            self.review_target = None;
        }
        let sel_before = (!review && self.review_target.is_some()).then(|| self.sel.clone());
        let from_body = (self.sel.focus.story == StoryRef::Body).then(|| self.sel.clone());
        let result = self.run_command(id, params);
        // The command is done: results that can't follow it are searched for anew.
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.follow_find_scope())).is_err() {
            self.clear_find_results();
        }
        if self.document_id != document {
            // Another document is active now: what follows compares this one before and after.
            return result;
        }
        if result.is_ok() && from_body.is_some() && self.in_header_footer() {
            self.hf_return = from_body;
        }
        if sel_before.is_some_and(|sel| sel != self.sel) {
            self.review_target = None;
        }
        if result.is_ok() {
            // Carried formatting the command changed (Bold) is for the caret it left; one it left
            // alone stays only if the caret did.
            if before.1.is_some() && self.pending_at == before.1 && self.pending != before.0 {
                self.pending_at = Some(self.sel.focus.clone());
            }
            self.drop_stale_carried();
        } else {
            (self.pending, self.pending_at) = before;
        }
        result
    }

    /// Runs a Markdown Source command. One that fails, in its own work or by a panic, leaves the text being
    /// edited, the document, its undo steps and the unsaved flag as they were.
    fn run_source(&mut self, id: &str, run: fn(&mut Session, &Value) -> crate::CmdResult, params: &Value) -> Result<Value, CmdError> {
        let (doc, sel, source, file) = (self.doc.clone(), self.sel.clone(), self.md_source.clone(), self.md_file.clone());
        let (history, redo, evicted) = (self.history.clone(), self.redo.clone(), self.undo_evicted);
        let (dirty, rev) = (self.dirty, self.rev);
        self.typing_open = false;
        let math = self.math.take();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let value = run(self, params)?;
            self.clamp_selection();
            #[cfg(test)]
            injected_panic();
            Ok(value)
        }))
        .unwrap_or_else(|p| Err(panicked(id, &*p)));
        if let Err(e) = &result {
            if self.rev != rev {
                // What was made of the text's document (its layout) isn't of the one that comes back.
                self.rev = self.rev.wrapping_add(1);
            }
            (self.doc, self.sel, self.md_source, self.md_file) = (doc, sel, source, file);
            (self.history, self.redo, self.undo_evicted) = (history, redo, evicted);
            (self.dirty, self.math) = (dirty, math);
            self.status = e.to_string();
        }
        result
    }

    fn run_command(&mut self, id: &str, params: &Value) -> Result<Value, CmdError> {
        let join = std::mem::take(&mut self.join_next);
        let (joinable, in_step) = (self.joinable, self.in_step);
        self.drop_stale_pronoun();
        let reg = self.registry.clone();
        let Some(spec) = reg.get(id) else { return Err(CmdError::Unknown(id.to_string())) };
        if let Some(why) = self.cannot_start(spec) {
            return Err(CmdError::Disabled(format!("{id}: {why}")));
        }
        if self.view_blocks(id, spec.mutates) {
            return Err(CmdError::Disabled(format!("{id}: the document is view only")));
        }
        if spec.mutates && crate::cmd::objects::object_lock_refuses(self, id) {
            return Err(CmdError::Disabled(format!("{id}: the object is locked")));
        }
        // Restrict Editing: refused outright, or allowed as long as it only edits the exceptions.
        let guard = if spec.mutates { crate::cmd::protect::check_before(self, id, params)? } else { false };
        // Markdown Source takes its own undo step, one for the whole visit, when its text reaches
        // the document.
        if crate::cmd::md_source::is_own(id) {
            return self.run_source(id, spec.run, params);
        }
        // Macro recording and Repeat. Set as Default and Reset change saved preferences: Repeat or
        // a macro must not redo them.
        let template_command = id.ends_with(".setDefault") || id == "defaults.reset";
        let record = !matches!(id, "tools.recordMacro" | "tools.macros" | "edit.undo" | "edit.redo" | "edit.repeat")
            && !template_command
            && (spec.mutates || id.starts_with("caret.") || id.starts_with("select."));
        // A password never lands in a recorded macro or Repeat.
        let kept = || {
            let mut p = params.clone();
            if let Some(m) = p.as_object_mut() {
                m.remove("password");
                if id == "styles.modify" {
                    m.remove("newDocuments");
                }
            }
            p
        };
        // Caret and selection commands add a macro step too, but a macro runner may leave its
        // successful prefix in the document.
        let steps_before = self.recording.as_ref().filter(|_| record || spec.mutates).map(|(_, steps)| steps.len());
        if record && let Some((_, steps)) = self.recording.as_mut() {
            steps.push((id.to_string(), kept()));
        }
        let last_command = spec.mutates.then(|| self.last_command.clone());
        if spec.mutates && !template_command && !matches!(id, "edit.undo" | "edit.redo" | "edit.repeat") {
            self.last_command = Some((id.to_string(), kept()));
        }
        // A command that fails leaves the equation being edited open and the caret in it, and a
        // header or footer edit's way back to the body as it was.
        let math_before = (self.math.clone(), self.sel.clone(), self.math_left);
        let hf_return_before = spec.mutates.then(|| self.hf_return.clone());
        // Typing, caret movement and selection outside the equation commands leave the equation.
        self.math_left = false;
        if self.math.is_some()
            && leaves_equation(id)
            && let Some(m) = self.math.take()
        {
            let off = m.at.off + doc4me_doc::para::OBJ.len_utf8();
            self.sel = Selection::caret(Pos { off, ..m.at });
            self.math_left = true;
        }
        // The undo stacks are snapshotted whole, not as a length: commands run nested commands,
        // whose checkpoints, undos and redos (and evictions at the limit) must be put back too.
        let before_doc = if spec.mutates {
            Some((
                self.doc.clone(),
                self.sel.clone(),
                self.history.clone(),
                self.redo.clone(),
                self.typing_open,
                self.undo_evicted,
                (self.column.clone(), self.column_mode),
                self.table_selection.clone(),
                self.dirty,
            ))
        } else {
            None
        };
        // After the snapshot: a command that is refused leaves the setting as it was.
        if spec.mutates && self.doc.settings.protection.as_deref() == Some("trackedChanges") {
            self.doc.settings.track_changes = true;
        }
        let typing = spec.id == "text.insert" || spec.id == "equation.type";
        if spec.mutates && !typing {
            self.typing_open = false;
        }
        let mut pushed = false;
        if spec.mutates {
            let label = if typing { "Typing" } else { spec.label };
            if !(in_step || join && joinable) || self.history.is_empty() {
                self.checkpoint(label);
                pushed = true;
            }
            self.joinable = true;
        } else if !spec.id.starts_with("caret.") && !spec.id.starts_with("view.") {
            // Non-mutating commands other than caret movement keep the typing group.
        } else if spec.id.starts_with("caret.") {
            self.typing_open = false;
        }
        // Only the paste right after a tracked cut makes it a move. A command that fails gives the
        // move back below: nothing came between the cut and the paste.
        let move_before = self.pending_move.clone();
        if (spec.mutates || id.starts_with("table.firstCell") || id.starts_with("table.lastCell"))
            && !matches!(id, "edit.cut" | "edit.paste" | "edit.pasteMerge" | "edit.pasteSpecial")
        {
            self.pending_move = None;
        }
        // Floating shape navigation ends with Esc, a caret move or an edit.
        if (spec.mutates || id.starts_with("caret.") || id == "select.collapse") && id != "select.floatingShapes" {
            self.shape_nav = false;
        }
        // Move Text / Copy Text wait only through caret moves and selections, for Enter.
        if (spec.mutates || matches!(id, "edit.undo" | "edit.redo" | "select.collapse"))
            && !matches!(id, "text.newParagraph" | "edit.moveText" | "edit.copyText")
        {
            self.move_text = None;
        }
        // The Spike belongs to no document: a refused Spike command puts it back on its own.
        let blocks_before = matches!(id, "edit.spike" | "edit.insertSpike").then(|| self.building_blocks.clone());
        // Comparing can put an untitled document here: refused, this one keeps its file and versions.
        let identity = matches!(id, "review.compare" | "review.combine").then(|| (self.path.clone(), self.file_name.clone(), self.versions.clone()));
        // A refused default proofing language isn't kept for new documents either.
        let language = (id == "review.language").then(|| (self.prefs.default_language.clone(), self.prefs.detect_language));
        let sel_before = self.sel.clone();
        let cells_before = self.table_selection.clone();
        let document_id = self.document_id;
        let mark = documents::document_id_mark();
        let mutates = spec.mutates;
        let waiting = (self.pending.clone(), self.pending_at.clone());
        let math_bold = self.math.as_ref().and_then(|m| m.bold);
        let rev_before = self.rev;
        // What an edit or the work after it moves along with the document.
        let around = mutates.then(|| Around::of(self));
        // The requests for the front end this command makes wait in a queue of their own: one that
        // fails in the work after it (Close, a dialog) drops them and nothing else.
        let queue_before = std::mem::take(&mut self.ui_requests);
        // Set As Default queues its change to the Normal template and may change `prefs`: both are
        // dropped when the command fails, and the outermost command writes the queue.
        let template_before = std::mem::take(&mut self.pending_template);
        let saves_defaults = template_command || id == "styles.modify" && params.get("newDocuments").and_then(Value::as_bool) == Some(true);
        let prefs_before = saves_defaults.then(|| self.prefs.clone());
        self.run_depth = self.run_depth.saturating_add(1);
        let (run, objects) = (spec.run, spec.objects);
        self.only_read = false;
        self.in_step = in_step || mutates && !matches!(id, "edit.undo" | "edit.redo" | "edit.repeat");
        // Equations build up with the user's recognized function names.
        let functions = if id.starts_with("equation.") || id.starts_with("insert.") { self.prefs.math_functions.clone() } else { None };
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            doc4me_doc::math_linear::with_functions(functions.as_deref(), || {
                crate::cmd::canvas::member_command(self, id).unwrap_or_else(|| match objects {
                    Some(targets) => crate::cmd::objects::run_on_objects(self, targets, run, params),
                    None => crate::cmd::column::dispatch(self, id, mutates, run, params),
                })
            })
        }));
        self.in_step = in_step;
        self.run_depth = self.run_depth.saturating_sub(1);
        if self.sel != sel_before || matches!(id, "edit.undo" | "edit.redo") {
            self.member = None;
        }
        let only_read = std::mem::take(&mut self.only_read);
        let mut result = result.unwrap_or_else(|p| Err(panicked(id, &*p)));
        // Set when the command did its work and something after it failed.
        let mut after_failed = false;
        // A command that changed nothing (Backspace at the start, an alignment the paragraph
        // already has) is not an edit: no undo step, the redo stack and the unsaved flag stay.
        let mut nothing_changed = false;
        if result.is_ok() {
            let looked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Comparing again makes the same document anew, still an edit to save or undo.
                !matches!(id, "edit.undo" | "edit.redo" | "edit.undoTo" | "edit.repeat" | "review.compare" | "review.combine")
                    && !id.starts_with("file.")
                    && document_id == self.document_id
                    && self.sel == sel_before
                    && (&self.pending, &self.pending_at) == (&waiting.0, &waiting.1)
                    && self.math.as_ref().is_none_or(|m| m.bold == math_bold)
                    && before_doc.as_ref().is_some_and(|(doc, _, _, _, _, _, column, table, _)| {
                        column.0 == self.column && *table == self.table_selection && doc.same_content(&self.doc)
                    })
                    // A connector left stale (by a file or an older edit) is rerouted: that is a change.
                    && !(crate::cmd::connectors::reroutes_after(id) && crate::cmd::connectors::reroute(self))
            }));
            match looked {
                Ok(same) => nothing_changed = same,
                Err(p) => {
                    result = Err(panicked(id, &*p));
                    after_failed = true;
                }
            }
        }
        let mut before_doc = before_doc;
        // The command opened, made, closed or switched to a document. Done, the document it
        // started in loses the undo step made for the command: opening another is no edit there.
        // Refused, the documents it opened close again and the first is active, as it was.
        if self.document_id != document_id {
            if result.is_ok() {
                if let Some((doc, sel, history, redo, typing_open, evicted, ..)) = before_doc.take() {
                    self.put_back_parked(document_id, doc, sel, history, redo, typing_open, evicted);
                }
            } else if self.is_open(document_id) {
                self.return_to(document_id, mark, after_failed);
            }
        }
        // The check of a protected document and the work after a command walk the document it made:
        // a refusal or a panic there takes the command back, as a failure of its own does.
        if result.is_ok() {
            let after = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // Restrict Editing: outside the exceptions nothing may change.
                if guard
                    && let Some((before, ..)) = &before_doc
                    && !crate::cmd::protect::outside_unchanged(before, &self.doc, &self.author)
                {
                    return Err(CmdError::Disabled(format!("{id}: only the editable regions of this protected document can change")));
                }
                if !(mutates && only_read) && !nothing_changed {
                    let before = before_doc.as_ref().map(|(doc, ..)| doc);
                    self.after_command(spec, before, &sel_before, &cells_before);
                }
                #[cfg(test)]
                injected_panic();
                Ok(())
            }));
            if let Err(e) = after.unwrap_or_else(|p| Err(panicked(id, &*p))) {
                result = Err(e);
                after_failed = true;
            }
        }
        // Last: nothing takes a written template back.
        if let Err(e) = self.settle_template(id, template_before, result.is_ok()) {
            result = Err(e);
            after_failed = true;
        }
        if after_failed && self.document_id != document_id && self.is_open(document_id) {
            self.return_to(document_id, mark, true);
        }
        let made = std::mem::replace(&mut self.ui_requests, queue_before);
        if !after_failed {
            for request in made {
                self.push_ui_request(request);
            }
        }
        if result.is_err()
            && let Some(prefs) = prefs_before
        {
            self.prefs = prefs;
        }
        match &result {
            Ok(_) if spec.mutates && only_read => {
                if let Some((_, _, h, r, t, ev, ..)) = before_doc {
                    self.history = h;
                    self.redo = r;
                    self.typing_open = t;
                    self.undo_evicted = ev;
                }
                self.clamp_selection();
                if self.sel != sel_before {
                    self.typing_open = false;
                    self.also_selected.clear();
                    self.table_selection = None;
                }
                if let Some(last) = last_command {
                    self.last_command = last;
                }
                if record && let Some((_, steps)) = self.recording.as_mut() {
                    steps.pop();
                }
            }
            Ok(_) if nothing_changed => {
                if let Some((doc, _, h, r, t, ev, _, _, dirty)) = before_doc {
                    // The same content: the blocks the undo steps share.
                    self.doc = doc;
                    self.history = h;
                    self.redo = r;
                    self.typing_open = t;
                    self.undo_evicted = ev;
                    self.dirty = dirty;
                    self.joinable = in_step || join && joinable;
                }
                // Selected ink stays selected: it was kept for the revision an edit would reach.
                let rev = self.rev;
                crate::cmd::draw::rekey_lasso(self, rev, rev);
                // Objects already lined up or evenly spaced stay picked for the next of these.
                if !matches!(id, "arrange.alignObjects" | "arrange.distribute") {
                    self.also_selected.clear();
                }
            }
            Ok(_) => {}
            Err(e) => {
                self.pending_move = move_before;
                if let Some((default, detect)) = language {
                    self.prefs.default_language = default;
                    self.prefs.detect_language = detect;
                }
                if let Some((path, name, versions)) = identity {
                    self.path = path;
                    self.file_name = name;
                    self.versions = versions;
                }
                let restored = before_doc.is_some();
                if let Some((d, s, h, r, t, ev, c, table, dirty)) = before_doc {
                    // What was made of the document on the way (its layout) isn't of the one that
                    // comes back.
                    if self.rev != rev_before {
                        self.rev = self.rev.wrapping_add(1);
                    } else if !d.same_content(&self.doc) {
                        self.layout = None;
                    }
                    self.dirty = dirty;
                    if pushed {
                        // Its undo step is gone: the next one of its group has none to join.
                        self.joinable = false;
                    }
                    self.doc = d;
                    self.sel = s;
                    if let Some(around) = around {
                        around.put_back(self);
                    }
                    self.find_again();
                    self.history = h;
                    self.redo = r;
                    self.typing_open = t;
                    // The steps the command pushed out are back, so they no longer count as gone.
                    self.undo_evicted = ev;
                    (self.column, self.column_mode) = c;
                    self.table_selection = table;
                    if let Some(blocks) = blocks_before {
                        self.building_blocks = blocks;
                    }
                    // The edit was taken back: Repeat still means the command before it.
                    if let Some(last) = last_command {
                        self.last_command = last;
                    }
                }
                // Nor does a macro being recorded keep the step of a command that failed.
                if let (Some(len), Some((_, steps))) = (steps_before, self.recording.as_mut()) {
                    steps.truncate(len);
                }
                if self.document_id == document_id {
                    if let Some(back) = hf_return_before {
                        self.hf_return = back;
                    }
                    let (math, sel, left) = math_before;
                    if math.is_some() && (restored || self.math.is_none()) {
                        (self.math, self.sel, self.math_left) = (math, sel, left);
                    } else if restored {
                        self.math = None;
                    } else if after_failed {
                        if self.rev == rev_before {
                            // No edit: it only moved the selection.
                            self.sel = sel_before;
                            self.table_selection = cells_before;
                        } else {
                            // Undo, a macro or a restored version, with no document to put back:
                            // what it did stays, and nothing may point into the one before.
                            self.also_selected.clear();
                            self.member = None;
                            self.clamp_selection();
                        }
                    }
                }
                self.status = e.to_string();
            }
        }
        result
    }

    /// The work after a command that did something: `before` is the document it started with, for
    /// one that edits.
    fn after_command(
        &mut self,
        spec: &crate::CommandSpec,
        before: Option<&Document>,
        sel_before: &Selection,
        cells_before: &Option<Arc<TableSelection>>,
    ) {
        let id = spec.id;
        if spec.mutates {
            // Formatting changed while tracking becomes a formatting revision.
            if let Some(before) = before {
                crate::cmd::fmt_revisions::record(self, id, before);
            }
            self.touch();
            self.doc.ensure_nonempty();
            if let Some(boxes) = before.and_then(|before| crate::cmd::boxes_before(id, before)) {
                crate::cmd::repair_deleted_text_boxes(self, &boxes);
            }
            self.doc.prune_text_boxes();
            // Glued connectors follow the shapes they join.
            if crate::cmd::connectors::reroutes_after(id) && crate::cmd::connectors::reroute(self) {
                self.touch();
            }
        }
        self.clamp_selection();
        self.note_typing(id, before, sel_before);
        // A selection command that moves the insertion point ends the typing group, like
        // caret movement: typing, Select, typing are two undo steps (#419).
        if !spec.mutates && self.sel != *sel_before {
            self.typing_open = false;
        }
        if spec.mutates && !matches!(id, "edit.undo" | "edit.redo") {
            self.note_edit();
        }
        // Outline view: collapsed headings follow edits; the caret stays where it shows.
        crate::cmd::outline::after_command(self, sel_before);
        // Extra selected objects last until something else is edited or selected.
        if !matches!(id, "select.addObject" | "arrange.ungroup" | "arrange.alignObjects" | "arrange.distribute")
            && !spec.objects.is_some_and(|o| o.each)
            && (spec.mutates || self.sel != *sel_before)
        {
            self.also_selected.clear();
        }
        if !id.starts_with("table.select")
            && !matches!(id, "edit.undo" | "edit.redo")
            && ((self.sel != *sel_before && self.selected_table_cells().is_none())
                // A caret or selection command that chose cells itself (Select All growing
                // from a cell, Shift+arrows across cells) keeps them.
                || ((id.starts_with("caret.") || id.starts_with("select.")) && same_cells(&self.table_selection, cells_before)))
        {
            self.table_selection = None;
        }
    }

    /// After a command: the queue it started with comes back; a change to the Normal template it
    /// made goes to the command that ran it or, at the outermost one, into the template. The
    /// template is a file anyone can replace, so a panic reading it is an error like the others.
    fn settle_template(&mut self, id: &str, before: Vec<crate::cmd::defaults::TemplateEdit>, succeeded: bool) -> Result<(), CmdError> {
        let edits = std::mem::replace(&mut self.pending_template, before);
        if !succeeded || edits.is_empty() {
            return Ok(());
        }
        if self.run_depth > 0 {
            self.pending_template.extend(edits);
            return Ok(());
        }
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::cmd::defaults::commit_template(self, edits)))
            .unwrap_or_else(|_| Err(CmdError::Failed(format!("{id}: the Normal template could not be updated"))))
    }

    /// The paragraph path the caret is in.
    pub fn caret_path(&self) -> &Path {
        &self.sel.focus.path
    }
    pub fn story(&self) -> StoryRef {
        self.sel.focus.story
    }

    /// Formatting typing would use at the caret: [`Self::caret_props`] without the run's
    /// direction. New text takes its direction from its own letters, as on screen, so a Latin link
    /// or date inserted into Hebrew isn't saved as right-to-left; the DOCX writer marks the
    /// right-to-left pieces itself. The complex-script language stays.
    pub fn typing_props(&self) -> CharProps {
        CharProps { rtl: None, ..self.caret_props() }
    }

    /// The formatting at the caret, as the ribbon and the panes show it.
    pub fn caret_props(&self) -> CharProps {
        if let Some(p) = self.waiting() {
            return p.clone();
        }
        // Over a selection, typing takes the first selected character's formatting, whichever way
        // the selection was made; the new text is not part of its link or note number.
        let (a, _) = self.sel.ordered();
        if !self.sel.is_collapsed()
            && let Some(p) = self.doc.para_at(&a).filter(|p| a.off < p.len())
        {
            let props = p.props_of_char(a.off);
            return without_note_style(if props.link.is_some() { props.unlinked() } else { props.clone() }).without_symbol();
        }
        let f = &self.sel.focus;
        let Some(p) = self.doc.para_at(f) else { return CharProps::default() };
        let props = p.props_at(f.off);
        // As in Word, text typed at either end of a hyperlink isn't part of it; only typing
        // inside the link extends it.
        let inside_link = props.link.is_some() && f.off > 0 && f.off < p.len() && {
            let next = p.props_of_char(f.off);
            next.link == props.link && next.link_info == props.link_info
        };
        let mut c = without_note_style(if props.link.is_some() && !inside_link { props.unlinked() } else { props.clone() }).without_symbol();
        // What a break clears belongs to that break, not to what is typed next to it.
        c.break_clear = None;
        c
    }

    /// Words in the document, as the status bar shows them (see [`Prefs::count_notes`]).
    pub fn word_count(&self) -> usize {
        if self.prefs.count_notes { self.doc.word_count_including_notes() } else { self.doc.word_count() }
    }

    /// Selected plain text.
    pub fn selected_text(&self) -> String {
        if let Some(ranges) = self.table_text_ranges() {
            return ranges.into_iter().filter_map(|(a, _)| self.doc.para(a.story, &a.path).map(|p| p.plain_text())).collect::<Vec<_>>().join("\n");
        }
        if let Some(rows) = self.column_segments() {
            // A block selection: each row's piece, as Copy takes it.
            return rows.iter().map(|(a, b)| self.doc.copy_range(a, b).plain_text()).collect::<Vec<_>>().join("\n");
        }
        let (a, b) = self.sel.ordered();
        self.doc.copy_range(&a, &b).plain_text()
    }

    /// The selected text as Copy hands it to other programs: symbol font characters as their
    /// Unicode ones, objects left out.
    pub fn selected_clipboard_text(&self) -> String {
        if self.selected_table_cells().is_some() {
            return self.selected_text();
        }
        if let Some(rows) = self.column_segments() {
            return rows.iter().map(|(a, b)| self.doc.copy_range(a, b).clipboard_text()).collect::<Vec<_>>().join("\n");
        }
        let (a, b) = self.sel.ordered();
        self.doc.copy_range(&a, &b).clipboard_text()
    }
}

/// The word being typed, left without a spelling squiggle until the caret leaves it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct TypedWord {
    /// Where the caret was when the word was typed.
    at: Pos,
    /// The word's byte range in its paragraph.
    start: usize,
    end: usize,
}

/// The citation style a document records (References › Style), APA when it records none or
/// one we don't know.
/// The byte range of the word the caret at `off` ends or sits in, counting apostrophes and
/// hyphens as the spelling check does; `None` unless a letter or digit comes before the caret.
fn typed_range(text: &str, off: usize) -> Option<(usize, usize)> {
    let in_word = |c: char| doc4me_doc::bidi::is_word_char(c) || matches!(c, '’' | '-');
    let before = text.get(..off)?;
    let start = before.char_indices().rev().take_while(|&(_, c)| in_word(c)).last().map(|(i, _)| i)?;
    let end = off.saturating_add(text.get(off..)?.chars().take_while(|&c| in_word(c)).map(char::len_utf8).sum::<usize>());
    text.get(start..off)?.chars().any(char::is_alphanumeric).then_some((start, end))
}
