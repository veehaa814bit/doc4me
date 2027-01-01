//! The document canvas: pages on a grey background, rendered by the engine into textures (one
//! per page, re-rendered only when the page's content changes), with the caret, selection,
//! rulers and mouse editing drawn by egui on top.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use doc4me_doc::{PartKind, Pos, StoryRef};
use doc4me_layout::{DocLayout, Page, Placed};
use egui::{Color32, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use serde_json::json;

use crate::WordApp;
use crate::theme::{Tokens, regular, semibold};

/// Points on screen per document point at 100% (96 px per inch, like a word processor).
pub const PX_PER_PT: f32 = 96.0 / 72.0;
pub(crate) const GAP: f32 = 18.0;
const RULER: f32 = 22.0;
/// How long a window keeps its size before the text of Read Mode and Web Layout is wrapped to it.
const RESIZE_SETTLE: f64 = 0.16;

/// Drag-select auto-scroll (#688): the pointer within this many points of the viewport's edge
/// starts scrolling, like Word.
const EDGE_MARGIN: f32 = 32.0;
/// Auto-scroll speed (points/s) at the margin's inner boundary and at (or past) the edge.
const EDGE_SPEED_MIN: f32 = 45.0;
const EDGE_SPEED_MAX: f32 = 720.0;
/// Longest frame time trusted for auto-scroll (a stall shouldn't jump the page).
const EDGE_MAX_DT: f32 = 0.1;

pub struct CanvasState {
    /// Where the found text is on the pages, kept while the document, its layout and the search stay.
    found: Option<FoundMarks>,
    /// The selection this window last put on the primary selection (Linux and the BSDs).
    pub(crate) primary: Option<crate::primary_selection::Offer>,
    /// The table size under the pointer in Insert › Table's grid, for this frame.
    pub(crate) table_preview: Option<(usize, usize)>,
    /// The command under the pointer on the floating toolbar, in a ribbon gallery or in one of the
    /// ribbon's menus, for this frame.
    pub(crate) command_preview: Option<(String, serde_json::Value)>,
    /// The control that was clicked, while the pointer is still on it.
    pub(crate) preview_spent: Option<&'static str>,
    /// The page with that table in it, or as that command would leave it ([`shown_preview`]).
    preview: Option<PagePreview>,
    textures: HashMap<usize, (u64, TextureHandle)>,
    /// What each page texture was rendered from ([`PageSig`]).
    page_sigs: HashMap<usize, PageSig>,
    /// What each page of the current layout holds, fingerprinted once per layout.
    pub(crate) page_keys: PageKeys,
    /// A gesture on a touchscreen over the document ([`touch_input`]).
    touch: Option<TouchGesture>,
    pub scroll_to_caret: bool,
    /// The command running comes from the pointer on the page, which stays where it is
    /// ([`WordApp::run_keep_view`]).
    pub(crate) keep_view: bool,
    /// A heading navigation click aligns its page against the navigation pane, not just visible.
    pub(crate) nav_to_caret: bool,
    /// Touchpad travel not yet converted to an entire reading-column turn.
    read_wheel_accum: f32,
    /// Last actual viewport seen during a resize, distinct from the committed reading page size.
    read_viewport: Option<egui::Vec2>,
    read_resized_at: f64,
    /// Web Layout's work area, as wide as it was last seen, and when it last changed.
    web_viewport: Option<(f32, f64)>,
    /// Reading controls (as opposed to window resizes) must reflow without debounce.
    pub(crate) read_force_reflow: bool,
    /// First text position on the column currently leading the reading viewport, captured from
    /// last frame's layout. Survives changing page sizes, even when the caret stays elsewhere.
    pub(crate) read_first_visible: Option<Pos>,
    /// An animated column-turn destination; intermediate offsets are allowed during the motion.
    read_target_page: Option<usize>,
    pub caret_visible_since: f64,
    /// The caret's colour and what it was worked out for ([`caret_color_at`]).
    caret_bg: Option<((u64, usize, u32, u32), Color32)>,
    dragging: bool,
    /// Alt+drag: where the column (block) selection started (page, x, y) and its last end.
    column_drag: Option<((usize, f32, f32), (usize, f32, f32))>,
    /// Selected text being dragged; Option/Alt or Ctrl copies instead of moving it.
    pub(crate) text_drag: Option<TextDrag>,
    /// The last primary press on the page (time, screen point, clicks in a row), to count
    /// double- and triple-presses as they go down (egui reports them on release).
    pub(crate) last_press: Option<(f64, Pos2, u8)>,
    /// The press before went into another header or footer, so the double-click it starts is done.
    pub(crate) hf_press_switched: bool,
    /// The input method's composition was begun in an equation.
    pub(crate) ime_in_math: bool,
    /// An input method just erased part of the equation; the text that follows replaces it.
    /// The value is the undo depth it left: a step made since is not to be joined.
    pub(crate) ime_math_erased: Option<usize>,
    /// The press began on the grey around the pages, so its drag keeps the arrow.
    press_on_grey: bool,
    /// A press on text over a Behind Text object, with where it was: a drag from there moves the
    /// object, a click edits the text.
    pub(crate) behind_press: Option<(doc4me_layout::hit::ObjectHit, Pos2)>,
    /// A drag after a double-click, triple-click or Ctrl/⌘+click: the unit it extends by, the
    /// unit first selected, and the last position the pointer hit.
    unit_drag: Option<UnitDrag>,
    pub last_highlight: String,
    pub highlighter: Option<String>,
    highlight_press: bool,
    pub last_font_color: String,
    pub last_shading: String,
    pub open_url: Option<String>,
    /// Screen rects of pages last frame (for the control channel: page ↔ screen coordinates).
    pub page_rects: Vec<Rect>,
    /// The page being looked at (see [`viewed_page`]), which the status bar names.
    pub viewed_page: Option<usize>,
    /// Effective scale (screen points per document point).
    pub scale: f32,
    pub canvas_rect: Option<Rect>,
    pub focused: bool,
    pub render_ms: f64,
    pub ime_preedit: String,
    /// The input method's caret in its composition, characters from the start; `None` = the end.
    pub(crate) ime_caret: Option<usize>,
    /// The composition as last drawn in the document's font.
    pub(crate) ime_composed: Option<crate::composition::Composed>,
    /// What an input method just deleted, until text replaces it.
    pub(crate) ime_erased: Option<crate::ime_delete::Erased>,
    /// What the input method is writing into, while the page has the keyboard.
    pub(crate) ime_context: Option<crate::ime_delete::Context>,
    /// The caret and revision an input method's own text left ([`crate::ime_delete::written`]).
    pub(crate) ime_written: Option<(doc4me_engine::Selection, u64)>,
    /// A list number selected by clicking it, formatted at its whole list level.
    pub(crate) number_sel: Option<(StoryRef, doc4me_doc::Path)>,
    pub want_focus: bool,
    pub context_issue: Option<serde_json::Value>,
    pub context_synonyms: Option<serde_json::Value>,
    /// Where in the selection the right click that opened the context menu landed, when its proofing rows are for the
    /// word there rather than for the selection or the caret.
    pub(crate) context_click: Option<Pos>,
    /// What the menu's proofing rows were looked up for.
    pub(crate) context_rows: crate::context_rows::ContextRows,
    /// The selection Find or the accessibility checker made to show it: the mini toolbar stays away from it.
    pub(crate) mini_dismissed: Option<doc4me_engine::Selection>,
    /// Typing into a SmartArt graphic: the item, and the undo depth and revision it left.
    pub(crate) smart_art_run: Option<(usize, usize, u64)>,
    /// The mini toolbar beside the text's shortcut menu.
    pub(crate) menu_bar: Option<crate::mini_toolbar::MenuBar>,
    /// Align (Picture and Shape Format) goes by the page instead of the margins.
    pub(crate) align_to_page: bool,
    /// The last frame left the keyboard nowhere.
    unfocused: bool,
    /// The page's own widget, last frame.
    pub(crate) id: Option<egui::Id>,
    /// This frame's Enter or Space is for something else: a menu item, a button or a box has the keyboard.
    pub(crate) keys_elsewhere: bool,
    /// Page number state under a right-click in the header or footer area.
    pub context_page_number: Option<(usize, doc4me_engine::cmd::page_number::PageNumber)>,
    /// The right-click context menu is open (the mini toolbar stands down while it is).
    pub context_menu_open: bool,
    /// Shift+F10 asked for the context menu at the caret (`ribbon_keys`).
    pub context_from_keys: bool,
    /// Where a context menu the keyboard opened shows (a right-click opens it at the pointer).
    context_at: Option<Pos2>,
    /// Where the equation menu opens for a click on the frame's options button, and whether the
    /// click's own frame is over.
    pub(crate) equation_menu: Option<(Pos2, bool)>,
    /// The grip and the options button of that frame on screen: a press on them isn't on the page.
    pub(crate) equation_parts: Option<[Rect; 2]>,
    /// Read Mode: the page number typed so far (Enter goes to it).
    pub(crate) read_goto: String,
    /// AutoComplete: the AutoText entry the letters before the caret begin (Enter inserts it).
    pub(crate) autotext_tip: Option<String>,
    /// Screen rect of the selection's first line, for the floating mini toolbar.
    pub mini_anchor: Option<Rect>,
    /// A picture, shape or text box being dragged by its frame.
    pub(crate) obj_drag: Option<crate::objects::ObjectDrag>,
    /// The selected picture in interactive crop mode, and an active crop-handle drag.
    pub(crate) crop: Option<(Pos, Option<usize>)>,
    pub(crate) crop_drag: Option<crate::crop::CropDrag>,
    /// An ink stroke being drawn with a pen (Draw tab).
    pub(crate) ink: Option<crate::ink::InkDrag>,
    /// The eraser is down: whether it has erased anything in this drag yet.
    pub(crate) erasing: Option<bool>,
    /// The lasso being drawn or dragged, and Ink Replay (Draw tab).
    pub(crate) ink_ui: crate::ink::InkUi,
    /// Wheel/touchpad scrolling (smooth notches, touchpad momentum).
    pub(crate) wheel: crate::scroll::CanvasScroll,
    /// Middle-click scrolling, where the platform supports it.
    pub(crate) auto_scroll: crate::autoscroll::AutoScroll,
    /// The scroll offset and its maximum at the end of last frame.
    pub(crate) scroll_offset: egui::Vec2,
    pub(crate) scroll_max: egui::Vec2,
    /// Explicit page turn to apply on the next frame (reading navigation buttons/keys).
    pub(crate) scroll_request: Option<egui::Vec2>,
    /// The viewport (the content's visible rect on screen) at the end of last frame; the
    /// drag-select edge auto-scroll decides this frame's scroll from it (#688).
    pub(crate) viewport: Option<egui::Rect>,
    /// Pages per row last frame.
    pub cols: usize,
    /// Keeps the reader's place while the pages change size or move into other rows.
    pub(crate) place: crate::zoom_anchor::Place,
    /// The comment whose balloon is selected (its text is editable in place, like Word's).
    pub balloon: Option<u32>,
    /// Give the selected balloon's text field keyboard focus on its next frame.
    pub(crate) balloon_focus: bool,
    /// A comment just made in the Comments pane (its document and number), whose field takes the keyboard.
    pub(crate) new_comment: Option<(u64, u32)>,
    /// The selected balloon shows a reply field.
    pub(crate) balloon_reply: bool,
    /// The selected balloon's height last frame (screen points), for its click area.
    balloon_h: f32,
    /// Screen rects of the comment balloons last frame (for the control channel and tests).
    pub balloon_rects: Vec<(u32, Rect)>,
    /// The comments stand as markers at the page's edge ([`crowded`]), as the last frame found.
    pub(crate) comments_crowded: bool,
    /// Screen rects of those markers last frame.
    pub(crate) comment_markers: Vec<(u32, Rect)>,
    /// The comment chosen in the Comments pane, with the document it is in.
    pub(crate) pane_comment: Option<(u64, u32)>,
    /// What a screen reader is told now ([`crate::announce`]).
    pub(crate) announcement: Option<crate::announce::Announcement>,
    /// Draw Table or Eraser is on (`table_pen`): presses draw instead of moving the caret.
    pub table_tool: Option<crate::table_pen::TableTool>,
    /// Current table-border pen used by the style menu and Border Painter.
    pub table_border: doc4me_doc::props::Border,
    /// The Draw Table stroke (or eraser press) in progress.
    pub(crate) table_stroke: Option<crate::table_pen::PenStroke>,
    /// A table border or the table's resize handle being dragged (`table_resize`).
    pub(crate) table_resize: Option<crate::table_resize::ResizeDrag>,
    /// A table selection area or move handle being dragged (`table_mouse`).
    pub(crate) table_drag: Option<crate::table_mouse::TableDrag>,
    /// The kind of tab stop a click on the ruler places (the selector in the rulers' corner).
    pub tab_kind: doc4me_doc::props::TabAlign,
    /// A tab stop being placed or dragged on the ruler.
    pub(crate) tab_drag: Option<crate::ruler_tabs::TabDrag>,
    /// A margin, indent or column edge being dragged on a ruler.
    pub(crate) live_drag: Option<crate::ruler_indents::LiveDrag>,
    /// The last key ran an Alt shortcut: the text its key sends (it may arrive a frame later)
    /// isn't typed. The next key press clears it.
    pub(crate) swallow_text: bool,
    /// Decimal digits collected while Alt is held for a Windows Alt code.
    pub(crate) alt_code: String,
    /// The composed character that may follow the Alt key release.
    pub(crate) alt_code_echo: Option<crate::keys::AltCodeEcho>,
    /// Alt-code state for focused egui text fields (Find, dialogs and ribbon controls).
    pub(crate) field_alt_code: crate::keys::FieldAltCode,
    /// Word's Ctrl+accent keys (Ctrl+' then e types é): the accent waiting for its letter.
    pub(crate) dead_accent: Option<crate::keys::Accent>,
    /// Create Link is waiting for a click on the text box to link to: the linking box's object.
    pub(crate) link_from: Option<doc4me_doc::Pos>,
    /// What screen readers were last told about the document (#488).
    pub(crate) a11y: crate::a11y::A11yCache,
}

impl CanvasState {
    #[cfg(test)]
    pub(crate) fn previewed(&self) -> Option<&doc4me_engine::Preview> {
        self.preview.as_ref().and_then(|p| p.shown.as_deref())
    }

    /// The command the page was last drawn for, whether or not it could be shown.
    pub(crate) fn command_previewed(&self) -> Option<&(String, serde_json::Value)> {
        self.preview.as_ref().filter(|p| !p.table).map(|p| &p.command)
    }

    /// The cached rendering of a page.
    pub(crate) fn page_texture(&self, page: usize) -> Option<&TextureHandle> {
        self.textures.get(&page).map(|(_, t)| t)
    }

    /// Pages holding a rendering.
    #[cfg(test)]
    pub(crate) fn texture_count(&self) -> usize {
        self.textures.len()
    }
}

impl CanvasState {
    /// The view of another document in this window: its own page, drags, menus and caches, with
    /// the tools and colours picked last and the window's size.
    pub(crate) fn for_another_document(&mut self) -> CanvasState {
        let mut new = CanvasState {
            scale: self.scale,
            canvas_rect: self.canvas_rect,
            read_viewport: self.read_viewport,
            web_viewport: self.web_viewport,
            caret_visible_since: self.caret_visible_since,
            swallow_text: self.swallow_text,
            want_focus: true,
            ..CanvasState::default()
        };
        new.take_tools(self);
        new
    }

    /// Take over the tools and colours picked last in `from`, the view worked in until now.
    pub(crate) fn take_tools(&mut self, from: &mut CanvasState) {
        self.last_highlight.clone_from(&from.last_highlight);
        self.highlighter = from.highlighter.take();
        self.last_font_color.clone_from(&from.last_font_color);
        self.last_shading.clone_from(&from.last_shading);
        self.table_border.clone_from(&from.table_border);
        self.tab_kind = from.tab_kind;
        if let Some(url) = from.open_url.take() {
            self.open_url = Some(url);
        }
    }

    /// The rows and columns of the table the page shows while Insert › Table's grid is pointed at.
    #[cfg(test)]
    pub(crate) fn previewed_table(&self) -> Option<(usize, usize)> {
        let shown = self.preview.as_ref().filter(|p| p.table && p.shown.is_some())?;
        let n = |key: &str| shown.command.1.get(key)?.as_u64().map(|n| n as usize);
        Some((n("rows")?, n("cols")?))
    }

    /// Scroll to `offset` next frame (Synchronous Scrolling moves the other windows so).
    pub(crate) fn request_scroll(&mut self, offset: egui::Vec2) {
        self.scroll_request = Some(offset);
    }

    /// The scroll waiting for the next frame, if any.
    #[cfg(test)]
    pub(crate) fn scroll_request(&self) -> Option<egui::Vec2> {
        self.scroll_request
    }
}

/// A live preview, kept while it is asked for again.
struct PagePreview {
    command: (String, serde_json::Value),
    /// Insert › Table's grid asked for it.
    table: bool,
    /// The layout it was made beside, and what was selected.
    live: std::sync::Arc<DocLayout>,
    sel: doc4me_engine::Selection,
    shown: Option<std::rc::Rc<doc4me_engine::Preview>>,
}

/// Most matches marked on the pages.
const MAX_FOUND_MARKS: usize = 5000;

/// The marked matches' places: page, story and rectangle in page points.
type FoundRects = std::rc::Rc<Vec<(usize, StoryRef, doc4me_geom::Rect)>>;

/// The places of the found text, and what they were worked out from.
struct FoundMarks {
    key: doc4me_engine::FindKey,
    rev: u64,
    page_hint: usize,
    /// Held, so that another layout can't have its address.
    layout: std::sync::Arc<DocLayout>,
    rects: FoundRects,
}

/// Where the page marks found text: every match with Reading Highlight on, otherwise the matches of
/// the Navigation pane's search while the pane is open, whichever of its tabs shows.
pub(crate) fn found_marks(app: &mut WordApp, layout: &std::sync::Arc<DocLayout>) -> FoundRects {
    let reading = app.session.find.highlight;
    let key = if reading {
        Some(app.session.highlight_key())
    } else if app.session.view.nav_pane && crate::panes::results_are_navigations(app) {
        app.session.find_key().cloned()
    } else {
        None
    };
    let Some(key) = key else {
        app.canvas.found = None;
        return FoundRects::default();
    };
    let (rev, page_hint) = (app.session.rev(), app.session.page_hint);
    if let Some(kept) = &app.canvas.found
        && kept.key == key
        && (kept.rev, kept.page_hint) == (rev, page_hint)
        && std::sync::Arc::ptr_eq(&kept.layout, layout)
    {
        return kept.rects.clone();
    }
    let found = if reading { app.session.find_highlights() } else { app.session.find_results() };
    let found: Vec<(Pos, Pos)> = found.iter().take(MAX_FOUND_MARKS).cloned().collect();
    let mut rects = Vec::new();
    for (a, b) in &found {
        rects.extend(layout.selection_rects(&app.session.doc, a, b, page_hint).into_iter().map(|(page, r)| (page, a.story, r)));
    }
    let rects = FoundRects::new(rects);
    app.canvas.found = Some(FoundMarks { key, rev, page_hint, layout: layout.clone(), rects: rects.clone() });
    rects
}

/// The page as Insert › Table would leave it while its grid is pointed at, or as a command of the
/// floating toolbar or a ribbon gallery would while its control is. It runs on a copy: a click applies the command to
/// the document.
fn shown_preview(app: &mut WordApp, live: &std::sync::Arc<DocLayout>) -> Option<std::rc::Rc<doc4me_engine::Preview>> {
    let command = app.canvas.command_preview.take();
    let table = app.canvas.table_preview.take().map(|(rows, cols)| ("insert.table".to_string(), json!({"rows": rows, "cols": cols})));
    let is_table = table.is_some();
    let Some(command) = table.or(command) else {
        app.canvas.preview = None;
        return None;
    };
    let kept = |p: &PagePreview| p.table == is_table && p.command == command && std::sync::Arc::ptr_eq(&p.live, live) && p.sel == app.session.sel;
    if !app.canvas.preview.as_ref().is_some_and(kept) {
        // A toolbar command that adds or takes away a page isn't shown: the pages would move and
        // the control with them, out from under the pointer.
        let shown =
            app.session.preview_layout(&command.0, &command.1).filter(|p| is_table || p.layout.pages.len() == live.pages.len()).map(std::rc::Rc::new);
        app.canvas.preview = Some(PagePreview { command, table: is_table, live: live.clone(), sel: app.session.sel.clone(), shown });
    }
    app.canvas.preview.as_ref().and_then(|p| p.shown.clone())
}

impl Default for CanvasState {
    fn default() -> Self {
        CanvasState {
            found: None,
            primary: None,
            table_preview: None,
            command_preview: None,
            preview_spent: None,
            preview: None,
            textures: HashMap::new(),
            page_sigs: HashMap::new(),
            page_keys: PageKeys::default(),
            touch: None,
            scroll_to_caret: true,
            keep_view: false,
            nav_to_caret: false,
            read_wheel_accum: 0.0,
            read_viewport: None,
            read_resized_at: 0.0,
            web_viewport: None,
            read_force_reflow: false,
            read_first_visible: None,
            read_target_page: None,
            caret_visible_since: 0.0,
            caret_bg: None,
            dragging: false,
            column_drag: None,
            text_drag: None,
            last_press: None,
            hf_press_switched: false,
            ime_in_math: false,
            ime_math_erased: None,
            press_on_grey: false,
            behind_press: None,
            unit_drag: None,
            last_highlight: "yellow".into(),
            highlighter: None,
            highlight_press: false,
            last_font_color: "C00000".into(),
            last_shading: "FFF2CC".into(),
            open_url: None,
            page_rects: Vec::new(),
            viewed_page: None,
            scale: PX_PER_PT,
            canvas_rect: None,
            focused: false,
            render_ms: 0.0,
            ime_preedit: String::new(),
            ime_caret: None,
            ime_composed: None,
            ime_erased: None,
            ime_context: None,
            ime_written: None,
            number_sel: None,
            want_focus: true,
            context_issue: None,
            context_synonyms: None,
            context_click: None,
            context_rows: Default::default(),
            mini_dismissed: None,
            smart_art_run: None,
            menu_bar: None,
            align_to_page: false,
            unfocused: false,
            id: None,
            keys_elsewhere: false,
            context_page_number: None,
            obj_drag: None,
            crop: None,
            crop_drag: None,
            ink: None,
            erasing: None,
            ink_ui: Default::default(),
            context_menu_open: false,
            context_from_keys: false,
            context_at: None,
            equation_menu: None,
            equation_parts: None,
            read_goto: String::new(),
            autotext_tip: None,
            mini_anchor: None,
            swallow_text: false,
            alt_code: String::new(),
            alt_code_echo: None,
            field_alt_code: Default::default(),
            dead_accent: None,
            wheel: Default::default(),
            auto_scroll: Default::default(),
            scroll_offset: egui::Vec2::ZERO,
            scroll_max: egui::Vec2::ZERO,
            scroll_request: None,
            place: Default::default(),
            viewport: None,
            cols: 1,
            balloon: None,
            balloon_focus: false,
            new_comment: None,
            balloon_reply: false,
            balloon_h: 0.0,
            balloon_rects: Vec::new(),
            comments_crowded: false,
            comment_markers: Vec::new(),
            pane_comment: None,
            announcement: None,
            table_tool: None,
            table_border: doc4me_doc::props::Border { style: doc4me_doc::props::BorderStyle::Single, width: 0.5, color: None, space: 0.0 },
            table_stroke: None,
            table_resize: None,
            table_drag: None,
            tab_kind: Default::default(),
            tab_drag: None,
            live_drag: None,
            link_from: None,
            a11y: Default::default(),
        }
    }
}

/// See [`CanvasState::unit_drag`].
struct UnitDrag {
    unit: &'static str,
    /// The press was in the selection bar (the page margin beside the text).
    from_bar: bool,
    /// Clicks in a row that made it (2 or 3; 1 for Ctrl/⌘+click and a click in the selection bar).
    clicks: u8,
    start: Pos,
    end: Pos,
    last: Pos,
}

/// A press on selected text: where it was, and once the pointer has moved, where it would drop.
#[derive(Clone, Debug)]
pub(crate) struct TextDrag {
    /// The press in screen coordinates.
    from: Pos2,
    /// Initial hit point (page, x, y), used when a press ends as a click.
    at: (usize, f32, f32),
    /// Drop point (page, x, y), set after moving past the click threshold.
    drop: Option<(usize, f32, f32)>,
    /// A short preview shown next to the pointer while dragging.
    ghost: String,
}

/// Clicks in a row for a press at `at` (time `now`) after `last`: within the double-click
/// delay and distance it counts up to 3 (a triple-click), otherwise it starts again at 1.
pub(crate) fn press_count(last: Option<(f64, Pos2, u8)>, now: f64, at: Pos2, delay: f64, dist: f32) -> u8 {
    match last {
        Some((t, p, n)) if now - t >= 0.0 && now - t < delay && p.distance(at) <= dist => n.saturating_add(1).min(3),
        _ => 1,
    }
}

impl CanvasState {
    /// True while a mouse drag-select is in progress (the mini toolbar waits for mouse-up).
    pub fn drag_selecting(&self) -> bool {
        self.dragging
    }

    /// Ends the text's part in a press an object takes over: no selection goes on from it.
    pub(crate) fn cancel_text_drag(&mut self) {
        self.dragging = false;
        self.highlight_press = false;
        self.column_drag = None;
        self.text_drag = None;
        self.unit_drag = None;
    }
}

/// Page positions in content space (points), for the current zoom.
pub struct Geometry {
    pub rects: Vec<Rect>,
    pub size: egui::Vec2,
    pub scale: f32,
    /// Pages per row.
    pub cols: usize,
    /// Per page, the vertical range (pixels from the page rect's top) that is on screen. The
    /// whole page, except with Hide White Space, which cuts the margins between pages.
    pub bands: Vec<(f32, f32)>,
}

/// Room kept above the first line and below the last line of a page when white space is hidden (points).
const WHITE_SPACE_PAD: f32 = 6.0;
/// The line drawn between two pages when white space is hidden (pixels).
const SEAM: f32 = 1.0;

/// Hide White Space: stack single-column pages (`rects`, full pages) so that only each page's
/// text area (`bodies`: top and bottom of the body in points, plus a little room) shows, with a
/// [`SEAM`] between pages. The first page keeps its top and the last its bottom. Rects keep the
/// full page size, so page coordinates still map as `(p - rect.min) / scale`; neighbouring rects
/// overlap in the hidden margins. Returns the moved rects, the visible band of each, and the
/// content height.
fn collapse_white_space(rects: &[Rect], bodies: &[(f32, f32)], scale: f32, avail_h: f32) -> (Vec<Rect>, Vec<(f32, f32)>, f32) {
    let n = rects.len();
    let scale = if scale.is_finite() { scale.clamp(0.01, 10.0) } else { PX_PER_PT };
    let avail_h = if avail_h.is_finite() { avail_h } else { 0.0 };
    let mut out = Vec::with_capacity(n);
    let mut bands = Vec::with_capacity(n);
    let Some(first) = rects.first() else { return (out, bands, avail_h) };
    let mut cursor = first.min.y;
    for (i, r) in rects.iter().enumerate() {
        let h = if r.height().is_finite() { r.height().max(0.0) } else { 0.0 };
        let (bt, bb) = bodies.get(i).copied().unwrap_or((0.0, h));
        let fin = |v: f32, d: f32| if v.is_finite() { v } else { d };
        let top = if i == 0 { 0.0 } else { (fin(bt, 0.0) * scale - WHITE_SPACE_PAD * scale).clamp(0.0, h) };
        let bot = if i + 1 == n { h } else { (fin(bb, 0.0) * scale + WHITE_SPACE_PAD * scale).clamp(top, h) };
        let y = cursor - top;
        out.push(Rect::from_min_size(pos2(r.min.x, y), r.size()));
        bands.push((top, bot));
        cursor = y + bot + SEAM;
    }
    (out, bands, (cursor - SEAM + GAP).max(avail_h))
}

/// True when any page is cut to a band (white space is hidden).
pub(crate) fn white_space_hidden(rects: &[Rect], bands: &[(f32, f32)]) -> bool {
    rects.iter().zip(bands).any(|(r, b)| b.0 > 0.5 || b.1 < r.height() - 0.5)
}

/// True when a double-click at `p` is on the space between two pages (or on the seam when white
/// space is hidden): Word's way to toggle Hide White Space.
fn on_page_gap(rects: &[Rect], bands: &[(f32, f32)], p: Pos2) -> bool {
    let hidden = white_space_hidden(rects, bands);
    rects.windows(2).enumerate().any(|(i, w)| {
        let (a, b) = (w[0], w[1]);
        let in_x = p.x >= a.min.x.min(b.min.x) && p.x <= a.max.x.max(b.max.x);
        let (y0, y1) = match bands.get(i) {
            Some(&(_, bot)) if hidden => (a.min.y + bot - 3.0, a.min.y + bot + SEAM + 3.0),
            _ => (a.max.y, b.min.y),
        };
        in_x && p.y >= y0 && p.y <= y1
    })
}

/// The markup area's width where there is one (points).
const MARKUP_COLUMN: f32 = 216.0;

/// Width of the markup area beside each page for comment and revision balloons (points), or 0.
pub fn markup_width(app: &WordApp) -> f32 {
    let [comments, others] = markup_needs(app);
    if others || (comments && !markers_shown(app)) { MARKUP_COLUMN } else { 0.0 }
}

/// Comments stand as markers at the page's edge, and the one picked opens as a card over the page:
/// the setting is on, only comments need the markup area, and it doesn't fit beside the page. (Behaviour from
/// KhianKrub, where it can't be turned off; here it is off until chosen.)
fn markers_shown(app: &WordApp) -> bool {
    app.ui.comment_markers && app.canvas.comments_crowded
}

/// Whether a page `rects` shows and the markup area are wider together than the document area, with
/// only comments needing it. The zooms that fit the window make room for the area themselves, and
/// Web Layout and Reading Mode size the page by it.
fn crowded(app: &WordApp, rects: &[Rect], scale: f32) -> bool {
    let v = &app.session.view;
    let [comments, others] = markup_needs(app);
    if !app.ui.comment_markers || !comments || others {
        return false;
    }
    if v.read_mode || v.mode != doc4me_layout::ViewMode::Print || matches!(v.fit.as_str(), "pageWidth" | "onePage" | "multiplePages") {
        return false;
    }
    let page = rects.iter().map(|r| r.width()).fold(0.0_f32, f32::max);
    app.canvas.canvas_rect.is_some_and(|area| page > 0.0 && page + MARKUP_COLUMN * scale + 2.0 * GAP + 20.0 > area.width())
}

/// What needs the markup area: [comments, revisions (formatting, moves, deletions)].
fn markup_needs(app: &WordApp) -> [bool; 2] {
    // Word shows comments either in balloons (contextual) or in the Comments pane (list); Track
    // Changes Options can put every revision inline (`Session::balloons_shown`).
    let s = &app.session;
    let m = &s.prefs.markup;
    let comments = m.comments && !s.doc.comments.is_empty();
    let formats = m.formatting && doc4me_engine::cmd::review::has_format_changes(&s.doc);
    let moves = m.insertions_deletions && doc4me_engine::cmd::moves::has_moves(&s.doc);
    let deletions = s.revisions_in_balloons() && doc4me_engine::cmd::review::has_deletions(&s.doc);
    let shown = s.balloons_shown();
    [shown && comments, shown && (formats || moves || deletions)]
}

/// A page dimension (points) safe to lay out: finite, at least 1 pt, at most `cap`.
fn sane_dim(v: f32, cap: f32) -> f32 {
    if v.is_finite() { v.clamp(1.0, cap) } else { 72.0 }
}

/// How many pages fit side by side: as many slots of `slot_px` (a page plus its markup area, on
/// screen) as the width holds with a gap around each, like Word's Print Layout when zoomed out.
/// At least `min_cols`, never more than `pages` (or 1 when `auto` is off and `min_cols` is 1).
fn columns_for(avail_w: f32, slot_px: f32, pages: usize, min_cols: usize, auto: bool) -> usize {
    let fit = if auto && avail_w.is_finite() && slot_px.is_finite() && slot_px > 0.0 {
        // Saturating float → int cast; bounded by the page count below.
        ((avail_w - GAP) / (slot_px + GAP)).floor().max(1.0) as usize
    } else {
        1
    };
    fit.max(min_cols).min(pages.max(1)).max(1)
}

/// Place pages (sizes in points) in rows of `cols`, left to right then top to bottom, each in a slot
/// as wide as the widest page plus `markup` and centred in `avail_w`. Returns the screen-space rects
/// (relative to the content's top-left) and the content size.
fn place_pages(sizes: &[(f32, f32)], markup: f32, scale: f32, cols: usize, avail: egui::Vec2) -> (Vec<Rect>, egui::Vec2) {
    let cols = cols.max(1);
    let scale = if scale.is_finite() { scale.clamp(0.01, 10.0) } else { PX_PER_PT };
    let markup = if markup.is_finite() { markup.clamp(0.0, 10_000.0) } else { 0.0 };
    let avail = vec2(if avail.x.is_finite() { avail.x.max(0.0) } else { 0.0 }, if avail.y.is_finite() { avail.y.max(0.0) } else { 0.0 });
    let maxw = sizes.iter().map(|&(w, _)| sane_dim(w, 1e5)).fold(0.0f32, f32::max).max(72.0) + markup;
    let slot = maxw * scale;
    let row_w = cols as f32 * slot + (cols as f32 - 1.0) * GAP;
    let content_w = (row_w + 2.0 * GAP).max(avail.x);
    let mut rects = Vec::with_capacity(sizes.len());
    let mut y = GAP;
    for row in sizes.chunks(cols) {
        let mut x = (content_w - row_w) / 2.0;
        let mut h = 0.0f32;
        for &(w, ph) in row {
            let (w, ph) = (sane_dim(w, 1e5), sane_dim(ph, 1e6));
            // Pages narrower than the widest keep their markup area beside them.
            let px = x + (maxw - markup - w).max(0.0) * scale / 2.0;
            rects.push(Rect::from_min_size(pos2(px, y), vec2(w * scale, ph * scale)));
            h = h.max(ph * scale);
            x += slot + GAP;
        }
        y += h + GAP;
    }
    (rects, vec2(content_w, y.max(avail.y)))
}

/// Book Pages: the first page (the cover) alone in the right-hand slot of its row,
/// then the rest in facing pairs (2–3, 4–5…), as a printed book opens. Each row is centred as a
/// pair, so the cover sits right above the right-hand pages; pages of different heights are
/// centred on their row. Returns what [`place_pages`] returns.
fn place_book_pages(sizes: &[(f32, f32)], markup: f32, scale: f32, avail: egui::Vec2) -> (Vec<Rect>, egui::Vec2) {
    let scale = if scale.is_finite() { scale.clamp(0.01, 10.0) } else { PX_PER_PT };
    let markup = if markup.is_finite() { markup.clamp(0.0, 10_000.0) } else { 0.0 };
    let avail = vec2(if avail.x.is_finite() { avail.x.max(0.0) } else { 0.0 }, if avail.y.is_finite() { avail.y.max(0.0) } else { 0.0 });
    let sizes: Vec<(f32, f32)> = sizes.iter().map(|&(w, h)| (sane_dim(w, 1e5), sane_dim(h, 1e6))).collect();
    let slot = |w: f32| (w + markup) * scale;
    // Rows: the cover, then pairs. Each row has an empty left slot as wide as `lead` (the cover's
    // missing partner, as wide as the cover), its width and its height on screen.
    let mut rows: Vec<(std::ops::Range<usize>, f32, f32, f32)> = Vec::new();
    if let Some(&(w, h)) = sizes.first() {
        let lead = slot(w) + GAP;
        rows.push((0..1, lead, lead + slot(w), h * scale));
    }
    let mut i = 1;
    while i < sizes.len() {
        let end = (i + 2).min(sizes.len());
        let row = sizes.get(i..end).unwrap_or_default();
        let w = row.iter().map(|&(pw, _)| slot(pw)).sum::<f32>() + GAP * (row.len().saturating_sub(1)) as f32;
        let h = row.iter().map(|&(_, ph)| ph * scale).fold(0.0f32, f32::max);
        rows.push((i..end, 0.0, w, h));
        i = end;
    }
    let widest = rows.iter().map(|r| r.2).fold(0.0f32, f32::max);
    let content_w = (widest + 2.0 * GAP).max(avail.x);
    let mut rects = Vec::with_capacity(sizes.len());
    let mut y = GAP;
    for (range, lead, row_w, row_h) in &rows {
        // A lone last page stays on the left, as the left-hand page of its spread.
        let pair_w = if range.len() == 1 && *lead == 0.0 { 2.0 * row_w + GAP } else { *row_w };
        let mut x = (content_w - pair_w) / 2.0 + lead;
        for &(w, ph) in sizes.get(range.clone()).unwrap_or_default() {
            rects.push(Rect::from_min_size(pos2(x, y + (row_h - ph * scale) / 2.0), vec2(w * scale, ph * scale)));
            x += slot(w) + GAP;
        }
        y += row_h + GAP;
    }
    (rects, vec2(content_w, y.max(avail.y)))
}

/// Web Layout's page width in points for a work area `avail_px` wide: all of it but the space
/// beside the page and the `markup` area, within what the layout takes.
fn web_page_width(avail_px: f32, scale: f32, markup: f32) -> f32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { PX_PER_PT };
    let w = (avail_px - 2.0 * GAP) / scale - markup;
    if w.is_finite() { w.clamp(144.0, 20_000.0) } else { doc4me_engine::ViewState::default().web_width }
}

/// Wrap Web Layout's text to the window: at once when the view is entered or zoomed, and when a
/// resize has come to rest, not at every step of one. `about` is the point a wheel or a pinch zooms
/// about. Returns the text that was read, with how far below the top of the view its line was,
/// where the text was wrapped anew.
fn web_wrap(app: &mut WordApp, ui: &Ui, avail: egui::Vec2, about: Option<Pos2>) -> Option<(Pos, f32)> {
    let view = &app.session.view;
    if view.mode != doc4me_layout::ViewMode::Web || view.read_mode {
        app.canvas.web_viewport = None;
        return None;
    }
    let now = ui.input(|i| i.time);
    let (last, rested) = app.canvas.web_viewport.unwrap_or((avail.x, f64::NEG_INFINITY));
    let entering = app.canvas.web_viewport.is_none();
    let rested = if (last - avail.x).abs() > 0.5 { now } else { rested };
    app.canvas.web_viewport = Some((avail.x, rested));
    let scale = view.zoom.clamp(0.1, 5.0) * PX_PER_PT;
    let width = web_page_width(avail.x, scale, markup_width(app));
    if (app.session.view.web_width - width).abs() <= 0.5 {
        return None;
    }
    if now - rested < RESIZE_SETTLE {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(170));
        return None;
    }
    let zoomed = (scale - app.canvas.scale).abs() > 1e-4;
    let read = (!entering).then(|| text_read(app, about, zoomed)).flatten();
    app.session.view.web_width = width;
    if entering {
        app.canvas.scroll_to_caret = true;
    }
    read
}

/// The text at `about`, or else in the middle of the view for a zoom and at its top for a resize,
/// and how far below the top of the view its line is. `None` at the start of the document, which
/// stays at its start.
fn text_read(app: &mut WordApp, about: Option<Pos2>, zoomed: bool) -> Option<(Pos, f32)> {
    let view = app.canvas.viewport.filter(|_| app.canvas.scroll_offset.y > 0.5)?;
    let at = about.map(|p| view.clamp(p)).unwrap_or(if zoomed { view.center() } else { pos2(view.min.x + GAP, view.min.y + 1.0) });
    let (page, rect) = app.canvas.page_rects.iter().enumerate().find(|(_, r)| at.y <= r.max.y).map(|(i, r)| (i, *r))?;
    let scale = app.canvas.scale;
    if !(scale.is_finite() && scale > 0.0) {
        return None;
    }
    let layout = app.session.layout();
    let pos = layout.hit(page, (at.x - rect.min.x) / scale, (at.y - rect.min.y) / scale, StoryRef::Body)?;
    let caret = layout.caret_on(&pos, page)?;
    Some((pos, rect.min.y + caret.top * scale - view.min.y))
}

/// Reading columns use readable text at the user's chosen zoom. The window holds roughly 3–5
/// narrow, full-height columns, and a resize reflows the text, not just the paper scale.
fn reading_size(avail: egui::Vec2, scale: f32, requested: Option<f32>) -> (f32, f32) {
    let width = if avail.x.is_finite() { avail.x.max(0.0) } else { 0.0 };
    let height = if avail.y.is_finite() { avail.y.max(0.0) } else { 0.0 };
    let px = if let Some(pt) = requested.filter(|v| v.is_finite()) {
        // Keep a selected full-page column usable on a narrow window, not clipped offscreen.
        (pt.clamp(144.0, 612.0) * scale).min((width - 2.0 * GAP).max(144.0))
    } else {
        let count = (width / 295.0).round().clamp(1.0, 5.0);
        ((width - (count + 1.0) * GAP) / count).max(192.0)
    };
    (px / scale, (height - 2.0 * GAP).max(192.0) / scale)
}

/// A single horizontal row of reflowed reading pages; no wrapping at the viewport edge.
fn place_read_pages(sizes: &[(f32, f32)], scale: f32, avail: egui::Vec2) -> (Vec<Rect>, egui::Vec2) {
    let mut x = GAP;
    let mut rects = Vec::with_capacity(sizes.len());
    for &(w, h) in sizes {
        let w = sane_dim(w, 20_000.0) * scale;
        let h = sane_dim(h, 20_000.0) * scale;
        rects.push(Rect::from_min_size(pos2(x, GAP), vec2(w, h)));
        x += w + GAP;
    }
    // Extra trailing canvas allows even the last column to sit directly beside the nav pane.
    let end = rects.last().map_or(avail.x, |p| p.left() + avail.x - GAP);
    (rects, vec2(x.max(end).max(avail.x), avail.y.max(0.0)))
}

/// Text at the start of a reading page. Unlike the editing caret, this records what the reader
/// can currently see, even when the caret is elsewhere in the document.
fn reading_page_start(layout: &DocLayout, page: usize) -> Option<Pos> {
    let p = layout.pages.get(page)?;
    p.items
        .iter()
        .find_map(|item| match item {
            Placed::Lines { story: StoryRef::Body, path, para, l0, .. } => Some(Pos::new(StoryRef::Body, path.clone(), para.lines.get(*l0)?.start)),
            _ => None,
        })
        .or_else(|| Some(Pos::body(p.first_block, 0)))
}

/// Resolve a reading anchor after page breaks change. Preserves the first visible text instead
/// of jumping to the editing caret (which may be thousands of columns away).
fn reading_anchor_page(layout: &DocLayout, anchor: &Pos) -> Option<usize> {
    layout.caret_on(anchor, 0).map(|c| c.page)
}

/// Read Mode: go to a page (counted from 0; past the last goes to the last).
pub(crate) fn go_to_read_page(app: &mut WordApp, page: usize) {
    app.canvas.read_target_page = Some(page.min(app.canvas.cols.saturating_sub(1)));
}

/// Turn one reading column left/right. Multiple ticks during an animation queue additional
/// columns, rather than rounding the partially animated position and losing a tick.
pub(crate) fn turn_read_page(app: &mut WordApp, direction: f32) {
    let step = app.session.view.read_width * app.canvas.scale + GAP;
    if step.is_finite() && step > 0.0 {
        let current = app.canvas.read_target_page.unwrap_or_else(|| (app.canvas.scroll_offset.x / step).round().max(0.0) as usize);
        let next = if direction < 0.0 { current.saturating_sub(1) } else { current.saturating_add(1) };
        app.canvas.read_target_page = Some(next.min(app.canvas.cols.saturating_sub(1)));
    }
}

/// Ease toward an exact column boundary; a late frame never overshoots. The final offset
/// is snapped exactly, so stopping leaves no partially visible column.
fn reading_animation_step(current: f32, target: f32, dt: f32) -> f32 {
    if !current.is_finite() || !target.is_finite() {
        return target.max(0.0);
    }
    let t = 1.0 - (-18.0 * dt.clamp(0.0, 0.1)).exp();
    let next = current + (target - current) * t;
    if (target - next).abs() <= 0.5 { target } else { next }
}

/// One mechanical wheel notch turns one column; precise touchpads accumulate to a turn.
/// Do not feed reading input into the editor's animated pixel scroller.
fn read_wheel_turns(events: &[egui::Event], hovered: bool, accum: &mut f32) -> i32 {
    if !hovered {
        return 0;
    }
    let mut turns = 0i32;
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event {
            if modifiers.command || modifiers.ctrl || !delta.is_finite() {
                continue;
            }
            let d = delta.x + delta.y;
            match unit {
                egui::MouseWheelUnit::Line => {
                    // Browsers typically emit three lines for one physical notch.
                    let n = if cfg!(target_arch = "wasm32") { (d / 3.0).round() } else { d.round() };
                    turns = turns.saturating_sub(n.clamp(-5.0, 5.0) as i32);
                    *accum = 0.0;
                }
                egui::MouseWheelUnit::Page => {
                    turns -= d.signum() as i32;
                    *accum = 0.0;
                }
                egui::MouseWheelUnit::Point => {
                    *accum = (*accum + d).clamp(-300.0, 300.0);
                    if accum.abs() >= 55.0 {
                        turns -= accum.signum() as i32;
                        // Discard excess pixels: a large wheel tick must not turn twice on
                        // the next event, while small touchpad deltas still add up to a turn.
                        *accum = 0.0;
                    }
                }
            }
        }
    }
    turns.clamp(-5, 5)
}

pub fn geometry(app: &WordApp, l: &DocLayout, avail: egui::Vec2) -> Geometry {
    let v = &app.session.view;
    let markup = markup_width(app);
    let maxw = l.pages.iter().map(|p| sane_dim(p.w, 1e5)).fold(0.0f32, f32::max).max(72.0) + markup;
    let maxh = l.pages.iter().map(|p| sane_dim(p.h, 20_000.0)).fold(0.0f32, f32::max).max(72.0);
    let web = v.mode != doc4me_layout::ViewMode::Print;
    let mut scale = v.zoom.clamp(0.1, 5.0) * PX_PER_PT;
    if v.read_mode {
        scale = v.read_zoom.clamp(0.75, 1.5) * PX_PER_PT;
        if v.read_layout == doc4me_engine::ReadLayout::OnePage {
            // One page at a time: never taller than the window (the text size still applies below that).
            scale = scale.min(((avail.y - 2.0 * GAP) / maxh).clamp(0.05, 6.0));
        }
        let sizes: Vec<(f32, f32)> = l.pages.iter().map(|p| (p.w, p.h)).collect();
        let (rects, size) = place_read_pages(&sizes, scale, avail);
        // Reading columns show whole pages (Hide White Space doesn't apply).
        let bands = rects.iter().map(|r| (0.0, r.height())).collect();
        return Geometry { rects, size, scale, cols: sizes.len().max(1), bands };
    }
    match v.fit.as_str() {
        "pageWidth" => scale = ((avail.x - 2.0 * GAP - 20.0) / maxw).clamp(0.1, 6.0),
        "onePage" => scale = ((avail.y - 2.0 * GAP) / maxh).min((avail.x - 2.0 * GAP) / maxw).clamp(0.05, 6.0),
        "multiplePages" => scale = ((avail.y - 2.0 * GAP) / maxh).min((avail.x - 3.0 * GAP) / (2.0 * maxw)).clamp(0.05, 6.0),
        _ => {}
    }
    if web {
        scale = PX_PER_PT * v.zoom.clamp(0.1, 5.0);
    }
    if !scale.is_finite() {
        scale = PX_PER_PT;
    }
    // Pages flow side by side in Print Layout whenever more than one fits across; One Page and
    // Page Width show one per row (and so does a zoom after One Page, #768), Web Layout has no pages. Reading Mode is handled above.
    let (min_cols, auto) = if web || v.fit == "onePage" || v.fit == "pageWidth" || v.single_column {
        (1, false)
    } else if v.multi_page {
        (2, true)
    } else {
        (1, true)
    };
    let book = v.book_pages && v.multi_page && min_cols == 2;
    let cols = if book { l.pages.len().clamp(1, 2) } else { columns_for(avail.x, maxw * scale, l.pages.len(), min_cols, auto) };
    let sizes: Vec<(f32, f32)> = l.pages.iter().map(|p| (p.w, p.h)).collect();
    let (mut rects, mut size) = if book { place_book_pages(&sizes, markup, scale, avail) } else { place_pages(&sizes, markup, scale, cols, avail) };
    let mut bands: Vec<(f32, f32)> = rects.iter().map(|r| (0.0, r.height())).collect();
    let editing_part = matches!(app.session.sel.focus.story, StoryRef::Part(_));
    if v.hide_white_space && v.mode == doc4me_layout::ViewMode::Print && !v.read_mode && cols == 1 && !editing_part && rects.len() > 1 {
        let bodies: Vec<(f32, f32)> = l.pages.iter().map(|p| (p.body.y, p.body.bottom())).collect();
        let (r, b, h) = collapse_white_space(&rects, &bodies, scale, avail.y);
        (rects, bands) = (r, b);
        size.y = h;
    }
    Geometry { rects, size, scale, cols, bands }
}

/// While a fit mode (Page Width, One Page, Multiple Pages) sizes the page, keep the session's zoom
/// equal to what is shown, as Word does. Zoom In/Out, the Zoom dialog and `view.state` then start
/// from the visible zoom; before, they stepped from the stale manual zoom, so Zoom In from a 163%
/// Page Width jumped to 110% (issue #67).
pub fn sync_fit_zoom(app: &mut WordApp, scale: f32) {
    let v = &mut app.session.view;
    if v.fit.is_empty() || v.read_mode || v.mode != doc4me_layout::ViewMode::Print || !scale.is_finite() {
        return;
    }
    v.zoom = (scale / PX_PER_PT).clamp(0.1, 5.0);
}

/// What a page texture was rendered from: a fingerprint of everything but the body's items (the
/// view, the page, its header and footer), and each body item's fingerprint with the page area it
/// paints, where that is known (text lines, fills and rules). An edit that changes only such items
/// redraws just their area ([`dirty_area`]).
#[derive(Clone, Debug, Default, PartialEq)]
struct PageSig {
    base: u64,
    content: std::rc::Rc<PageContent>,
}

/// The part of a [`PageSig`] that comes from the layout alone.
#[derive(Debug, Default, PartialEq)]
struct PageContent {
    /// The page's size, header and footer.
    frame: u64,
    items: Vec<(u64, Option<[f32; 4]>)>,
    /// `items` as one number.
    items_key: u64,
}

impl PageContent {
    fn of(page: &Page) -> Self {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (page.w.to_bits(), page.h.to_bits()).hash(&mut h);
        for list in [&page.header, &page.footer] {
            list.len().hash(&mut h);
            for it in list.iter() {
                item_hash(it, &mut h);
            }
        }
        let mut all = std::collections::hash_map::DefaultHasher::new();
        // Text turned with its box isn't drawn where it is laid out: a change redraws the page.
        let turned = doc4me_layout::display::turned_boxes(page);
        let turned = |it: &Placed| matches!(it, Placed::Lines { story: StoryRef::Part(id), .. } if turned.contains(id));
        let items = page
            .items
            .iter()
            .map(|it| {
                let mut ih = std::collections::hash_map::DefaultHasher::new();
                item_hash(it, &mut ih);
                let k = ih.finish();
                k.hash(&mut all);
                (k, item_area(it, page).filter(|_| !turned(it)))
            })
            .collect();
        PageContent { frame: h.finish(), items, items_key: all.finish() }
    }
}

/// The [`PageContent`] of the pages seen so far of one layout. Working one out walks every item of
/// the page (thousands of cell borders in a big table), too slow to do again every frame.
#[derive(Default)]
pub(crate) struct PageKeys {
    /// The layout they describe. Held weakly: while this points at it, its address isn't reused.
    layout: std::sync::Weak<DocLayout>,
    pages: HashMap<usize, std::rc::Rc<PageContent>>,
    /// How many pages were fingerprinted so far.
    pub(crate) hashed: usize,
}

impl PageKeys {
    fn get(&mut self, layout: &std::sync::Arc<DocLayout>, i: usize, page: &Page) -> std::rc::Rc<PageContent> {
        if !std::ptr::eq(self.layout.as_ptr(), std::sync::Arc::as_ptr(layout)) {
            self.layout = std::sync::Arc::downgrade(layout);
            self.pages.clear();
        }
        let hashed = &mut self.hashed;
        let content = self.pages.entry(i).or_insert_with(|| {
            *hashed = hashed.saturating_add(1);
            std::rc::Rc::new(PageContent::of(page))
        });
        std::rc::Rc::clone(content)
    }
}

impl PageSig {
    /// The texture cache's key: all of it.
    fn key(&self) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        (self.base, self.content.items_key).hash(&mut h);
        h.finish()
    }
}

/// One laid-out item's fingerprint.
pub(crate) fn item_hash(it: &Placed, h: &mut impl Hasher) {
    std::mem::discriminant(it).hash(h);
    match it {
        Placed::Lines { para, l0, l1, x, y, turn, .. } => {
            (std::sync::Arc::as_ptr(para) as usize, l0, l1, x.to_bits(), y.to_bits(), turn).hash(h);
        }
        Placed::Fill { rect, color } => format!("{rect:?}{color:?}").hash(h),
        Placed::Rule { x0, y0, x1, y1, border } => format!("{x0}{y0}{x1}{y1}{border:?}").hash(h),
        Placed::Image { rect, media, crop, spin, .. } => format!("{rect:?}{media}{crop:?}{spin:?}").hash(h),
        Placed::Shape { rect, kind, fill, stroke, stroke_width, effects, freeform, spin, extra } => {
            format!("{rect:?}{kind:?}{fill:?}{stroke:?}{stroke_width}{effects:?}{spin:?}{extra:?}").hash(h);
            freeform.as_ref().map(|f| std::sync::Arc::as_ptr(f) as usize).hash(h);
        }
        Placed::Graphic { rect, graphic, spin, .. } => {
            (std::sync::Arc::as_ptr(graphic) as usize, rect.x.to_bits(), rect.y.to_bits(), rect.w.to_bits(), rect.h.to_bits()).hash(h);
            format!("{spin:?}").hash(h)
        }
        Placed::Clip { rect, spin, items } => format!("{rect:?}{spin:?}{items:?}").hash(h),
        Placed::Cell { .. } | Placed::Object { .. } => {}
    }
}

/// The page area (x0, y0, x1, y1, points) an item paints, for the kinds whose extent is plain:
/// text lines (the page's full width, their height; list labels and indents stay inside), fills
/// and rules. `None` for the rest.
fn item_area(it: &Placed, page: &Page) -> Option<[f32; 4]> {
    match it {
        Placed::Lines { para, l0, l1, y, turn, .. } if !turn.is_turned() && l0 < l1 => {
            let first = para.lines.get(*l0)?;
            let last = para.lines.get(l1 - 1)?;
            Some([0.0, y + first.top, page.w, y + last.top + last.height])
        }
        Placed::Fill { rect, .. } => Some([rect.x, rect.y, rect.x + rect.w, rect.y + rect.h]),
        Placed::Rule { x0, y0, x1, y1, .. } => Some([x0.min(*x1) - 6.0, y0.min(*y1) - 6.0, x0.max(*x1) + 6.0, y0.max(*y1) + 6.0]),
        _ => None,
    }
}

/// Whether the pages are drawn dark: View › Switch Modes, or in Read Mode the Page Color's Inverse
/// (Switch Modes is left out there). What is drawn over the pages (ink, drag outlines) follows it.
pub(crate) fn dark_page(app: &WordApp) -> bool {
    let v = &app.session.view;
    if v.read_mode { v.read_page_color == doc4me_engine::ReadPageColor::Inverse } else { v.dark_mode }
}

/// Render options for this view's pages: marks, markup, dark or tinted paper, header and body
/// dimming. (Not what depends on one page's scale: subpixel text.)
pub(crate) fn page_render_options(app: &WordApp, dim_body: bool) -> doc4me_render::RenderOptions {
    use doc4me_doc::Rgb;
    use doc4me_engine::ReadPageColor;
    let view = &app.session.view;
    let mut opts = screen_render_options();
    opts.display.marks = view.marks;
    opts.display.always = app.session.prefs.marks;
    opts.display.placeholders = true;
    opts.display.markup = view.show_markup;
    // Ink Replay draws the ink itself, stroke by stroke, over pages without it.
    opts.display.hide_ink = view.hide_ink || view.draw.replay;
    opts.display.revisions = app.session.prefs.markup.clone();
    opts.display.dim_header = !dim_body;
    opts.display.dim_body = dim_body;
    opts.dark = dark_page(app);
    opts.dark_paper = doc4me_render::DARK_PAPER;
    let tint = match app.session.prefs.screen_paper.as_deref() {
        Some("green") => Some(Rgb(218, 236, 218)),
        Some("cream") => Some(Rgb(250, 240, 215)),
        Some("gray") => Some(Rgb(224, 224, 224)),
        _ => None,
    };
    // Read Mode's Page Color takes the place of the document's own page colour and picture.
    opts.screen_paper = match view.read_page_color {
        _ if !view.read_mode => tint,
        ReadPageColor::None => tint.or(Some(Rgb::WHITE)),
        ReadPageColor::Sepia => Some(doc4me_render::SEPIA_PAPER),
        ReadPageColor::Inverse => Some(Rgb::WHITE),
    };
    opts
}

/// The caret colour that shows against `bg`: black or white, whichever contrasts more (WCAG
/// contrast ratio), as Word's caret inverts what lies under it. A white caret on white paper, or a
/// black one on a dark page colour or highlight, would vanish (WordCraft #299).
fn caret_contrast(bg: doc4me_doc::Rgb) -> Color32 {
    let lin = |v: u8| {
        let c = f32::from(v) / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let l = 0.2126 * lin(bg.0) + 0.7152 * lin(bg.1) + 0.0722 * lin(bg.2);
    // Contrast with black (l + 0.05) / 0.05 against with white 1.05 / (l + 0.05).
    if (l + 0.05) * (l + 0.05) >= 0.05 * 1.05 { Color32::BLACK } else { Color32::WHITE }
}

/// The caret colour at page point (`x`, `y`) of page `page`: [`caret_contrast`] of the paper,
/// shading or highlight there. Kept until the page as drawn or the point changes, so the blink
/// doesn't build the page's draw list every frame.
fn caret_color_at(app: &mut WordApp, layout: &std::sync::Arc<DocLayout>, page: usize, x: f32, y: f32, dim_body: bool) -> Color32 {
    let Some(p) = layout.pages.get(page) else { return Color32::BLACK };
    let content = app.canvas.page_keys.get(layout, page, p);
    let key = (page_sig(app, content, 1.0, dim_body).key(), page, x.to_bits(), y.to_bits());
    if let Some((k, c)) = app.canvas.caret_bg
        && k == key
    {
        return c;
    }
    let c = caret_contrast(doc4me_render::background_at(&app.session.doc, p, &page_render_options(app, dim_body), x, y));
    app.canvas.caret_bg = Some((key, c));
    c
}

fn page_sig(app: &WordApp, content: std::rc::Rc<PageContent>, scale_px: f32, dim_body: bool) -> PageSig {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    scale_px.to_bits().hash(&mut h);
    let v = &app.session.view;
    (v.marks, app.session.prefs.marks, v.show_markup, doc4me_render::DARK_PAPER, v.hide_ink, v.draw.replay, v.hf_document_text).hash(&mut h);
    app.session.prefs.markup.hash(&mut h);
    dim_body.hash(&mut h);
    let paper = page_render_options(app, dim_body);
    (paper.dark, paper.screen_paper, paper.too_large_note).hash(&mut h);
    app.session.prefs.screen_text_smoothing.hash(&mut h);
    format!("{:?}", app.session.doc.settings.page_picture).hash(&mut h);
    format!("{:?}{:?}", app.session.doc.settings.page_color, app.session.doc.settings.watermark).hash(&mut h);
    format!("{:?}", app.session.doc.settings.official_marks).hash(&mut h);
    app.session.doc.media.len().hash(&mut h);
    content.frame.hash(&mut h);
    PageSig { base: h.finish(), content }
}

/// What changed between two renders of a page, as the page area to redraw (points, with room for
/// glyphs reaching past their lines), when only items of known extent changed and they cover at
/// most half the page; `None` means draw it all.
fn dirty_area(old: &PageSig, new: &PageSig, page: &Page) -> Option<[f32; 4]> {
    if old.base != new.base {
        return None;
    }
    let had: std::collections::HashSet<u64> = old.content.items.iter().map(|(k, _)| *k).collect();
    let has: std::collections::HashSet<u64> = new.content.items.iter().map(|(k, _)| *k).collect();
    let mut area: Option<[f32; 4]> = None;
    let changed = new.content.items.iter().filter(|(k, _)| !had.contains(k)).chain(old.content.items.iter().filter(|(k, _)| !has.contains(k)));
    for (_, a) in changed {
        let a = (*a)?;
        area = Some(match area {
            None => a,
            Some(b) => [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])],
        });
    }
    // Italics, accents and underlines can reach a little past a line's box.
    const ROOM: f32 = 10.0;
    let a = area?;
    let a = [(a[0] - ROOM).max(0.0), (a[1] - ROOM).max(0.0), (a[2] + ROOM).min(page.w), (a[3] + ROOM).min(page.h)];
    let finite = a.iter().all(|v| v.is_finite());
    (finite && a[2] > a[0] && a[3] > a[1] && (a[2] - a[0]) * (a[3] - a[1]) <= page.w * page.h * 0.5).then_some(a)
}

/// The page being looked at: the page of `caret` (page, top, bottom) while any of it is inside the
/// window, else the page at the window's top: the first whose shown band (with Hide White Space
/// the rects overlap in the hidden margins) ends below it, the last page past the end. A page
/// that shows no more there than the gap to the row of pages below doesn't count: Go To leaves
/// such a sliver of the page above.
fn viewed_page(caret: Option<(usize, f32, f32)>, rects: &[Rect], bands: &[(f32, f32)], window: egui::Rangef) -> usize {
    if let Some((page, from, to)) = caret
        && to >= window.min
        && from <= window.max
    {
        return page;
    }
    // Each page's shown top and bottom.
    let shown: Vec<(f32, f32)> =
        rects.iter().enumerate().map(|(i, r)| bands.get(i).map_or((r.min.y, r.max.y), |b| (r.min.y + b.0, r.min.y + b.1))).collect();
    let last = shown.len().saturating_sub(1);
    let mut i = 0;
    while let Some(&(top, mut bottom)) = shown.get(i) {
        // The pages of a row overlap in height; the next row starts below them all.
        let mut end = i + 1;
        while let Some(next) = shown.get(end).filter(|n| n.0 < bottom && n.1 > top) {
            bottom = bottom.max(next.1);
            end += 1;
        }
        let gap = shown.get(end..).unwrap_or_default().iter().take(end - i).map(|n| n.0 - bottom).fold(f32::INFINITY, f32::min);
        let gap = if gap.is_finite() { gap.max(0.0) } else { 0.0 };
        if let Some(k) = (i..end).find(|k| shown.get(*k).is_some_and(|s| s.1 > window.min + gap)) {
            return k;
        }
        i = end;
    }
    last
}

fn to_screen(origin: Pos2, page_rect: Rect, scale: f32, x: f32, y: f32) -> Pos2 {
    pos2(origin.x + page_rect.min.x + x * scale, origin.y + page_rect.min.y + y * scale)
}

/// Fill `r`, an area of story `story`'s text on page `page` drawn at `at`, where the text shows: turned
/// with its text box. Returns the screen area it covers.
#[allow(clippy::too_many_arguments)]
fn fill_text_area(
    painter: &egui::Painter,
    layout: &DocLayout,
    page: usize,
    story: StoryRef,
    r: doc4me_geom::Rect,
    at: Rect,
    scale: f32,
    color: Color32,
) -> Rect {
    let Some((cx, cy, spin)) = layout.text_turn(page, story, r.x + r.w / 2.0, r.y + r.h / 2.0) else {
        let sr = Rect::from_min_size(pos2(at.min.x + r.x * scale, at.min.y + r.y * scale), vec2(r.w * scale, r.h * scale));
        painter.rect_filled(sr, 0.0, color);
        return sr;
    };
    let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)].map(|(x, y)| {
        let (x, y) = spin.apply(cx, cy, x, y);
        pos2(at.min.x + x * scale, at.min.y + y * scale)
    });
    painter.add(egui::Shape::convex_polygon(corners.to_vec(), color, Stroke::NONE));
    Rect::from_points(&corners)
}

/// Place a raster at a physical-pixel-aligned origin and its exact device-pixel size.
fn texel_aligned_rect(layout: Rect, texture_px: egui::Vec2, ppp: f32) -> Rect {
    let snap = |v: f32| (v * ppp).round() / ppp;
    Rect::from_min_size(pos2(snap(layout.min.x), snap(layout.min.y)), texture_px / ppp)
}

pub(crate) fn page_screen_scale(rect: Rect, page: &Page, fallback: f32) -> f32 {
    if page.w > 0.0 { rect.width() / page.w } else { fallback }
}

/// Closest the drawing grid's lines get on screen; zoomed far out, every other line is skipped.
const DRAWING_GRID_MIN_PX: f32 = 4.0;
/// Most grid lines drawn each way on one page (page sizes come from files).
const DRAWING_GRID_MAX_LINES: usize = 2000;

/// The View › Gridlines drawing grid over a page's text area, in document points: the x of each
/// vertical line and the y of each horizontal line, starting at the margins and `step` (across,
/// down) apart, never outside the margins. Drawn on screen only — never printed or exported.
fn drawing_grid(body: doc4me_geom::Rect, step: (f32, f32)) -> (Vec<f32>, Vec<f32>) {
    let axis = |start: f32, len: f32, step: f32| -> Vec<f32> {
        if !(step.is_finite() && step > 0.0 && start.is_finite() && len.is_finite() && len >= 0.0) {
            return Vec::new();
        }
        let end = start + len + 0.01;
        (0..DRAWING_GRID_MAX_LINES).map(|k| start + k as f32 * step).take_while(|p| *p <= end).collect()
    };
    (axis(body.x, body.w, step.0), axis(body.y, body.h, step.1))
}

/// The drawing grid's spacing in points at a screen scale: the document's spacing (`w:drawingGrid*Spacing`;
/// ECMA-376's 1/8 inch when it doesn't say), doubled until the lines are at least
/// [`DRAWING_GRID_MIN_PX`] apart on screen.
pub(crate) fn drawing_grid_step(spacing: f32, scale: f32) -> f32 {
    let mut step = if spacing.is_finite() && spacing > 0.0 { spacing } else { doc4me_doc::DEFAULT_GRID };
    if !(scale.is_finite() && scale > 0.0) {
        return step;
    }
    for _ in 0..16 {
        if step * scale >= DRAWING_GRID_MIN_PX {
            break;
        }
        step *= 2.0;
    }
    step
}

fn selected_table_rects(session: &doc4me_engine::Session, layout: &DocLayout) -> Vec<(usize, doc4me_geom::Rect)> {
    let Some(sel) = session.selected_table_cells() else { return Vec::new() };
    let mut out = Vec::new();
    for (page, p) in layout.pages.iter().enumerate() {
        for item in p.items.iter().chain(&p.header).chain(&p.footer) {
            if let Placed::Cell { rect, story, table, row, cell, covered, .. } = item
                && *story == sel.story
                && *table == sel.table
                && sel.cells.contains(&(*row, *cell))
            {
                if *covered && let Some(t) = session.doc.table(*story, table) {
                    let g = t.grid_col(*row, *cell);
                    let origin = (0..*row).rev().find_map(|r| {
                        let c = t.cell_at_grid(r, g)?;
                        (t.rows.get(r)?.cells.get(c)?.props.vmerge == doc4me_doc::props::VMerge::Restart).then_some((r, c))
                    });
                    if origin.is_some_and(|o| sel.cells.contains(&o)) {
                        continue;
                    }
                }
                out.push((page, *rect));
            }
        }
    }
    out
}

/// The canvas of a window that shows one document in one pane.
pub(crate) const MAIN: &str = "document_canvas";

/// The page view, as the canvas called `name`: no other in its window has that name. It keeps the
/// keyboard focus and a press that is going on when a pane opens or closes beside it; counted from
/// its place among the window's parts, it would be another widget then.
pub(crate) fn show_as(app: &mut WordApp, ui: &mut Ui, name: impl std::hash::Hash + std::fmt::Debug) {
    let t = Tokens::get(ui.ctx());
    let full = ui.available_rect_before_wrap();
    // Full pagination is expensive. During a resize keep the already laid-out columns and
    // reflow once the viewport has been stable briefly; ordinary reading controls update now.
    let mut reflow_anchor: Option<Pos> = None;
    if app.session.view.read_mode {
        let now = ui.input(|i| i.time);
        let resized = app.canvas.read_viewport.is_none_or(|v| (v - full.size()).length_sq() > 0.5);
        let entering = app.canvas.read_viewport.is_none();
        if resized {
            app.canvas.read_viewport = Some(full.size());
            app.canvas.read_resized_at = now;
        }
        let scale = app.session.view.read_zoom.clamp(0.75, 1.5) * PX_PER_PT;
        let (w, h) = reading_size(full.size(), scale, app.session.view.read_column_width);
        let changed = (app.session.view.read_width - w).abs() > 0.5 || (app.session.view.read_height - h).abs() > 0.5;
        let forced = std::mem::take(&mut app.canvas.read_force_reflow) || entering;
        if changed && (forced || now - app.canvas.read_resized_at >= RESIZE_SETTLE) {
            if !entering {
                reflow_anchor = app.canvas.read_first_visible.clone();
            }
            app.session.view.read_width = w;
            app.session.view.read_height = h;
            app.canvas.scroll_to_caret = entering;
        } else if changed {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(170));
        }
        if forced && !entering && reflow_anchor.is_none() {
            // A spacing change can repaginate without changing physical page dimensions.
            reflow_anchor = app.canvas.read_first_visible.clone();
        }
    } else {
        app.canvas.read_viewport = None;
        app.canvas.read_force_reflow = false;
        app.canvas.read_first_visible = None;
        app.canvas.read_target_page = None;
    }
    crate::ink::replay_tick(app, ui.ctx());
    // Keys and typed text first when the document had the keyboard last frame: what they change
    // is laid out and drawn in this same frame, so a typed character shows at once rather than a
    // frame later. (A click that gives the document the keyboard this frame: its keys below.)
    // While "Save changes?" is up, keys answer it rather than edit the document behind it.
    let keys_first = app.canvas.focused && !matches!(app.dialog, Some(crate::dialogs::Dialog::SaveChanges { .. }));
    if keys_first {
        let escape_ends_scroll = app.canvas.auto_scroll.active() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if !escape_ends_scroll {
            crate::keys::canvas_events(app, ui.ctx());
        }
    }
    let show_ruler = app.session.view.ruler && app.session.view.mode == doc4me_layout::ViewMode::Print && !app.session.view.read_mode;
    let (hruler, vruler, area) = if show_ruler {
        // Either ruler can be off on its own (View › Horizontal Ruler, Vertical Ruler).
        let (show_h, show_v) = (app.session.view.ruler_horizontal, app.session.view.ruler_vertical);
        let min = pos2(full.min.x + if show_v { RULER } else { 0.0 }, full.min.y + if show_h { RULER } else { 0.0 });
        let h = show_h.then(|| Rect::from_min_max(pos2(min.x, full.min.y), pos2(full.max.x, min.y)));
        let v = show_v.then(|| Rect::from_min_max(pos2(full.min.x, min.y), pos2(min.x, full.max.y)));
        (h, v, Rect::from_min_max(min, full.max))
    } else {
        (None, None, full)
    };
    app.canvas.canvas_rect = Some(area);
    // Ctrl/⌘ + wheel (and trackpad pinch) zooms the document, like Word. egui reports both as a
    // zoom factor and doesn't scroll for them. Start from the shown scale so fit modes zoom too.
    // With animation effects off the wheel zooms in whole steps, each at once.
    let animate = app.animations_on();
    let opts = ui.ctx().options(|o| o.input_options);
    let (mut touch_pan, touch_zoom) = touch_input(app, ui, area);
    let wheel_zoom = ui.input(|i| app.canvas.wheel.zoom(i, &opts, animate));
    let zoom_delta = wheel_zoom * touch_zoom;
    if (zoom_delta - 1.0).abs() > 1e-3 && (ui.rect_contains_pointer(area) || (touch_zoom - 1.0).abs() > 1e-3) {
        let reading = app.session.view.read_mode;
        let pct = (app.canvas.scale / PX_PER_PT * zoom_delta * 100.0).clamp(if reading { 75.0 } else { 10.0 }, if reading { 150.0 } else { 500.0 });
        let id = if reading { "view.readTextSize" } else { "view.zoom" };
        let _ = app.run(id, json!({"value": pct}));
    }
    let avail = if app.session.view.read_mode { area.size() } else { area.size() - vec2(14.0, 0.0) };
    // The point a pinch or the wheel zooms about: between the fingers, or else the pointer. The
    // fingers may have moved on together, and the place between them with them.
    let zoom_about = if (touch_zoom - 1.0).abs() > 1e-3 {
        app.canvas.touch.as_ref().and_then(TouchGesture::middle).map(|p| (p - touch_pan, touch_pan))
    } else if (wheel_zoom - 1.0).abs() > 1e-3 {
        ui.input(|i| i.pointer.latest_pos()).filter(|p| area.contains(*p)).map(|p| (p, egui::Vec2::ZERO))
    } else {
        None
    };
    let web_place = web_wrap(app, ui, avail, zoom_about.map(|(p, _)| p));
    let live = app.session.layout();
    let asked = (app.canvas.table_preview, app.canvas.command_preview.clone());
    let preview = shown_preview(app, &live);
    let layout = preview.as_ref().map_or_else(|| live.clone(), |p| p.layout.clone());
    // A formatting command keeps every position in the text, so what is drawn over the document
    // follows the previewed page. A new table moves them: only its page and caret are shown.
    let table_preview = preview.as_ref().filter(|_| app.canvas.preview.as_ref().is_some_and(|p| p.table)).cloned();
    let command_preview = preview.is_some() && table_preview.is_none();
    // `shown_layout` takes the preview that Insert › Table's grid or the mini toolbar asked for, and neither asks again
    // before the real run. A measuring run puts the request back: without that, the page lost the preview for a frame.
    if ui.is_sizing_pass() {
        (app.canvas.table_preview, app.canvas.command_preview) = asked;
    }
    if let Some(anchor) = reflow_anchor
        && let Some(page) = reading_anchor_page(&layout, &anchor)
    {
        let step = app.session.view.read_width * app.session.view.read_zoom.clamp(0.75, 1.5) * PX_PER_PT + GAP;
        app.canvas.read_target_page = None;
        app.canvas.scroll_request = Some(vec2(page as f32 * step, 0.0));
    }
    let geo = geometry(app, &layout, avail);
    // A pane or toolbar resize changes the reachable last column immediately. Navigation must
    // clamp against this frame's geometry, not the previous frame's scroll maximum.
    // The same goes for the first frame of a document that comes back: it has no last frame.
    if app.session.view.read_mode || app.canvas.viewport.is_none() {
        app.canvas.scroll_max = (geo.size - area.size()).max(egui::Vec2::ZERO);
    }
    // The status bar's zoom readout and slider were laid out before this, from the last frame's
    // scale: after a zoom change draw again at once, so they follow in the next frame rather than
    // whenever something else next repaints (the caret's blink).
    if (geo.scale - app.canvas.scale).abs() > 1e-6 {
        ui.ctx().request_repaint();
    }
    app.canvas.scale = geo.scale;
    sync_fit_zoom(app, geo.scale);
    app.canvas.cols = geo.cols;
    // Web Layout's text was wrapped anew: the line that was read stays where it was.
    if let Some((at, y)) = web_place
        && let Some(caret) = layout.caret_on(&at, 0)
        && let Some(page) = geo.rects.get(caret.page)
    {
        app.canvas.scroll_max = (geo.size - area.size()).max(egui::Vec2::ZERO);
        app.canvas.scroll_request = Some(vec2(0.0, (page.min.y + caret.top * geo.scale - y).clamp(0.0, app.canvas.scroll_max.y)));
    }
    // Zooming or resizing changed the size of the pages or moved them into other rows: what the
    // reader was looking at stays in view, unless the view is on its way somewhere else.
    let mut anchored = false;
    if app.session.view.read_mode || app.canvas.nav_to_caret || app.canvas.scroll_to_caret || app.canvas.scroll_request.is_some() {
        crate::zoom_anchor::forget(&mut app.canvas);
    } else {
        let (mode, fit) = (app.session.view.mode, app.session.view.fit.clone());
        if let Some(offset) = crate::zoom_anchor::keep(&mut app.canvas, &geo, mode, &fit, area, zoom_about) {
            app.canvas.scroll_request = Some(offset);
            anchored = true;
            if zoom_about.is_some() {
                touch_pan = egui::Vec2::ZERO;
            }
        }
    }
    let caret = layout.caret_on(&preview.as_ref().map_or(app.session.sel_ends(), |p| &p.sel).focus, app.session.page_hint);
    // Editing a header/footer (or a note) dims the body; once per frame, for every page.
    let dim_body = dims_body(app, &layout);
    if let Some(c) = caret.filter(|_| preview.is_none()) {
        app.session.page_hint = c.page;
    }
    let mut scroll_target: Option<Rect> = None;
    if command_preview {
        // The page holds its place while text reflows under the pointer.
    } else if app.canvas.nav_to_caret {
        app.canvas.read_target_page = None;
        if let Some(c) = caret
            && let Some(pr) = geo.rects.get(c.page)
        {
            let x = (pr.left() - GAP).max(0.0);
            let y = if app.session.view.read_mode { 0.0 } else { (pr.top() + c.top * geo.scale - 40.0).max(0.0) };
            app.canvas.scroll_request = Some(vec2(x, y));
        }
        app.canvas.nav_to_caret = false;
    } else if app.canvas.scroll_to_caret && app.session.view.read_mode && app.canvas.scroll_request.is_none() {
        if let Some(c) = caret
            && let Some(pr) = geo.rects.get(c.page)
        {
            // Ordinary caret-follow only reveals an offscreen position, as in Print Layout.
            // A click in a visible column must not align that whole column to the left.
            let x = pr.left() + c.x * geo.scale;
            let left = app.canvas.scroll_offset.x;
            if x < left || x > left + area.width() {
                app.canvas.read_target_page = None;
                app.canvas.scroll_request = Some(vec2((pr.left() - GAP).max(0.0), 0.0));
            }
        }
    } else if app.canvas.scroll_to_caret
        && let Some(c) = caret
        && let Some(pr) = geo.rects.get(c.page)
    {
        let r = Rect::from_min_size(
            pos2(pr.min.x + c.x * geo.scale, pr.min.y + c.top * geo.scale),
            vec2((c.width * geo.scale).max(2.0), c.height * geo.scale),
        );
        scroll_target = Some(r.expand2(vec2(40.0, 60.0)));
    }
    app.canvas.scroll_to_caret = false;
    let mut origin = area.min;
    let id = egui::Id::unique((egui::Id::unique(name), ui.ctx().viewport_id()));
    let mut ui_area = ui.new_child(egui::UiBuilder::new().max_rect(area).scope_id(id));
    // The canvas scrolls itself on wheel/touchpad input (crate::scroll): touchpads 1:1 with
    // momentum, wheel notches eased in (or all at once with animation effects off). Applied
    // before drawing, so it shows this frame. In reading mode, wheel and touchpad events turn
    // whole columns instead.
    let hovered = ui.rect_contains_pointer(area) && ui.ctx().dragged_id().is_none();
    let notch = crate::scroll::notch_px(app.canvas.scale / PX_PER_PT) * app.ui.scroll_speed.factor();
    app.canvas.wheel.touchpad = app.ui.touchpad_scroll_speed.factor();
    let wheel_delta = if app.session.view.read_mode {
        let turns = ui.input(|i| read_wheel_turns(&i.events, hovered, &mut app.canvas.read_wheel_accum));
        for _ in 0..turns.unsigned_abs() {
            turn_read_page(app, turns.signum() as f32);
        }
        if let Some(page) = app.canvas.read_target_page {
            let step = app.session.view.read_width * geo.scale + GAP;
            let x = (page as f32 * step).min(app.canvas.scroll_max.x);
            let dt = ui.input(|i| i.stable_dt);
            let next = if animate { reading_animation_step(app.canvas.scroll_offset.x, x, dt) } else { x };
            app.canvas.scroll_request = Some(vec2(next, 0.0));
            if next == x {
                app.canvas.read_target_page = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        // Discard any pixel-scroll inertia left from editing mode.
        app.canvas.wheel = Default::default();
        egui::Vec2::ZERO
    } else {
        app.canvas.read_wheel_accum = 0.0;
        ui.input(|i| app.canvas.wheel.frame(i, &opts, hovered, notch, area.height(), animate))
    };
    // Dragging a selection near the viewport's edge scrolls on (#688): from a crawl at the margin
    // to full speed at the edge, through the same offset the wheel writes.
    let (down, pointer, dt) = ui.input(|i| (i.pointer.primary_down(), i.pointer.latest_pos(), i.stable_dt));
    let auto_delta = if !app.session.view.read_mode
        && app.canvas.drag_selecting()
        && down
        && let Some(vp) = app.canvas.viewport
        && let Some(p) = pointer
    {
        vec2(edge_scroll(p.x, vp.min.x, vp.max.x, dt), edge_scroll(p.y, vp.min.y, vp.max.y, dt))
    } else {
        egui::Vec2::ZERO
    };
    let middle_delta = if app.session.view.read_mode || app.dialog.is_some() {
        app.canvas.auto_scroll.cancel();
        egui::Vec2::ZERO
    } else {
        app.canvas.auto_scroll.update(ui, area)
    };
    let delta = wheel_delta + auto_delta + middle_delta + touch_pan;
    let mut scroll_area = egui::ScrollArea::both()
        .id_salt("canvas_scroll")
        .auto_shrink([false, false])
        // Bringing the caret into view glides there, or jumps with animation effects off.
        .animated(animate)
        .scroll_source(egui::scroll_area::ScrollSource { mouse_wheel: false, ..Default::default() });
    if app.session.view.read_mode {
        scroll_area = scroll_area.scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    }
    if delta != egui::Vec2::ZERO || app.canvas.scroll_request.is_some() || app.session.view.read_mode {
        let before = app.canvas.scroll_offset;
        let step = app.session.view.read_width * geo.scale + GAP;
        let snapped = if step.is_finite() && step > 0.0 { vec2((before.x / step).round() * step, 0.0) } else { egui::Vec2::ZERO };
        let after = match app.canvas.scroll_request.take() {
            Some(request) if anchored => clamped_scroll(request, delta, app.canvas.scroll_max),
            Some(request) => request.clamp(egui::Vec2::ZERO, app.canvas.scroll_max),
            None if app.session.view.read_mode => snapped.clamp(egui::Vec2::ZERO, app.canvas.scroll_max),
            None => clamped_scroll(before, delta, app.canvas.scroll_max),
        };
        if after == before && wheel_delta != egui::Vec2::ZERO {
            app.canvas.wheel.hit_edge();
        }
        if auto_delta != egui::Vec2::ZERO && after != before {
            // The scroll keeps going without new input.
            ui.ctx().request_repaint();
        }
        scroll_area = scroll_area.scroll_offset(after);
    }
    if app.canvas.wheel.is_animating() {
        ui.ctx().request_repaint();
    }
    let out = scroll_area.show_viewport(&mut ui_area, |ui, viewport| {
        origin = ui.min_rect().min - viewport.min.to_vec2();
        let content = Rect::from_min_size(ui.min_rect().min, geo.size);
        let resp = ui.allocate_rect(content, Sense::click_and_drag());
        if let Some(tr) = scroll_target {
            ui.scroll_to_rect(Rect::from_min_size(ui.min_rect().min + tr.min.to_vec2(), tr.size()), None);
        }
        let painter = ui.painter_at(ui.clip_rect());
        let ppp = ui.ctx().pixels_per_point();
        let max_tex = ui.ctx().input(|i| i.max_texture_side) as f32;
        let mut rendered = 0;
        let t0 = crate::now_ms();
        let mut rects = Vec::with_capacity(geo.rects.len());
        let content_origin = ui.min_rect().min;
        for (i, pr) in geo.rects.iter().enumerate() {
            let sr = pr.translate(content_origin.to_vec2());
            let Some(page) = layout.pages.get(i) else { continue };
            let (band_top, band_bot) = geo.bands.get(i).copied().unwrap_or((0.0, sr.height()));
            let scale_px = (geo.scale * ppp).min(max_tex / page.w.max(1.0)).min(max_tex / page.h.clamp(1.0, 1e6)).max(0.05);
            // Most reading documents have many columns; skip expensive page hashing for offscreen
            // pages. We still emit their rectangles for hit testing and the control channel.
            if !sr.intersects(ui.clip_rect().expand(200.0)) {
                rects.push(sr);
                continue;
            }
            let content = app.canvas.page_keys.get(&layout, i, page);
            let sig = page_sig(app, content, scale_px, dim_body);
            let key = sig.key();
            let mut fresh = app.canvas.textures.get(&i).is_some_and(|(k, _)| *k == key);
            // Hide White Space shows only a band of the page; everything below paints into it.
            let band_of = |r: Rect| Rect::from_min_max(pos2(r.min.x - 4.0, r.min.y + band_top), pos2(r.max.x + 4.0, r.min.y + band_bot));
            let visible = band_of(sr).intersects(ui.clip_rect().expand(200.0));
            // Render before placing the page: a page re-rendered in this frame (a zoom step, an
            // edit) then sits on the pixel grid in this frame too, rather than a frame later.
            if visible && !fresh && (rendered < 2 || !app.canvas.textures.contains_key(&i) && rendered < 4) {
                let mut opts = page_render_options(app, dim_body);
                match app.session.prefs.screen_text_smoothing.as_deref() {
                    Some("grayscale") => opts.text_darkening = false,
                    Some("subpixel") => {
                        opts.text_darkening = false;
                        opts.lcd_text = (scale_px - geo.scale * ppp).abs() < 0.001;
                    }
                    _ => {}
                }
                opts.display.hide_body = dim_body && !app.session.view.hf_document_text && editing_header_footer(app, &layout);
                // An edit to a few lines redraws just them, into the page's texture as it is.
                let (pw, ph) = doc4me_render::page_size_px(page, scale_px);
                let same_size = app.canvas.textures.get(&i).is_some_and(|(_, tex)| tex.size() == [pw as usize, ph as usize]);
                let area = app.canvas.page_sigs.get(&i).filter(|_| same_size).and_then(|old| dirty_area(old, &sig, page));
                match (area, app.canvas.textures.get_mut(&i)) {
                    (Some(a), Some((k, tex))) => {
                        let x0 = ((a[0] * scale_px).floor().max(0.0) as u32).min(pw - 1);
                        let y0 = ((a[1] * scale_px).floor().max(0.0) as u32).min(ph - 1);
                        let x1 = ((a[2] * scale_px).ceil() as u32).clamp(x0 + 1, pw);
                        let y1 = ((a[3] * scale_px).ceil() as u32).clamp(y0 + 1, ph);
                        let img = doc4me_render::render_page_area(
                            preview.as_ref().map_or(&app.session.doc, |p| &p.doc),
                            page,
                            scale_px,
                            x0,
                            y0,
                            x1 - x0,
                            y1 - y0,
                            &opts,
                        );
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight());
                        tex.set_partial([x0 as usize, y0 as usize], ci, egui::TextureOptions::LINEAR);
                        *k = key;
                    }
                    (_, slot) => {
                        let img = doc4me_render::render_page(preview.as_ref().map_or(&app.session.doc, |p| &p.doc), page, scale_px, &opts);
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight());
                        match slot {
                            Some((k, tex)) => {
                                tex.set(ci, egui::TextureOptions::LINEAR);
                                *k = key;
                            }
                            None => {
                                let tex = ui.ctx().load_texture(format!("page{i}"), ci, egui::TextureOptions::LINEAR);
                                app.canvas.textures.insert(i, (key, tex));
                            }
                        }
                    }
                }
                app.canvas.page_sigs.insert(i, sig);
                rendered += 1;
                fresh = true;
            } else if visible && !fresh {
                ui.ctx().request_repaint();
            }
            let current_scale = geo.scale * ppp;
            let visual_sr = if fresh && (scale_px - current_scale).abs() <= 0.0001_f32.max(current_scale.abs() * 0.0001) {
                app.canvas.textures.get(&i).map_or(sr, |(_, tex)| texel_aligned_rect(sr, tex.size_vec2(), ppp))
            } else {
                sr
            };
            rects.push(visual_sr);
            if !visible {
                continue;
            }
            let band = band_of(visual_sr);
            let painter = if band_top <= 0.0 && band_bot >= sr.height() {
                painter.clone()
            } else {
                painter.with_clip_rect(painter.clip_rect().intersect(band))
            };
            // Shadow and paper.
            painter.rect_filled(visual_sr.translate(vec2(0.0, 2.0)).expand(1.5), 1.0, t.page_shadow);
            let paper = page_render_options(app, dim_body).paper_of(&app.session.doc);
            painter.rect_filled(visual_sr, 0.0, Color32::from_rgb(paper.0, paper.1, paper.2));
            if let Some((_, tex)) = app.canvas.textures.get(&i) {
                painter.image(tex.id(), visual_sr, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
            }
            let page_scale = page_screen_scale(visual_sr, page, geo.scale);
            // Header/footer editing chrome, including section labels and Same as Previous state.
            if editing_header_footer(app, &layout)
                && let Some(labels) = doc4me_engine::cmd::hf::page_labels(&app.session, &layout, i)
            {
                let sect_body = page.body;
                let hy = visual_sr.min.y + sect_body.y * page_scale - 4.0;
                let fy = visual_sr.min.y + sect_body.bottom() * page_scale + 4.0;
                let k = page_scale.clamp(0.55, 1.0);
                let (tag_h, font) = (18.0 * k, regular(11.0 * k));
                if page.hf_turned {
                    let hx = visual_sr.min.x + sect_body.right() * page_scale + 4.0;
                    let fx = visual_sr.min.x + sect_body.x * page_scale - 4.0;
                    for ((x, header), (label, linked)) in [(hx, true), (fx, false)].into_iter().zip(labels.clone()) {
                        dashed(&painter, pos2(x, visual_sr.min.y), pos2(x, visual_sr.max.y), Stroke::new(1.0, t.accent));
                        let mut top = visual_sr.min.y + 2.0;
                        for text in std::iter::once(hf_label(&label)).chain(linked.then(|| tl!("Same as Previous").to_string())) {
                            let galley = painter.layout_no_wrap(text, font.clone(), t.accent_text);
                            let w = galley.size().x + 12.0 * k;
                            let tx = if header { visual_sr.max.x - 2.0 - w } else { visual_sr.min.x + 2.0 };
                            let tr = Rect::from_min_size(pos2(tx, top), vec2(w, tag_h));
                            painter.rect_filled(tr, 2.0, t.checked);
                            painter.galley(pos2(tr.min.x + 6.0 * k, tr.center().y - galley.size().y / 2.0), galley, t.accent_text);
                            top += tag_h + 2.0;
                        }
                    }
                }
                for ((y, header), (label, linked)) in [(hy, true), (fy, false)].into_iter().zip(labels).filter(|_| !page.hf_turned) {
                    dashed(&painter, pos2(visual_sr.min.x, y), pos2(visual_sr.max.x, y), Stroke::new(1.0, t.accent));
                    let top = if header { y - tag_h } else { y };
                    let tag = |painter: &egui::Painter, text: &str, left: bool| {
                        let galley = painter.layout_no_wrap(text.to_string(), font.clone(), t.accent_text);
                        let w = galley.size().x + 12.0 * k;
                        let x = if left { visual_sr.min.x + 2.0 } else { visual_sr.max.x - 2.0 - w };
                        let rect = Rect::from_min_size(pos2(x, top), vec2(w, tag_h));
                        painter.rect_filled(rect, 2.0, t.checked);
                        painter.galley(pos2(rect.min.x + 6.0 * k, rect.center().y - galley.size().y / 2.0), galley, t.accent_text);
                    };
                    tag(&painter, &hf_label(&label), true);
                    if linked {
                        tag(&painter, tl!("Same as Previous"), false);
                    }
                }
            }
            // View › Gridlines: the drawing grid over the text area (Print Layout, on screen only).
            if app.session.view.gridlines && app.session.view.mode == doc4me_layout::ViewMode::Print && !app.session.view.read_mode {
                let settings = &app.session.doc.settings;
                // A section with a document grid (`w:docGrid`) shows that grid: lines at the line
                // pitch and, for a character grid, columns at the character pitch.
                let sections = preview.as_ref().map_or(&app.session.doc, |p| &p.doc).sections();
                let sect = sections.get(page.section).map(|(_, s)| *s);
                let step = match sect.and_then(|s| s.grid_line_pitch().map(|lp| (s, lp))) {
                    Some((s, lp)) => {
                        let size = app.session.doc.styles.resolve_char(Some("Normal"), &Default::default()).size;
                        let cp = s.grid_char_pitch(size).map_or(f32::INFINITY, |cp| drawing_grid_step(cp, page_scale));
                        (cp, drawing_grid_step(lp, page_scale))
                    }
                    None => (drawing_grid_step(settings.grid_h, page_scale), drawing_grid_step(settings.grid_v, page_scale)),
                };
                let (xs, ys) = drawing_grid(page.body, step);
                let stroke = Stroke::new(1.0, t.blue.linear_multiply(0.22));
                let (x0, x1) = (visual_sr.min.x + page.body.x * page_scale, visual_sr.min.x + page.body.right() * page_scale);
                let (y0, y1) = (visual_sr.min.y + page.body.y * page_scale, visual_sr.min.y + page.body.bottom() * page_scale);
                for x in xs {
                    let sx = visual_sr.min.x + x * page_scale;
                    painter.line_segment([pos2(sx, y0), pos2(sx, y1)], stroke);
                }
                for y in ys {
                    let sy = visual_sr.min.y + y * page_scale;
                    painter.line_segment([pos2(x0, sy), pos2(x1, sy)], stroke);
                }
            }
            // View › Text Boundaries: outline the page's text area (screen only).
            if app.session.view.text_boundaries && app.session.view.mode == doc4me_layout::ViewMode::Print && !app.session.view.read_mode {
                let area = Rect::from_min_max(
                    pos2(visual_sr.min.x + page.body.x * page_scale, visual_sr.min.y + page.body.y * page_scale),
                    pos2(visual_sr.min.x + page.body.right() * page_scale, visual_sr.min.y + page.body.bottom() * page_scale),
                );
                painter.rect_stroke(area, 0.0, Stroke::new(1.0, t.border_strong), egui::StrokeKind::Outside);
            }
            // Table Layout › View Gridlines: the cell edges without a border (on screen only), and
            // always those of the header or footer being edited.
            let editing = editing_header_footer(app, &layout).then(|| text_box_host(app, &layout).unwrap_or(app.session.sel.focus.story));
            if app.session.view.table_gridlines || editing.is_some() {
                let at = |p: doc4me_geom::Point| pos2(visual_sr.min.x + p.x * page_scale, visual_sr.min.y + p.y * page_scale);
                for (a, b) in crate::gridlines::segments(page, app.session.view.table_gridlines, editing) {
                    painter.line_segment([at(a), at(b)], Stroke::new(0.5, t.blue.linear_multiply(0.6)));
                }
            }
        }
        // Hide White Space: a thin line where one page ends and the next begins.
        for (i, pair) in rects.windows(2).enumerate() {
            let Some(&(_, bot)) = geo.bands.get(i) else { continue };
            if white_space_hidden(&geo.rects, &geo.bands) {
                let y = pair[0].min.y + bot;
                painter.rect_filled(Rect::from_min_max(pos2(pair[0].min.x, y), pos2(pair[0].max.x, y + SEAM)), 0.0, t.border_strong);
            }
        }
        if rendered > 0 {
            app.canvas.render_ms = crate::now_ms() - t0;
        }
        // Keep the renderings of the pages near the view (a page's takes several megabytes), and
        // drop the rest and those of pages that no longer exist.
        let clip = ui.clip_rect();
        let near = clip.expand2(vec2(clip.width() + 200.0, clip.height() + 200.0));
        let n = layout.pages.len();
        let keep = |k: &usize| *k < n && rects.get(*k).is_some_and(|r| r.intersects(near));
        app.canvas.textures.retain(|k, _| keep(k));
        app.canvas.page_sigs.retain(|k, _| keep(k));
        app.canvas.page_rects = rects.clone();
        let caret = layout.caret_on(&app.session.sel.focus, app.session.page_hint).and_then(|c| {
            let (r, page) = (rects.get(c.page)?, layout.pages.get(c.page)?);
            let top = r.min.y + c.top * page_screen_scale(*r, page, geo.scale);
            Some((c.page, top, top + c.height * page_screen_scale(*r, page, geo.scale)))
        });
        app.canvas.viewed_page = Some(viewed_page(caret, &rects, &geo.bands, clip.y_range()));
        if let Some(p) = &table_preview {
            // The preview shows its page and where the caret would be. What is drawn over the
            // document (selection, frames, comments) is placed by the document's own layout.
            app.canvas.mini_anchor = None;
            if let Some(c) = layout.caret_on(&p.sel.focus, app.session.page_hint)
                && let Some(pr) = rects.get(c.page)
            {
                let scale = layout.pages.get(c.page).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
                let (x, y) = ((pr.min.x + c.x * scale).round() + 0.5, pr.min.y + c.top * scale);
                let opts = page_render_options(app, dim_body);
                let color = layout
                    .pages
                    .get(c.page)
                    .map_or(Color32::BLACK, |page| caret_contrast(doc4me_render::background_at(&p.doc, page, &opts, c.x, c.top + c.height / 2.0)));
                painter.line_segment([pos2(x, y), pos2(x, y + c.height * scale)], Stroke::new(1.5, color));
            }
            return (resp, rects);
        }
        balloons(app, ui, &painter, &rects, &layout, geo.scale);
        let now = crowded(app, &rects, geo.scale);
        if now != app.canvas.comments_crowded {
            app.canvas.comments_crowded = now;
            ui.ctx().request_repaint();
        }
        crate::comment_mark::show(app, &painter, &rects, &layout, geo.scale, t.accent);
        // Find › Reading Highlight, and what the Navigation pane's search found.
        for (pi, story, r) in found_marks(app, &layout).iter() {
            if let Some(pr) = rects.get(*pi).filter(|pr| pr.intersects(clip)) {
                let scale = layout.pages.get(*pi).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
                fill_text_area(&painter, &layout, *pi, *story, *r, *pr, scale, t.find_highlight);
            }
        }
        // Selection (a selected object shows its frame instead).
        if app.session.selected_table_cells().is_some() || (!app.session.sel.is_collapsed() && crate::objects::selected(app).is_none()) {
            // A column selection highlights each row's piece.
            let pieces: Vec<(Pos, Pos)> = match app.session.column_segments() {
                Some(segs) => segs.to_vec(),
                None => vec![app.session.sel.ordered()],
            };
            let selected_in = |layout: &DocLayout| -> Vec<_> {
                if app.session.selected_table_cells().is_some() {
                    selected_table_rects(&app.session, layout)
                } else {
                    let (doc, hint) = (&app.session.doc, app.session.page_hint);
                    pieces.iter().flat_map(|(a, b)| doc4me_engine::cmd::table_mouse::selection_rects(layout, doc, a, b, hint)).collect()
                }
            };
            let selected = selected_in(&layout);
            // While a command of the mini toolbar is previewed the bar stays by the selection as it
            // is, so the control pointed at doesn't move.
            let still = if command_preview { selected_in(&live) } else { Vec::new() };
            // The mini toolbar stands by what is seen of the selection's first line.
            let mut drawn: Vec<Rect> = Vec::new();
            let story = app.session.sel.focus.story;
            for (pi, r) in selected {
                if let Some(pr) = rects.get(pi) {
                    let scale = layout.pages.get(pi).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
                    drawn.push(fill_text_area(&painter, &layout, pi, story, r, *pr, scale, t.selection));
                }
            }
            for (n, (pi, r)) in still.into_iter().enumerate() {
                let Some(pr) = rects.get(pi) else { continue };
                let scale = live.pages.get(pi).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
                if n == 0 {
                    drawn.clear();
                }
                drawn.push(fill_text_area(&painter, &live, pi, story, r, *pr, scale, Color32::TRANSPARENT));
            }
            let rtl = crate::mini_toolbar::reads_right_to_left(app);
            app.canvas.mini_anchor = crate::mini_toolbar::visible_anchor(drawn, ui.clip_rect(), rtl);
        } else {
            app.canvas.mini_anchor = None;
        }
        crate::number_select::paint(
            app,
            &layout,
            &rects,
            |page| layout.pages.get(page).zip(rects.get(page)).map_or(geo.scale, |(pg, rect)| page_screen_scale(*rect, pg, geo.scale)),
            &painter,
        );
        // Content controls: the frame of the one the caret is in (all of them in Design Mode).
        crate::content_controls::paint(app, &painter, &t, &layout, &rects, geo.scale);
        // Legacy form fields: where they are, and a protected form's text box.
        crate::form_fields::paint(app, &layout, &rects, geo.scale);
        // Read Aloud: the sentence being spoken.
        if let Some((a, b)) = crate::read_aloud::highlight(app) {
            for (pi, r) in layout.selection_rects(&app.session.doc, &a, &b, app.session.page_hint) {
                if let Some(pr) = rects.get(pi) {
                    let sr =
                        Rect::from_min_size(pos2(pr.min.x + r.x * geo.scale, pr.min.y + r.y * geo.scale), vec2(r.w * geo.scale, r.h * geo.scale));
                    painter.rect_filled(sr, 0.0, t.accent.gamma_multiply(0.16));
                    painter.hline(sr.x_range(), sr.max.y - 0.5, egui::Stroke::new(1.5, t.accent));
                }
            }
        }
        // Caret.
        let focused = resp.has_focus() || app.canvas.focused;
        // Editing an equation: its frame, and the caret inside it.
        let mut math_caret = false;
        app.canvas.equation_parts = None;
        if let Some(m) = app.session.math.clone()
            && let Some((pi, ex, base, ml)) = layout.equation_geom(&m.at, app.session.page_hint)
            && let Some(pr) = rects.get(pi)
        {
            math_caret = true;
            let s = layout.pages.get(pi).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
            let zone = Rect::from_min_max(
                pos2(pr.min.x + ex * s - 2.0, pr.min.y + (base - ml.ascent) * s - 2.0),
                pos2(pr.min.x + (ex + ml.width) * s + 2.0, pr.min.y + (base + ml.descent) * s + 2.0),
            );
            let argument = if m.pos.path.is_empty() { None } else { ml.arg_extent(&m.pos.path) }.map(|(x0, x1, up, down)| {
                Rect::from_min_max(
                    pos2(pr.min.x + (ex + x0) * s, pr.min.y + (base - up) * s),
                    pos2(pr.min.x + (ex + x1) * s, pr.min.y + (base + down) * s),
                )
            });
            crate::equation_frame::show(app, ui, &painter, zone, argument);
            if let Some(slot) = ml.slot(&m.pos.path, m.pos.off) {
                let x = (pr.min.x + (ex + slot.x) * s).round() + 0.5;
                let y0 = pr.min.y + (base - slot.y - slot.a) * s;
                let y1 = pr.min.y + (base - slot.y + slot.d) * s;
                let since = crate::now_ms() - app.canvas.caret_visible_since;
                // The caret glides and fades like Word's (`caret_glide`).
                let on = ((since / 530.0) as u64).is_multiple_of(2);
                let look = crate::caret_glide::look(app, ui, content_origin, &geo, [pos2(x, y0), pos2(x, y1)], focused, since, on);
                if look.opacity > 0.0 && focused {
                    let color = caret_color_at(app, &layout, pi, ex + slot.x, base - slot.y, dim_body);
                    painter.line_segment(look.bar, Stroke::new(1.5, color.gamma_multiply(look.opacity)));
                }
                if focused {
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(530 - (since as u64 % 530)));
                    let cr = Rect::from_min_max(pos2(x, y0), pos2(x + 1.0, y1));
                    crate::ime_delete::report(app, ui.ctx(), resp.id, cr);
                }
            }
        }
        if !math_caret
            && let Some(c) = layout.caret_on(&app.session.sel.focus, app.session.page_hint)
            && let Some(pr) = rects.get(c.page)
        {
            let scale = layout.pages.get(c.page).map_or(geo.scale, |page| page_screen_scale(*pr, page, geo.scale));
            let x = pr.min.x + c.x * scale;
            let y0 = pr.min.y + c.top * scale;
            let y1 = y0 + c.height * scale;
            let since = crate::now_ms() - app.canvas.caret_visible_since;
            let on = ((since / 530.0) as u64).is_multiple_of(2);
            let turn = layout.text_turn(c.page, app.session.sel.focus.story, c.x, c.top + c.height / 2.0);
            let bar = if let Some((cx, cy, spin)) = turn {
                // In a text box turned on the page: the caret turns with the text.
                [(c.x, c.top), (c.x + c.width, c.top + c.height)].map(|(px, py)| {
                    let (px, py) = spin.apply(cx, cy, px, py);
                    pos2(pr.min.x + px * scale, pr.min.y + py * scale)
                })
            } else if c.width > 0.0 {
                // Turned text (a table cell's text direction): the caret lies across the page.
                [pos2(x, y0.round() + 0.5), pos2(x + c.width * scale, y0.round() + 0.5)]
            } else {
                [pos2(x.round() + 0.5, y0), pos2(x.round() + 0.5, y1)]
            };
            // The caret glides and fades like Word's (`caret_glide`).
            let shown = app.session.sel.is_collapsed() && app.session.selected_table_cells().is_none() && focused;
            let look = crate::caret_glide::look(app, ui, content_origin, &geo, bar, shown, since, on);
            // (A composition shows the input method's own caret.)
            let shown = shown && app.canvas.ime_preedit.is_empty();
            let mut caret_color = || caret_color_at(app, &layout, c.page, c.x + c.width / 2.0, c.top + c.height / 2.0, dim_body);
            if shown && look.opacity > 0.0 {
                painter.line_segment(look.bar, Stroke::new(1.5, caret_color().gamma_multiply(look.opacity)));
            }
            if focused {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(530 - (since as u64 % 530)));
            }
            // The composition, in the document's own font; the candidate window goes by the input
            // method's caret in it.
            let composed = if app.canvas.ime_preedit.is_empty() || turn.is_some() {
                app.canvas.ime_composed = None;
                None
            } else {
                let probe = (c.x + c.width / 2.0, c.top + c.height / 2.0);
                let ink = caret_color_at(app, &layout, c.page, probe.0, probe.1, dim_body);
                let paper = layout.pages.get(c.page).map_or(doc4me_doc::Rgb(255, 255, 255), |p| {
                    doc4me_render::background_at(&app.session.doc, p, &page_render_options(app, dim_body), probe.0, probe.1)
                });
                let paper = Color32::from_rgb(paper.0, paper.1, paper.2);
                crate::composition::paint(app, &painter, &layout, (x, pr.min.y, scale), (ink, paper))
            };
            // IME candidate window placement.
            let cr = if let Some(caret) = composed {
                caret
            } else if turn.is_some() {
                Rect::from_points(&bar).expand(0.5)
            } else {
                Rect::from_min_max(pos2(x, y0), pos2(x + 1.0, y1))
            };
            if focused {
                crate::ime_delete::report(app, ui.ctx(), resp.id, cr);
            }
            if composed.is_none() && !app.canvas.ime_preedit.is_empty() {
                let caret_color = caret_color_at(app, &layout, c.page, c.x + c.width / 2.0, c.top + c.height / 2.0, dim_body);
                // The composition is interface text, but it may be in a script the interface fonts lack
                // (Bangla, Thai ...): borrow the document fonts' fallback faces, or it draws as boxes (#565).
                let new = crate::theme::faces_for_preedit(
                    &app.canvas.ime_preedit,
                    &app.borrowed_faces,
                    |c| (c as u32) < 0x250,
                    |c| doc4me_fonts::FontDb::global().fallback_for(c, u32::MAX),
                );
                if !new.is_empty() {
                    app.borrowed_faces.extend(new);
                    crate::theme::install_fonts_extra(ui.ctx(), app.fonts_hans, app.fonts_system_cjk, &app.borrowed_faces);
                    ui.ctx().request_repaint();
                }
                // (Across the page, in turned text, the caret has a width and no height.)
                let size = (c.height.max(c.width) * scale * 0.8).max(1.0);
                let g = painter.text(pos2(x, y1), egui::Align2::LEFT_BOTTOM, &app.canvas.ime_preedit, regular(size), caret_color);
                painter.line_segment([pos2(g.min.x, g.max.y), pos2(g.max.x, g.max.y)], Stroke::new(1.0, caret_color));
            }
        }
        crate::objects::paint(app, &painter, &t, &layout, &rects, geo.scale);
        crate::ink::paint(app, &painter, &rects, &layout, geo.scale);
        crate::table_pen::paint(app, &painter, &t, &layout, &rects, geo.scale);
        crate::table_resize::paint(app, &painter, &t, &layout, &rects, geo.scale);
        crate::table_mouse::paint(app, &painter, &t, &layout, &rects, geo.scale);
        paint_text_drop(app, &painter, &t, &layout, &rects, geo.scale);
        crate::content_controls::list_button(app, ui);
        (resp, rects)
    });
    app.canvas.scroll_offset = out.state.clamped_offset();
    if !app.session.view.read_mode {
        let (mode, fit) = (app.session.view.mode, app.session.view.fit.clone());
        crate::zoom_anchor::drawn(&mut app.canvas, &geo, mode, &fit, area, out.inner_rect);
    }
    crate::ink::replay_bar(app, ui, out.inner_rect);
    app.canvas.scroll_max = (out.content_size - out.inner_rect.size()).max(egui::Vec2::ZERO);
    if app.session.view.read_mode {
        let step = app.session.view.read_width * geo.scale + GAP;
        if step.is_finite() && step > 0.0 {
            let page = (app.canvas.scroll_offset.x / step).round().max(0.0) as usize;
            app.canvas.read_first_visible = reading_page_start(&layout, page.min(layout.pages.len().saturating_sub(1)));
        }
    }
    // The viewport barely moves between frames; the auto-scroll decides this frame's scroll before
    // the scroll area is built, so it reads last frame's viewport.
    app.canvas.viewport = Some(out.inner_rect);
    let (resp, rects) = out.inner;
    let middle_gesture = app.canvas.auto_scroll.blocks_input();
    // A click on the page leaves the selected comment balloon.
    // (Its own card lies over the page: a press on Reply or Resolve is not one on the page.)
    let on_balloon = |app: &WordApp| {
        let at = ui.input(|i| i.pointer.interact_pos());
        app.canvas.balloon_rects.iter().any(|(id, card)| app.canvas.balloon == Some(*id) && at.is_some_and(|at| card.contains(at)))
            || app.canvas.comment_markers.iter().any(|(_, mark)| at.is_some_and(|at| mark.contains(at)))
    };
    if !middle_gesture && app.canvas.balloon.is_some() && ui.input(|i| i.pointer.any_pressed()) && resp.contains_pointer() && !on_balloon(app) {
        deselect_balloon(app, ui.ctx());
    }
    // A press in the document brings back a mini toolbar that a click on the ribbon put away.
    if !middle_gesture && resp.contains_pointer() && ui.input(|i| i.pointer.any_pressed()) {
        app.canvas.mini_dismissed = None;
    }
    // The keyboard is nowhere: a menu or list has closed, Enter has ended a box of the ribbon, or a
    // check box or the ribbon's empty space was clicked. Typing goes on in the document, as in Word.
    // From the frame after, as the key that did it (Escape) is not for the page.
    let nowhere = app.dialog.is_none()
        && !app.modal_open()
        && !egui::Popup::is_any_open(ui.ctx())
        && !ui.input(|i| i.pointer.any_down())
        && ui.memory(|m| m.focused().is_none());
    if std::mem::replace(&mut app.canvas.unfocused, nowhere) && nowhere {
        app.canvas.want_focus = true;
    } else if nowhere {
        ui.ctx().request_repaint();
    }
    app.canvas.id = Some(resp.id);
    // Focus: the canvas takes keyboard focus on click and keeps Tab/arrows.
    // Not while a dialog is to be answered: the page has the keyboard again once it closes.
    let held = app.modal_open();
    if !held && (resp.clicked() || resp.drag_started() || app.canvas.want_focus) {
        resp.request_focus();
        app.canvas.want_focus = false;
    }
    if resp.has_focus() {
        ui.memory_mut(|m| {
            m.set_focus_lock_filter(resp.id, egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true })
        });
    }
    app.canvas.focused = resp.has_focus() && !held;
    if !app.canvas.focused {
        app.canvas.ime_context = None;
    }
    // Focus: back in the text, the ribbon goes away again.
    if resp.clicked() {
        app.ribbon_dropped = false;
    }
    // Screen readers: the document under the canvas, with the caret (#488).
    crate::a11y::expose(app, ui.ctx(), resp.id, &live, &rects, area);
    if table_preview.is_some() {
        // The pointer is on the grid; a click on the page closes it.
        rulers(app, ui, hruler, vruler, &rects, &live, geo.scale);
        return;
    }
    // Double-click the space between two pages (or the line between them) to hide or show it.
    if !middle_gesture
        && resp.double_clicked()
        && app.session.view.mode == doc4me_layout::ViewMode::Print
        && !app.session.view.read_mode
        && let Some(p) = resp.interact_pointer_pos()
        && on_page_gap(&rects, &geo.bands, p)
    {
        let _ = app.run("view.hideWhiteSpace", json!({"value": !app.session.view.hide_white_space}));
    } else
    // Draw Table / Eraser own the mouse while on (no caret moves); else the usual editing.
    if !middle_gesture && !crate::table_pen::pointer(app, ui, &resp, &rects, &layout, geo.scale) {
        mouse(app, ui, &resp, &rects, &layout, geo.scale);
    }
    // A click on a check box ticks it.
    if !middle_gesture {
        crate::content_controls::clicks(app, &resp);
    }
    // In a protected form a click fills a form field in; otherwise a double-click opens its Options.
    if !middle_gesture {
        crate::form_fields::clicks(app, &resp);
    }
    // Right-click: move the caret there (unless inside the selection), then the context menu.
    // Right-click in an equation puts the caret there and opens the equation menu.
    if !middle_gesture
        && resp.secondary_clicked()
        && let Some(p) = resp.interact_pointer_pos()
        && let Some((page, x, y)) = page_at(&rects, &layout, geo.scale, p)
    {
        match layout.equation_hit(page, x, y, app.session.sel.focus.story) {
            Some((at, inner)) => {
                app.session.set_selection(doc4me_engine::Selection::caret(at));
                let _ = app.run("equation.edit", json!({"pos": serde_json::to_value(&inner).unwrap_or_default()}));
            }
            None if app.session.math.is_some() => {
                let _ = app.run("equation.exit", json!({}));
            }
            None => {}
        }
    }
    // Right-click on a picture, shape or text box selects it (its menu offers Wrap Text).
    if !middle_gesture
        && resp.secondary_clicked()
        && app.session.math.is_none()
        && let Some(p) = resp.interact_pointer_pos()
        && let Some((page, x, y)) = page_at(&rects, &layout, geo.scale, p)
    {
        if crate::objects::select_at(app, &layout, &rects, geo.scale, p) {
            app.canvas.context_issue = None;
            app.canvas.context_synonyms = None;
        } else if let Some((story, path)) = layout.label_at(page, x, y) {
            crate::number_select::select(app, story, path);
            app.canvas.context_issue = None;
            app.canvas.context_synonyms = None;
        } else if let Some(pos) = layout.hit_drawn(page, x, y, app.session.sel.focus.story) {
            let inside = crate::context_rows::on_selection(&app.session, &pos);
            if !inside {
                app.session.set_selection(doc4me_engine::Selection::caret(pos.clone()));
            }
            crate::context_rows::look_up_clicked(app, inside.then_some(pos));
        }
    }
    if !middle_gesture && resp.secondary_clicked() {
        app.canvas.context_page_number = resp
            .interact_pointer_pos()
            .and_then(|p| page_at(&rects, &layout, geo.scale, p))
            .filter(|(page, x, y)| layout.header_footer_zone(*page, *x, *y).is_some())
            .map(|(page, _, _)| (page, doc4me_engine::cmd::page_number::state(&mut app.session, page)))
            .filter(|(_, state)| *state != doc4me_engine::cmd::page_number::PageNumber::None);
    }
    // AutoComplete's tip just above the caret, as Word shows it.
    if let Some(name) = app.canvas.autotext_tip.clone()
        && app.canvas.focused
        && let Some(caret) = ui.ctx().output(|o| o.ime.as_ref().map(|i| i.cursor_rect))
    {
        egui::Area::new(ui.scope_id().with("autotext_tip"))
            .order(egui::Order::Tooltip)
            .fixed_pos(caret.left_top() - vec2(0.0, 26.0))
            .interactable(false)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::symmetric(6, 2)).show(ui, |ui| {
                    ui.label(crate::i18n::fmt(tl!("{name} (Press ENTER to Insert)"), &[("name", &name)]));
                });
            });
    }
    // Shift+F10: the context menu at the caret, with what a right-click there would offer.
    if std::mem::take(&mut app.canvas.context_from_keys)
        && let Some(at) = ui.ctx().output(|o| o.ime.as_ref().map(|i| i.cursor_rect.left_bottom())).or(app.canvas.viewport.map(|v| v.center()))
    {
        app.canvas.context_page_number = None;
        if crate::objects::selected(app).is_some() {
            app.canvas.context_issue = None;
            app.canvas.context_synonyms = None;
        } else {
            crate::context_rows::look_up(app, None);
        }
        let menu = egui::Popup::default_response_id(&resp);
        app.canvas.context_at = Some(at);
        egui::Popup::open_id(ui.ctx(), menu);
        crate::ribbon_keys::opened_from_keys(ui.ctx(), menu);
    }
    // The options button on the frame of the equation being edited, the frame after its click: the
    // click itself would close a menu opened with it.
    match app.canvas.equation_menu.take() {
        Some((at, false)) => {
            app.canvas.equation_menu = Some((at, true));
            ui.ctx().request_repaint();
        }
        Some((at, true)) if app.session.math.is_some() => {
            app.canvas.context_page_number = None;
            app.canvas.context_at = Some(at);
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        }
        _ => {}
    }
    if !middle_gesture && resp.secondary_clicked() {
        app.canvas.context_at = None;
    }
    if !middle_gesture {
        let mut menu = egui::Popup::context_menu(&resp);
        if let Some(at) = app.canvas.context_at {
            menu = menu.anchor(egui::PopupAnchor::Position(at));
        }
        let shown = menu.show(crate::rtl::inside(|ui| context_menu(app, ui)));
        // Stand down while the context menu owns the pointer so the two never double up;
        // `context_menu_opened` also covers the click that dismisses the menu.
        app.canvas.context_menu_open = resp.context_menu_opened();
        if !app.canvas.context_menu_open {
            app.canvas.context_at = None;
        } else if let Some(shown) = shown {
            crate::mini_toolbar::beside_menu(app, ui.ctx(), shown.response.rect);
        }
    }
    if let Some(c) = crate::ink::cursor(app).filter(|_| resp.hovered() || app.canvas.ink.is_some()) {
        ui.ctx().set_cursor_icon(c);
    } else if resp.hovered() || app.canvas.obj_drag.is_some() {
        let (at, mods) = ui.input(|i| (i.pointer.latest_pos(), i.modifiers));
        let over_object = at.and_then(|p| crate::objects::cursor(app, &layout, &rects, geo.scale, p, mods.command));
        let alt = mods.alt;
        let free = app.canvas.text_drag.is_none() && app.canvas.obj_drag.is_none() && app.canvas.crop_drag.is_none();
        // Ctrl/⌘ over a link shows the hand, as a click there follows it; with Shift only on text,
        // where it still does.
        let hand = mods.command
            && free
            && !app.canvas.dragging
            && app.session.painter.is_none()
            && at.is_some_and(|p| link_at(app, &layout, &rects, geo.scale, p, !mods.shift).is_some());
        let over_object = if hand { Some(egui::CursorIcon::PointingHand) } else { over_object };
        // The grey around the pages keeps the arrow, unless a drag begun on a page goes on there.
        let grey = free
            && over_object.is_none()
            && if app.canvas.dragging { app.canvas.press_on_grey } else { at.is_some_and(|p| !rects.iter().any(|r| r.contains(p))) };
        let bar = over_object.is_none()
            && app.canvas.text_drag.is_none()
            && app.canvas.obj_drag.is_none()
            && (grey || at.is_some_and(|p| over_selection_bar(app, &layout, &rects, geo.scale, p, alt)));
        let pen = app.canvas.highlighter.as_deref().filter(|_| over_object.is_none() && !bar && app.session.painter.is_none());
        if let Some((color, p)) = pen.zip(ui.input(|i| i.pointer.latest_pos())) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            paint_highlighter_pen(ui, p, color);
        } else {
            ui.ctx().set_cursor_icon(over_object.unwrap_or(if bar {
                egui::CursorIcon::Default
            } else if app.session.painter.is_some() {
                egui::CursorIcon::Copy
            } else {
                egui::CursorIcon::Text
            }));
        }
    }
    crate::table_resize::cursor(app, ui, &resp, &layout, &rects, geo.scale);
    crate::table_mouse::cursor(app, ui, &resp, &layout, &rects, geo.scale);
    crate::table_pen::cursor(app, ui, &resp);
    app.canvas.auto_scroll.paint(ui, area);
    // The Enter that chose from a menu gives the page the keyboard, and isn't typed on it: it would
    // put a paragraph mark in place of the selected text.
    let ours = !app.canvas.keys_elsewhere || resp.clicked() || resp.drag_started();
    if !keys_first && ours && app.canvas.focused && !matches!(app.dialog, Some(crate::dialogs::Dialog::SaveChanges { .. })) {
        let escape_ends_scroll = app.canvas.auto_scroll.active() && ui.input(|i| i.key_pressed(egui::Key::Escape));
        if !escape_ends_scroll {
            crate::keys::canvas_events(app, ui.ctx());
        }
    }
    let _ = origin;
    rulers(app, ui, hruler, vruler, &rects, &layout, geo.scale);
    if app.ui.mini_toolbar {
        crate::mini_toolbar::show(app, ui.ctx(), app.canvas.mini_anchor, area);
    }
    if app.session.view.read_mode {
        // Fixed navigation chrome, independent of the horizontally moving columns.
        let step = app.session.view.read_width * app.canvas.scale + GAP;
        let current = if step > 0.0 { (app.canvas.scroll_offset.x / step).round() as usize + 1 } else { 1 };
        let total = layout.pages.len();
        let footer = Rect::from_min_size(pos2(area.max.x - 260.0, area.max.y - 38.0), vec2(250.0, 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(footer), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.add_enabled(app.canvas.scroll_offset.x > 0.5, egui::Button::new("‹")).on_hover_text(tl!("Previous Page")).clicked() {
                        turn_read_page(app, -1.0);
                    }
                    // A page number being typed shows in place of the current one until Enter.
                    let shown =
                        if app.canvas.read_goto.is_empty() { current.min(total.max(1)).to_string() } else { format!("{}_", app.canvas.read_goto) };
                    ui.label(format!("{shown} / {total}"));
                    if ui
                        .add_enabled(app.canvas.scroll_offset.x + 0.5 < app.canvas.scroll_max.x, egui::Button::new("›"))
                        .on_hover_text(tl!("Next Page"))
                        .clicked()
                    {
                        turn_read_page(app, 1.0);
                    }
                    if ui.button(tl!("Edit Document")).clicked() {
                        let _ = app.run("view.printLayout", json!({}));
                    }
                });
            });
        });
    }
}

/// The comment whose text the caret is in, or that the selection starts or ends in; a reply shows
/// with the comment it answers.
fn comment_at_selection(s: &doc4me_engine::Session) -> Option<u32> {
    use doc4me_doc::InlineObject;
    let mut open: Vec<u32> = Vec::new();
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    for off in p.object_offsets() {
        match p.object_at(off) {
            Some(InlineObject::CommentStart { id }) if off <= f.off => open.push(*id),
            // Just after the last commented letter still counts, as with a selection's end.
            Some(InlineObject::CommentEnd { id }) if off < f.off => open.retain(|x| x != id),
            _ => {}
        }
    }
    let id = open.last().copied()?;
    Some(s.doc.comments.get(&id).and_then(|c| c.parent).unwrap_or(id))
}

/// Comment balloons in the markup area right of each page, joined to their anchors, with each
/// comment's replies under it. Clicking a balloon selects it, like Word: its text becomes editable
/// in place, with Reply, Resolve and Delete (the same commands as the Comments pane).
fn balloons(app: &mut WordApp, ui: &mut Ui, painter: &egui::Painter, rects: &[Rect], layout: &DocLayout, scale: f32) {
    app.canvas.balloon_rects.clear();
    app.canvas.comment_markers.clear();
    let mw = markup_width(app);
    let markers = mw <= 0.0 && markers_shown(app) && markup_needs(app)[0];
    if app.canvas.balloon.is_some_and(|id| (mw <= 0.0 && !markers) || !app.session.doc.comments.contains_key(&id)) {
        deselect_balloon(app, ui.ctx());
    }
    if mw <= 0.0 && !markers {
        return;
    }
    let t = Tokens::get(ui.ctx());
    let clip = ui.clip_rect();
    // Replies hang under the comment they answer rather than getting balloons of their own.
    let is_reply = |c: &doc4me_doc::Comment| c.parent.is_some_and(|p| app.session.doc.comments.contains_key(&p));
    let mut replies: HashMap<u32, Vec<u32>> = HashMap::new();
    for (id, c) in &app.session.doc.comments {
        if let Some(p) = c.parent.filter(|_| is_reply(c)) {
            replies.entry(p).or_default().push(*id);
        }
    }
    // (page, anchor x, anchor y, item) for each anchored, unresolved-or-not comment, each
    // tracked formatting change (Word's default shows those in balloons too) and, when revisions
    // go in balloons, each tracked deletion.
    let mut by_page: HashMap<usize, Vec<(f32, f32, Balloon, Pos)>> = HashMap::new();
    let m = &app.session.prefs.markup;
    let comments = if m.comments { doc4me_engine::cmd::review::comment_list(&app.session) } else { Vec::new() };
    // Track Changes Options can show only the comment at the caret (or the one being edited).
    // So do markers, where the comment picked or at the caret opens as a card.
    let only = (markers || m.comment_display == doc4me_layout::display::CommentDisplay::Selected)
        .then(|| app.canvas.balloon.or_else(|| comment_at_selection(&app.session)));
    let mut marks: Vec<(usize, f32, u32, Pos)> = Vec::new();
    for (id, pos) in comments {
        let Some(pos) = pos else { continue };
        let hidden = only.is_some_and(|shown| shown != Some(id));
        if (hidden && !markers) || app.session.doc.comments.get(&id).is_some_and(is_reply) {
            continue;
        }
        let Some(c) = layout.caret_on(&pos, app.session.page_hint) else { continue };
        if markers {
            marks.push((c.page, c.top + c.height / 2.0, id, pos.clone()));
        }
        if hidden {
            continue;
        }
        by_page.entry(c.page).or_default().push((c.x, c.top + c.height, Balloon::Comment(id), pos));
    }
    let formats = if m.formatting { doc4me_engine::cmd::review::format_changes(&app.session) } else { Vec::new() };
    for (pos, author, props) in formats.into_iter().take(500) {
        let Some(c) = layout.caret_on(&pos, app.session.page_hint) else { continue };
        let what = crate::panes::describe_props(&props).join(", ");
        let text = if what.is_empty() { tl!("Formatted").to_string() } else { format!("{}: {what}", tl!("Formatted")) };
        by_page.entry(c.page).or_default().push((c.x, c.top + c.height, Balloon::Format(author, text), pos));
    }
    // Each end of a tracked move.
    let moves = if m.insertions_deletions { doc4me_engine::cmd::review::move_changes(&app.session) } else { Vec::new() };
    for (pos, author, from) in moves.into_iter().take(500) {
        let Some(c) = layout.caret_on(&pos, app.session.page_hint) else { continue };
        let text = if from { tl!("Moved from") } else { tl!("Moved to") }.to_string();
        by_page.entry(c.page).or_default().push((c.x, c.top + c.height, Balloon::Format(author, text), pos));
    }
    // Show revisions in balloons: each tracked deletion, taken out of the text, at its place.
    let deletions = if app.session.revisions_in_balloons() { doc4me_engine::cmd::review::deletion_balloons(&app.session) } else { Vec::new() };
    for d in deletions {
        let Some(c) = layout.caret_on(&d.at, app.session.page_hint) else { continue };
        let text = format!("{}: {}", tl!("Deleted"), d.text);
        by_page.entry(c.page).or_default().push((c.x, c.top + c.height, Balloon::Format(d.author, text), d.at));
    }
    let palette = t.author_colors;
    // Along the text the line runs over the paper.
    let paper = if dark_page(app) { t.author_colors } else { crate::theme::AUTHORS };
    let on_paper = |author: usize| paper.get(author % paper.len()).copied().unwrap_or(t.blue);
    let mut authors: Vec<String> = Vec::new();
    let mut clicked: Option<(u32, Pos)> = None;
    // The markup area extends each page.
    for (pi, pr) in rects.iter().enumerate() {
        let page_scale = layout.pages.get(pi).map_or(scale, |page| page_screen_scale(*pr, page, scale));
        let area = Rect::from_min_max(pos2(pr.max.x, pr.min.y), pos2(pr.max.x + mw * page_scale, pr.max.y));
        if mw > 0.0 && area.intersects(clip) {
            painter.rect_filled(area, 0.0, t.markup_area);
            painter.line_segment([area.left_top(), area.left_bottom()], Stroke::new(1.0, t.markup_edge));
        }
    }
    // Comments on one line stand side by side, the first at the edge.
    let mut row: Option<(usize, f32, f32)> = None;
    for (pi, y, id, pos) in marks {
        let Some(pr) = rects.get(pi) else { continue };
        let page_scale = layout.pages.get(pi).map_or(scale, |page| page_screen_scale(*pr, page, scale));
        let side = (18.0 * page_scale / PX_PER_PT).clamp(14.0, 26.0);
        // At the page's right edge, or the window's when the page runs past it.
        let edge = pr.max.x.min(clip.max.x - 6.0) - side;
        let x = match row {
            Some((page, line, x)) if page == pi && (line - y).abs() < 1.0 => x - side - 2.0,
            _ => edge,
        };
        row = Some((pi, y, x));
        let mark = Rect::from_center_size(pos2(x, pr.min.y + y * page_scale), vec2(side, side));
        if !mark.intersects(clip) {
            continue;
        }
        let r = ui.interact(mark, ui.scope_id().with(("comment_marker", id)), Sense::click());
        let on = only.flatten() == Some(id);
        painter.rect(mark, 4.0, if on || r.hovered() { t.checked } else { t.balloon }, Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
        crate::icons::paint(painter, mark.shrink(side * 0.18), "comment", t.accent, t.accent);
        let name = app.session.doc.comments.get(&id).map(|c| {
            let text: String = app.session.doc.plain_text(StoryRef::Part(c.part)).chars().take(200).collect();
            format!("{}: {}: {}", tl!("Comment"), author_name(&c.author), text.trim())
        });
        let name = name.unwrap_or_default();
        crate::widgets::name_button(&r, &name);
        let r = r.on_hover_text(&name).on_hover_cursor(egui::CursorIcon::PointingHand);
        if r.clicked() {
            clicked = Some((id, pos));
        }
        app.canvas.comment_markers.push((id, mark));
    }
    let mut pages: Vec<usize> = by_page.keys().copied().collect();
    pages.sort_unstable();
    for pi in pages {
        let Some(list) = by_page.get_mut(&pi) else { continue };
        let Some(pr) = rects.get(pi) else { continue };
        if !pr.expand(400.0).intersects(clip) {
            continue;
        }
        list.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.total_cmp(&b.0)));
        let page_scale = layout.pages.get(pi).map_or(scale, |page| page_screen_scale(*pr, page, scale));
        let w = (MARKUP_COLUMN * page_scale - 20.0).max(60.0).min((clip.width() - 16.0).max(60.0));
        // A card that has no markup area lies over the page's edge where the window ends.
        let beside = pr.max.x + 10.0;
        let over_page = markers && beside + w > clip.max.x - 8.0;
        let x0 = if over_page { (clip.max.x - w - 8.0).max(clip.min.x + 8.0) } else { beside };
        let mut next_y = pr.min.y;
        for (ax, ay, item, pos) in list.iter() {
            let id = match item {
                Balloon::Comment(id) => id,
                Balloon::Format(author, text) => {
                    // A read-only card: who formatted, and how.
                    let author = author_name(author);
                    let ai = authors.iter().position(|a| *a == author).unwrap_or_else(|| {
                        authors.push(author.clone());
                        authors.len() - 1
                    });
                    let color = palette.get(ai % palette.len()).copied().unwrap_or(t.blue);
                    let fs = (11.0 * page_scale / PX_PER_PT).clamp(8.0, 16.0);
                    let anchor = pos2(pr.min.x + ax * page_scale, pr.min.y + ay * page_scale);
                    let top = (anchor.y - 12.0).max(next_y);
                    let head = painter.layout(author, semibold(fs), t.text, w - 16.0);
                    let body = painter.layout(text.clone(), regular(fs), t.text_dim, w - 16.0);
                    let card = Rect::from_min_size(pos2(x0, top), vec2(w, head.size().y + body.size().y + 16.0));
                    next_y = card.max.y + 6.0;
                    if !card.intersects(clip) {
                        continue;
                    }
                    let lead = Stroke::new(1.0, color.linear_multiply(0.7));
                    dashed(painter, anchor, pos2(pr.max.x, anchor.y), Stroke::new(1.0, on_paper(ai).linear_multiply(0.7)));
                    painter.line_segment([pos2(pr.max.x, anchor.y), pos2(x0, top + 10.0)], lead);
                    card_shapes(painter, &t, card, color, false, None);
                    let y = card.min.y + 6.0;
                    let hh = head.size().y;
                    painter.galley(pos2(card.min.x + 10.0, y), head, t.text);
                    painter.galley(pos2(card.min.x + 10.0, y + hh + 4.0), body, t.text_dim);
                    continue;
                }
            };
            let Some(c) = app.session.doc.comments.get(id) else { continue };
            let resolved = c.resolved;
            let author = author_name(&c.author);
            let ai = authors.iter().position(|a| *a == author).unwrap_or_else(|| {
                authors.push(author.clone());
                authors.len() - 1
            });
            let color = palette.get(ai % palette.len()).copied().unwrap_or(t.blue);
            let fs = (11.0 * page_scale / PX_PER_PT).clamp(8.0, 16.0);
            let thread: Vec<u32> = replies.get(id).cloned().unwrap_or_default();
            let anchor = pos2(pr.min.x + ax * page_scale, pr.min.y + ay * page_scale);
            // Over the page it goes under the line with the comment, not on it.
            let top = (anchor.y + if over_page { 4.0 } else { -12.0 }).max(next_y);
            let active = app.canvas.balloon == Some(*id);
            // Lay out a read-only balloon's text: the comment, then each reply under a rule.
            let mut lines: Vec<(std::sync::Arc<egui::Galley>, f32)> = Vec::new();
            let card = if active {
                Rect::from_min_size(pos2(x0, top), vec2(w, app.canvas.balloon_h.max(24.0)))
            } else {
                let dim = |r: bool| if r { t.text_dim } else { t.text };
                lines.push((balloon_head(painter, &t, c, fs, w - 16.0), 0.0));
                let body = app.session.doc.plain_text(StoryRef::Part(c.part));
                lines.push((painter.layout(body.trim().to_string(), regular(fs), dim(resolved), w - 16.0), 4.0));
                for rid in &thread {
                    let Some(r) = app.session.doc.comments.get(rid) else { continue };
                    lines.push((balloon_head(painter, &t, r, fs, w - 16.0), 9.0));
                    let text = app.session.doc.plain_text(StoryRef::Part(r.part));
                    lines.push((painter.layout(text.trim().to_string(), regular(fs), dim(resolved), w - 16.0), 4.0));
                }
                let h = lines.iter().map(|(g, gap)| g.size().y + gap).sum::<f32>() + 12.0;
                Rect::from_min_size(pos2(x0, top), vec2(w, h))
            };
            if !card.intersects(clip) {
                next_y = card.max.y + 6.0;
                continue;
            }
            let selected = active || (app.session.sel.focus.path == pos.path && app.session.sel.focus.story == pos.story);
            // Leader: from the anchor along the text to the page edge, then to the card.
            let lead = Stroke::new(if selected { 1.5 } else { 1.0 }, color.linear_multiply(if selected { 1.0 } else { 0.7 }));
            if !over_page {
                dashed(
                    painter,
                    anchor,
                    pos2(pr.max.x, anchor.y),
                    Stroke::new(lead.width, on_paper(ai).linear_multiply(if selected { 1.0 } else { 0.7 })),
                );
                painter.line_segment([pos2(pr.max.x, anchor.y), pos2(x0, top + 10.0)], lead);
            }
            let card = if active {
                active_balloon(app, ui, painter, *id, &thread, card, fs, color)
            } else {
                card_shapes(painter, &t, card, color, selected, None);
                let mut y = card.min.y + 6.0;
                for (i, (g, gap)) in lines.into_iter().enumerate() {
                    y += gap;
                    if i >= 2 && i % 2 == 0 {
                        // A reply starts: a hairline between it and what it answers.
                        painter.hline(card.min.x + 10.0..=card.max.x - 8.0, y - gap / 2.0, Stroke::new(1.0, t.border));
                    }
                    let h = g.size().y;
                    painter.galley(pos2(card.min.x + 10.0, y), g, t.text);
                    y += h;
                }
                let r = ui.interact(card, ui.scope_id().with(("balloon", *id)), Sense::click());
                // A screen reader tells the balloons apart by who wrote them and what they say.
                let name = app.session.doc.comments.get(id).map(|c| {
                    let text: String = app.session.doc.plain_text(StoryRef::Part(c.part)).chars().take(200).collect();
                    format!("{}: {}: {}", tl!("Comment"), author_name(&c.author), text.trim())
                });
                crate::widgets::name_button(&r, name.as_deref().unwrap_or(tl!("Comment")));
                if r.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if r.clicked() {
                    clicked = Some((*id, pos.clone()));
                }
                card
            };
            next_y = card.max.y + 6.0;
            app.canvas.balloon_rects.push((*id, card));
        }
    }
    if let Some((id, p)) = clicked {
        select_balloon(app, ui.ctx(), id);
        app.session.set_selection(doc4me_engine::Selection::caret(p));
    }
}

/// What a proofing issue is, in the language of the menus. The spelling message comes in the text's
/// language; a grammar rule's is a catalog key or, for Polish, already an explanation in Polish.
fn issue_heading(issue: &serde_json::Value) -> String {
    let text = |key: &str| issue.get(key).and_then(|v| v.as_str()).unwrap_or("");
    if text("kind") == "spelling" { tl!("Possible spelling mistake").to_string() } else { crate::i18n::proof_message(text("message")) }
}

/// What a balloon in the markup area shows.
enum Balloon {
    Comment(u32),
    /// A tracked formatting change, move or deletion: its author and "Formatted: …" /
    /// "Moved from" / "Deleted: …".
    Format(String, String),
}

fn author_name(a: &str) -> String {
    if a.is_empty() { tl!("Author").to_string() } else { a.to_string() }
}

/// The first line of a comment in its balloon: who wrote it, and when in this computer's time zone.
fn balloon_head(painter: &egui::Painter, t: &Tokens, c: &doc4me_doc::Comment, fs: f32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = width;
    job.append(&author_name(&c.author), 0.0, egui::TextFormat::simple(semibold(fs), t.text));
    job.append(&doc4me_engine::cmd::comment_local_date(c), 6.0, egui::TextFormat::simple(regular((fs * 0.9).max(8.0)), t.text_dim));
    painter.layout_job(job)
}

/// A balloon card's background, border and author-colour stripe; `slot` paints them under
/// widgets added before the card's size was known.
fn card_shapes(painter: &egui::Painter, t: &Tokens, card: Rect, color: Color32, selected: bool, slot: Option<egui::layers::ShapeIdx>) {
    let shapes = vec![
        egui::Shape::rect_filled(card.translate(vec2(0.0, 1.0)), 4.0, t.page_shadow),
        egui::Shape::rect_filled(card, 4.0, if selected { t.checked } else { t.balloon }),
        egui::Shape::rect_stroke(card, 4.0, Stroke::new(if selected { 1.5 } else { 1.0 }, color), egui::StrokeKind::Inside),
        egui::Shape::rect_filled(Rect::from_min_size(card.min, vec2(4.0, card.height())), egui::CornerRadius { nw: 4, sw: 4, ne: 0, se: 0 }, color),
    ];
    match slot {
        Some(i) => painter.set(i, egui::Shape::Vec(shapes)),
        None => {
            painter.extend(shapes);
        }
    }
}

/// The selected balloon: the comment and its replies as editable fields (each edit is one undo
/// step via `review.editComment`), an optional reply field, and Reply / Resolve / Delete.
/// `card` carries last frame's size; returns this frame's.
#[allow(clippy::too_many_arguments)]
fn active_balloon(app: &mut WordApp, ui: &mut Ui, painter: &egui::Painter, id: u32, thread: &[u32], card: Rect, fs: f32, color: Color32) -> Rect {
    let t = Tokens::get(ui.ctx());
    let slot = painter.add(egui::Shape::Noop);
    // The card's own click area sits under its fields, so a click on its padding stays here.
    let _ = ui.interact(card, ui.scope_id().with(("balloon", id)), Sense::click());
    let inner = Rect::from_min_max(pos2(card.min.x + 10.0, card.min.y + 6.0), pos2(card.max.x - 6.0, card.min.y + 20_000.0));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::top_down(egui::Align::Min)));
    child.spacing_mut().item_spacing.y = 3.0;
    let (font, bold, small) = (regular(fs), semibold(fs), regular((fs * 0.9).max(8.0)));
    let focus = std::mem::take(&mut app.canvas.balloon_focus);
    let name = |app: &WordApp, cid: u32| app.session.doc.comments.get(&cid).map(|c| author_name(&c.author)).unwrap_or_default();
    // In this computer's time zone, as in the Comments pane.
    let when = |app: &WordApp, ui: &mut Ui, cid: u32| {
        let date = app.session.doc.comments.get(&cid).map(doc4me_engine::cmd::comment_local_date).unwrap_or_default();
        if !date.is_empty() {
            ui.label(egui::RichText::new(date).font(small.clone()).color(t.text_dim));
        }
    };
    let resolved = app.session.doc.comments.get(&id).is_some_and(|c| c.resolved);
    child.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(name(app, id)).font(bold.clone()).color(t.text));
        when(app, ui, id);
        if resolved {
            ui.label(egui::RichText::new(tl!("Resolved")).font(small.clone()).color(t.resolved_text));
        }
    });
    crate::panes::comment_editor(app, &mut child, id, Some(font.clone()), focus && !app.canvas.balloon_reply);
    for rid in thread {
        child.add_space(4.0);
        child.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new(name(app, *rid)).font(bold.clone()).color(t.text));
            when(app, ui, *rid);
        });
        crate::panes::comment_editor(app, &mut child, *rid, Some(font.clone()), false);
    }
    if app.canvas.balloon_reply && crate::panes::reply_editor(app, &mut child, id, Some(font.clone()), focus) {
        app.canvas.balloon_reply = false;
    }
    let (mut reply, mut resolve, mut delete) = (false, false, false);
    child.add_space(2.0);
    child.horizontal(|ui| {
        let button = |ui: &mut Ui, s: &str, command: &str| {
            let on = crate::widgets::enabled(app, command);
            ui.add_enabled(on, egui::Button::new(egui::RichText::new(s).font(small.clone())).small()).clicked()
        };
        reply = button(ui, tl!("Reply"), "review.reply");
        resolve = button(ui, if resolved { tl!("Reopen") } else { tl!("Resolve") }, "review.resolveComment");
        delete = button(ui, tl!("Delete"), "review.deleteComment");
    });
    let card = Rect::from_min_max(card.min, pos2(card.max.x, child.min_rect().max.y + 6.0));
    app.canvas.balloon_h = card.height();
    card_shapes(painter, &t, card, color, true, Some(slot));
    if reply {
        app.canvas.balloon_reply = true;
        app.canvas.balloon_focus = true;
    }
    if resolve {
        let _ = app.run("review.resolveComment", json!({"id": id, "value": !resolved}));
    }
    if delete {
        deselect_balloon(app, ui.ctx());
        let _ = app.run("review.deleteComment", json!({"id": id}));
    }
    card
}

/// Select a comment's balloon (its text gets the keyboard), writing back any edit in the one
/// selected before.
pub fn select_balloon(app: &mut WordApp, ctx: &egui::Context, id: u32) {
    if app.canvas.balloon == Some(id) {
        return;
    }
    deselect_balloon(app, ctx);
    app.canvas.balloon = Some(id);
    app.canvas.balloon_focus = true;
    app.canvas.balloon_h = 0.0;
    crate::comment_mark::announce(app);
}

/// Leave the selected balloon, writing back what was typed in it (its fields may not be drawn
/// again to notice they lost focus).
pub fn deselect_balloon(app: &mut WordApp, ctx: &egui::Context) {
    let Some(id) = app.canvas.balloon.take() else { return };
    app.canvas.balloon_reply = false;
    app.canvas.balloon_focus = false;
    let thread: Vec<u32> =
        std::iter::once(id).chain(app.session.doc.comments.iter().filter(|(_, c)| c.parent == Some(id)).map(|(k, _)| *k)).collect();
    for c in thread {
        crate::panes::commit_comment(app, ctx, c);
    }
    crate::panes::commit_reply(app, ctx, id);
}

fn dashed(p: &egui::Painter, a: Pos2, b: Pos2, s: Stroke) {
    p.extend(egui::Shape::dashed_line(&[a, b], s, 4.0, 3.0));
}

/// Page index and document coordinates under a screen point.
pub fn page_at(rects: &[Rect], layout: &DocLayout, scale: f32, p: Pos2) -> Option<(usize, f32, f32)> {
    let i = nearest_page(rects, p)?;
    let r = rects.get(i)?;
    let scale = layout.pages.get(i).map_or(scale, |page| page_screen_scale(*r, page, scale));
    Some((i, (p.x - r.min.x) / scale, (p.y - r.min.y) / scale))
}

/// The page whose screen rect is under (or nearest to) a screen point.
pub fn nearest_page(rects: &[Rect], p: Pos2) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (i, r) in rects.iter().enumerate() {
        let d = if r.contains(p) {
            // Pages overlap in the margins Hide White Space cuts: the one whose middle is nearer wins.
            1e-3 * (p.y - r.center().y).abs() / r.height().max(1.0)
        } else {
            let dx = (r.min.x - p.x).max(p.x - r.max.x).max(0.0);
            let dy = (r.min.y - p.y).max(p.y - r.max.y).max(0.0);
            dx + dy * 2.0
        };
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i)
}

/// The drag auto-scroll along one axis for a pointer at `p` inside the viewport band `lo..hi`, in
/// the wheel's convention (positive = content moves down the screen, toward the document's start):
/// nothing while the pointer is [`EDGE_MARGIN`] or more inside, then ramping from
/// [`EDGE_SPEED_MIN`] at the margin to [`EDGE_SPEED_MAX`] at the edge (and capping beyond it),
/// applied over `dt` seconds. Junk numbers scroll nothing.
/// Fingers on a touchscreen over the document, as Word takes them: one finger drags the pages
/// along (no selecting), two pinch to zoom, and a tap (a finger lifted where it went down) places
/// the caret.
#[derive(Clone, Debug, Default)]
struct TouchGesture {
    /// The fingers down, and where each is now.
    fingers: Vec<(u64, Pos2)>,
    start: Pos2,
    /// How far the first finger has gone from where it went down.
    travel: f32,
    /// A second finger came down: a pinch, never a tap.
    pinched: bool,
    /// Every finger is up (this frame).
    ended: bool,
    /// Where the last finger came up.
    end: Pos2,
}

impl TouchGesture {
    /// Halfway between the first two fingers.
    fn middle(&self) -> Option<Pos2> {
        match self.fingers.as_slice() {
            [a, b, ..] => Some(a.1 + (b.1 - a.1) / 2.0),
            _ => None,
        }
    }
}

/// The farthest a finger moves for a tap, points.
const TAP_SLOP: f32 = 10.0;

/// This frame's touchscreen input over `area`: how far the fingers dragged the pages (screen
/// points, positive when the content moves down or right) and the factor two of them zoomed by.
fn touch_input(app: &mut WordApp, ui: &Ui, area: Rect) -> (egui::Vec2, f32) {
    let touches: Vec<(u64, egui::TouchPhase, Pos2)> = ui.input(|i| {
        i.events
            .iter()
            .filter_map(|e| match e {
                egui::Event::Touch { id, phase, pos, .. } => Some((id.0, *phase, *pos)),
                _ => None,
            })
            .collect()
    });
    // A gesture that ended last frame has done its work.
    if app.canvas.touch.as_ref().is_some_and(|g| g.ended) {
        app.canvas.touch = None;
    }
    let (mut pan, mut zoom) = (egui::Vec2::ZERO, 1.0f32);
    let spread = |f: &[(u64, Pos2)]| match f {
        [a, b, ..] => (a.1 - b.1).length(),
        _ => 0.0,
    };
    for (id, phase, pos) in touches {
        match phase {
            egui::TouchPhase::Start => {
                if app.canvas.touch.is_none() {
                    if !area.contains(pos) {
                        continue;
                    }
                    app.canvas.touch = Some(TouchGesture { start: pos, ..Default::default() });
                }
                if let Some(g) = app.canvas.touch.as_mut() {
                    g.fingers.retain(|f| f.0 != id);
                    g.fingers.push((id, pos));
                    g.pinched |= g.fingers.len() > 1;
                }
            }
            egui::TouchPhase::Move => {
                let Some(g) = app.canvas.touch.as_mut() else { continue };
                let (before, middle) = (spread(&g.fingers), g.middle());
                let Some(f) = g.fingers.iter_mut().find(|f| f.0 == id) else { continue };
                let prev = std::mem::replace(&mut f.1, pos);
                if g.fingers.len() == 1 && !g.pinched {
                    pan += pos - prev;
                    g.travel = g.travel.max((pos - g.start).length());
                } else if g.fingers.len() >= 2 && before > 1.0 {
                    zoom *= spread(&g.fingers) / before;
                    if let Some((from, to)) = middle.zip(g.middle()) {
                        pan += to - from;
                    }
                }
            }
            egui::TouchPhase::End | egui::TouchPhase::Cancel => {
                let Some(g) = app.canvas.touch.as_mut() else { continue };
                g.fingers.retain(|f| f.0 != id);
                if g.fingers.is_empty() {
                    g.ended = true;
                    g.end = pos;
                    g.pinched |= phase == egui::TouchPhase::Cancel;
                }
            }
        }
    }
    (pan, if zoom.is_finite() && zoom > 0.0 { zoom } else { 1.0 })
}

fn edge_scroll(p: f32, lo: f32, hi: f32, dt: f32) -> f32 {
    if !(p.is_finite() && lo.is_finite() && hi.is_finite() && dt.is_finite()) || hi <= lo {
        return 0.0;
    }
    let dt = dt.clamp(0.0, EDGE_MAX_DT);
    let speed = |into: f32| egui::emath::lerp(EDGE_SPEED_MIN..=EDGE_SPEED_MAX, (into / EDGE_MARGIN).clamp(0.0, 1.0));
    if p < lo + EDGE_MARGIN {
        speed(lo + EDGE_MARGIN - p) * dt
    } else if p > hi - EDGE_MARGIN {
        -speed(p - (hi - EDGE_MARGIN)) * dt
    } else {
        0.0
    }
}

/// The scroll offset after `delta` (the wheel's convention) reaches `before`: clamped to the
/// scrollable range, so a document shorter than the viewport never moves.
fn clamped_scroll(before: egui::Vec2, delta: egui::Vec2, max: egui::Vec2) -> egui::Vec2 {
    (before - delta).clamp(egui::Vec2::ZERO, max)
}

fn mouse(app: &mut WordApp, ui: &Ui, resp: &egui::Response, rects: &[Rect], layout: &DocLayout, scale: f32) {
    // A pen or the eraser (Draw tab) owns the pointer.
    if crate::ink::pointer(app, ui, resp, rects, layout, scale) {
        return;
    }
    // The grip and the options button of the equation's frame take their own presses.
    if let Some(parts) = app.canvas.equation_parts {
        let at = app.canvas.touch.as_ref().map(|g| g.end).or_else(|| {
            // Press and release in one frame leave no origin.
            ui.input(|i| i.pointer.press_origin().or_else(|| if i.pointer.primary_pressed() { i.pointer.interact_pos() } else { None }))
        });
        if at.is_some_and(|p| parts.iter().any(|r| r.contains(p))) && !app.canvas.dragging {
            return;
        }
    }
    // A finger drags the pages rather than selecting; a tap places the caret where it lifted.
    if let Some(g) = &app.canvas.touch {
        if g.ended
            && !g.pinched
            && g.travel <= TAP_SLOP
            && let Some((page, x, y)) = page_at(rects, layout, scale, g.end)
            && let Some(pos) = layout.hit_drawn(page, x, y, app.session.sel.focus.story)
        {
            let _ = app.run("caret.set", json!({"pos": pos}));
            app.session.page_hint = page;
            app.canvas.want_focus = true;
        }
        app.canvas.dragging = false;
        return;
    }
    let pointer = resp.interact_pointer_pos().or_else(|| resp.hover_pos());
    // An object drag follows the pointer anywhere until it's released.
    let object_pointer = pointer.or_else(|| app.canvas.obj_drag.as_ref().and_then(|_| ui.input(|i| i.pointer.latest_pos())));
    if let Some(at) = object_pointer
        && crate::objects::pointer(app, ui, resp, rects, layout, scale, at)
    {
        return;
    }
    // A press on a table border (or the table's resize handle) drags it instead of the caret.
    if crate::table_resize::pointer(app, ui, resp, rects, layout, scale) {
        return;
    }
    if crate::table_mouse::pointer(app, ui, resp, rects, layout, scale) {
        return;
    }
    let Some(p) = pointer else { return };
    // While drag-selecting, the pointer may sit past the viewport's edge (or the window's):
    // hit-test where it would be inside the view, so as the edge auto-scroll moves the content the
    // selection keeps growing under a stationary pointer (#688).
    let p = if app.canvas.dragging
        && ui.input(|i| i.pointer.primary_down())
        && let Some(vp) = app.canvas.viewport
    {
        vp.clamp(p)
    } else {
        p
    };
    let Some((page, x, y)) = page_at(rects, layout, scale, p) else { return };
    let mods = ui.input(|i| i.modifiers);
    let story = app.session.sel.focus.story;
    // Inside an equation, clicks place the caret in it (and double-clicks don't select words).
    if (resp.double_clicked() || resp.triple_clicked()) && layout.equation_hit(page, x, y, story).is_some() {
        return;
    }
    // Outline view: a paragraph's symbol selects it with what is under it; a double-click
    // expands or collapses the heading.
    if app.session.view.mode == doc4me_layout::ViewMode::Outline
        && let Some(block) = layout.outline_symbol_at(page, x, y)
    {
        if resp.double_clicked() {
            let _ = app.run("outline.toggle", json!({ "block": block }));
        } else if ui.input(|i| i.pointer.primary_pressed()) && resp.contains_pointer() {
            let _ = app.run("outline.selectSubtree", json!({ "block": block }));
            app.session.page_hint = page;
        }
        return;
    }
    // The press already selected the word or paragraph (and a drag may have grown it).
    let released_clicks = if resp.triple_clicked() {
        3
    } else if resp.double_clicked() {
        2
    } else {
        0
    };
    if released_clicks > 0 && app.canvas.unit_drag.as_ref().is_some_and(|d| d.clicks == released_clicks) {
        app.canvas.unit_drag = None;
        app.canvas.dragging = false;
        finish_selection(app);
        return;
    }
    // Double-click in the header/footer area edits it; double-click in the body leaves it. Print
    // Layout only: the other views show no margins.
    let print = app.session.view.mode == doc4me_layout::ViewMode::Print && !app.session.view.read_mode;
    let hf_zone = if print { layout.header_footer_zone(page, x, y) } else { None };
    if resp.double_clicked() || resp.triple_clicked() {
        // Its first press already went into the header or footer and placed the caret.
        if app.canvas.hf_press_switched {
            app.canvas.dragging = false;
            return;
        }
        // Whatever this click completes, the press it came with is over.
        app.canvas.column_drag = None;
    }
    if resp.double_clicked() {
        if let Some((_, header)) = hf_zone
            && enters_header_footer(app, story, hf_zone)
        {
            app.canvas.dragging = false;
            let id = if header { "insert.editHeader" } else { "insert.editFooter" };
            if app.run(id, json!({ "page": page })).is_ok()
                && let Some(pos) = app.session.layout().hit_drawn(page, x, y, app.session.sel.focus.story)
            {
                app.session.set_selection(doc4me_engine::Selection::caret(pos));
                app.session.page_hint = page;
            }
            return;
        }
        if double_click_leaves(app, story) && hf_zone.is_none() {
            app.canvas.dragging = false;
            let _ = app.run("insert.closeHeader", json!({}));
            if let Some(pos) = layout.hit_drawn(page, x, y, StoryRef::Body) {
                app.session.set_selection(doc4me_engine::Selection::caret(pos));
            }
            return;
        }
        // Double-click a field showing its code: edit the code.
        if let Some(pos) = layout.hit_drawn(page, x, y, story)
            && let Some(field) = field_showing_code(app, &pos)
        {
            app.canvas.dragging = false;
            app.session.set_selection(doc4me_engine::Selection::caret(field));
            let _ = app.run("fields.setCode", json!({}));
            return;
        }
        let _ = app.run("select.word", json!({}));
        app.canvas.dragging = false;
        finish_selection(app);
        return;
    }
    if resp.triple_clicked() {
        let _ = app.run("select.paragraph", json!({"cell": true}));
        app.canvas.dragging = false;
        finish_selection(app);
        return;
    }
    let pressed = ui.input(|i| i.pointer.primary_pressed()) && resp.contains_pointer();
    if pressed {
        app.canvas.press_on_grey = !rects.iter().any(|r| r.contains(ui.input(|i| i.pointer.press_origin()).unwrap_or(p)));
        let now = ui.input(|i| i.time);
        let (delay, dist) = ui.ctx().options(|o| (o.input_options.max_double_click_delay, o.input_options.max_click_dist));
        let clicks = press_count(app.canvas.last_press, now, p, delay, dist);
        app.canvas.last_press = Some((now, p, clicks));
        app.canvas.unit_drag = None;
        app.canvas.highlight_press = false;
        app.canvas.number_sel = None;
        if clicks <= 1 {
            app.canvas.hf_press_switched = false;
        }
        // A double-click that enters or leaves a header/footer is handled on release.
        // Beside the page Ctrl/⌘ has no sentence or link to act on.
        if app.canvas.press_on_grey && mods.command {
            return;
        }
        let hf_switch =
            enters_header_footer(app, story, hf_zone) || app.canvas.hf_press_switched || (double_click_leaves(app, story) && hf_zone.is_none());
        let story = pointer_story(app, layout, page, x, y, story);
        // While editing a header or footer, a press in another one (the footer, or another page's
        // own) edits that one with the caret at the press: the caret put back in the first one
        // would take the view away from what was clicked.
        if !mods.shift
            && matches!(part_kind(app, story), Some(PartKind::Header | PartKind::Footer))
            && let Some((_, header)) = hf_zone
            && enters_header_footer(app, story, hf_zone)
        {
            app.canvas.column_drag = None;
            app.canvas.hf_press_switched = true;
            let id = if header { "insert.editHeader" } else { "insert.editFooter" };
            if app.run(id, json!({ "page": page })).is_ok() {
                let to = app.session.sel.focus.story;
                if let Some(pos) = app.session.layout().hit_drawn(page, x, y, to) {
                    app.session.set_selection(doc4me_engine::Selection::caret(pos));
                }
                app.session.page_hint = page;
            }
            return;
        }
        // A press in the header or footer area from the body leaves the caret where it is, as in
        // Word: at the nearest body text it scrolled the view there, away from the footer the
        // double-click was aiming at.
        if hf_switch && !mods.shift && hf_zone.is_some() && story == StoryRef::Body && app.session.sel.focus.story == StoryRef::Body {
            app.canvas.column_drag = None;
            return;
        }
        if !mods.shift
            && clicks == 1
            && let Some((label_story, path)) = layout.label_at(page, x, y)
        {
            crate::number_select::select(app, label_story, path);
            app.session.page_hint = page;
            app.canvas.want_focus = true;
            return;
        }
        if !mods.shift
            && let Some((at, inner)) = layout.equation_hit(page, x, y, story)
        {
            app.session.set_selection(doc4me_engine::Selection::caret(at));
            let _ = app.run("equation.edit", json!({"pos": serde_json::to_value(&inner).unwrap_or_default()}));
            app.session.page_hint = page;
            return;
        }
        if app.session.math.is_some() {
            let _ = app.run("equation.exit", json!({}));
        }
        // The selection bar (the margin beside body text): a click selects the line, a double-click
        // the paragraph, a triple-click or Ctrl/⌘+click the document; Shift+click extends by lines;
        // dragging grows the selection by what was clicked.
        if !mods.alt
            && story == StoryRef::Body
            && let Some(line) = layout.selection_bar_at(page, x, y)
        {
            press_selection_bar(app, line, page, clicks, mods);
            return;
        }
        let Some(pos) = layout.hit_drawn(page, x, y, story) else { return };
        // Ctrl/⌘+click follows a hyperlink.
        if mods.command
            && let Some((link, _)) = link_under(app, layout, page, x, y, &pos)
        {
            follow_link(app, &link);
            return;
        }
        // A press inside selected text starts a move; the platform's copy modifier keeps the
        // selection in place. A press that never crosses the drag threshold is an ordinary click.
        let copy_key = drop_copies(ui);
        if clicks == 1
            && !app.canvas.press_on_grey
            && app.canvas.highlighter.is_none()
            && app.session.painter.is_none()
            && !mods.shift
            && (!mods.alt || copy_key)
            && (!mods.command || copy_key)
            && !app.session.sel.is_collapsed()
            && app.session.selected_table_cells().is_none()
            && app.session.column_segments().is_none()
            && pos.story == app.session.sel.focus.story
            && {
                let (a, b) = app.session.sel.ordered();
                a <= pos && pos <= b
            }
        {
            let ghost = drag_ghost(&app.session.selected_text());
            app.canvas.text_drag = Some(TextDrag { from: p, at: (page, x, y), drop: None, ghost });
            app.canvas.dragging = true;
            app.session.page_hint = page;
            return;
        }
        let pj = serde_json::to_value(&pos).unwrap_or_default();
        // Alt+drag selects a column (block) of text.
        if mods.alt && !mods.shift && !mods.command {
            let _ = app.run("caret.set", json!({"pos": pj}));
            app.session.page_hint = page;
            app.canvas.column_drag = Some(((page, x, y), (page, x, y)));
            app.canvas.dragging = true;
            return;
        }
        app.canvas.column_drag = None;
        let story_before = app.session.sel.focus.story;
        let set = app.run("caret.set", json!({"pos": pj, "extend": mods.shift}));
        app.canvas.highlight_press = set.is_ok();
        // Going into a text box shows Shape Format; clicks inside it then keep the tab the user chose.
        if !mods.shift
            && !mods.command
            && app.session.sel.focus.story != story_before
            && in_text_box(app)
            && crate::ribbon::has_shape_selected(&app.session)
        {
            app.ui.tab = "Shape Format".into();
        }
        // Double-click selects a word, triple-click a paragraph, Ctrl/⌘+click a sentence; holding
        // the button and dragging then extends by whole units (Word, #549).
        let unit = match clicks {
            _ if mods.shift => None,
            3 if !hf_switch => Some("paragraph"),
            2 if !hf_switch => Some("word"),
            1 if mods.command => Some("sentence"),
            _ => None,
        };
        if let Some(unit) = unit {
            let _ = app.run(&format!("select.{unit}"), json!({}));
            let (start, end) = app.session.sel.ordered();
            app.canvas.unit_drag = Some(UnitDrag { unit, from_bar: false, clicks, start, end, last: pos });
        }
        app.session.page_hint = page;
        app.canvas.dragging = true;
        // Format painter applies on mouse up.
    } else if app.canvas.dragging
        && ui.input(|i| i.pointer.primary_down())
        && let Some(d) = app.canvas.text_drag.as_mut()
    {
        let reach = ui.ctx().options(|o| o.input_options.max_click_dist);
        if d.drop.is_some() || (p - d.from).length() > reach {
            d.drop = Some((page, x, y));
        }
        let moving = d.drop.is_some();
        let copy = drop_copies(ui);
        ui.ctx().set_cursor_icon(if !moving {
            egui::CursorIcon::Default
        } else if copy {
            egui::CursorIcon::Copy
        } else {
            egui::CursorIcon::Grabbing
        });
    } else if app.canvas.dragging
        && !ui.input(|i| i.pointer.primary_down())
        && let Some(d) = app.canvas.text_drag.take()
    {
        app.canvas.dragging = false;
        match d.drop {
            Some((page, x, y)) => {
                let params = json!({"page": page, "x": x, "y": y, "copy": drop_copies(ui)});
                if app.run("edit.dropText", params).is_ok() {
                    app.session.page_hint = page;
                }
            }
            None => {
                let (page, x, y) = d.at;
                if let Some(pos) = layout.hit_drawn(page, x, y, story) {
                    let _ = app.run("caret.set", json!({"pos": pos}));
                }
            }
        }
    } else if app.canvas.dragging
        && ui.input(|i| i.pointer.primary_down())
        && let Some((from, last)) = app.canvas.column_drag
    {
        if last != (page, x, y) {
            app.canvas.column_drag = Some((from, (page, x, y)));
            let story = app.session.sel.focus.story;
            let _ = app.run(
                "select.column",
                json!({"from": {"page": from.0, "x": from.1, "y": from.2}, "to": {"page": page, "x": x, "y": y}, "story": story}),
            );
        }
    } else if app.canvas.dragging
        && ui.input(|i| i.pointer.primary_down())
        && let Some(d) = app.canvas.unit_drag.as_mut()
    {
        // Lines grow line by line wherever the pointer is across; the whole document can't grow.
        let target = match d.unit {
            "line" => layout.body_line_at(page, y),
            "document" => None,
            _ => layout.hit_drawn(page, x, y, story),
        };
        if let Some(pos) = target
            && pos != d.last
        {
            d.last = pos.clone();
            let params = json!({"unit": d.unit, "start": d.start, "end": d.end, "pos": pos});
            let _ = app.run("select.dragUnit", params);
            app.session.page_hint = page;
            app.canvas.caret_visible_since = crate::now_ms();
        }
    } else if app.canvas.dragging && ui.input(|i| i.pointer.primary_down()) {
        if let Some(pos) = layout.hit_drawn(page, x, y, story)
            && pos != app.session.sel_ends().focus
        {
            // Through the command, so from one table cell into another the drag takes whole cells
            // (Word); straight to the session, as the app's `run` would scroll on every frame.
            let _ = app.session.run("caret.set", &json!({"pos": pos, "extend": true}));
            app.session.page_hint = page;
            app.canvas.caret_visible_since = crate::now_ms();
        }
        // The pointer was clamped into the viewport above, so when the edge auto-scroll moves the
        // content under it, this hit-test keeps the selection growing (#688).
    } else if app.canvas.dragging && !ui.input(|i| i.pointer.primary_down()) {
        // Also one frame late, when the press and the release came in the same frame.
        app.canvas.dragging = false;
        app.canvas.column_drag = None;
        app.canvas.unit_drag = None;
        finish_selection(app);
    }
    // A press is done with the pointer, and a tip would lie over the shortcut menu.
    let tips =
        resp.hovered() && !app.canvas.dragging && !app.canvas.context_menu_open && !ui.input(|i| i.pointer.any_pressed() || i.pointer.any_down());
    // What is under the pointer may be in another story than the caret: a footnote, a header.
    let under = pointer_story(app, layout, page, x, y, story);
    let hovered = if tips && !resp.secondary_clicked() { layout.hit_drawn(page, x, y, under) } else { None };
    let link = if hovered.is_some() { link_at(app, layout, rects, scale, p, true) } else { None };
    // Hover a tracked change: what it is, who made it and when. A link's tip comes before it.
    if link.is_none()
        && let Some(tip) = hovered.as_ref().and_then(|pos| crate::revision_tip::under(app, layout, page, x, y, pos))
    {
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("revision_tip"), egui::PopupAnchor::Pointer).show(|ui| {
            ui.label(tip);
        });
    }
    // Hover a link, on text or on a picture, shape or text box: show its target.
    if let Some((link, tip)) = link {
        // The link's own ScreenTip stands in for its address, as in Word.
        // A bookmark Doc4Me or Word made for itself (`_Toc123`, `_Ref42`) has no name to show.
        let link = tip.unwrap_or(if link.starts_with("#_") { tl!("This document").to_string() } else { link });
        let key = if cfg!(target_os = "macos") { "⌘" } else { "Ctrl" };
        let tip = format!("{link}\n{}", crate::i18n::fmt(tl!("{key}+Click to follow link"), &[("key", key)]));
        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), egui::Id::unique("link_tip"), egui::PopupAnchor::Pointer).show(|ui| {
            ui.label(tip);
        });
    }
}

/// A press in the selection bar beside the line that starts at `line`.
fn press_selection_bar(app: &mut WordApp, line: Pos, page: usize, clicks: u8, mods: egui::Modifiers) {
    app.canvas.column_drag = None;
    app.session.page_hint = page;
    let (unit, start, end) = if mods.shift {
        let anchor = app.session.sel.anchor.clone();
        app.canvas.highlight_press = app.run("select.dragUnit", json!({"unit": "line", "start": anchor, "end": anchor, "pos": line})).is_ok();
        ("line", anchor.clone(), anchor)
    } else {
        let unit = match clicks {
            _ if mods.command => "document",
            3.. => "document",
            2 => "paragraph",
            _ => "line",
        };
        let set = app.run("caret.set", json!({ "pos": line }));
        app.canvas.highlight_press = set.is_ok();
        let (id, params) = match unit {
            "document" => ("select.all", json!({"whole": true})),
            "paragraph" => ("select.paragraph", json!({})),
            _ => ("select.line", json!({})),
        };
        let _ = app.run(id, params);
        let (start, end) = app.session.sel.ordered();
        (unit, start, end)
    };
    app.canvas.unit_drag = Some(UnitDrag { unit, from_bar: true, clicks, start, end, last: line });
    app.canvas.dragging = true;
}

/// Whether the pointer at `p` shows the selection bar's arrow: over the bar, or while a drag that
/// began there goes on. A drag of selected text keeps its own pointer.
fn over_selection_bar(app: &WordApp, layout: &DocLayout, rects: &[Rect], scale: f32, p: Pos2, alt: bool) -> bool {
    if app.canvas.dragging {
        return app.canvas.unit_drag.as_ref().is_some_and(|d| d.from_bar);
    }
    !alt && app.session.sel.focus.story == StoryRef::Body
        && page_at(rects, layout, scale, p).is_some_and(|(page, x, y)| layout.selection_bar_at(page, x, y).is_some())
}

/// Highlighter mode's pointer: the highlight icon with its nib at `p`, in the mode's colour.
fn paint_highlighter_pen(ui: &Ui, p: Pos2, color: &str) {
    let ink = doc4me_engine::cmd::format::highlight_color(color).and_then(|h| h.rgb());
    let (dark, light) = (Color32::from_gray(40), Color32::WHITE);
    let accent = ink.map_or(light, |c| Color32::from_rgb(c.0, c.1, c.2));
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("highlighter_pen")));
    let r = Rect::from_min_size(p - vec2(4.0, 18.0), vec2(24.0, 24.0));
    painter.circle_filled(r.center(), 13.0, light.gamma_multiply(0.75));
    crate::icons::paint(&painter, r, "highlight", dark, accent);
}

/// The pointer finished selecting text: an armed Format Painter formats it, else highlighter mode
/// highlights it. A click that made no selection of its own (one in the header band beside an
/// earlier selection) highlights nothing.
fn finish_selection(app: &mut WordApp) {
    let selected = std::mem::take(&mut app.canvas.highlight_press);
    // A plain click with the Format Painter armed formats the word clicked, as in Word.
    if app.session.sel.is_collapsed() && !(selected && app.session.painter.is_some()) {
        return;
    }
    if app.session.painter.is_some() {
        let _ = app.run("edit.pasteFormat", json!({}));
    } else if selected {
        apply_highlighter(app);
    }
}

/// Highlights the selection in highlighter mode. Where highlighting is refused the mode goes off
/// and says why, so the pen doesn't go on doing nothing.
fn apply_highlighter(app: &mut WordApp) {
    let Some(color) = app.canvas.highlighter.clone() else { return };
    if let Err(e) = app.run("format.highlight", json!({ "color": color })) {
        app.canvas.highlighter = None;
        app.status(crate::i18n::fmt(tl!("Highlighter off: {error}"), &[("error", &crate::i18n::reason(&e))]));
    }
}

/// Whether a text drag copies instead of moving: Option on macOS, Ctrl elsewhere.
fn drop_copies(ui: &Ui) -> bool {
    let m = ui.input(|i| i.modifiers);
    if ui.ctx().os() == egui::os::OperatingSystem::Mac { m.alt } else { m.ctrl }
}

/// Keep the dragged-text preview small enough to follow the pointer without covering the page.
fn drag_ghost(text: &str) -> String {
    const LINES: usize = 3;
    const CHARS: usize = 40;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let mut out: Vec<String> = Vec::new();
    for l in lines.by_ref().take(LINES) {
        let mut line: String = l.chars().take(CHARS).collect();
        if l.chars().nth(CHARS).is_some() {
            line.push('…');
        }
        out.push(line);
    }
    if lines.next().is_some()
        && let Some(last) = out.last_mut()
        && !last.ends_with('…')
    {
        last.push('…');
    }
    out.join("\n")
}

/// While selected text is dragged, show its prospective caret and a faint preview by the pointer.
fn paint_text_drop(app: &WordApp, painter: &egui::Painter, t: &Tokens, layout: &DocLayout, rects: &[Rect], scale: f32) {
    let Some(d) = app.canvas.text_drag.as_ref() else { return };
    let Some((page, x, y)) = d.drop else { return };
    if !d.ghost.is_empty()
        && let Some(at) = painter.ctx().pointer_latest_pos()
    {
        let ink = Color32::from_gray(30).gamma_multiply(0.5);
        let g = painter.layout_no_wrap(d.ghost.clone(), egui::FontId::proportional(13.0), ink);
        let at = at + vec2(14.0, 18.0);
        let back = Rect::from_min_size(at, g.size()).expand(3.0);
        painter.rect_filled(back, 2.0, Color32::WHITE.gamma_multiply(0.45));
        painter.rect_stroke(back, 2.0, Stroke::new(1.0, t.accent.gamma_multiply(0.35)), egui::StrokeKind::Inside);
        painter.galley(at, g, ink);
    }
    let story = app.session.sel.focus.story;
    let Some(pos) = layout.hit_drawn(page, x, y, story) else { return };
    let Some(c) = layout.caret_on(&pos, page) else { return };
    let (Some(page_rect), Some(page_data)) = (rects.get(c.page), layout.pages.get(c.page)) else { return };
    let page_scale = page_screen_scale(*page_rect, page_data, scale);
    let top = to_screen(pos2(0.0, 0.0), *page_rect, page_scale, c.x, c.top);
    let bottom = to_screen(pos2(0.0, 0.0), *page_rect, page_scale, c.x, c.top + c.height);
    painter.line_segment([top, bottom], Stroke::new(2.0, t.accent));
}

/// Horizontal and vertical rulers for the caret's page and paragraph.
fn rulers(app: &mut WordApp, ui: &mut Ui, h: Option<Rect>, v: Option<Rect>, rects: &[Rect], layout: &DocLayout, scale: f32) {
    let t = Tokens::get(ui.ctx());
    for bar in h.iter().chain(&v) {
        ui.painter().rect_filled(*bar, 0.0, t.canvas);
    }
    if let (Some(h), Some(v)) = (h, v) {
        let corner = Rect::from_min_max(pos2(v.min.x, h.min.y), pos2(v.max.x, h.max.y));
        ui.painter().rect_filled(corner, 0.0, t.canvas);
        crate::ruler_tabs::selector(app, ui, corner);
    }
    let caret_page = app.session.page_hint.min(layout.pages.len().saturating_sub(1));
    let pi = ruler_page(rects, caret_page, app.canvas.canvas_rect);
    let (Some(page), Some(pr)) = (layout.pages.get(pi), rects.get(pi)) else { return };
    let on_caret_page = pi == caret_page;
    // `layout.margins` edits the caret's section: on a page of another one the margins are only shown.
    let own_section = layout.pages.get(caret_page).is_some_and(|p| p.section == page.section);
    let scale = page_screen_scale(*pr, page, scale);
    let sect = app.session.doc.sections().get(page.section).map(|(_, s)| (*s).clone()).unwrap_or_default();
    // Graduations in the File › Options unit.
    let (unit, div, step) = ruler_scale(app.session.units());
    // What a drag snaps to.
    let grid = crate::ruler_indents::drag_step(ui, unit, div);
    if let Some(h) = h {
        // Horizontal.
        let hp = ui.painter_at(h);
        let x0 = pr.min.x;
        let bar = Rect::from_min_max(pos2(x0, h.min.y + 4.0), pos2(x0 + page.w * scale, h.max.y - 3.0));
        hp.rect_filled(bar, 0.0, t.ruler_margin);
        let text = Rect::from_min_max(pos2(x0 + page.body.x * scale, bar.min.y), pos2(x0 + page.body.right() * scale, bar.max.y));
        hp.rect_filled(text, 0.0, t.ruler);
        page_setup_on_double_click(app, ui, bar.intersect(h), "ruler_h_page_setup");
        // As the page draws it: a list level's indents are in the layout's formatting, not in the styles'.
        let focus = app.session.sel.focus.clone();
        let rp = on_caret_page
            .then(|| {
                layout
                    .para_props_at(&focus, pi)
                    .cloned()
                    .or_else(|| app.session.doc.para_at(&focus).map(|para| app.session.doc.styles.resolve_para(&para.props)))
            })
            .flatten();
        // The caret paragraph's reading direction anchors the whole scale (#692): for a right-to-left
        // paragraph it runs from the page's right edge and the numbers increase right-to-left, so the
        // ruler matches the indent and tab markers, which sit at the paragraph's start edge.
        let rtl = rp.as_ref().map_or(sect.rtl && !on_caret_page, |rp| rp.bidi);
        let origin = if rtl { page.w - page.body.right() } else { page.body.x };
        // A distance along the reading direction (points from the page's start edge) and back.
        let sx = |d: f32| ruler_x(d, x0, scale, page.w, rtl);
        let s_at = |x: f32| ruler_d(x, x0, scale, page.w, rtl);
        for (d, mark) in ruler_marks(origin, page.w, (unit, div, step), scale) {
            let x = sx(d);
            match mark {
                RulerMark::Label(n) => {
                    hp.text(pos2(x, bar.center().y), egui::Align2::CENTER_CENTER, n.abs().to_string(), regular(9.5), t.ruler_tick);
                }
                RulerMark::Tick(len) => {
                    hp.line_segment([pos2(x, bar.center().y - len / 2.0), pos2(x, bar.center().y + len / 2.0)], Stroke::new(1.0, t.ruler_tick));
                }
            }
        }
        // Margins: the edges of the white text area drag the section's margins. Registered before
        // the indent markers, so a marker sitting on an edge keeps the pointer where they overlap.
        let (le, re) = (x0 + page.body.x * scale, x0 + page.body.right() * scale);
        for (edge, zone) in [
            (MarginEdge::Left, Rect::from_min_max(pos2(le - 10.0, bar.min.y), pos2(le + 3.0, bar.max.y))),
            (MarginEdge::Right, Rect::from_min_max(pos2(re - 3.0, bar.min.y), pos2(re + 10.0, bar.max.y))),
        ] {
            if own_section {
                margin_handle(app, ui, edge, zone, |p| (p.x - x0) / scale, &sect, grid);
            }
        }
        // The spaces between the section's columns; the indent markers go over them.
        let columns = if on_caret_page { crate::column_ruler::show(app, ui, layout, pi, bar, x0, scale) } else { None };
        // The caret line's column: of the text, its table cell or its text box.
        let (col_x, w) =
            layout.para_column_at(&focus, pi).or_else(|| crate::table_ruler::text_area(app, layout, pi)).unwrap_or((page.body.x, page.body.w));
        let start = if rtl { page.w - (col_x + w) } else { col_x };
        if let Some(rp) = rp {
            // Indents and tabs are measured from the paragraph's start edge: the right margin of a
            // right-to-left paragraph, where the start-indent markers sit.
            let px = |s: f32| sx(start + s);
            let dist_at = |x: f32| s_at(x) - start;
            let tab_ruler = crate::ruler_tabs::Ruler { bar, text, width: w, step: unit / div as f32 / 2.0, rtl, x_of: &px, dist_at: &dist_at };
            crate::ruler_tabs::stops(app, ui, &hp, &tab_ruler, &rp.tabs);
            // Over the ruler's own surface, where a press sets a tab stop.
            if let Some(columns) = &columns {
                crate::column_ruler::grips(app, ui, columns, bar, x0, scale, grid);
            }
            // Table column borders, registered before the paragraph indent grips.
            crate::table_ruler::columns(app, ui, layout, pi, bar, x0, scale);
            // The indent markers, over all of those.
            let indents = crate::ruler_indents::Indents::of(&rp, page.number, app.session.doc.settings.odf.is_some());
            crate::ruler_indents::markers(app, ui, &hp, &tab_ruler, &indents, (start, page.w - start - w), grid);
        }
    }
    let Some(v) = v else { return };
    // Vertical.
    let vp = ui.painter_at(v);
    let y0 = pr.min.y;
    let vbar = Rect::from_min_max(pos2(v.min.x + 4.0, y0), pos2(v.max.x - 3.0, y0 + page.h.min(20_000.0) * scale));
    vp.rect_filled(vbar, 0.0, t.ruler_margin);
    let (te, be) = (y0 + page.body.y * scale, y0 + page.body.bottom() * scale);
    vp.rect_filled(Rect::from_min_max(pos2(vbar.min.x, te), pos2(vbar.max.x, be)), 0.0, t.ruler);
    page_setup_on_double_click(app, ui, vbar.intersect(v), "ruler_v_page_setup");
    for (edge, ey) in [(MarginEdge::Top, te), (MarginEdge::Bottom, be)] {
        let zone = Rect::from_min_max(pos2(vbar.min.x, ey - 4.0), pos2(vbar.max.x, ey + 4.0));
        if own_section {
            margin_handle(app, ui, edge, zone, |p| (p.y - y0) / scale, &sect, grid);
        }
    }
    let origin = page.body.y;
    let mut k = -((origin / unit).ceil() as i32) * div;
    loop {
        let ypt = origin + k as f32 * unit / div as f32;
        if ypt > page.h.min(20_000.0) {
            break;
        }
        if ypt >= 0.0 && k % div == 0 && k != 0 {
            vp.text(
                pos2(vbar.center().x, y0 + ypt * scale),
                egui::Align2::CENTER_CENTER,
                (k / div * step).abs().to_string(),
                regular(9.5),
                t.ruler_tick,
            );
        } else if ypt >= 0.0 && k % (div / 2) == 0 {
            let sy = y0 + ypt * scale;
            vp.line_segment([pos2(vbar.center().x - 2.5, sy), pos2(vbar.center().x + 2.5, sy)], Stroke::new(1.0, t.ruler_tick));
        }
        k += 1;
        if k > 2000 {
            break;
        }
    }
    if on_caret_page {
        crate::table_ruler::rows(app, ui, layout, pi, vbar, y0, scale);
    }
}

/// One mark drawn along a horizontal ruler.
#[derive(Clone, Copy, Debug, PartialEq)]
enum RulerMark {
    /// A whole-inch number, `n` inches from the start margin.
    Label(i32),
    /// A tick line, `len` screen points long.
    Tick(f32),
}

/// The page the rulers show: the caret's, or while that is scrolled out of `view` the page most of
/// is in it, so the rulers still line up with what is on the screen.
fn ruler_page(rects: &[Rect], caret_page: usize, view: Option<Rect>) -> usize {
    let Some(view) = view else { return caret_page };
    let area = |r: &Rect| {
        let r = r.intersect(view);
        if r.is_positive() { r.width() * r.height() } else { 0.0 }
    };
    if rects.get(caret_page).is_some_and(|r| area(r) > 0.0) {
        return caret_page;
    }
    let most = rects.iter().enumerate().map(|(i, r)| (i, area(r))).filter(|(_, a)| *a > 0.0).max_by(|a, b| a.1.total_cmp(&b.1));
    most.map_or(caret_page, |(i, _)| i)
}

/// Double-click a ruler to open Page Setup.
fn page_setup_on_double_click(app: &mut WordApp, ui: &Ui, area: Rect, id: &str) {
    if !area.is_positive() {
        return;
    }
    let ruler = ui.interact(area, ui.scope_id().with(id), Sense::click());
    crate::widgets::name_field(&ruler, tl!("Ruler"));
    if ruler.double_clicked() {
        let _ = app.run("ui.dialog", json!({"name": "pageSetup"}));
    }
}

/// The marks of a horizontal ruler with their distance from the page's start edge (points along
/// the reading direction): ticks every 1/8 inch past `origin` (the start margin, so the margin is
/// numbered backwards to the page edge) out to `width`, their labels counting whole inches from
/// the start margin. Sub-half-inch ticks drop out when they'd sit closer than ~4 screen points.
fn ruler_marks(origin: f32, width: f32, (unit, div, step): (f32, i32, i32), scale: f32) -> Vec<(f32, RulerMark)> {
    let div = div.max(2);
    let mut marks = Vec::new();
    let mut k = -((origin / unit).ceil() as i32) * div;
    loop {
        let d = origin + k as f32 * unit / div as f32;
        if d > width {
            break;
        }
        if d >= 0.0 {
            let mark = if k % div == 0 {
                (k != 0).then_some(RulerMark::Label(k / div * step))
            } else if scale * unit / div as f32 > 4.0 || k % 2 == 0 {
                Some(RulerMark::Tick(if k % (div / 2) == 0 {
                    5.0
                } else if div >= 8 && k % (div / 4) == 0 {
                    3.0
                } else {
                    1.5
                }))
            } else {
                None
            };
            if let Some(mark) = mark {
                marks.push((d, mark));
            }
        }
        k += 1;
        if k > 400 {
            break;
        }
    }
    marks
}

/// Screen x of a point `d` points from the page's start edge, on a page whose left edge sits at
/// `x0` drawn at `scale`. A right-to-left paragraph reads from the right, so its scale mirrors.
fn ruler_x(d: f32, x0: f32, scale: f32, page_w: f32, rtl: bool) -> f32 {
    if rtl { x0 + (page_w - d) * scale } else { x0 + d * scale }
}

/// The inverse of [`ruler_x`]: the distance from the page's start edge under screen `x`.
fn ruler_d(x: f32, x0: f32, scale: f32, page_w: f32, rtl: bool) -> f32 {
    if rtl { page_w - (x - x0) / scale } else { (x - x0) / scale }
}

/// A ruler's graduation for a unit: points per numbered step, divisions per step, and how much
/// each step counts (millimetre rulers number every centimetre as 10, 20…).
fn ruler_scale(u: doc4me_geom::Unit) -> (f32, i32, i32) {
    use doc4me_geom::Unit;
    match u {
        Unit::Centimeters => (doc4me_geom::PT_PER_CM, 4, 1),
        Unit::Millimeters => (doc4me_geom::PT_PER_CM, 4, 10),
        Unit::Points => (72.0, 8, 72),
        Unit::Picas => (72.0, 8, 6),
        Unit::Inches => (72.0, 8, 1),
    }
}

/// One edge of a page's text area on a ruler.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum MarginEdge {
    Left,
    Right,
    Top,
    Bottom,
}

impl MarginEdge {
    fn param(self) -> &'static str {
        match self {
            MarginEdge::Left => "left",
            MarginEdge::Right => "right",
            MarginEdge::Top => "top",
            MarginEdge::Bottom => "bottom",
        }
    }
    fn label(self) -> &'static str {
        match self {
            MarginEdge::Left => "Left Margin",
            MarginEdge::Right => "Right Margin",
            MarginEdge::Top => "Top Margin",
            MarginEdge::Bottom => "Bottom Margin",
        }
    }
}

/// The least text width (or height) a margin drag leaves: one inch, in points.
const MIN_TEXT: f32 = 72.0;

/// The margin (points) after dragging `edge` of the text area on a ruler to `at` points from the
/// page's left (or top) edge: snapped to `step` points, never negative, and leaving at least an
/// inch of text between it and the opposite margin.
pub(crate) fn dragged_margin(edge: MarginEdge, at: f32, s: &doc4me_doc::section::SectionProps, step: f32) -> f32 {
    let (raw, room, cur) = match edge {
        MarginEdge::Left => (at - s.gutter, s.page_w - s.margin_right - s.gutter - MIN_TEXT, s.margin_left),
        MarginEdge::Right => (s.page_w - at, s.page_w - s.margin_left - s.gutter - MIN_TEXT, s.margin_right),
        MarginEdge::Top => (at, s.page_h - s.margin_bottom - MIN_TEXT, s.margin_top),
        MarginEdge::Bottom => (s.page_h - at, s.page_h - s.margin_top - MIN_TEXT, s.margin_bottom),
    };
    if !raw.is_finite() || !room.is_finite() {
        return cur;
    }
    crate::ruler_indents::snap(raw, step).clamp(0.0, room.max(0.0))
}

/// A draggable margin edge on a ruler: `to_pt` turns the pointer into points from the page's
/// left (or top) edge. A whole drag is one undo step, through `layout.margins`.
fn margin_handle(
    app: &mut WordApp,
    ui: &Ui,
    edge: MarginEdge,
    zone: Rect,
    to_pt: impl Fn(Pos2) -> f32,
    sect: &doc4me_doc::section::SectionProps,
    step: f32,
) {
    let cursor =
        if matches!(edge, MarginEdge::Left | MarginEdge::Right) { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
    let r = ui.interact(zone, ui.scope_id().with(("ruler_margin", edge)), Sense::drag()).on_hover_cursor(cursor);
    crate::widgets::name_button(&r, tl!(edge.label()));
    let r = if r.dragged() { r } else { r.on_hover_text(tl!(edge.label())) };
    if let Some(pp) = crate::ruler_indents::live_drag(app, ui, &r) {
        let v = if app.session.doc.settings.gutter_at_top {
            // The gutter lies above the text, so it is no part of the sides, and the top edge is
            // the margin and the gutter together.
            let sides = doc4me_doc::section::SectionProps { gutter: 0.0, ..sect.clone() };
            dragged_margin(edge, to_pt(pp) - if edge == MarginEdge::Top { sect.gutter } else { 0.0 }, &sides, step)
        } else {
            dragged_margin(edge, to_pt(pp), sect, step)
        };
        let was = match edge {
            MarginEdge::Left => sect.margin_left,
            MarginEdge::Right => sect.margin_right,
            MarginEdge::Top => sect.margin_top,
            MarginEdge::Bottom => sect.margin_bottom,
        };
        if (v - was).abs() > 1e-3 {
            crate::ruler_indents::live_run(app, "layout.margins", json!({ edge.param(): v }));
        }
    }
}

/// Paint the selection with the Format Painter's formatting, when it is armed and something
/// selected (including an explicitly selected empty cell).
pub(crate) fn apply_format_painter(app: &mut WordApp) {
    if app.session.painter.is_some() && (!app.session.sel.is_collapsed() || app.session.selected_table_cells().is_some()) {
        let _ = app.run("edit.pasteFormat", json!({}));
    }
}

/// Convert a page position (points) to screen coordinates (for agents and tests).
pub fn page_to_screen(app: &mut WordApp, page: usize, x: f32, y: f32) -> Option<Pos2> {
    let r = app.canvas.page_rects.get(page)?;
    let layout = app.session.layout();
    let scale = layout.pages.get(page).map_or(app.canvas.scale, |page_data| page_screen_scale(*r, page_data, app.canvas.scale));
    Some(to_screen(pos2(0.0, 0.0), *r, scale, x, y))
}

/// Whether the caret is in a text box's story.
pub fn in_text_box(app: &WordApp) -> bool {
    part_kind(app, app.session.sel.focus.story) == Some(PartKind::TextBox)
}

fn part_kind(app: &WordApp, s: StoryRef) -> Option<PartKind> {
    match s {
        StoryRef::Part(id) => app.session.doc.parts.get(&id).map(|p| p.kind),
        StoryRef::Body => None,
    }
}

/// Whether a press in a page's header/footer area (`zone`, from `header_footer_zone`) goes into
/// another header/footer than `story`: from the body, the other one of the two, or with Different
/// First Page on, page 1's header while editing page 2's.
fn enters_header_footer(app: &WordApp, story: StoryRef, zone: Option<(Option<StoryRef>, bool)>) -> bool {
    zone.is_some_and(|(shown, header)| match part_kind(app, story) {
        _ if story == StoryRef::Body => true,
        Some(PartKind::Header) => !header || shown != Some(story),
        Some(PartKind::Footer) => header || shown != Some(story),
        _ => false,
    })
}

/// Whether a double-click outside the header/footer area leaves `story` (the caret's) for the
/// body, as from a header or footer. Not from the body, a text box, or a footnote or endnote:
/// notes are edited like the body, so a double-click in one selects the word.
fn double_click_leaves(app: &WordApp, story: StoryRef) -> bool {
    story != StoryRef::Body && !matches!(part_kind(app, story), Some(PartKind::TextBox | PartKind::Footnote | PartKind::Endnote))
}

/// The story a press at (x, y) edits while `story` holds the caret. A press in a footnote, an
/// endnote or a text box edits it; one outside a text box goes back to where the box is. While
/// editing a header or footer, only its own text boxes are in reach.
fn pointer_story(app: &WordApp, layout: &DocLayout, page: usize, x: f32, y: f32, story: StoryRef) -> StoryRef {
    let is_note = |s: StoryRef| matches!(part_kind(app, s), Some(PartKind::Footnote | PartKind::Endnote));
    let is_box = |s: StoryRef| part_kind(app, s) == Some(PartKind::TextBox);
    let host = if is_box(story) { text_box_host(app, layout).unwrap_or(StoryRef::Body) } else { story };
    let in_hf = matches!(part_kind(app, host), Some(PartKind::Header | PartKind::Footer));
    let hf_box = if in_hf { layout.header_footer_text_box_at(page, x, y).map(StoryRef::Part) } else { None };
    match (hf_box, layout.story_at(page, x, y)) {
        (Some(b), _) => b,
        (None, Some(s)) if is_note(s) => s,
        (None, Some(s)) if is_box(s) && !in_hf => s,
        (None, Some(StoryRef::Body)) if is_note(story) => StoryRef::Body,
        (None, None) if is_note(story) && above_note(layout, page, x, y, story) => StoryRef::Body,
        _ if is_box(story) => host,
        _ => story,
    }
}

/// Whether (x, y) on `page`, on no story's text, lies above the text of `note` there and beside or
/// below body text: that blank space is the body's, as the notes sit below it. Blank space beside
/// or between the note's own lines stays the note's.
fn above_note(layout: &DocLayout, page: usize, x: f32, y: f32, note: StoryRef) -> bool {
    // The note's topmost line on the page: the one nearest the page's top-left corner.
    let top = layout.hit_drawn(page, 0.0, 0.0, note).and_then(|pos| layout.caret_on(&pos, page)).filter(|c| c.page == page).map(|c| c.top);
    top.is_none_or(|top| y < top - 2.0) && layout.hit_drawn(page, x, y, StoryRef::Body).is_some()
}

/// The story a text box's story sits in (where the box is), when the caret is in a text box.
pub(crate) fn text_box_host(app: &WordApp, layout: &DocLayout) -> Option<StoryRef> {
    match app.session.sel.focus.story {
        StoryRef::Part(id) if in_text_box(app) => layout.text_box_story(id, app.session.page_hint),
        _ => None,
    }
}

/// Editing a header or footer, or a text box in one.
pub fn editing_header_footer(app: &WordApp, layout: &DocLayout) -> bool {
    let story = text_box_host(app, layout).unwrap_or(app.session.sel.focus.story);
    matches!(part_kind(app, story), Some(PartKind::Header | PartKind::Footer))
}

/// Translate the header/footer kind and section number independently for the page label.
fn hf_label(label: &str) -> String {
    match label.split_once(" -Section ") {
        Some((kind, rest)) => {
            let number = rest.trim_end_matches('-');
            crate::i18n::fmt(tl!("{kind} -Section {n}-"), &[("kind", tl!(kind)), ("n", number)])
        }
        None => tl!(label).to_string(),
    }
}

/// The body is dimmed while editing anything but the body, a text box in it or a note, which
/// belongs to it.
fn dims_body(app: &WordApp, layout: &DocLayout) -> bool {
    match app.session.sel.focus.story {
        StoryRef::Body => false,
        StoryRef::Part(_) if in_text_box(app) => editing_header_footer(app, layout),
        story => !matches!(part_kind(app, story), Some(PartKind::Footnote | PartKind::Endnote)),
    }
}

/// Caret position on screen.
pub fn caret_screen(app: &mut WordApp) -> Option<(Pos2, f32)> {
    let l = app.session.layout();
    let c = l.caret_on(&app.session.sel.focus, app.session.page_hint)?;
    let p = page_to_screen(app, c.page, c.x, c.top)?;
    let scale = app
        .canvas
        .page_rects
        .get(c.page)
        .and_then(|r| l.pages.get(c.page).map(|page| page_screen_scale(*r, page, app.canvas.scale)))
        .unwrap_or(app.canvas.scale);
    Some((p, c.height.max(c.width) * scale))
}

/// Ctrl+Alt+Page Up / Down: the caret to the first or last line showing in the window, in the
/// column it is in (Shift extends the selection).
pub fn caret_to_window_edge(app: &mut WordApp, bottom: bool, extend: bool) {
    let (Some(area), Some((caret, _))) = (app.canvas.canvas_rect, caret_screen(app)) else { return };
    let x = caret.x.clamp(area.left() + 1.0, area.right() - 1.0);
    // Step in from the edge until a page is under the point (the gap between pages has none).
    let mut found = None;
    for i in 0..40 {
        let y = if bottom { area.bottom() - 2.0 - i as f32 * 6.0 } else { area.top() + 2.0 + i as f32 * 6.0 };
        if let Some(pos) = pos_from_screen(app, pos2(x, y)) {
            found = Some(pos);
            break;
        }
    }
    if let Some(pos) = found {
        let _ = app.run("caret.set", json!({"pos": pos, "extend": extend}));
    }
}

pub fn pos_from_screen(app: &mut WordApp, p: Pos2) -> Option<Pos> {
    let layout = app.session.layout();
    let (page, x, y) = page_at(&app.canvas.page_rects, &layout, app.canvas.scale, p)?;
    let story = app.session.sel.focus.story;
    app.session.layout().hit_drawn(page, x, y, story)
}

/// Right-click inside an equation: its structures' actions, display and conversion.
fn equation_menu(app: &mut WordApp, ui: &mut Ui) {
    ui.set_min_width(260.0);
    let acts = app.session.run("equation.structureActions", &json!({})).ok().and_then(|v| v.get("actions").cloned()).unwrap_or_default();
    let mut last_level = None;
    for a in acts.as_array().into_iter().flatten() {
        let (Some(action), Some(label), Some(level)) =
            (a.get("action").and_then(|v| v.as_str()), a.get("label").and_then(|v| v.as_str()), a.get("level").and_then(|v| v.as_u64()))
        else {
            continue;
        };
        if last_level.is_some_and(|l| l != level) {
            ui.separator();
        }
        last_level = Some(level);
        if crate::widgets::menu_choice(ui, tl!(label)).clicked() {
            let _ = app.run("equation.structure", json!({"action": action, "level": level}));
            app.canvas.want_focus = true;
            ui.close();
        }
    }
    if last_level.is_some() {
        ui.separator();
    }
    let display = app.session.run("equation.get", &json!({})).ok().and_then(|v| v.get("display").and_then(|d| d.as_bool())).unwrap_or(false);
    let items: [(&str, &str, serde_json::Value); 5] = [
        (if display { "Change to Inline" } else { "Change to Display" }, "equation.display", json!({"value": !display})),
        ("Professional", "equation.convert", json!({"to": "professional"})),
        ("Linear", "equation.convert", json!({"to": "linear"})),
        ("Equation Number", "equation.number", json!({})),
        ("Close Equation", "equation.exit", json!({})),
    ];
    for (label, id, params) in items {
        if crate::widgets::menu_choice(ui, tl!(label)).clicked() {
            let _ = app.run(id, params);
            app.canvas.want_focus = true;
            ui.close();
        }
    }
}

fn context_menu(app: &mut WordApp, ui: &mut Ui) {
    crate::context_rows::refresh(app, ui);
    crate::ribbon_keys::focus_first(ui);
    // New ids once rows have gone: a release, a typed letter or a screen reader's click names the row it was for by its
    // id, and the ids follow the order of the rows, so with the old ones it could run another row.
    let ids = app.canvas.context_rows.ids;
    ui.push_id(ids, |ui| context_menu_rows(app, ui));
    crate::context_rows::note_focus(app, ui);
}

fn context_menu_rows(app: &mut WordApp, ui: &mut Ui) {
    if app.session.math.is_some() {
        return equation_menu(app, ui);
    }
    ui.set_min_width(220.0);
    let item = |ui: &mut Ui, app: &mut WordApp, label: &str, id: &str, params: serde_json::Value| {
        let sc = crate::widgets::shortcut_text(app, id);
        let on = crate::widgets::enabled(app, id);
        let row = ui.add_enabled(on, crate::widgets::menu_row(tl!(label), sc));
        crate::widgets::say_menu_item(&row, tl!(label), None);
        if row.clicked() {
            let _ = app.run(id, params);
            ui.close();
        }
    };
    if let Some((page, state)) = app.canvas.context_page_number {
        use doc4me_engine::cmd::page_number::PageNumber;
        let label = if state == PageNumber::Hidden { "Show Page Number on This Page" } else { "Hide Page Number on This Page" };
        if crate::widgets::menu_choice(ui, tl!(label)).clicked() {
            if let Err(error) = app.run("hf.hidePageNumber", json!({"page": page, "hide": state != PageNumber::Hidden})) {
                let message = if error.contains("table") {
                    tl!("The page starts right after a table, so its page number can't be hidden on its own.").to_string()
                } else if error.contains("paragraph") {
                    tl!("The page starts in the middle of a paragraph, so its page number can't be hidden on its own.").to_string()
                } else {
                    error
                };
                app.status(message);
            }
            ui.close();
        }
        ui.separator();
    }
    if let Some(issue) = app.canvas.context_issue.clone() {
        let sugg: Vec<String> = issue
            .get("suggestions")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let message = issue_heading(&issue);
        ui.label(egui::RichText::new(message).small().weak());
        if sugg.is_empty() {
            ui.label(egui::RichText::new(tl!("(no suggestions)")).italics());
        }
        for sgt in sugg {
            if crate::widgets::menu_choice(ui, egui::RichText::new(&sgt).strong()).clicked() {
                // The command changes the issue at the caret.
                let before = app.session.sel.clone();
                let moved = app.canvas.context_click.clone().map(|at| app.session.sel = doc4me_engine::Selection::caret(at)).is_some();
                // A refused edit leaves the selection as the menu found it.
                if app.run("review.applySuggestion", json!({"text": sgt})).is_err() && moved {
                    app.session.sel = before;
                }
                ui.close();
            }
        }
        if issue.get("kind").and_then(|k| k.as_str()) == Some("spelling") {
            let word = issue.get("text").and_then(|w| w.as_str()).map_or_else(|| json!({}), |w| json!({"word": w}));
            item(ui, app, "Ignore All", "review.ignoreAll", word.clone());
            item(ui, app, "Add to Dictionary", "review.addToDictionary", word);
        }
        ui.separator();
    }
    item(ui, app, "Cut", "edit.cut", json!({}));
    let copies = crate::widgets::enabled(app, "edit.copy");
    let copy = ui.add_enabled(copies, crate::widgets::menu_row(tl!("Copy"), crate::widgets::shortcut_text(app, "edit.copy")));
    crate::widgets::say_menu_item(&copy, tl!("Copy"), None);
    if copy.clicked() {
        // `WordApp::run` hands the copy to the system clipboard.
        let _ = app.run("edit.copy", json!({}));
        ui.close();
    }
    // How to paste, chosen before pasting: the ribbon's Paste menu, row for row.
    item(ui, app, "Paste", "edit.paste", json!({}));
    item(ui, app, "Keep Text Only", "edit.pasteText", json!({}));
    item(ui, app, "Merge Formatting", "edit.pasteMerge", json!({}));
    if crate::widgets::enabled(app, "edit.pasteIntoCells") {
        item(ui, app, "Paste into Every Selected Cell", "edit.pasteIntoCells", json!({}));
    }
    item(ui, app, "Paste Special…", "edit.pasteSpecial", json!({}));
    ui.separator();
    if crate::number_select::active(app).is_some() {
        item(ui, app, "Continue Numbering", "para.continueNumbering", json!({}));
        item(ui, app, "Restart at 1", "para.restartNumbering", json!({}));
        item(ui, app, "Modify Multilevel List…", "ui.dialog", json!({"name": "defineList"}));
        item(ui, app, "Increase Indent", "para.indent", json!({}));
        item(ui, app, "Decrease Indent", "para.outdent", json!({}));
        ui.separator();
    }
    // After Convert to Thai Digits, the selected text that must stay Arabic goes back to 0–9.
    if doc4me_engine::cmd::format::selection_has_thai_digits(&app.session) {
        item(ui, app, "Convert to Arabic Digits", "format.arabicDigits", json!({}));
    }
    if let Some(syn) = app.canvas.context_synonyms.clone().and_then(|v| v.as_array().cloned()).filter(|a| !a.is_empty()) {
        crate::ribbon_keys::sub_menu(ui, tl!("Synonyms"), |ui| {
            for w in syn.iter().filter_map(|x| x.as_str()) {
                if crate::widgets::menu_choice(ui, w).clicked() {
                    // The word that was looked up; quotes around it stay.
                    let at = app.canvas.context_click.clone().unwrap_or_else(|| app.session.sel.focus.clone());
                    if let Some((anchor, focus)) = doc4me_engine::cmd::review::thesaurus_word(&app.session, &at) {
                        let before = app.session.sel.clone();
                        app.session.sel = doc4me_engine::Selection { anchor, focus };
                        // A refused edit leaves the selection as the menu found it.
                        if app.run("text.insert", json!({"text": w, "raw": true})).is_err() {
                            app.session.sel = before;
                        }
                    }
                    ui.close();
                }
            }
        });
    }
    item(ui, app, "Font…", "ui.dialog", json!({"name": "font"}));
    item(ui, app, "Paragraph…", "ui.dialog", json!({"name": "paragraph"}));
    match doc4me_engine::cmd::insert::link_here(&app.session) {
        Some(link) => {
            item(ui, app, "Edit Hyperlink…", "ui.dialog", json!({"name": "link"}));
            if crate::widgets::menu_choice(ui, tl!("Open Hyperlink")).clicked() {
                follow_link(app, &link.url);
                ui.close();
            }
            if crate::widgets::menu_choice(ui, tl!("Copy Hyperlink")).clicked() {
                ui.ctx().copy_text(link.url);
                ui.close();
            }
            item(ui, app, "Remove Hyperlink", "insert.removeLink", json!({}));
            item(ui, app, "QR Code", "insert.qrCode", json!({}));
        }
        None => item(ui, app, "Link…", "ui.dialog", json!({"name": "link"})),
    }
    item(ui, app, "New Comment", "review.newComment", json!({}));
    if !doc4me_engine::cmd::fields::selected(&app.session).is_empty() {
        ui.separator();
        item(ui, app, tl!("Update Field"), "references.updateFields", json!({}));
        item(ui, app, tl!("Edit Field…"), "fields.setCode", json!({}));
        item(ui, app, tl!("Toggle Field Codes"), "fields.toggleCode", json!({}));
    } else if doc4me_engine::cmd::references::caret_in_toc(&app.session) {
        ui.separator();
        item(ui, app, tl!("Update Field"), "references.updateToc", json!({}));
        item(ui, app, "Update Page Numbers Only", "references.updateTocPages", json!({}));
        item(ui, app, "Remove Table of Contents", "references.removeToc", json!({}));
    } else if doc4me_engine::cmd::ref_lists::caption_list_at_caret(&app.session).is_some() {
        ui.separator();
        item(ui, app, "Update Table", "references.updateListHere", json!({}));
        item(ui, app, "Update Page Numbers Only", "references.updateListHere", json!({"pagesOnly": true}));
        item(ui, app, "Delete Table", "references.removeListHere", json!({}));
    }
    if doc4me_engine::cmd::references::caption_at_caret(&app.session).is_some() {
        ui.separator();
        item(ui, app, "Update Caption Numbers", "references.updateCaptionNumbers", json!({}));
        item(ui, app, "Remove Caption", "references.removeCaption", json!({}));
    }
    if doc4me_engine::cmd::objects::selected_embedded_file(&app.session).is_ok() {
        ui.separator();
        item(ui, app, "Open Embedded File With…", "ui.openEmbeddedWith", json!({}));
        item(ui, app, "Save Embedded File As…", "object.saveEmbedded", json!({}));
    }
    let selected_object = doc4me_engine::cmd::objects::selected(&app.session).is_some();
    if selected_object || app.session.sel.focus.path.cell().is_some() {
        item(ui, app, "View Alt Text…", "view.altTextPane", json!({"value": true}));
    }
    // A selected picture, shape, text box or chart: its own items, then Wrap Text (#513).
    let picture = matches!(doc4me_engine::cmd::objects::selected(&app.session), Some((_, doc4me_doc::para::InlineObject::Image { .. })));
    let object = doc4me_engine::cmd::objects::object_selection(&app.session).is_some();
    if picture || object {
        ui.separator();
    }
    if picture {
        item(ui, app, "Change Picture…", "ui.changePicture", json!({}));
        item(ui, app, "Save as Picture…", "ui.savePicture", json!({}));
        item(ui, app, "Reset Picture", "picture.reset", json!({}));
        item(ui, app, "Size and Crop…", "ui.tab", json!({"tab": "Picture Format"}));
        item(ui, app, if crate::crop::active(app).is_some() { "Leave Crop" } else { "Crop" }, "ui.crop", json!({}));
        crate::ribbon_keys::sub_menu(ui, tl!("Compress Pictures"), |ui| {
            for ppi in [330, 220, 150, 96] {
                crate::ribbon::mi_text(ui, app, &format!("{ppi} ppi"), "picture.compress", json!({"ppi": ppi}));
            }
        });
    }
    if picture || object {
        item(ui, app, "Insert Caption…", "references.caption", json!({}));
    }
    if crate::widgets::enabled(app, "shape.fill") {
        item(ui, app, "Format Shape…", "view.formatShapePane", json!({"value": true}));
    }
    if crate::widgets::enabled(app, "shape.addText") {
        item(ui, app, "Add Text", "shape.addText", json!({}));
    }
    if object {
        item(ui, app, "Delete", "object.delete", json!({}));
        crate::ribbon_keys::sub_menu(ui, tl!("Wrap Text"), |ui| crate::ribbon::wrap_text_items(ui, app));
        if let Some(lines) = crate::drag_readout::menu_lines(app) {
            ui.separator();
            ui.label(egui::RichText::new(&lines[0]).small().weak());
            ui.label(egui::RichText::new(&lines[1]).small().weak());
        }
    }
    if let Some(pick) = crate::context_rows::table_pick(&app.session) {
        use crate::context_rows::TablePick;
        ui.separator();
        crate::ribbon_keys::sub_menu(ui, tl!("Insert"), |ui| {
            item(ui, app, "Insert Rows Above", "table.insertRowAbove", json!({}));
            item(ui, app, "Insert Rows Below", "table.insertRowBelow", json!({}));
            item(ui, app, "Insert Columns to the Left", "table.insertColumnLeft", json!({}));
            item(ui, app, "Insert Columns to the Right", "table.insertColumnRight", json!({}));
        });
        crate::ribbon_keys::sub_menu(ui, tl!("Delete"), |ui| {
            item(ui, app, "Delete Cells", "table.deleteCells", json!({}));
            item(ui, app, "Delete Rows", "table.deleteRow", json!({}));
            item(ui, app, "Delete Columns", "table.deleteColumn", json!({}));
            item(ui, app, "Delete Table", "table.deleteTable", json!({}));
        });
        if pick == TablePick::Cell {
            item(ui, app, "Split Cells…", "table.split", json!({}));
        } else if pick != TablePick::Table {
            item(ui, app, "Merge Cells", "table.merge", json!({}));
        }
        if matches!(pick, TablePick::Rows | TablePick::Columns | TablePick::Table) {
            item(ui, app, "Distribute Rows", "table.distributeRows", json!({}));
            item(ui, app, "Distribute Columns", "table.distributeColumns", json!({}));
        }
        if pick == TablePick::Table {
            crate::ribbon_keys::sub_menu(ui, tl!("AutoFit"), |ui| {
                item(ui, app, "AutoFit Contents", "table.autofit", json!({"mode": "contents"}));
                item(ui, app, "AutoFit Window", "table.autofit", json!({"mode": "window"}));
                item(ui, app, "Fixed Column Width", "table.autofit", json!({"mode": "fixed"}));
            });
            item(ui, app, "Insert Caption…", "references.caption", json!({}));
        }
        item(ui, app, "Text Direction", "table.textDirection", json!({}));
        let sel = &app.session.sel.focus;
        let repeats =
            sel.path.cell().and_then(|(tp, _, _)| app.session.doc.table(sel.story, &tp)).is_some_and(|t| t.props.continued_caption.is_some());
        crate::ribbon::mi_check(ui, app, "Repeat Caption on Next Page", repeats, "table.continuedCaption", json!({}));
        item(ui, app, "Table Properties…", "table.properties", json!({}));
    }
}

/// The simple field at or just before `pos` when it shows its code (View › Field Codes, or its
/// own toggle): where it is.
fn field_showing_code(app: &WordApp, pos: &doc4me_doc::Pos) -> Option<doc4me_doc::Pos> {
    let para = app.session.doc.para_at(pos)?;
    let width = doc4me_doc::para::OBJ.len_utf8();
    [Some(pos.off), pos.off.checked_sub(width)].into_iter().flatten().find_map(|off| match para.object_at(off) {
        Some(doc4me_doc::para::InlineObject::Field { code, .. }) if *code != app.session.view.field_codes => {
            Some(doc4me_doc::Pos { off, ..pos.clone() })
        }
        _ => None,
    })
}

/// Render options for page rasters shown on screen: on macOS, text is darkened the way the system
/// draws it, so a page looks as it does in other Mac apps; on Linux and the BSDs it is hinted
/// lightly, as other apps there do. Baselines sit on whole device pixels everywhere. Exports never
/// change.
pub(crate) fn screen_render_options() -> doc4me_render::RenderOptions {
    doc4me_render::RenderOptions {
        text_darkening: cfg!(target_os = "macos"),
        baseline_snap: true,
        hinting: cfg!(all(unix, not(target_os = "macos"))),
        too_large_note: Some((tl!("Picture too large to display").into(), tl!("Make the picture smaller to show it").into())),
        ..Default::default()
    }
}

/// Ctrl/⌘+click on `link`, on text or on a picture: a place in this document takes the caret there
/// (Back, Alt+Left, returns from it); a web or email address opens; any other is not followed.
pub(crate) fn follow_link(app: &mut WordApp, link: &str) {
    if link.starts_with('#') {
        let _ = app.run("web.follow", json!({"link": link}));
    } else if let Some(url) = doc4me_doc::link::followable_url(link) {
        app.canvas.open_url = Some(url);
    } else {
        app.status(tl!("Only web (http, https) and email (mailto) links can be followed"));
    }
}

/// The hyperlink at the screen point `p` with its own ScreenTip: with `objects`, the one on the
/// picture, shape or text box there, which lies over the text; else the text's.
fn link_at(app: &WordApp, layout: &DocLayout, rects: &[Rect], scale: f32, p: Pos2, objects: bool) -> Option<(String, Option<String>)> {
    let (page, x, y) = page_at(rects, layout, scale, p)?;
    let object = if objects { crate::objects::link_at(app, layout, rects, scale, p) } else { None };
    // An object over the text keeps the text's link from the pointer.
    if object.is_none() && crate::objects::covers(app, layout, rects, scale, p) {
        return None;
    }
    object.or_else(|| {
        let story = pointer_story(app, layout, page, x, y, app.session.sel.focus.story);
        layout.hit_drawn(page, x, y, story).and_then(|pos| link_under(app, layout, page, x, y, &pos))
    })
}

/// The hyperlink under the pointer at (x, y) on `page`, where `pos` is the caret position the
/// point hits. The hit snaps to the nearest text, so the link only counts when the point is on
/// the linked character itself, not beside, above or below it (issue #413).
fn link_under(app: &WordApp, layout: &DocLayout, page: usize, x: f32, y: f32, pos: &Pos) -> Option<(String, Option<String>)> {
    let doc = &app.session.doc;
    let para = doc.para_at(pos)?;
    let at = doc4me_geom::Point::new(x, y);
    // The caret falls between characters: the one under the point is on either side of it.
    [(pos.off, para.next_boundary(pos.off)), (para.prev_boundary(pos.off), pos.off)].into_iter().filter(|(a, b)| a < b).find_map(|(a, b)| {
        let props = para.props_of_char(a);
        // A cross-reference (`REF … \h`) leads to its bookmark, unless it is in a link itself.
        let reference = || match para.object_at(a) {
            Some(doc4me_doc::InlineObject::Field { instr, .. }) => doc4me_layout::fields::reference_link(instr),
            _ => None,
        };
        let link = props.link.clone().filter(|l| !l.is_empty()).or_else(reference)?;
        let link = (link, props.link_tooltip().map(|t| t.chars().take(500).collect()));
        let (from, to) = (Pos { off: a, ..pos.clone() }, Pos { off: b, ..pos.clone() });
        layout.selection_rects(doc, &from, &to, page).into_iter().any(|(pi, r)| pi == page && r.contains(at)).then_some(link)
    })
}

#[cfg(test)]
#[path = "canvas_paper_tests.rs"]
mod paper_tests;

#[cfg(test)]
#[path = "canvas_link_tests.rs"]
mod link_tests;

#[cfg(test)]
#[path = "canvas_highlighter_tests.rs"]
mod highlighter_tests;

#[cfg(test)]
#[path = "canvas_selection_bar_tests.rs"]
mod selection_bar_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// What a picture shows of its file is part of the page's fingerprint: a crop put on or taken off
    /// in the same frame (Reset Picture, Undo) redraws the page, and its thumbnail.
    #[test]
    fn a_crop_changes_the_fingerprint_of_the_page() {
        let key = |crop: [f32; 4]| {
            let image = Placed::Image {
                rect: Default::default(),
                media: "m".into(),
                crop,
                story: StoryRef::Body,
                path: Default::default(),
                off: 0,
                spin: Default::default(),
            };
            PageContent::of(&Page { items: vec![image], ..Default::default() })
        };
        assert_eq!(key([0.0; 4]), key([0.0; 4]));
        assert_ne!(key([0.0; 4]), key([0.1, 0.0, 0.0, 0.0]));
    }

    #[test]
    fn table_selection_highlights_only_the_selected_column_even_when_cells_are_empty_or_merged() {
        use doc4me_doc::{Block, Document, Path, Pos, StoryRef, Table};
        let mut d = Document::new();
        let mut t = Table::new(3, 3, 300.0);
        t.merge(0, 1, 1, 1);
        d.body.insert(0, std::sync::Arc::new(Block::Table(t)));
        let mut session = doc4me_engine::Session::new(d);
        session.sel = doc4me_engine::Selection::caret(Pos { story: StoryRef::Body, path: Path(vec![0, 2, 1, 0]), off: 0 });
        session.run("table.selectColumn", &serde_json::json!({})).unwrap();
        let layout = session.layout();
        let rects = selected_table_rects(&session, &layout);
        assert_eq!(rects.len(), 2, "the continuation must not shade the merged cell twice");
        assert!(rects.iter().all(|(_, r)| (r.w - 100.0).abs() < 0.1));
        let x = rects[0].1.x;
        assert!(rects.iter().all(|(_, r)| (r.x - x).abs() < 0.1));
        session.run("table.selectCell", &serde_json::json!({})).unwrap();
        assert!(session.sel.is_collapsed());
        assert_eq!(selected_table_rects(&session, &layout).len(), 1, "an empty selected cell still has a highlight");
    }

    /// Typing in a paragraph redraws only that paragraph's band of the page; a change the band
    /// can't hold (a new header) or that covers most of the page draws it all.
    #[test]
    fn an_edit_redraws_only_the_lines_it_changed() {
        let text = (1..=12).map(|i| format!("Paragraph {i} with a few words of text in it")).collect::<Vec<_>>().join("\n");
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text(&text)), crate::Services::default());
        let sig = |a: &mut WordApp| {
            let l = a.session.layout();
            (page_sig(a, std::rc::Rc::new(PageContent::of(&l.pages[0])), 2.0, false), l.pages[0].clone())
        };
        let (before, _) = sig(&mut a);
        a.run("select.text", serde_json::json!({"text": "Paragraph 7"})).unwrap();
        a.run("select.collapse", serde_json::json!({"end": true})).unwrap();
        a.run("text.insert", serde_json::json!({"text": "x"})).unwrap();
        let (after, page) = sig(&mut a);
        assert_ne!(before.key(), after.key());
        let area = dirty_area(&before, &after, &page).expect("a band, not the page");
        let line = page.items.iter().find_map(|it| item_area(it, &page)).map_or(0.0, |r| r[3] - r[1]);
        assert!(area[3] - area[1] < line * 2.0 + 21.0, "{area:?} (one line is {line} pt)");
        assert!(area[1] > 72.0 + line * 5.0, "below the paragraphs before it: {area:?}");
        // Nothing new laid out: the same key, nothing to redraw.
        assert_eq!(after.key(), sig(&mut a).0.key());
        // A header: everything.
        a.run("insert.header", serde_json::json!({})).ok();
        a.run("text.insert", serde_json::json!({"text": "Header"})).ok();
        let (with_header, page) = sig(&mut a);
        if with_header.base != after.base {
            assert_eq!(dirty_area(&after, &with_header, &page), None);
        }
        // Most of the page changed: everything.
        let all = PageSig {
            base: after.base,
            content: std::rc::Rc::new(PageContent {
                items: after.content.items.iter().map(|(k, r)| (k.wrapping_add(1), *r)).collect(),
                ..Default::default()
            }),
        };
        assert_eq!(dirty_area(&after, &all, &page), None);
    }

    #[test]
    fn reading_animation_eases_then_lands_exactly_on_column_start() {
        let goal = 330.0;
        let one = reading_animation_step(0.0, goal, 1.0 / 60.0);
        assert!(one > 0.0 && one < goal);
        let mut pos = one;
        for _ in 0..60 {
            let next = reading_animation_step(pos, goal, 1.0 / 60.0);
            assert!((pos..=goal).contains(&next));
            pos = next;
        }
        assert_eq!(pos, goal);
        assert!(reading_animation_step(500.0, goal, 0.1).is_finite());
    }

    #[test]
    fn reading_wheel_snaps_one_column_per_tick_and_respects_touchpads() {
        let ev = |unit, y| egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit,
            delta: vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let mut partial = 0.0;
        for _ in 0..6 {
            assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Point, -65.0)], true, &mut partial), 1);
            assert_eq!(partial, 0.0, "a large wheel tick cannot spill into the next column");
        }
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Line, -1.0)], true, &mut partial), 1);
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Line, 1.0)], true, &mut partial), -1);
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Point, -20.0)], true, &mut partial), 0);
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Point, -20.0)], true, &mut partial), 0);
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Point, -20.0)], true, &mut partial), 1);
        assert_eq!(read_wheel_turns(&[ev(egui::MouseWheelUnit::Line, -1.0)], false, &mut partial), 0);
        let (rects, size) = place_read_pages(&[(240.0, 500.0); 10], 1.0, vec2(1100.0, 600.0));
        let last_left = rects.last().unwrap().left();
        assert!((size.x - 1100.0 - (last_left - GAP)).abs() < 1.0, "last column aligns against the pane");
        assert!(reading_size(vec2(1440.0, 750.0), PX_PER_PT, Some(612.0)).0 <= 612.0);
    }

    /// #167: dragging a ruler's margin edge sets that margin, snapped, never negative, and
    /// always leaving an inch of text.
    #[test]
    fn margin_drags_are_clamped() {
        let s = doc4me_doc::section::SectionProps {
            page_w: 612.0,
            page_h: 792.0,
            margin_left: 72.0,
            margin_right: 72.0,
            margin_top: 72.0,
            margin_bottom: 72.0,
            gutter: 0.0,
            ..Default::default()
        };
        assert_eq!(dragged_margin(MarginEdge::Left, 100.0, &s, 4.5), 99.0, "snapped to 1/16 inch");
        assert_eq!(dragged_margin(MarginEdge::Right, 612.0 - 36.0, &s, 4.5), 36.0);
        assert_eq!(dragged_margin(MarginEdge::Left, -50.0, &s, 4.5), 0.0, "never negative");
        assert_eq!(dragged_margin(MarginEdge::Left, 600.0, &s, 4.5), 612.0 - 72.0 - 72.0, "an inch of text is left");
        assert_eq!(dragged_margin(MarginEdge::Right, 0.0, &s, 4.5), 612.0 - 72.0 - 72.0);
        assert_eq!(dragged_margin(MarginEdge::Top, 9.0, &s, 4.5), 9.0);
        assert_eq!(dragged_margin(MarginEdge::Bottom, 100.0, &s, 4.5), 792.0 - 72.0 - 72.0);
        let g = doc4me_doc::section::SectionProps { gutter: 36.0, ..s.clone() };
        assert_eq!(dragged_margin(MarginEdge::Left, 144.0, &g, 4.5), 108.0, "the gutter isn't margin");
        assert_eq!(dragged_margin(MarginEdge::Left, f32::NAN, &s, 4.5), 72.0, "junk keeps the margin");

        // Through the command: the result is applied and is one undo step.
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        let sect = doc4me_engine::cmd::page::sect(&app.session);
        let v = dragged_margin(MarginEdge::Left, sect.page_w, &sect, 4.5);
        app.run("layout.margins", json!({"left": v})).unwrap();
        let after = doc4me_engine::cmd::page::sect(&app.session);
        assert!(after.page_w - after.margin_left - after.margin_right - after.gutter >= MIN_TEXT - 0.01);
        assert!(app.session.undo());
        assert_eq!(doc4me_engine::cmd::page::sect(&app.session).margin_left, sect.margin_left);
    }

    /// Show revisions in balloons: a document whose only revision is a deletion gets the markup
    /// area for its balloon; the other modes have nothing to show there, and neither does the view
    /// while the Comments pane is open.
    #[test]
    fn a_deletion_alone_opens_the_markup_area_when_revisions_go_in_balloons() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("document.setText", json!({"text": "keep gone"})).unwrap();
        a.run("review.trackChanges", json!({"value": true})).unwrap();
        a.run("select.range", json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 9}})).unwrap();
        a.run("text.delete", json!({})).unwrap();
        assert_eq!(markup_width(&a), 0.0, "comments and formatting only: nothing to show");
        a.run("review.trackingOptions", json!({"balloons": "revisions"})).unwrap();
        assert!(markup_width(&a) > 0.0, "the deletion's balloon needs the markup area");
        a.run("view.commentsPane", json!({"value": true})).unwrap();
        assert_eq!(markup_width(&a), 0.0);
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        a.run("review.trackingOptions", json!({"insertionsDeletions": false})).unwrap();
        assert_eq!(markup_width(&a), 0.0, "deletions not shown at all");
    }

    /// #549: presses count as double/triple as they go down; slow or far presses start again.
    #[test]
    fn presses_count_up_to_three() {
        let at = pos2(100.0, 100.0);
        assert_eq!(press_count(None, 5.0, at, 0.3, 6.0), 1);
        assert_eq!(press_count(Some((5.0, at, 1)), 5.1, at, 0.3, 6.0), 2);
        assert_eq!(press_count(Some((5.1, at, 2)), 5.2, at + vec2(3.0, 0.0), 0.3, 6.0), 3);
        assert_eq!(press_count(Some((5.2, at, 3)), 5.3, at, 0.3, 6.0), 3, "stays a triple");
        assert_eq!(press_count(Some((5.0, at, 1)), 5.5, at, 0.3, 6.0), 1, "too slow");
        assert_eq!(press_count(Some((5.0, at, 1)), 5.1, at + vec2(20.0, 0.0), 0.3, 6.0), 1, "too far");
        assert_eq!(press_count(Some((5.0, at, 1)), 4.0, at, 0.3, 6.0), 1, "the clock went back");
    }

    /// #549: double-click a word and drag: the selection grows by whole words; triple-click and
    /// drag: by whole paragraphs (Word's behaviour).
    #[test]
    fn multi_click_drag_extends_by_units() {
        use egui::{Event, PointerButton};
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "Alpha beta gamma delta\rSecond para\rThird para"})).unwrap();
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        for _ in 0..6 {
            h.step();
        }
        let screen = |h: &mut egui_kittest::Harness<'_, WordApp>, pos: Pos| {
            let c = h.state_mut().session.layout().caret(&pos).expect("caret");
            page_to_screen(h.state_mut(), c.page, c.x + 1.0, c.top + c.height / 2.0).expect("on screen")
        };
        let button =
            |at: Pos2, pressed: bool| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Default::default() };
        let multi_drag = |h: &mut egui_kittest::Harness<'_, WordApp>, from: Pos2, to: Pos2, clicks: usize| {
            h.event(Event::PointerMoved(from));
            for i in 0..clicks {
                h.event(button(from, true));
                h.step();
                if i + 1 < clicks {
                    h.event(button(from, false));
                    h.step();
                }
            }
            for k in 1..=4 {
                h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
                h.step();
            }
            h.event(button(to, false));
            for _ in 0..3 {
                h.step();
            }
        };
        // Double-click inside "beta", drag into "gamma": "beta gamma " is selected.
        let (from, to) = (screen(&mut h, Pos::body(0, 8)), screen(&mut h, Pos::body(0, 13)));
        multi_drag(&mut h, from, to, 2);
        let (s, e) = h.state().session.sel.ordered();
        assert_eq!((s, e), (Pos::body(0, 6), Pos::body(0, 17)), "whole words");
        // Let the double-click time pass, then triple-click the second paragraph and drag into the third.
        for _ in 0..40 {
            h.step();
        }
        let (from, to) = (screen(&mut h, Pos::body(1, 3)), screen(&mut h, Pos::body(2, 2)));
        multi_drag(&mut h, from, to, 3);
        let sel = h.state().session.sel.clone();
        assert_eq!((sel.anchor, sel.focus), (Pos::body(1, 0), Pos::body(2, 10)), "whole paragraphs");
        // A plain double-click (no drag) still selects just the word.
        h.state_mut().run("select.collapse", json!({})).unwrap();
        for _ in 0..40 {
            h.step();
        }
        let at = screen(&mut h, Pos::body(0, 1));
        multi_drag(&mut h, at, at, 2);
        let (s, e) = h.state().session.sel.ordered();
        assert_eq!((s, e), (Pos::body(0, 0), Pos::body(0, 6)));
    }

    /// #167: a comment balloon edits in place like Word's: click it, type, leave it, and the
    /// comment has the new text as one undo step.
    #[test]
    fn a_balloon_edits_its_comment() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "Some text here"})).unwrap();
        a.run("select.text", json!({"text": "text"})).unwrap();
        let id = a.run("review.newComment", json!({"text": "Original"})).unwrap()["id"].as_u64().unwrap() as u32;
        a.run("view.commentsPane", json!({"value": false})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        for _ in 0..6 {
            h.step();
        }
        let card = h.state().canvas.balloon_rects.iter().find(|(i, _)| *i == id).map(|(_, r)| *r).expect("the comment has a balloon");
        let at = card.left_top() + vec2(30.0, 8.0);
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        h.step();
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        for _ in 0..3 {
            h.step();
        }
        assert_eq!(h.state().canvas.balloon, Some(id), "the click selected the balloon");
        let depth = h.state().session.undo_depth();
        for piece in ["Edited", " twice"] {
            h.event(egui::Event::Text(piece.into()));
            h.step();
        }
        assert_eq!(h.state().session.undo_depth(), depth, "nothing is written while typing");
        h.event(egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND });
        for _ in 0..3 {
            h.step();
        }
        let part = h.state().session.doc.comments[&id].part;
        let text = h.state().session.doc.plain_text(StoryRef::Part(part));
        assert!(text.contains("Edited twice") && text.contains("Original"), "{text:?}");
        assert_eq!(h.state().session.undo_depth(), depth + 1, "one undo step for the edit");
        assert!(h.state_mut().session.undo());
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Part(part)), "Original");
    }

    /// #513: right-clicking a picture selects it and offers Wrap Text, as in Word; choosing
    /// Square there wraps text around it.
    #[test]
    fn right_click_on_a_picture_offers_wrap_text() {
        use egui_kittest::kittest::Queryable;
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "Text before the picture "})).unwrap();
        let mut png = Vec::new();
        let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png), "width": 160})).unwrap();
        let pos = doc4me_engine::cmd::objects::selected(&a.session).unwrap().0;
        a.session.sel = doc4me_engine::Selection::caret(Pos::body(0, 0));
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        for _ in 0..6 {
            h.step();
        }
        let rect = h.state_mut().session.layout().object(&pos, 0).expect("the picture is laid out").rect;
        let at = crate::frame::to_screen(h.state().canvas.page_rects[0], h.state().canvas.scale, rect).center();
        h.event(egui::Event::PointerMoved(at));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Default::default() });
            h.step();
        }
        h.step();
        let picked = doc4me_engine::cmd::objects::object_selection(&h.state().session).map(|(p, _)| p);
        assert_eq!(picked, Some(pos.clone()), "the right-click selected the picture");
        h.get_by_label_contains("Wrap Text").hover();
        for _ in 0..3 {
            h.step();
        }
        assert!(h.query_by_label_contains("Fix Position on Page").is_some(), "the anchoring choices are offered");
        h.get_by_label_contains("Square").click();
        for _ in 0..3 {
            h.step();
        }
        let o = doc4me_engine::cmd::objects::selected(&h.state().session).unwrap().1;
        assert_eq!(o.frame().unwrap().2.wrap, doc4me_doc::para::Wrap::Square);
    }

    #[test]
    fn only_web_and_email_links_are_followed() {
        for ok in ["https://example.com/a?b#c", "http://example.com", "HTTPS://EXAMPLE.COM", "mailto:someone@example.com"] {
            assert!(doc4me_doc::link::followable_url(ok).is_some(), "{ok}");
        }
        for bad in [
            "file:///etc/passwd",
            "file://C:/Windows/System32/calc.exe",
            "C:\\Windows\\System32\\calc.exe",
            "/usr/bin/xterm",
            "javascript:alert(1)",
            "ms-msdt:/id",
            "smb://host/share",
            " https://example.com",
            "\thttps://example.com",
            "https\u{0}://example.com",
            "",
            "example.com",
            // The opener would read these as paths of local files.
            "https://host:99999/",
            "https://",
        ] {
            assert!(doc4me_doc::link::followable_url(bad).is_none(), "{bad:?}");
        }
    }

    /// #688: the drag auto-scroll waits in the middle, ramps in from both edges and never leaves
    /// the scrollable range.
    #[test]
    fn edge_auto_scroll_ramps_from_the_margins_and_clamps() {
        let dt = 1.0 / 60.0;
        let (lo, hi) = (100.0, 500.0);
        // Nothing while the pointer is inside, including just within the margin.
        for y in [(lo + hi) / 2.0, lo + EDGE_MARGIN, hi - EDGE_MARGIN] {
            assert_eq!(edge_scroll(y, lo, hi, dt), 0.0, "y = {y}");
        }
        // Direction: above the top edge scrolls back (positive), below the bottom scrolls on
        // (negative), in the wheel's convention.
        assert!(edge_scroll(lo + 1.0, lo, hi, dt) > 0.0);
        assert!(edge_scroll(hi - 1.0, lo, hi, dt) < 0.0);
        // The ramp grows monotonically from the margin to the edge and caps past it.
        let above: Vec<f32> = (0..=8).map(|k| edge_scroll(lo + EDGE_MARGIN - k as f32 * EDGE_MARGIN / 8.0, lo, hi, dt)).collect();
        assert_eq!(above[0], 0.0);
        assert!(above.windows(2).all(|w| w[0] < w[1] && w[1] > 0.0), "{above:?}");
        assert_eq!(above[8], EDGE_SPEED_MAX * dt, "the hard edge scrolls at full speed");
        assert_eq!(edge_scroll(lo - 3.0 * EDGE_MARGIN, lo, hi, dt), above[8], "past the edge the speed caps");
        let below: Vec<f32> = (0..=4).map(|k| edge_scroll(hi - EDGE_MARGIN + k as f32 * EDGE_MARGIN / 4.0, lo, hi, dt)).collect();
        assert_eq!(below[0], 0.0);
        assert!(below.windows(2).all(|w| w[0] > w[1] && w[1] < 0.0), "{below:?}");
        assert_eq!(below[4], -EDGE_SPEED_MAX * dt);
        assert_eq!(edge_scroll(hi + 3.0 * EDGE_MARGIN, lo, hi, dt), below[4], "past the edge the speed caps");
        // A stalled frame doesn't jump the page.
        assert!(edge_scroll(hi - 1.0, lo, hi, 100.0) <= EDGE_SPEED_MAX * EDGE_MAX_DT + 1e-3);
        // Junk in, nothing out; neither an empty (or inverted) band.
        for (p, lo, hi, dt) in
            [(f32::NAN, lo, hi, dt), (200.0, f32::NAN, hi, dt), (200.0, lo, f32::INFINITY, dt), (200.0, lo, hi, f32::NAN), (200.0, 500.0, 100.0, dt)]
        {
            assert_eq!(edge_scroll(p, lo, hi, dt), 0.0);
        }

        // Applying it clamps to the scrollable range; a document that fits never scrolls.
        let max = vec2(0.0, 400.0);
        assert_eq!(clamped_scroll(egui::Vec2::ZERO, vec2(0.0, 50.0), max).y, 0.0, "never past the top");
        assert_eq!(clamped_scroll(vec2(0.0, 400.0), vec2(0.0, -50.0), max).y, 400.0, "never past the bottom");
        assert_eq!(clamped_scroll(vec2(0.0, 300.0), vec2(0.0, 50.0), max).y, 250.0);
        assert_eq!(clamped_scroll(egui::Vec2::ZERO, vec2(0.0, 50.0), egui::Vec2::ZERO).y, 0.0, "nothing to scroll");
    }

    /// Issue #123: zoomed out, pages sit side by side in rows when the width allows; at 100% a
    /// letter page in an ordinary window stays one per row.
    /// Issue #123: zoomed out, pages sit side by side in rows when the width allows; at 100% a
    /// letter page in an ordinary window stays one per row.
    /// the cover alone on the right, then facing spreads 2–3, 4–5; a lone last page on the left.
    #[test]
    fn book_pages_put_the_cover_alone_on_the_right() {
        let p = (612.0, 792.0);
        let scale = 0.25;
        let (rects, size) = place_book_pages(&[p, p, p, p], 0.0, scale, vec2(1000.0, 600.0));
        assert_eq!(rects.len(), 4);
        let mid = size.x / 2.0;
        assert!(rects[0].left() > mid, "cover in the right-hand slot: {rects:?}");
        assert!((rects[0].left() - rects[2].left()).abs() < 1e-3, "cover above the right-hand pages");
        assert!(rects[1].right() < mid && rects[2].left() > mid, "pages 2 and 3 face each other");
        assert_eq!(rects[1].top(), rects[2].top());
        assert!(rects[1].top() > rects[0].bottom());
        assert!((rects[3].left() - rects[1].left()).abs() < 1e-3, "lone page 4 is a left-hand page");
        let (one, _) = place_book_pages(&[p], 0.0, scale, vec2(1000.0, 600.0));
        assert_eq!(one.len(), 1);
        assert!(one[0].left() > 500.0);
        assert_eq!(place_book_pages(&[], 0.0, scale, vec2(1000.0, 600.0)).0.len(), 0);
        for scale in [f32::NAN, 0.0, -1.0, 1e9] {
            let (rects, size) = place_book_pages(&[(f32::NAN, f32::INFINITY), (-1.0, 0.0), (1e30, 1e30)], f32::NAN, scale, vec2(f32::NAN, -1.0));
            assert!(size.is_finite() && rects.iter().all(|r| r.min.is_finite() && r.max.is_finite()), "{scale}");
        }
    }

    #[test]
    fn pages_flow_into_rows_when_they_fit() {
        let letter = 612.0 * PX_PER_PT;
        assert_eq!(columns_for(1200.0, letter, 10, 1, true), 1, "100%: one page per row");
        assert_eq!(columns_for(1200.0, letter * 0.6, 10, 1, true), 2, "60%: two per row");
        assert_eq!(columns_for(1200.0, letter * 0.25, 10, 1, true), 5, "25%: five per row");
        assert_eq!(columns_for(1200.0, letter * 0.25, 3, 1, true), 3, "never more columns than pages");
        assert_eq!(columns_for(1200.0, letter * 0.25, 10, 1, false), 1, "fit modes that show one page");
        assert_eq!(columns_for(300.0, letter, 10, 2, true), 2, "Multiple Pages keeps two");
        // Hostile numbers never panic and give at least one column.
        for (w, slot, n) in
            [(f32::NAN, letter, 5), (1200.0, f32::NAN, 5), (f32::INFINITY, 1.0, 5), (1200.0, 0.0, 5), (-5.0, -1.0, 5), (1e30, 1e-30, 0)]
        {
            let c = columns_for(w, slot, n, 1, true);
            assert!((1..=n.max(1)).contains(&c), "{w} {slot} {n}: {c}");
        }

        // Mixed sizes: a landscape page among portrait ones, three per row.
        let sizes = [(612.0, 792.0), (792.0, 612.0), (612.0, 792.0), (612.0, 792.0)];
        let scale = 0.25;
        let (rects, size) = place_pages(&sizes, 0.0, scale, 3, vec2(1000.0, 600.0));
        assert_eq!(rects.len(), 4);
        assert_eq!(rects[0].top(), rects[1].top());
        assert_eq!(rects[1].top(), rects[2].top());
        assert!(rects[0].right() < rects[1].left() && rects[1].right() < rects[2].left(), "left to right: {rects:?}");
        assert!(rects[3].top() > rects[0].bottom(), "next row below the tallest page");
        assert_eq!(rects[3].left(), rects[0].left(), "rows share columns");
        assert!((rects[1].width() - 792.0 * scale).abs() < 1e-3);
        assert!(size.x >= 1000.0 && size.y >= rects[3].bottom());
        // Each page's centre maps back to that page.
        for (i, r) in rects.iter().enumerate() {
            assert_eq!(nearest_page(&rects, r.center()), Some(i));
        }
        // Hostile page sizes and scales stay finite.
        let bad = [(f32::NAN, f32::INFINITY), (-1.0, 0.0), (1e30, 1e30)];
        for scale in [f32::NAN, 0.0, -1.0, 1e9] {
            let (rects, size) = place_pages(&bad, f32::NAN, scale, 0, vec2(f32::NAN, -1.0));
            assert_eq!(rects.len(), 3);
            assert!(size.x.is_finite() && size.y.is_finite());
            assert!(rects.iter().all(|r| r.min.x.is_finite() && r.max.y.is_finite()), "{rects:?}");
        }
    }

    #[test]
    fn texel_aligned_rect_snaps_the_origin_and_sizes_from_texture_pixels() {
        let layout = Rect::from_min_size(pos2(10.25, 20.75), vec2(80.0, 120.0));
        let visual = texel_aligned_rect(layout, vec2(161.0, 241.0), 2.0);

        assert_eq!(visual.min, pos2(10.5, 21.0));
        assert_eq!(visual.size(), vec2(80.5, 120.5));
    }

    /// 0.5 cm in points.
    const HALF_CM: f32 = 72.0 * 0.5 / 2.54;

    #[test]
    fn drawing_grid_starts_at_the_margins_and_stays_inside_them() {
        // Letter page with 1" margins: the text area is 468 x 648 pt from (72, 72).
        let body = doc4me_geom::Rect::new(72.0, 72.0, 468.0, 648.0);
        let (xs, ys) = drawing_grid(body, (HALF_CM, HALF_CM));
        assert_eq!(xs.first().copied(), Some(72.0));
        assert_eq!(ys.first().copied(), Some(72.0));
        assert!(xs.iter().all(|x| (72.0..=540.0).contains(x)), "{xs:?}");
        assert!(ys.iter().all(|y| (72.0..=720.0).contains(y)), "{ys:?}");
        // 0.5 cm apart, the same both ways: 468 pt holds 33 steps, 648 pt holds 45.
        assert_eq!(xs.len(), 34);
        assert_eq!(ys.len(), 46);
        for w in xs.windows(2).chain(ys.windows(2)) {
            assert!((w[1] - w[0] - HALF_CM).abs() < 0.01, "{w:?}");
        }
        // The document's own spacing, different across and down: 1/8 inch across, 1/4 inch down.
        let (xs, ys) = drawing_grid(body, (9.0, 18.0));
        assert_eq!((xs.len(), ys.len()), (53, 37));
        // A grid line that lands on the margin is kept.
        let (xs, _) = drawing_grid(doc4me_geom::Rect::new(0.0, 0.0, 100.0, 10.0), (25.0, 25.0));
        assert_eq!(xs, vec![0.0, 25.0, 50.0, 75.0, 100.0]);
    }

    #[test]
    fn drawing_grid_survives_hostile_sizes() {
        let r = doc4me_geom::Rect::new;
        for (body, step) in [
            (r(72.0, 72.0, 468.0, 648.0), 0.0),
            (r(72.0, 72.0, 468.0, 648.0), -5.0),
            (r(72.0, 72.0, 468.0, 648.0), f32::NAN),
            (doc4me_geom::Rect { x: f32::NAN, y: 0.0, w: f32::INFINITY, h: -10.0 }, HALF_CM),
        ] {
            let (xs, ys) = drawing_grid(body, (step, step));
            assert!(xs.is_empty() && ys.is_empty(), "{body:?} {step}");
        }
        let (xs, ys) = drawing_grid(r(0.0, 0.0, 1.0e9, 1.0e9), (HALF_CM, HALF_CM));
        assert_eq!((xs.len(), ys.len()), (DRAWING_GRID_MAX_LINES, DRAWING_GRID_MAX_LINES));
        // Zoomed far out, lines thin out instead of filling the page.
        let grid = doc4me_doc::DEFAULT_GRID;
        assert_eq!(drawing_grid_step(grid, PX_PER_PT), grid);
        assert_eq!(drawing_grid_step(HALF_CM, PX_PER_PT), HALF_CM);
        assert!(drawing_grid_step(grid, 0.1) * 0.1 >= DRAWING_GRID_MIN_PX);
        assert_eq!(drawing_grid_step(grid, 0.0), grid);
        assert_eq!(drawing_grid_step(grid, f32::NAN), grid);
        // A missing or broken spacing falls back to the spec's 1/8 inch.
        for bad in [0.0, -3.0, f32::NAN, f32::INFINITY] {
            assert_eq!(drawing_grid_step(bad, PX_PER_PT), grid);
        }
    }

    #[test]
    fn texel_aligned_rect_keeps_integer_pixel_pages_unchanged() {
        let layout = Rect::from_min_size(pos2(10.0, 20.0), vec2(80.0, 120.0));
        let visual = texel_aligned_rect(layout, vec2(160.0, 240.0), 2.0);

        assert_eq!(visual, layout);
    }

    /// A misspelled French word is one in the menu's language too.
    #[test]
    fn the_spelling_heading_is_in_the_interface_language() {
        let french = serde_json::json!({"kind": "spelling", "message": "Faute d\u{2019}orthographe possible", "lang": "fr"});
        assert_eq!(super::issue_heading(&french), "Possible spelling mistake");
        let grammar = serde_json::json!({"kind": "grammar", "message": "Repeated word: \"the\""});
        assert_eq!(super::issue_heading(&grammar), "Repeated word: \"the\"");
    }

    /// #692: a right-to-left paragraph mirrors the horizontal ruler's scale: the inch numbers
    /// count from the right margin, and reading a pointer position back inverts the mapping
    /// exactly, so the indent drags keep editing the same indents.
    #[test]
    fn the_ruler_scale_mirrors_for_right_to_left() {
        let (x0, scale, page_w, unit) = (100.0, 1.25, 612.0, 72.0);
        // 0 sits on the page's right edge and the inches rise leftward.
        assert_eq!(ruler_x(0.0, x0, scale, page_w, true), x0 + page_w * scale);
        assert_eq!(ruler_x(page_w, x0, scale, page_w, true), x0);
        // The inches count from the start margin, which is the right one: on an asymmetric page
        // (body from 72 to 468) 1 sits an inch left of the right body edge, mirroring left-to-right.
        let (body_x, body_right) = (72.0, 468.0);
        assert_eq!(ruler_x(body_x + unit, x0, scale, page_w, false), x0 + (body_x + unit) * scale);
        assert_eq!(ruler_x(page_w - body_right + unit, x0, scale, page_w, true), x0 + (body_right - unit) * scale);
        // Reading the pointer back inverts placing exactly, both ways: drags see the same indents.
        for rtl in [false, true] {
            for d in [0.0, 9.0, 72.0, 306.0, 612.0] {
                let x = ruler_x(d, x0, scale, page_w, rtl);
                assert!((ruler_d(x, x0, scale, page_w, rtl) - d).abs() < 1e-3, "rtl={rtl}: {x} reads back near {d}");
            }
        }

        // The marks: inches labelled from the start margin (the page edge counts backwards into
        // the margin, the margin itself has no mark), half inches the long ticks, ending on the
        // far page edge.
        let marks = ruler_marks(72.0, page_w, (unit, 8, 1), scale);
        let at = |d: f32| marks.iter().find(|(td, _)| (*td - d).abs() < 1e-4).map(|(_, m)| *m);
        assert_eq!(marks.first().map(|(d, _)| *d), Some(0.0));
        assert_eq!(marks.last().map(|(d, _)| *d), Some(page_w));
        assert_eq!(at(0.0), Some(RulerMark::Label(-1)));
        assert_eq!(at(72.0), None);
        assert_eq!(at(72.0 + unit), Some(RulerMark::Label(1)));
        assert_eq!(at(72.0 + 2.0 * unit), Some(RulerMark::Label(2)));
        assert_eq!(at(72.0 + unit / 2.0), Some(RulerMark::Tick(5.0)));
        assert_eq!(at(72.0 + unit / 8.0), Some(RulerMark::Tick(1.5)));
        // Zoomed out, sub-half-inch ticks drop out rather than smudge together.
        let coarse = ruler_marks(72.0, page_w, (unit, 8, 1), 0.3);
        assert!(!coarse.iter().any(|(_, m)| matches!(m, RulerMark::Tick(1.5))));
        assert!(coarse.iter().any(|(_, m)| matches!(m, RulerMark::Tick(3.0))));
        // Laid on screen, the same ticks run the other way when mirrored.
        let xs = |rtl| marks.iter().map(|(d, _)| ruler_x(*d, x0, scale, page_w, rtl)).collect::<Vec<_>>();
        assert!(xs(false).windows(2).all(|w| w[0] < w[1]));
        assert!(xs(true).windows(2).all(|w| w[0] > w[1]));
    }

    /// #692: Home › Paragraph › Right-to-Left Text Direction flips the ruler on screen: the
    /// inch numbers mirror about the page's centre and rise right-to-left.
    #[test]
    fn setting_a_paragraph_rtl_mirrors_the_ruler_numbers() {
        let ctx = egui::Context::default();
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "Hello"})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let mut t = 0.0;
        // The horizontal ruler's inch labels: (text, centre x).
        let mut labels = |a: &mut WordApp| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { time: Some(t), screen_rect: Some(screen), ..Default::default() };
            let out = ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            });
            // The first frames only install fonts; the canvas appears after them.
            let found = a.canvas.canvas_rect.as_ref().map_or_else(Vec::new, |area| {
                // Ruler labels sit in the strip above the canvas, right of the vertical ruler.
                out.shapes
                    .iter()
                    .filter_map(|clipped| match &clipped.shape {
                        egui::Shape::Text(text) if text.pos.y >= area.min.y - RULER && text.pos.y < area.min.y && text.pos.x >= area.min.x => {
                            Some((text.galley.text().to_owned(), text.pos.x + text.galley.size().x / 2.0))
                        }
                        _ => None,
                    })
                    .collect::<Vec<(String, f32)>>()
            });
            out.drop_without_applying_deltas();
            found
        };
        let inch =
            |labels: &[(String, f32)], n: &str| labels.iter().find(|(s, _)| s == n).map(|(_, x)| *x).unwrap_or_else(|| panic!("the ruler shows {n}"));
        // The first frames install fonts and lay the page out.
        for _ in 0..4 {
            labels(&mut a);
        }
        let centre = a.canvas.page_rects[a.session.page_hint].center().x;
        let before = labels(&mut a);
        let (before1, before2) = (inch(&before, "1"), inch(&before, "2"));
        assert!(before1 < centre && before1 < before2, "left to right: the numbers rise away from the left margin");

        a.run("para.rtl", json!({})).unwrap();
        let after = labels(&mut a);
        let (after1, after2) = (inch(&after, "1"), inch(&after, "2"));
        assert!(after1 > centre && after1 > after2, "right to left: the numbers rise away from the right margin");
        assert!((after1 - (2.0 * centre - before1)).abs() < 1.0, "1 mirrors about the page centre: {before1} → {after1}");
        assert!((after2 - (2.0 * centre - before2)).abs() < 1.0, "2 mirrors about the page centre: {before2} → {after2}");
    }

    #[test]
    fn the_page_in_view_follows_the_caret_while_it_is_on_screen() {
        let page = |x: f32, y: f32, h: f32| Rect::from_min_size(pos2(x, y), vec2(80.0, h));
        let at = |top: f32| egui::Rangef::new(top, top + 100.0);
        let one: Vec<Rect> = (0..4).map(|i| page(0.0, i as f32 * 110.0, 100.0)).collect();
        let bands = vec![(0.0, 100.0); 4];
        let caret = |p: usize, y: f32| Some((p, p as f32 * 110.0 + y, p as f32 * 110.0 + y + 10.0));
        assert_eq!(viewed_page(caret(1, 5.0), &one, &bands, egui::Rangef::new(0.0, 150.0)), 1);
        assert_eq!(viewed_page(caret(0, 5.0), &one, &bands, at(330.0)), 3, "the caret is off screen");
        assert_eq!(viewed_page(None, &one, &bands, at(220.0)), 2, "no caret: the top page");
        assert_eq!(viewed_page(None, &one, &bands, at(316.0)), 3, "4 points of page 2 is a sliver");
        assert_eq!(viewed_page(None, &one, &bands, at(300.0)), 2);
        assert_eq!(viewed_page(None, &one, &bands, at(900.0)), 3, "past the end");
        // Two columns, the last row not full, and pages of different heights in a row.
        let two = [page(0.0, 0.0, 100.0), page(90.0, 0.0, 100.0), page(0.0, 110.0, 100.0)];
        assert_eq!(viewed_page(None, &two, &bands, at(96.0)), 2);
        assert_eq!(viewed_page(None, &two, &bands, at(80.0)), 0);
        let uneven = [page(0.0, 0.0, 100.0), page(90.0, 0.0, 200.0), page(0.0, 210.0, 100.0)];
        assert_eq!(viewed_page(None, &uneven, &[(0.0, 100.0), (0.0, 200.0), (0.0, 100.0)], at(50.0)), 0);
        assert_eq!(viewed_page(None, &uneven, &[(0.0, 100.0), (0.0, 200.0), (0.0, 100.0)], at(196.0)), 2);
        assert_eq!(viewed_page(None, &[], &[], at(0.0)), 0);
    }

    #[test]
    fn hiding_white_space_stacks_page_bands_and_keeps_hit_testing() {
        let scale = 1.0;
        let sizes = [(612.0, 792.0); 3];
        let (rects, _) = place_pages(&sizes, 0.0, scale, 1, vec2(800.0, 600.0));
        // Body from 72 to 720 pt on every page.
        let bodies = [(72.0, 720.0); 3];
        let (moved, bands, h) = collapse_white_space(&rects, &bodies, scale, 600.0);
        assert_eq!(bands[0].0, 0.0, "first page keeps its top");
        assert_eq!(bands[2].1, 792.0, "last page keeps its bottom");
        assert_eq!(bands[1], (66.0, 726.0));
        // Bands abut with one seam, so the content is much shorter than three full pages.
        assert_eq!(moved[1].min.y + bands[1].0, moved[0].min.y + bands[0].1 + SEAM);
        assert!(h < rects[2].bottom() - 2.0 * 66.0 * 2.0);
        // A point inside page 2's band maps to that page and the right page coordinates.
        let p = pos2(moved[1].center().x, moved[1].min.y + 300.0);
        assert_eq!(page_at_index(&moved, p), Some(1));
        // Just above the seam is page 1's text area, just below is page 2's, though the rects overlap.
        let seam = moved[0].min.y + bands[0].1;
        assert_eq!(nearest_page(&moved, pos2(moved[0].center().x, seam - 2.0)), Some(0));
        assert_eq!(nearest_page(&moved, pos2(moved[0].center().x, seam + SEAM + 2.0)), Some(1));
        assert!(on_page_gap(&moved, &bands, pos2(moved[0].center().x, seam + 0.5)));
        assert!(!on_page_gap(&moved, &bands, pos2(moved[0].center().x, seam - 40.0)));
        // Hostile numbers never panic.
        let _ = collapse_white_space(&rects, &[(f32::NAN, f32::INFINITY), (-1e9, 1e9)], f32::NAN, f32::NAN);
        let _ = collapse_white_space(&[], &[], 1.0, 1.0);
    }

    fn page_at_index(rects: &[Rect], p: Pos2) -> Option<usize> {
        nearest_page(rects, p)
    }
}

#[cfg(test)]
#[path = "window_tests/canvas.rs"]
mod window_canvas;

#[cfg(test)]
#[path = "window_tests/canvas_markup.rs"]
pub(crate) mod window_canvas_markup;

#[cfg(test)]
#[path = "window_tests/comments_pane.rs"]
mod window_comments_pane;

#[cfg(test)]
#[path = "window_tests/canvas_overlays.rs"]
mod window_canvas_overlays;
