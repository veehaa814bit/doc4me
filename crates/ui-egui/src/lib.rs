//! Doc4Me's egui front end: a Word-style window (title bar with Quick Access Toolbar, ribbon,
//! rulers, page canvas, panes, status bar, Backstage, dialogs) over `doc4me-engine`.
//!
//! The UI is thin: it reads `Session` state and acts through [`WordApp::run`] (command ids), so
//! the menus, ribbon, shortcuts, control channel and MCP all reach the same behaviour.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

/// What the operating system says about light and dark. macOS and Windows answer through winit;
/// winit reports nothing on Linux, where the desktop portal does ([`desktop_theme`]). `None` means
/// nobody answered, not a preference.
fn system_theme(ctx: &egui::Context, desktop_dark: Option<bool>) -> Option<egui::Theme> {
    ctx.system_theme().or_else(|| desktop_dark.map(|dark| if dark { egui::Theme::Dark } else { egui::Theme::Light }))
}

/// An English UI string in the current interface language ([`i18n::t`]).
#[macro_export]
macro_rules! tl {
    ($s:expr) => {
        $crate::i18n::t($s)
    };
}

pub mod a11y;
pub mod a11y_pane;
pub mod agents;
mod announce;
pub mod async_saves;
pub mod autoscroll;
pub mod backstage;
pub mod band_motifs;
pub(crate) mod bullet_library;
pub mod canvas;
pub mod caret_glide;
pub mod chart_format_pane;
pub mod chrome;
pub mod citation_options;
pub mod cloud_drive;
pub mod colors;
mod column_ruler;
mod command_search;
mod comment_mark;
mod compare;
mod composition;
pub mod content_controls;
mod context_rows;
pub mod control;
mod control_ui;
#[cfg(test)]
mod control_ui_tests;
pub mod crop;
pub mod desktop_theme;
mod dialog_keys;
pub mod dialogs;
pub mod dialogs_bullet;
pub mod dialogs_chart;
pub mod dialogs_controls;
pub mod dialogs_custom_xml;
pub mod dialogs_data;
pub mod dialogs_forms;
pub mod dialogs_frameset;
pub mod dialogs_insert;
pub mod dialogs_keyboard;
pub mod dialogs_layout;
pub mod dialogs_link;
pub mod dialogs_lists;
pub mod dialogs_misc;
pub mod dialogs_notes;
pub mod dialogs_object;
pub mod dialogs_page;
pub mod dialogs_para;
pub mod dialogs_paragraph;
pub mod dialogs_properties;
mod dialogs_quick;
pub mod dialogs_refs;
pub mod dialogs_review;
pub mod dialogs_ribbon;
pub mod dialogs_smart_art;
pub mod dialogs_style;
pub mod dialogs_table_style;
pub mod dialogs_templates;
pub mod dialogs_tools;
pub mod dialogs_watermark;
pub mod dialogs_wphelp;
pub mod dictate;
mod doc_windows;
pub mod documents;
pub mod drag_readout;
mod equation_frame;
pub mod equation_tab;
mod field_clipboard;
mod field_names;
/// The built-in file browser, for desktops without a system file dialog (#576).
#[cfg(not(target_arch = "wasm32"))]
pub mod file_browser;
mod file_dialogs;
pub mod font_download;
mod font_notice;
mod font_pins;
pub mod form_fields;
pub mod format_panes;
pub mod frame;
pub mod get_addins;
mod gridlines;
pub mod guides;
pub mod hf_pane;
pub mod i18n;
pub mod icons;
mod ime_delete;
pub mod ink;
pub mod keys;
mod keytips;
mod language_names;
pub mod language_packs;
mod line_looks;
mod list_levels;
pub mod lists_pane;
pub mod md_source;
pub mod mini_toolbar;
mod nav_tree;
pub mod net;
pub mod number_select;
mod number_text;
pub mod numfield;
pub mod object_pane;
pub mod objects;
pub mod online_pictures;
pub mod options;
mod options_search;
pub mod panes;
mod paste_keys;
pub mod paste_picture;
pub mod pointer;
mod position_menu;
pub mod previews;
mod primary_selection;
pub mod print_page;
pub mod printer_options;
pub mod printer_papers;
pub mod printing;
mod qr;
pub mod read_aloud;
mod recent_files;
mod revision_tip;
pub mod ribbon;
pub mod ribbon_keys;
pub mod rtl;
pub mod ruler_indents;
mod ruler_tabs;
pub mod screen_clip;
mod screen_glyphs;
pub mod scroll;
pub mod selection_pane;
mod shape_gradient;
mod shape_line;
mod shape_menu;
pub mod spelling_pane;
pub mod style_format;
pub mod system_clipboard;
pub mod table_mouse;
pub mod table_pane;
pub mod table_pen;
pub mod table_resize;
pub mod table_ruler;
pub mod theme;
pub mod toc_options;
pub mod translator;
pub mod ui_commands;
pub mod updates;
pub mod widgets;
pub mod window_geometry;
pub mod windows;
pub mod wordart_menus;
mod zoom_anchor;
pub mod zotero;

use doc4me_engine::Session;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub use control::ControlRequest;
pub use file_dialogs::{FileDialogAnswer, FileDialogRequest, SaveTypes, open_filters, save_filters};

/// What the name of a file in [`Services::inbox`] starts with when it was picked as the page's
/// background picture rather than to be inserted.
pub const PAGE_PICTURE_INBOX: &str = "page-picture/";

/// The same for a picture picked for the open dialog: a QR code's logo, a watermark.
pub const DIALOG_PICTURE_INBOX: &str = "dialog-picture/";

/// Platform services injected by the host (file dialogs, file I/O).
#[derive(Default)]
pub struct Services {
    /// Pick a file to open; the argument says what for (`document`, `picture`).
    pub pick_open: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// Pick a path to save to, given a suggested name.
    pub pick_save: Option<Box<dyn Fn(&str) -> Option<String>>>,
    /// Desktop: show a native file dialog without blocking the UI thread (#94); used instead of
    /// `pick_open` / `pick_save` when set. The host sends the picked path (`Ok(None)` when
    /// cancelled) through the returned channel once the user answers, and wakes the UI; a dropped
    /// sender counts as cancelled. An `Err` says no system dialog could be shown, and the app shows
    /// its built-in file browser instead (#576). The app shows one dialog at a time ([`file_dialogs`]).
    pub file_dialog: Option<Box<dyn Fn(FileDialogRequest) -> std::sync::mpsc::Receiver<FileDialogAnswer>>>,
    /// Desktop, with File › Options › General › Open each file in one window only: whether another
    /// running copy of the app has this file open; its window is then brought to the front.
    pub show_open_file: Option<Box<dyn Fn(&str) -> bool>>,
    /// Web: open a file picker; the file arrives later through `inbox`.
    pub open_async: Option<Box<dyn Fn(&str)>>,
    /// Web: files (name, bytes) delivered asynchronously (picker, drag and drop).
    pub inbox: Option<Inbox>,
    /// Web: hand bytes to the browser as a download. An error means no download started (the
    /// browser can't tell the page whether the user then kept the file).
    pub download: Option<Box<dyn Fn(&str, &[u8]) -> Result<(), String>>>,
    /// Web: saves whose browser picker finishes after `download` returns.
    pub async_saves: Option<async_saves::AsyncSaves>,
    /// Web: told whether the document has unsaved changes after each pass, for the browser's
    /// leave-page guard (`beforeunload` runs between frames and can't ask the app).
    pub on_dirty: Option<Box<dyn Fn(bool)>>,
    /// Hand PDF bytes to the system's print flow. Web: the browser's print dialog on that PDF (no
    /// download, no intermediate file). Desktop: the PDF opens in the system's viewer (a temporary
    /// file), where the user prints (#15). An error means nothing was opened.
    pub print: Option<Box<dyn Fn(&[u8]) -> Result<(), String>>>,
    /// Discover system printers without blocking the UI thread.
    pub printers: Option<printing::Discover>,
    /// The papers a printer has, by its name: envelopes, photo papers and other forms of its own.
    pub print_papers: Option<printer_papers::Ask>,
    /// What a printer's driver offers for a job beside, by the printer's name: trays, kinds of paper, qualities.
    pub printer_options: Option<printer_options::Ask>,
    /// Windows: opens the driver's own settings window for a printer.
    pub printer_window: Option<printer_options::OpenWindow>,
    /// Submit a prepared PDF to the selected system printer.
    pub print_native: Option<printing::Submit>,
    /// Desktop: show the system's app chooser for a copy of a file (its name and contents) taken
    /// from the document; the answer says why it couldn't. The host makes the copy.
    pub open_with: Option<ui_commands::OpenWith>,
    /// Desktop: the picture on the system clipboard, if any — egui's paste only carries text
    /// (#45). Read when Paste finds no text; see [`paste_picture`].
    pub clipboard_picture: Option<Box<dyn Fn() -> Option<paste_picture::ClipboardPicture>>>,
    /// Requests to free web services (Online Pictures, Translate, Get Add-ins, Dictate's speech
    /// model): make `req` and answer on the returned channel, waking the UI. The desktop app uses
    /// the system's `curl`, the web app the browser. See [`net`].
    pub fetch: Option<Box<dyn Fn(net::FetchRequest) -> std::sync::mpsc::Receiver<net::FetchAnswer>>>,
    pub language_pack_root: Option<std::path::PathBuf>,
    /// Desktop: the app's own folder for the person's templates, used while File › Options names
    /// no folder that can be used. It is made when a template is first saved.
    pub templates_dir: Option<std::path::PathBuf>,
    /// Browse and open Google Drive or OneDrive documents. OAuth and network access remain in the
    /// host (desktop system browser or browser OAuth in the web app); this hook answers asynchronously.
    pub cloud_drive: Option<cloud_drive::CloudDriveHook>,
    /// Desktop: Home › Dictate. Listen to the microphone and recognise speech on the computer
    /// (whisper.cpp), sending events on the returned channel until the stop switch is set; an
    /// `Err` says it couldn't start. See [`dictate`].
    pub dictate: Option<Box<dyn Fn(dictate::DictationRequest) -> Result<dictate::Dictation, String>>>,
    /// Desktop: Insert › Screenshot › Screen Clipping. Start the system's screen clipping and
    /// answer on the returned channel once the user is done (`Ok(None)` when they cancelled),
    /// waking the UI; an `Err` says it couldn't start. See [`screen_clip`].
    pub screen_clip: Option<Box<dyn Fn() -> Result<std::sync::mpsc::Receiver<screen_clip::ScreenClip>, String>>>,
    /// Whether the system has animation effects on (Windows: Animation effects; macOS: Reduce
    /// motion; Linux and the BSDs: the desktop's setting; browsers: `prefers-reduced-motion`), or
    /// `None` when it doesn't say. What "Use system setting" follows ([`theme::Animations`]).
    /// Asked every frame, so a change in the system's settings shows at once: the host answers
    /// from memory and does any slow asking elsewhere. Without the hook, animation effects stay on.
    pub animations_enabled: Option<Box<dyn Fn() -> Option<bool>>>,
    /// Desktop: the text on the system clipboard, if any. Ctrl+V gets it from egui's paste event;
    /// the ribbon and context-menu Paste read it here (#584).
    pub clipboard_text: Option<Box<dyn Fn() -> Option<String>>>,
    /// Linux and the BSDs: put text on the primary selection, which a middle click in another
    /// program pastes. False when the system didn't take it. See [`primary_selection`].
    pub set_primary_text: Option<Box<dyn Fn(&str) -> bool>>,
    /// Desktop: the system clipboard in more formats than text (HTML, RTF, pictures), so copied
    /// objects reach other programs and other Doc4Me windows. See [`system_clipboard`].
    pub system_clipboard: Option<system_clipboard::SystemClipboard>,
    /// Web: keep a font the user added (stored file name, original bytes) for the next visit
    /// (#582). Desktop fonts are stored by the font database itself, in the app's font folder.
    pub store_font: Option<Box<dyn Fn(&str, &[u8])>>,
    /// Web: Load System Installed Fonts: asks the browser for the fonts installed on this computer, first
    /// those of the families given (`font_key`s of the fonts the document asks for and doesn't have).
    pub load_system_fonts: Option<Box<dyn Fn(std::collections::BTreeSet<String>)>>,
    /// Web: forget a stored font (its stored file name) once the user removes it.
    pub forget_font: Option<Box<dyn Fn(&str)>>,
    /// Desktop: File › Options › General › Make Doc4Me the default for Word documents (#295),
    /// only from that button (never a programmatic command). Windows opens the Settings app's
    /// Default apps page (apps can't set defaults themselves); Linux and BSD set it with
    /// `xdg-mime`. `None` (web, macOS) hides the button; macOS shows how to do it in Finder
    /// instead. An error means nothing changed.
    pub make_default_app: Option<Box<dyn Fn() -> Result<DefaultApp, String>>>,
}

/// What [`Services::make_default_app`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DefaultApp {
    /// The system's default-apps settings opened; the user picks Doc4Me there (Windows).
    SettingsOpened,
    /// Doc4Me is now the default app for Word documents (Linux, BSD).
    MadeDefault,
}

/// Files delivered asynchronously.
pub type Inbox = std::sync::Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>;

/// UI state that persists between runs (and that agents can read and set).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiState {
    pub tab: String,
    pub backstage: bool,
    pub backstage_page: String,
    /// File › Print settings (#641); not saved.
    #[serde(skip)]
    pub print: print_page::PrintSettings,
    pub ribbon_collapsed: bool,
    pub quick_access_toolbar: bool,
    /// Ribbon rows to show (1: tabs, 2: compact commands, 3: commands and group labels). `None`
    /// keeps the old `ribbon_collapsed` setting working and means the default three rows.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "deserialize_ribbon_rows")]
    pub ribbon_rows: Option<u8>,
    pub recent: Vec<String>,
    /// Whether to remember paths opened or saved for File › Home and Open.
    pub remember_recent: bool,
    /// Multilevel lists the user saved by name in Define New Multilevel List.
    #[serde(deserialize_with = "crate::dialogs_lists::lenient_saved_lists")]
    pub saved_lists: Vec<dialogs_lists::SavedList>,
    /// Symbols inserted from the Symbol dialog, most recent first (#321).
    pub recent_symbols: Vec<dialogs_insert::RecentSymbol>,
    /// Date and Time › Set as Default: the date picture, its language and whether it updates.
    pub date_time_format: String,
    pub date_time_language: String,
    pub date_time_update: bool,
    /// Colours picked in the Colors dialog (More Colors…), most recent first (#606).
    pub recent_colors: Vec<String>,
    /// Fonts chosen in a font box or the Font dialog, most recent first.
    /// Fonts pinned to the top of the font lists, in the order they were pinned.
    #[serde(deserialize_with = "font_pins::lenient")]
    pub pinned_fonts: Vec<String>,
    #[serde(deserialize_with = "widgets::lenient_recent_fonts")]
    pub recent_fonts: Vec<String>,
    /// Interface theme: light, dark, or follow the OS appearance (#115).
    pub theme: theme::Appearance,
    /// A faint Thai motif on the title bar and ribbon strip; none preserves the default appearance.
    pub band_motif: theme::BandMotif,
    /// The mouse pointer's arrow; other pointer shapes remain system-controlled.
    pub pointer: pointer::Pointer,
    /// Interface size in percent (#475): scales the whole interface on top of the system's
    /// display scale. Junk or out-of-range saved values read as 100 % or are clamped to 80–200 %.
    pub interface_size: theme::InterfaceSize,
    /// Animation effects (smooth scrolling, fades): on, off, or follow the system's setting, which
    /// is the default. An unknown saved value reads as the default.
    pub animations: theme::Animations,
    /// The dark-mode switch `ui.json` held before `theme` (#115): read once to migrate, never written.
    #[serde(rename = "dark", skip_serializing)]
    pub(crate) legacy_dark: Option<bool>,
    pub nav_tab: String,
    /// User name (File › Options) for comments and tracked changes. `None` keeps the default.
    pub author: Option<String>,
    /// Desktop: the main window's size and position, restored at the next launch.
    pub window: Option<window_geometry::WindowGeometry>,
    /// Interface language: `auto` (follow the system) or a code from [`i18n::LANGUAGES`].
    pub language: String,
    /// Editing preferences; the session owns them while running (see [`WordApp::prefs`]).
    pub editing: doc4me_engine::Prefs,
    /// Read Aloud speed (1 = normal) and whether it skips citations and bibliographies.
    pub read_aloud_rate: f32,
    pub read_aloud_skip_citations: bool,
    /// The Table of Contents content-control button opened by its keyboard shortcut; not saved.
    #[serde(skip)]
    pub toc_options_open: bool,
    /// The citation options button's second key in the Alt+Shift+F12 sequence; not saved.
    #[serde(skip)]
    pub citation_options_pending: bool,
    /// The context-aware citation options menu; not saved.
    #[serde(skip)]
    pub citation_options_open: bool,
    /// Show ribbon and Quick Access Toolbar KeyTips on Alt/F10 (#620).
    pub keytips_enabled: bool,
    /// Digits entered for a multi-key Quick Access Toolbar badge; never persisted.
    #[serde(skip)]
    pub keytip_prefix: String,
    /// Keytips (Alt) state; not persisted, it resets each session.
    #[serde(skip)]
    pub keytips: crate::keytips::Phase,
    /// Alt is held according to key or modifier events; never persisted.
    #[serde(skip)]
    pub alt_pressed: bool,
    /// Since the last Alt press, another key or a mouse button was pressed: the Alt release
    /// that follows ends a chord (Alt+click, Alt+drag column selection), not a keytip tap.
    #[serde(skip)]
    pub alt_chord_used: bool,
    /// View › Switch Modes: show pages dark (white text on black), kept between runs. Only the
    /// pages: the interface follows [`UiState::theme`] (#312).
    pub dark_page: bool,
    /// Whether the Navigation pane was open, so it is at the next launch too.
    pub nav_pane: bool,
    /// File › Options › Advanced › Numerals: the digits the page shows.
    pub numerals: doc4me_layout::NumeralMode,
    /// View › Text Boundaries: outline the text area of each page on screen.
    pub text_boundaries: bool,
    /// File › Options › Proofing: check spelling as you type (on, the default).
    pub check_spelling: bool,
    /// File › Options › Advanced › Animation: the caret glides to its new place and its blink
    /// fades, as Word's does on Windows (on, the default), or it jumps and blinks on and off
    /// (off).
    pub caret_animation: bool,
    /// How far the mouse wheel and the touchpad move the document.
    pub scroll_speed: scroll::ScrollSpeed,
    pub touchpad_scroll_speed: scroll::ScrollSpeed,
    /// What the status bar counts.
    pub status_count: ui_commands::StatusCount,
    /// Show File › Home when Doc4Me starts without a document.
    pub start_screen: bool,
    /// A file another running copy of Doc4Me has open is shown there instead of opening again.
    pub one_window_per_file: bool,
    /// Comments stand as markers at the page's edge where their balloons don't fit beside it.
    pub comment_markers: bool,
    /// Linux: the display server to use from the next start.
    pub display_server: ui_commands::DisplayServer,
    /// Where the user put the task panes: `left`, `right` or `float` by pane key.
    pub pane_docks: std::collections::BTreeMap<String, String>,
    /// Where the user left each floating task pane, `[x, y, width, height]` by pane key.
    pub pane_rects: std::collections::BTreeMap<String, [f32; 4]>,
    /// Task panes the user moved in front of others, by key; the rest keep their usual order.
    pub pane_order: Vec<String>,
    /// Snap selected pictures and shapes to nearby page, margin and object edges.
    pub alignment_guides: bool,
    /// Custom keyboard shortcuts (Customize Keyboard, #368); the session owns them while running.
    pub keyboard: doc4me_engine::KeyMap,
    /// WordPerfect-style offline command help display preferences.
    pub wp_help: dialogs_wphelp::HelpOptions,
    /// Custom ribbon tabs and groups, hidden tabs and the Quick Access Toolbar (Customize Ribbon,
    /// #379); the session owns them while running.
    pub ribbon: doc4me_engine::RibbonLayout,
    /// Caption labels the user added (References › Insert Caption › New Label), kept between
    /// runs like Word keeps them in its Normal template (#402).
    pub caption_labels: Vec<String>,
    /// The label Insert Caption used last, which it offers next time.
    pub last_caption_label: String,
    /// The Bullet Library's bullets (#11245); `None` (never changed) is the built-in library.
    #[serde(deserialize_with = "crate::bullet_library::lenient", skip_serializing_if = "Option::is_none")]
    pub bullet_library: Option<Vec<crate::dialogs_bullet::DefineBulletForm>>,
    /// Draw › Add Pen: the pens added to the pen gallery; the session owns them while running.
    /// Entries that aren't pens are dropped on reading.
    #[serde(deserialize_with = "doc4me_engine::cmd::draw::lenient_pens")]
    pub ink_pens: Vec<doc4me_engine::cmd::draw::CustomPen>,
    /// File › Options › General: initials for comments; empty = the user name's. The session
    /// owns them while running, like `author`.
    pub initials: String,
    /// The File › Options pane last shown ([`doc4me_engine::cmd::options::PANES`]).
    pub options_pane: String,
    /// File › Options › Advanced: how many recent documents File › Home and Open list (0–50).
    pub recent_count: usize,
    /// File › Options › General: show the mini toolbar over a selection.
    pub mini_toolbar: bool,
    /// File › Options › Display: print the page colour (off, as in Word).
    pub print_backgrounds: bool,
    /// File › Options › Display: update fields (dates, page numbers, SEQ…) before printing.
    pub update_fields_before_print: bool,
    /// The custom dictionary (File › Options › Proofing, Add to Dictionary), kept between runs.
    pub dictionary: Vec<String>,
    /// The Translator pane's service and target language.
    pub translator: translator::Settings,
    /// The add-ins installed from Get Add-ins: each pack's text, installed again at start-up.
    pub addins: Vec<String>,
    /// File › Options › Trust Center: Doc4Me may connect to online services (Online Pictures,
    /// Translate, Get Add-ins, Dictate's speech model and release checks. When off, every request
    /// through these services is blocked.
    pub online_services: bool,
    /// File › Options › Agents: the person lets AI agents use this window ([`agents`]). None of
    /// these has a command: only the person changes them.
    pub agents_allowed: bool,
    /// The folder agents open files from; empty: the default agent folder.
    pub agents_read_folder: String,
    /// The folder agents save files to; empty: the default agent folder.
    pub agents_write_folder: String,
    pub agents_when_closed: agents::WhenClosed,
    /// File › Options › Trust Center: the public OAuth client ID configured by the user for
    /// Google Drive. This is an identifier, never a client secret or access token.
    pub google_drive_client_id: String,
    /// File › Options › Trust Center: the public OAuth client ID configured by the user for
    /// OneDrive. This is an identifier, never a client secret or access token.
    pub onedrive_client_id: String,
    /// A build or deployment supplies this public ID, so the Trust Center doesn't expose a field
    /// that could override the configured Google Drive client.
    #[serde(skip)]
    pub google_drive_client_id_managed: bool,
    /// A build or deployment supplies this public ID, so the Trust Center doesn't expose a field
    /// that could override the configured OneDrive client.
    #[serde(skip)]
    pub onedrive_client_id_managed: bool,
    /// File › Options › General: ask once a day at start-up for newer Doc4Me releases.
    pub check_updates: bool,
    /// Whether the user has answered the one-time update-check permission prompt.
    pub update_asked: bool,
    /// The local date of the last release check (`YYYY-MM-DD`).
    pub update_checked_on: String,
    /// A release version the user chose to skip.
    pub update_skipped: String,
    /// Tell the user where to get fonts that a document needs but this computer lacks.
    pub font_download_notice: bool,
}

/// Most recent documents kept (File › Options › Advanced offers 0–50, as Word does).
pub const MAX_RECENT: usize = 50;
/// The longest AutoSave leaves changes unsaved while typing goes on with no pause: a crash or a
/// forced quit then loses half a minute at most (the soak test, stab-001, found everything since
/// the last pause lost).
pub const AUTOSAVE_MAX_WAIT_MS: f64 = 30_000.0;
/// Most custom dictionary words read back from `ui.json`.
pub const MAX_DICTIONARY: usize = 10_000;

impl Default for UiState {
    fn default() -> Self {
        UiState {
            tab: "Home".into(),
            backstage: false,
            backstage_page: "home".into(),
            print: print_page::PrintSettings::default(),
            ribbon_collapsed: false,
            quick_access_toolbar: true,
            ribbon_rows: None,
            recent: Vec::new(),
            remember_recent: true,
            saved_lists: Vec::new(),
            recent_symbols: Vec::new(),
            recent_colors: Vec::new(),
            recent_fonts: Vec::new(),
            pinned_fonts: Vec::new(),
            theme: theme::Appearance::default(),
            band_motif: theme::BandMotif::default(),
            pointer: pointer::Pointer::default(),
            interface_size: theme::InterfaceSize::default(),
            animations: theme::Animations::default(),
            legacy_dark: None,
            nav_tab: "headings".into(),
            author: None,
            window: None,
            language: i18n::AUTO.into(),
            editing: doc4me_engine::Prefs::default(),
            read_aloud_rate: 1.0,
            read_aloud_skip_citations: true,
            toc_options_open: false,
            citation_options_pending: false,
            citation_options_open: false,
            keytips_enabled: true,
            keytip_prefix: String::new(),
            keytips: crate::keytips::Phase::Off,
            alt_pressed: false,
            alt_chord_used: false,
            dark_page: false,
            nav_pane: false,
            numerals: doc4me_layout::NumeralMode::default(),
            text_boundaries: false,
            check_spelling: true,
            caret_animation: true,
            scroll_speed: Default::default(),
            touchpad_scroll_speed: Default::default(),
            status_count: Default::default(),
            start_screen: false,
            one_window_per_file: false,
            comment_markers: false,
            display_server: Default::default(),
            pane_docks: Default::default(),
            pane_rects: Default::default(),
            pane_order: Vec::new(),
            alignment_guides: true,
            keyboard: doc4me_engine::KeyMap::default(),
            wp_help: dialogs_wphelp::HelpOptions::default(),
            ribbon: doc4me_engine::RibbonLayout::default(),
            caption_labels: Vec::new(),
            last_caption_label: String::new(),
            date_time_format: String::new(),
            date_time_language: String::new(),
            date_time_update: false,
            bullet_library: None,
            ink_pens: Vec::new(),
            initials: String::new(),
            options_pane: "general".into(),
            recent_count: 12,
            mini_toolbar: true,
            print_backgrounds: false,
            update_fields_before_print: false,
            dictionary: Vec::new(),
            translator: translator::Settings::default(),
            addins: Vec::new(),
            online_services: true,
            agents_allowed: false,
            agents_read_folder: String::new(),
            agents_write_folder: String::new(),
            agents_when_closed: Default::default(),
            google_drive_client_id: String::new(),
            onedrive_client_id: String::new(),
            google_drive_client_id_managed: false,
            onedrive_client_id_managed: false,
            check_updates: false,
            update_asked: false,
            update_checked_on: String::new(),
            update_skipped: String::new(),
            font_download_notice: true,
        }
    }
}

impl UiState {
    /// Read `ui.json` leniently: a setting with a value of the wrong type (or a newer or older
    /// version's idea of it) falls back to its default instead of discarding every setting.
    /// `None` only when the file isn't a JSON object.
    pub fn from_json(bytes: &[u8]) -> Option<UiState> {
        let v: Value = serde_json::from_slice(bytes).ok()?;
        v.is_object().then(|| options::lenient(&v))
    }

    /// Current ribbon height, with older preferences using only `ribbonCollapsed` still honored.
    pub fn ribbon_rows(&self) -> u8 {
        self.ribbon_rows.filter(|rows| (1..=3).contains(rows)).unwrap_or(if self.ribbon_collapsed { 1 } else { 3 })
    }

    /// Set the 1–3 row display while keeping the old collapse flag compatible with existing code
    /// and saved preferences.
    pub fn set_ribbon_rows(&mut self, rows: u8) {
        let rows = rows.clamp(1, 3);
        self.ribbon_rows = Some(rows);
        self.ribbon_collapsed = rows == 1;
    }

    /// How many recent documents to list.
    pub fn recent_shown(&self) -> usize {
        self.recent_count.min(MAX_RECENT)
    }
}

fn deserialize_ribbon_rows<'de, D>(deserializer: D) -> Result<Option<u8>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(value.as_u64().filter(|rows| (1..=3).contains(rows)).map(|rows| rows as u8))
}

/// The application.
pub struct WordApp {
    language_pack_download: Option<language_packs::Download>,
    language_pack_refresh: Option<net::Pending>,
    language_pack_errors: std::collections::BTreeMap<String, String>,
    pub session: Session,
    pub ui: UiState,
    pub services: Services,
    /// File › Print: asynchronous native printer discovery and job state.
    pub printing: printing::State,
    print_feedback_seen: Option<printing::Feedback>,
    pub canvas: canvas::CanvasState,
    /// View › Window: the split pane and the other windows on the document.
    pub windows: windows::Windows,
    /// View Side by Side: the other document in the window.
    pub(crate) beside: Option<compare::Beside>,
    /// The documents' own windows, and which one is active.
    pub(crate) doc_windows: doc_windows::DocWindows,
    /// The number of the window on the document being drawn, when it isn't the first one
    /// ([`windows::show_others`]), and whether it was closed by command.
    pub(crate) view_window: Option<u32>,
    pub(crate) close_view: bool,
    /// Insert › Screenshot › Screen Clipping in progress.
    pub(crate) screen_clip: Option<screen_clip::Clipping>,
    /// Insert › Online Pictures, while its window is open.
    pub(crate) online_pictures: Option<online_pictures::Browser>,
    /// The Translator pane (Review › Translate), while it is open.
    pub(crate) translator: Option<translator::Translator>,
    /// Get Add-ins, while its window is open.
    pub(crate) addins_store: Option<get_addins::Store>,
    /// Home › Dictate, while it runs.
    pub(crate) dictation: Option<dictate::Active>,
    /// The notice that an opened document's font isn't installed and is drawn with Sarabun.
    pub(crate) font_notice: Option<String>,
    /// Documents already checked for the optional missing-font notice.
    pub(crate) font_notice_seen: Vec<u64>,
    /// Whether the host asked to show the missing-font notice on opened files.
    pub(crate) font_notices: bool,
    /// Content control frames, check boxes and lists on the page.
    pub controls: content_controls::ControlUi,
    /// Legacy form fields on the page: clicks, lists and text boxes in a protected form.
    pub forms: form_fields::FormUi,
    pub dialog: Option<dialogs::Dialog>,
    /// The Colors dialog (More Colors…), shown above any other dialog (#606).
    pub colors: Option<colors::ColorsDialog>,
    /// The Restrict Editing pane (#412).
    pub restrict: dialogs_review::RestrictPane,
    /// Review › Spelling & Grammar: the issue its pane is on.
    pub spelling: Option<spelling_pane::SpellingForm>,
    /// References › Manage Table of Contents.
    pub lists_pane: lists_pane::ListsPane,
    /// Layout › Selection Pane is open.
    pub selection_pane: bool,
    pub status_msg: Option<(String, f64)>,
    pub(crate) field_clipboard: field_clipboard::FieldClipboard,
    /// Selections put on the primary selection so far, by any window.
    pub(crate) primary_offers: u64,
    pub previews: previews::Previews,
    /// Media key of the picture a pending Change Picture replaces (#147).
    pub change_picture_target: Option<String>,
    /// Modify Style › Format…: the scratch document its dialog formats.
    pub style_scratch: Option<style_format::StyleScratch>,
    /// Web: a recipient list was asked for (Select Recipients › Use an Existing List…), so the
    /// next text file from the picker loads as recipients instead of opening (#240).
    pub recipient_list_pending: bool,
    /// Mail Merge Helper › Header Options: the header source whose field names the next data
    /// source opened there takes (`mailings.recipients` `headerSource`).
    pub(crate) header_source: Option<String>,
    /// The release check and banner, available in native desktop builds.
    pub(crate) updates: updates::UpdateState,
    /// Whether this process has run first-start update checks.
    update_started: bool,
    /// The font database's [`generation`](doc4me_fonts::FontDb::generation) last seen: when
    /// fonts are added or removed (by any route) the font lists and the layout are refreshed.
    font_generation: u64,
    /// A file picked for the open dialog (Templates and Add-ins › Attach…, Organizer ›
    /// Browse…); the dialog takes it on its next frame.
    pub(crate) dialog_pick: Option<String>,
    /// The Navigation pane's search box.
    pub(crate) nav_search: panes::NavSearch,
    pub(crate) nav_tree: nav_tree::NavTree,
    /// Alternative text still being typed.
    pub(crate) alt_draft: Option<a11y_pane::AltDraft>,
    /// Why the last File › Export wrote nothing, said on the Export page (it covers the status bar).
    pub(crate) export_error: String,
    /// Why the last open or save asked for on a File page didn't happen, said on that page.
    pub(crate) page_error: String,
    /// macOS: the window has no title bar; leave room for the traffic lights.
    pub integrated_titlebar: bool,
    control_rx: Option<std::sync::mpsc::Receiver<ControlRequest>>,
    shot_token: u64,
    queued_shots: Vec<(u64, f64, u32)>,
    pending_shots: Vec<PendingShot>,
    /// The window pictures taken since the last frame, by token.
    taken_shots: std::sync::Arc<std::sync::Mutex<Vec<(u64, std::sync::Arc<egui::ColorImage>)>>>,
    agents: Option<agents::Agents>,
    /// An agent's input is being played: the folders it is kept to, and the frames left.
    acting: Option<(std::sync::Arc<doc4me_engine::file_access::AutomationRoots>, u8)>,
    /// The frame that last played input from a control channel.
    automated_at: Option<u64>,
    pub(crate) synthetic: Vec<egui::Event>,
    /// What the control channel carries from frame to frame.
    pub(crate) control: control_ui::Pending,
    /// The synthetic touch (`ui.touch`) the pointer follows, as egui-winit does for a real one.
    pub(crate) touch_pointer: Option<u64>,
    /// Badge rects recorded during layout for the current keytip phase (cleared by `logic`, painted by `show`).
    pub(crate) keytip_rects: Vec<(egui::Rect, String)>,
    /// Where the list a keytip opened (Review › Show Comments, P1) shows its letters.
    pub(crate) keytip_menu_at: Option<egui::Pos2>,
    styled: bool,
    /// The CJK face order the installed UI fonts use (Chinese first, or Japanese first).
    fonts_hans: bool,
    /// Whether the installed UI fonts include an installed CJK fallback font (#241).
    fonts_system_cjk: bool,
    /// CJK text is (about to be) on screen in a non-CJK interface, e.g. the language names in
    /// File ▸ Options: load the installed CJK fallback font if no embedded face covers it.
    pub(crate) want_system_cjk: bool,
    /// Document faces the interface borrows for what people wrote in scripts its own fonts lack (see [`screen_glyphs`]).
    pub(crate) borrowed_faces: Vec<std::sync::Arc<doc4me_fonts::FontFace>>,
    pub(crate) screen_glyphs: screen_glyphs::ScreenGlyphs,
    fonts_frames: u32,
    /// The effective interface theme last installed in egui ([`theme::apply`]).
    applied_theme: Option<theme::Appearance>,
    /// The desktop's light/dark choice, watched while the app runs (Linux has no winit answer).
    desktop_theme: desktop_theme::DesktopTheme,
    /// The last answer [`desktop_theme`] gave, so a frame that asks costs nothing.
    desktop_dark: Option<bool>,
    /// The interface language whose editing language the session last got ([`i18n::Lang::editing_lang`]).
    applied_editing: Option<i18n::Lang>,
    /// What the system last said about its animation effects ([`Services::animations_enabled`]).
    system_animations: Option<bool>,
    /// Whether the processor draws the window ([`WordApp::set_software_drawing`]).
    software_drawing: bool,
    /// Whether egui's own animations were last switched on or off ([`theme::apply_animations`]).
    applied_animations: Option<bool>,
    /// egui's zoom factor in the pass before, which the screen's size in this one is measured with.
    pass_zoom: Option<f32>,
    pub frame_ms: f64,
    /// Frames laid out since the start (`ui.inspect` reports it, for frame rates).
    pub frames: u64,
    /// When this frame began ([`Self::logic`]).
    frame_start: f64,
    /// The last frame that read a key or typed text: how long the app took over it, from the
    /// frame's start to its drawing done (what the graphics card then shows is not included),
    /// and how many such frames there have been.
    pub key_frame_ms: f64,
    pub key_frames: u64,
    /// The same for the last frame, whatever it read.
    pub frame_cpu_ms: f64,
    /// The window title last sent; a viewport command schedules a repaint, so only send changes.
    sent_title: String,
    /// The last full-screen state sent to or reported by the OS window.
    sent_full_screen: bool,
    seen_full_screen: Option<bool>,
    pub quit_requested: bool,
    pub autosave: bool,
    pub word_count: (u64, usize),
    pub(crate) char_count: (Option<(u64, bool, ui_commands::StatusCount)>, usize),
    /// Focus: the ribbon is dropped down over the hidden one's place.
    pub(crate) ribbon_dropped: bool,
    /// App choosers being shown for embedded files.
    pub(crate) open_with: Vec<std::sync::mpsc::Receiver<Result<(), String>>>,
    /// Missing fonts for the current layout, shared by the status bar and font boxes.
    pub missing_fonts: crate::chrome::MissingFontsMemo,
    last_autosave: f64,
    /// When AutoSave first saw the current unsaved changes ([`AUTOSAVE_MAX_WAIT_MS`]).
    dirty_since: Option<f64>,
    /// The tab shown before the Equation tab came up (restored when editing ends).
    pub(crate) equation_prev_tab: Option<String>,
    /// SmartArt Text Pane: the item last focused (Promote, Demote and Add Shape act on it) and
    /// the item being typed in (its keystrokes join one undo step).
    pub smart_art_item: Option<usize>,
    pub(crate) smart_art_typing: Option<usize>,
    /// The tab shown before Outline view brought up the Outlining tab (restored when it closes).
    pub(crate) outline_prev_tab: Option<String>,
    /// Zotero commands in flight (`ui.zotero.*`).
    pub zotero: zotero::ZoteroLink,
    /// File › Open: cloud provider links and the current asynchronous Drive request.
    pub(crate) cloud_drive: cloud_drive::State,
    pub(crate) recent_files: recent_files::RecentFiles,
    /// The selected remote item for the document currently open in the editor.
    cloud_target: Option<cloud_drive::CloudFile>,
    /// Remote save waiting for Google Drive or OneDrive to finish.
    cloud_save: Option<CloudSaveInFlight>,
    next_cloud_save_ticket: u64,
    /// The egui context, once the first frame has run (background work wakes the UI with it).
    pub(crate) ctx: Option<egui::Context>,
    /// Read Aloud: the start of the sentence the caret was last moved to, and the last error shown.
    pub(crate) read_aloud_at: Option<doc4me_engine::doc::Pos>,
    pub(crate) read_aloud_error: Option<String>,
    /// The file AutoSave may write for the document shown.
    autosave_file: documents::AutoSaveFile,
    /// Tells a paste shortcut the shell sent nothing for.
    paste_keys: paste_keys::PasteKeys,
    /// Web: saves whose browser picker hasn't finished yet.
    saves_in_flight: Vec<SaveInFlight>,
    /// Web: a command held by the Save Changes prompt until its save finishes.
    awaiting_save: Option<AwaitingSave>,
    /// The document the window shows ([`Self::sync_document`]), and what it keeps for the others.
    shown_document: u64,
    parked: std::collections::HashMap<u64, documents::Parked>,
    /// Quitting: the documents (and their revisions) the user has said not to save.
    quit_unsaved: Vec<(u64, u64)>,
    /// The document an open file dialog was asked from.
    pub(crate) pick_document: Option<u64>,
    /// The file dialog the host is showing, and what its answer is for ([`file_dialogs`]).
    file_dialog: Option<file_dialogs::PendingDialog>,
    /// The built-in file browser, when it is open, and the folder it showed last (#576).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) file_browser: file_browser::State,
    /// File › Info: the property field being typed in and the document revision after its last
    /// keystroke, so one visit's keystrokes make a single undo step (and anything else in
    /// between, such as an Undo, starts a new one).
    pub(crate) info_editing: Option<(&'static str, u64)>,
    /// Whether the local recovery store has finished its first scan.
    recovery_seen: bool,
    /// Another document than the one the window started with was made or opened.
    chose_document: bool,
    /// Visits to Markdown Source so far: each has a text field of its own.
    pub(crate) md_source_visit: u64,
}

/// The answer to "Do you want to save changes?" (`ui.saveChanges`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveChoice {
    Save,
    DontSave,
    Cancel,
}

/// How Save in the Save Changes prompt went.
enum PromptSave {
    /// Written, keeping everything: the held-back command may run.
    Saved,
    /// Not saved (a format that doesn't keep everything); the command is cancelled.
    NotSaved,
    /// Web: the browser's save picker finishes later.
    Later(u64),
}

/// Web: a save the browser's picker hasn't finished.
struct SaveInFlight {
    ticket: u64,
    name: String,
    document: u64,
    marked_saved: bool,
}

/// Web: the command a Save Changes prompt holds back until its picker save ends.
struct AwaitingSave {
    ticket: u64,
    then: String,
    params: Value,
    document: u64,
    rev: u64,
}

struct CloudSaveInFlight {
    ticket: u64,
    document: u64,
    revision: u64,
    name: String,
}

impl SaveChoice {
    pub fn parse(s: &str) -> Option<SaveChoice> {
        Some(match s {
            "save" => SaveChoice::Save,
            "dontSave" => SaveChoice::DontSave,
            "cancel" => SaveChoice::Cancel,
            _ => return None,
        })
    }
}

/// Commands that move neither the caret nor the text, so the view stays where the user is reading.
const KEEP_VIEW: &[&str] = &[
    "file.save",
    "file.saveAs",
    "file.saveTemplate",
    "file.exportPdf",
    "file.exportPng",
    "file.exportJpeg",
    "file.printPdf",
    "file.print",
    "file.printMarkup",
    "file.properties",
    "file.info",
    "file.rename",
    "file.privacy",
    "file.privacyOptions",
    "file.setAuthor",
    "file.compatibility",
    "file.encrypt",
    "file.share",
    "file.options",
    "object.saveEmbedded",
    "table.viewGridlines",
];

impl WordApp {
    pub fn new(session: Session, services: Services) -> Self {
        // Tests never start the system's speech program (which would speak on the developer's
        // machine, and answer at a time the test can't know): the player holds each sentence.
        #[cfg(test)]
        let session = {
            let mut session = session;
            session.has_windows = true;
            session.read_aloud.backend = doc4me_engine::speech::Backend::Hold;
            session
        };
        // Numeral › System follows the system locale, found here rather than in layout.
        if let Some(tag) = sys_locale::get_locale() {
            doc4me_engine::set_system_locale(&tag);
        }
        WordApp {
            shown_document: session.document_id(),
            parked: Default::default(),
            quit_unsaved: Vec::new(),
            pick_document: None,
            session,
            ui: UiState::default(),
            services,
            printing: printing::State::default(),
            print_feedback_seen: None,
            canvas: canvas::CanvasState::default(),
            windows: windows::Windows::default(),
            beside: None,
            doc_windows: Default::default(),
            view_window: None,
            close_view: false,
            screen_clip: None,
            online_pictures: None,
            translator: None,
            addins_store: None,
            dictation: None,
            font_notice: None,
            font_notice_seen: Vec::new(),
            font_notices: false,
            controls: Default::default(),
            forms: Default::default(),
            dialog: None,
            colors: None,
            restrict: Default::default(),
            spelling: None,
            lists_pane: Default::default(),
            selection_pane: false,
            status_msg: None,
            field_clipboard: Default::default(),
            primary_offers: 0,
            previews: previews::Previews::default(),
            integrated_titlebar: false,
            control_rx: None,
            shot_token: 0,
            queued_shots: Vec::new(),
            pending_shots: Vec::new(),
            taken_shots: Default::default(),
            agents: None,
            acting: None,
            automated_at: None,
            synthetic: Vec::new(),
            control: Default::default(),
            touch_pointer: None,
            keytip_rects: Vec::new(),
            keytip_menu_at: None,
            styled: false,
            fonts_hans: false,
            fonts_system_cjk: false,
            want_system_cjk: false,
            borrowed_faces: Vec::new(),
            screen_glyphs: Default::default(),
            fonts_frames: 0,
            applied_theme: None,
            // Inert until the app binary calls `watch_desktop_theme`.
            desktop_theme: desktop_theme::DesktopTheme::default(),
            desktop_dark: None,
            applied_editing: None,
            system_animations: None,
            software_drawing: false,
            applied_animations: None,
            pass_zoom: None,
            frame_ms: 0.0,
            frames: 0,
            frame_start: 0.0,
            key_frame_ms: 0.0,
            key_frames: 0,
            frame_cpu_ms: 0.0,
            sent_title: String::new(),
            language_pack_download: None,
            language_pack_refresh: None,
            language_pack_errors: Default::default(),
            sent_full_screen: false,
            seen_full_screen: None,
            quit_requested: false,
            autosave: true,
            word_count: (0, 0),
            char_count: (None, 0),
            ribbon_dropped: false,
            open_with: Vec::new(),
            missing_fonts: Default::default(),
            last_autosave: 0.0,
            dirty_since: None,
            equation_prev_tab: None,
            smart_art_item: None,
            smart_art_typing: None,
            outline_prev_tab: None,
            zotero: zotero::ZoteroLink::default(),
            cloud_drive: cloud_drive::State::default(),
            recent_files: Default::default(),
            cloud_target: None,
            cloud_save: None,
            next_cloud_save_ticket: 1,
            ctx: None,
            read_aloud_at: None,
            read_aloud_error: None,
            autosave_file: Default::default(),
            paste_keys: Default::default(),
            saves_in_flight: Vec::new(),
            awaiting_save: None,
            change_picture_target: None,
            style_scratch: None,
            recipient_list_pending: false,
            header_source: None,
            updates: updates::UpdateState::default(),
            update_started: false,
            font_generation: doc4me_fonts::FontDb::global().generation(),
            dialog_pick: None,
            nav_search: panes::NavSearch::default(),
            nav_tree: Default::default(),
            alt_draft: None,
            export_error: String::new(),
            page_error: String::new(),
            file_dialog: None,
            #[cfg(not(target_arch = "wasm32"))]
            file_browser: file_browser::State::default(),
            info_editing: None,
            recovery_seen: false,
            chose_document: false,
            md_source_visit: 0,
        }
    }

    pub fn with_control(mut self, rx: std::sync::mpsc::Receiver<ControlRequest>) -> Self {
        self.control_rx = Some(rx);
        self
    }

    /// Preferences to save between runs: the UI state plus the current user name and editing
    /// preferences.
    pub fn prefs(&self) -> UiState {
        let mut ui = self.ui.clone();
        ui.author = Some(self.session.author.clone());
        ui.initials = self.session.initials.clone();
        ui.dictionary = doc4me_engine::proof::user_dictionary();
        ui.editing = self.session.prefs.clone();
        ui.read_aloud_rate = self.session.read_aloud.rate();
        ui.read_aloud_skip_citations = self.session.read_aloud.skip_citations;
        ui.dark_page = self.session.view.dark_mode;
        ui.nav_pane = self.session.view.nav_pane;
        ui.numerals = self.session.view.numeral;
        ui.text_boundaries = self.session.view.text_boundaries;
        ui.check_spelling = self.session.view.proofing;
        ui.keyboard = self.session.keymap.clone();
        ui.ribbon = self.session.ribbon.clone();
        ui.ink_pens = self.session.view.draw.pens.clone();
        ui
    }

    /// Restore preferences saved by [`WordApp::prefs`].
    pub fn apply_prefs(&mut self, ui: UiState) {
        self.ui = ui;
        self.ui.backstage = false;
        // As in Word, the app starts on Home, not on the tab it was closed with.
        self.ui.tab = "Home".into();
        // A `ui.json` from before the theme setting: its dark-mode switch picks Dark or Light.
        if let Some(dark) = self.ui.legacy_dark.take() {
            self.ui.theme = if dark { theme::Appearance::Dark } else { theme::Appearance::Light };
        }
        // The session owns the name from here on; `prefs` copies it back when saving.
        // A name the user cleared stays blank.
        if let Some(author) = self.ui.author.take().filter(|name| name.is_empty() || !name.trim().is_empty()) {
            self.session.author = author;
        }
        self.session.initials = std::mem::take(&mut self.ui.initials).chars().take(doc4me_engine::cmd::options::MAX_INITIALS_CHARS).collect();
        for w in std::mem::take(&mut self.ui.dictionary).iter().take(MAX_DICTIONARY) {
            let w = w.trim();
            if !w.is_empty() && w.chars().count() <= doc4me_engine::cmd::options::MAX_WORD_CHARS {
                doc4me_engine::proof::add_word(w);
            }
        }
        // An older version listed the names of files picked in the browser, which open nothing.
        if cfg!(target_arch = "wasm32") {
            self.ui.recent.clear();
        }
        self.session.prefs = std::mem::take(&mut self.ui.editing);
        if self.session.prefs.default_zoom.is_some() {
            self.session.apply_document_zoom();
        }
        if let Some(folder) = self.session.prefs.proof_packs.remove("pt") {
            self.session.prefs.proof_packs.entry("pt-br".into()).or_insert(folder);
        }
        self.session.apply_default_font_to_blank();
        doc4me_engine::proof::set_local_packs(self.session.prefs.proof_packs.clone());
        doc4me_engine::proof::set_dictionaries_folder(self.session.prefs.dictionaries_folder.as_deref().map(std::path::PathBuf::from));
        // Words other programs added to the dictionary file since; a missing or damaged file costs
        // nothing but those.
        if let Some(file) = &self.session.prefs.custom_dictionary {
            match doc4me_engine::custom_dict::load(std::path::Path::new(file)) {
                Ok(words) => words.iter().for_each(|w| doc4me_engine::proof::add_word(w)),
                Err(e) => log::warn!("the custom dictionary: {e}"),
            }
        }
        self.session.read_aloud.set_rate(self.ui.read_aloud_rate);
        self.session.read_aloud.skip_citations = self.ui.read_aloud_skip_citations;
        self.session.view.dark_mode = self.ui.dark_page;
        self.session.view.nav_pane = self.ui.nav_pane;
        self.session.view.numeral = self.ui.numerals;
        self.session.view.text_boundaries = self.ui.text_boundaries;
        self.session.view.proofing = self.ui.check_spelling;
        // Keys for commands this version doesn't have are dropped.
        self.session.keymap = std::mem::take(&mut self.ui.keyboard);
        let reg = self.session.registry.clone();
        self.session.keymap.retain_known(&reg);
        // So are ribbon and toolbar commands.
        self.session.ribbon = std::mem::take(&mut self.ui.ribbon);
        self.session.ribbon.retain_known(&reg);
        self.session.view.draw.pens = std::mem::take(&mut self.ui.ink_pens);
        get_addins::reinstall(self);
    }

    /// Run a command the user asked for (ribbon, shortcut, Backstage, file drop). Close on a
    /// document with unsaved changes first asks Save / Don't Save / Cancel, and the command runs once that is answered (`ui.saveChanges`).
    pub fn run(&mut self, id: &str, params: Value) -> Result<Value, String> {
        if let Some(result) = number_select::route(self, id, &params) {
            return result;
        }
        if id == "file.recover" && params.as_object().is_none_or(|p| p.is_empty()) {
            self.ui.backstage = true;
            self.ui.backstage_page = "recover".into();
        }
        if let Some(r) = self.show_open_file(id, &params) {
            return Ok(r);
        }
        // Closing the document shown is Close, which asks about its changes; with `id` or `force`
        // the engine closes it without asking.
        let id = if id == "file.closeDocument" && discards_document(id, &params) { "file.close" } else { id };
        // With several windows on the document (View › New Window), Close closes this one alone.
        if id == "file.close" && params.as_object().is_none_or(|p| p.is_empty()) {
            if let Some(n) = self.view_window {
                self.close_view = true;
                return Ok(json!({"closedWindow": n}));
            }
            if windows::close_first(self).is_some() {
                return Ok(json!({"closedWindow": 1}));
            }
        }
        // Insert › Text from File asks for a document when the user hasn't supplied a path.
        // So does Insert › Object, which puts the document's contents in too.
        if matches!(id, "insert.textFromFile" | "insert.object") && params.get("path").is_none() && widgets::enabled(self, id) {
            self.pick_text_from_file();
            return Ok(json!({"pending": if id == "insert.object" { "insertObject" } else { "insertTextFromFile" }}));
        }
        // 3D Models without a file picks one first (no undo step for asking).
        if id == "insert.model3d" && params.get("path").is_none() && params.get("data").is_none() && widgets::enabled(self, id) {
            self.pick_model3d();
            return Ok(json!({"pending": "insertModel3d"}));
        }
        // A button whose command needs input the user hasn't given yet opens its dialog (#240).
        if let Some(name) = input_dialog(id, &params)
            && widgets::enabled(self, id)
        {
            self.dialog = dialogs::Dialog::open(name, self);
            return Ok(json!({"pending": name}));
        }
        // Others open the pane, the menu or the File page where it is given.
        if params.as_object().is_none_or(|p| p.is_empty())
            && widgets::enabled(self, id)
            && let Some(result) = command_search::open_place(self, id)
        {
            return result;
        }
        if flushes_comment_drafts(id, &params) {
            panes::flush_comment_drafts(self);
        }
        if self.awaiting_save.is_some() && discards_document(id, &params) {
            self.status(tl!("Waiting for the save to finish…"));
            return Ok(json!({"pending": "save"}));
        }
        if (self.session.dirty || self.save_unconfirmed() || panes::has_drafts(self, self.session.document_id())) && discards_document(id, &params) {
            let name =
                self.session.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.title_stem());
            self.dialog = Some(dialogs::Dialog::SaveChanges {
                name,
                then: id.to_string(),
                params,
                document: self.session.document_id(),
                message: String::new(),
            });
            return Ok(json!({"pending": "saveChanges"}));
        }
        // The ribbon and context-menu Paste commands send no text: read the system clipboard's, as
        // Ctrl+V's paste event carries it (#584).
        let mut params = params;
        // All but Keep Text Only also get the clipboard's HTML and RTF: a Doc4Me copy (ours or
        // another window's) or another program's formatted content.
        let pastes =
            matches!(id, "edit.paste" | "edit.pasteText" | "edit.pasteMerge" | "edit.pasteIntoCells" | "edit.pasteNestedTable" | "edit.pasteSpecial");
        // (A caller that passes them has said what to paste: the clipboard isn't read.)
        let rich_given = params.get("html").is_some() || params.get("rtf").is_some();
        let doc4me_copy = pastes && id != "edit.pasteText" && system_clipboard::add_rich(self, &mut params);
        if pastes
            && !rich_given
            && params.get("text").is_none()
            && let Some(text) = self.services.clipboard_text.as_ref().and_then(|f| f()).filter(|t| !t.is_empty())
            && let Some(o) = params.as_object_mut()
        {
            // Picture files copied in a file manager reach us as their paths: paste the pictures,
            // as Ctrl+V does.
            if id == "edit.paste"
                && !doc4me_copy
                && self.session.math.is_none()
                && let Some(r) = paste_picture::paste_named(self, &text)
            {
                return r;
            }
            o.insert("text".into(), Value::String(text));
        }
        // Paste without system clipboard text: a picture there is newer than our own copy (copying
        // here replaces the clipboard), so it wins (#45), unless the clipboard holds a Doc4Me
        // copy, whose picture is only for other programs, or formatted text. Text that only names
        // the picture (a browser's Copy Image adds its address) doesn't come before it either.
        if matches!(id, "edit.paste" | "edit.pasteMerge" | "edit.pasteNestedTable")
            && !rich_given
            && !doc4me_copy
            && doc4me_engine::cmd::paste::picture_first(&params)
        {
            let status = self.status_msg.clone();
            match paste_picture::paste(self) {
                // A picture that can't be read, with its address as text: the text then.
                Some(Err(_)) if params.get("text").is_some() => self.status_msg = status,
                Some(r) => return r,
                None => {}
            }
        }
        let previous_selection = self.session.sel.clone();
        let empty_comment = id == "review.newComment" && params.get("text").and_then(Value::as_str).is_none_or(|t| t.trim().is_empty());
        let applied = widgets::applied_font(id, &params);
        // A selection the user makes brings back a mini toolbar that was put away, also over the same text (Ctrl+A in
        // a document that holds the match alone).
        if id.starts_with("select.") || (id.starts_with("caret.") && params.get("extend").and_then(Value::as_bool) == Some(true)) {
            self.canvas.mini_dismissed = None;
        }
        // Find goes to a match to show it, from the dialog, the ribbon or a shortcut alike.
        let searched = matches!(id, "edit.find" | "edit.findNext" | "edit.findPrevious" | "edit.replace");
        let mut r = self.execute_user(id, params);
        // The clipboard can hold what no paste reads (a copied file, a sound): that isn't empty.
        if pastes && (self.services.system_clipboard.is_some() || self.services.clipboard_picture.is_some()) {
            r = r.map_err(|e| {
                if e != "the clipboard is empty" {
                    return e;
                }
                let e = tl!("There is nothing on the clipboard that can be pasted here.").to_string();
                self.status(e.clone());
                e
            });
        }
        if searched {
            mini_toolbar::put_away_if_moved(self, &previous_selection);
        }
        if let (Ok(_), Some(name)) = (&r, applied) {
            widgets::push_recent_font(&mut self.ui.recent_fonts, &name);
        }
        if empty_comment
            && let Ok(v) = &r
            && let Some(comment) = v.get("id").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
        {
            panes::type_in_new_comment(self, comment);
        }
        // Proofing opens its pane; scripts keep the structured result.
        if matches!(id, "review.spelling" | "review.editor")
            && let Ok(v) = &r
        {
            self.spelling = Some(spelling_pane::SpellingForm::new(self, v.clone()));
        }
        if matches!(id, "insert.picture" | "insert.icon" | "insert.onlinePicture") {
            self.select_inserted_picture(&r);
        }
        if self.session.sel != previous_selection {
            self.canvas.number_sel = None;
        }
        // Copy and Cut hand the copy to the system clipboard, whatever ran them (keys, ribbon,
        // context menu, command search).
        if matches!(id, "edit.copy" | "edit.cut") && r.as_ref().is_ok_and(|v| v.get("copied").and_then(Value::as_bool) == Some(true)) {
            system_clipboard::publish(self);
        }
        // Check Accessibility shows its findings in the Accessibility pane, kept up to date there.
        if id == "file.accessibility" && r.is_ok() {
            self.session.view.accessibility_pane = true;
        }
        // Match Fields and Check for Errors show what they found.
        if let Ok(v) = &r
            && let Some(d) = dialogs::Dialog::report(id, v)
        {
            self.dialog = Some(d);
        }
        r
    }

    /// Run a command for a script or an agent (control channel, MCP bridge): never asks first.
    /// UI-level commands (`ui.*`) are handled here, the rest by the engine.
    pub fn execute(&mut self, id: &str, params: Value) -> Result<Value, String> {
        // A pending Change Picture only survives until the next action (#147).
        if !matches!(id, "ui.changePicture" | "picture.change" | "insert.picture") {
            self.change_picture_target = None;
        }
        if !matches!(id, "ui.openRecipientList" | "mailings.recipients") {
            self.recipient_list_pending = false;
        }
        if let Some(r) = self.ui_command(id, &params) {
            return r;
        }
        if let Some(result) = language_packs::command(self, id, &params) {
            if let Err(error) = &result {
                self.status(error.clone());
            }
            return result;
        }
        if id == "file.autosave" {
            return self.set_autosave(&params);
        }
        if let Some(r) = table_pen::toggle(self, id, &params) {
            return r;
        }
        let ctx = self.ctx.clone();
        if let Some(r) = zotero::command(self, id, &params, ctx.as_ref()) {
            if let Err(e) = &r {
                self.status(e.clone());
            }
            return r;
        }
        if id == "file.save" && params.get("path").is_none() && self.cloud_target.as_ref().and_then(Self::cloud_save_name).is_some() {
            return self.save_cloud_document(&params);
        }
        // Web: saving and exporting become downloads.
        if self.services.download.is_some() && matches!(id, "file.save" | "file.saveAs" | "file.exportPdf" | "file.exportPng" | "file.exportJpeg") {
            // Text typed in Markdown Source goes into the document first, as for the engine's save.
            doc4me_engine::cmd::md_source::apply(&mut self.session);
            let name = params.get("path").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| self.default_save_name());
            let name = if id == "file.exportPdf" && !name.to_ascii_lowercase().ends_with(".pdf") { format!("{name}.pdf") } else { name };
            let radio_warning = doc4me_engine::cmd::file::radio_export_warning(&self.session.doc, &name, &params)?;
            let lower = name.to_ascii_lowercase();
            let name = if id == "file.exportJpeg" && !lower.ends_with(".jpg") && !lower.ends_with(".jpeg") { format!("{name}.jpg") } else { name };
            // A save with a password encrypts this and later saves (`file.save`'s `password`).
            if matches!(id, "file.save" | "file.saveAs")
                && let Some(pw) = params.get("password").filter(|v| !v.is_null())
            {
                if !doc4me_engine::io::can_encrypt(&name) || pw.as_str().is_none_or(str::is_empty) {
                    return Err("only Word documents (.docx, .docm, .dotx, .dotm) can be saved with a password, and it can't be empty".into());
                }
                self.session.run("file.encrypt", &json!({"password": pw})).map_err(|e| e.to_string())?;
            }
            // A copy in the clear of a document that has a password is never handed to the browser.
            if matches!(id, "file.save" | "file.saveAs")
                && let Err(why) = doc4me_engine::cmd::file::check_keeps_password(&self.session, &name)
            {
                self.status(why.clone());
                return Err(why);
            }
            let core = &self.session.doc.core;
            let stamps = (self.session.doc.settings.zoom, core.last_modified_by.clone(), core.created.clone(), core.modified.clone(), core.revision);
            // A save is a save, download or not: advance the revision and modified stamp (#262).
            if matches!(id, "file.save" | "file.saveAs") {
                self.session.stamp_save();
            }
            // Word documents are encrypted with the document's password, if it has one.
            let password =
                if matches!(id, "file.save" | "file.saveAs") { self.session.password.as_ref().map(doc4me_engine::Password::as_str) } else { None };
            let opts = doc4me_engine::cmd::file::export_options(&self.session, &params);
            let written = doc4me_engine::io::save_bytes_with(&name, &self.session.doc, password, &opts);
            // A save that never happened leaves no stamps.
            let restore = |doc: &mut doc4me_doc::Document, stamps| {
                (doc.settings.zoom, doc.core.last_modified_by, doc.core.created, doc.core.modified, doc.core.revision) = stamps;
            };
            let bytes = match written {
                Ok(bytes) => bytes,
                Err(e) => {
                    restore(&mut self.session.doc, stamps);
                    return Err(e);
                }
            };
            // A ticket left over from an unrelated download (for example Save Picture) isn't this
            // document save.
            let saves = self.services.async_saves.clone();
            if let Some(saves) = &saves {
                let _ = saves.take_started();
            }
            if let Some(d) = &self.services.download
                && let Err(e) = d(&name, &bytes)
            {
                if let Some(saves) = &saves {
                    let _ = saves.take_started();
                }
                let msg = i18n::fmt(tl!("Couldn't download {name}: {error}"), &[("name", &name), ("error", &i18n::reason(&e))]);
                log::error!("download of {name} failed: {e}");
                self.status(msg.clone());
                restore(&mut self.session.doc, stamps);
                return Err(msg);
            }
            // An export is a copy, and so is a save in a format that doesn't keep everything (a
            // page image, plain text): the document itself still has unsaved changes.
            let marked_saved = matches!(id, "file.save" | "file.saveAs") && keeps_everything(&name) && radio_warning.is_none();
            if marked_saved {
                self.session.dirty = false;
            } else {
                // The document itself wasn't saved: it keeps the stamps it had.
                restore(&mut self.session.doc, stamps);
            }
            if let Some(ticket) = saves.as_ref().and_then(async_saves::AsyncSaves::take_started) {
                let document = self.session.document_id();
                self.saves_in_flight.push(SaveInFlight { ticket, name: name.clone(), document, marked_saved });
                return Ok(json!({"downloaded": name, "bytes": bytes.len(), "pendingSave": ticket}));
            }
            return Ok(json!({"downloaded": name, "bytes": bytes.len()}));
        }
        if id == "review.resolveComment" {
            panes::flush_discussion(self, self.session.document_id(), &params);
        }
        let old_path = (id == "file.rename").then(|| self.session.path.clone()).flatten();
        let stroke_step = self.steps_over_a_stroke(id, &params);
        let document = self.session.document_id();
        let r = self.session.run(id, &params).map_err(|e| e.to_string());
        if r.is_ok() {
            table_pen::remember(self, id, &params);
        }
        self.chose_document |= self.session.document_id() != document;
        self.sync_document();
        // A Markdown file edited in the formatted view was written out again, not kept as it was.
        if let Ok(v) = &r
            && v.get("rewritten").and_then(Value::as_bool) == Some(true)
        {
            self.status(tl!("Saved. Edits in the formatted view meant writing the Markdown out again, so its own layout wasn't kept."));
        }
        // An explicit save to the document's own file lets AutoSave keep writing there.
        if let Ok(v) = &r
            && matches!(id, "file.save" | "file.saveAs")
            && v.get("saved").and_then(Value::as_bool) == Some(true)
            && v.get("path").and_then(Value::as_str).map(std::path::Path::new) == self.session.path.as_deref()
        {
            self.autosave_file.allow(self.session.path.as_ref());
            self.cloud_target = None;
        }
        // A document read from a file here can have AutoSave turned on; one made from bytes that
        // only name a file can't, until it is saved.
        if r.is_ok() && id == "file.open" && params.get("path").is_some_and(Value::is_string) {
            let from_bytes = params.get("data").is_some_and(Value::is_string);
            self.autosave_file.known = if from_bytes { None } else { self.session.path.clone() };
        }
        // A rename keeps the document and its AutoSave target; Recent keeps only the new path.
        if r.is_ok()
            && let Some(old) = old_path.filter(|old| self.session.path.as_ref() != Some(old))
        {
            let file = &mut self.autosave_file;
            for path in [&mut file.allowed, &mut file.known] {
                if path.as_ref() == Some(&old) {
                    *path = self.session.path.clone();
                }
            }
            let old = old.to_string_lossy();
            self.ui.recent.retain(|recent| recent != &old);
        }
        if let Ok(v) = &r {
            self.keep_web_font(id, &params, v);
        }
        if matches!(id, "review.newComment" | "review.reply")
            && let Some(comment) = r.as_ref().ok().and_then(|v| v.get("id")?.as_u64()).and_then(|n| u32::try_from(n).ok())
        {
            panes::forget_drafts(self, comment);
        }
        self.after_command(id, r.is_ok() && stroke_step);
        if let Err(e) = &r {
            self.status(e.clone());
        }
        r
    }

    /// Web: store a font added from bytes, or forget the removed ones ([`Services::store_font`]).
    fn keep_web_font(&self, id: &str, params: &Value, result: &Value) {
        match id {
            "font.add" => {
                if let (Some(store), Some(file), Some(data)) =
                    (&self.services.store_font, result.get("file").and_then(Value::as_str), params.get("data").and_then(Value::as_str))
                    && let Some(bytes) = doc4me_engine::cmd::insert::base64_decode(data)
                {
                    store(file, &bytes);
                }
            }
            "font.remove" => {
                if let Some(forget) = &self.services.forget_font {
                    for f in result.get("removed").and_then(Value::as_array).into_iter().flatten() {
                        if let Some(file) = f.get("file").and_then(Value::as_str) {
                            forget(file);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// Fonts were added or removed (a command, the web shell loading stored fonts): lay out
    /// again and refresh the font lists and their previews.
    fn watch_fonts(&mut self, ctx: &egui::Context) {
        let db = doc4me_fonts::FontDb::global();
        let generation = db.generation();
        if generation == self.font_generation {
            return;
        }
        self.font_generation = generation;
        self.session.relayout();
        self.previews.fonts_changed(ctx, db.user_fonts().iter().flat_map(|f| f.families()));
        ctx.request_repaint();
    }

    /// Answer the Save Changes prompt: Save (through Save As for a new document) and carry on,
    /// carry on without saving, or cancel. A browser picker keeps the command pending until it ends.
    fn answer_save_changes(&mut self, choice: SaveChoice) -> Result<Value, String> {
        let Some(dialogs::Dialog::SaveChanges { then, params, document, .. }) = self.dialog.take() else {
            return Err("no Save Changes prompt is open".into());
        };
        if document != self.session.document_id() {
            return Err("the document the prompt asked about has been replaced".into());
        }
        if choice == SaveChoice::Cancel {
            self.quit_unsaved.clear();
        }
        let go = match choice {
            SaveChoice::Cancel => false,
            SaveChoice::DontSave => {
                if let Err(e) = self.session.discard_recovery_copy() {
                    log::warn!("recovery: {e}");
                }
                if then == "file.exit" {
                    self.quit_unsaved.push((document, self.session.rev()));
                }
                true
            }
            // A new document: ask where through Save As; the command runs once that has saved,
            // which with the desktop's non-blocking dialog is on a later frame (#94).
            SaveChoice::Save if self.save_needs_name() => {
                return match self.save_as(file_dialogs::AfterSave::Continue { then, params, document }) {
                    file_dialogs::Asked::Done(r) => r,
                    file_dialogs::Asked::Pending => Ok(json!({"pending": "saveAs"})),
                    file_dialogs::Asked::Busy => Ok(json!({"done": false})),
                };
            }
            SaveChoice::Save => match self.save_for_prompt() {
                // The file is written, but not a comment's text that the document refused.
                Ok(PromptSave::Saved) if panes::has_drafts(self, document) => {
                    let error = panes::flush_comment_drafts(self).unwrap_or_default();
                    return Err(self.prompt_again(
                        i18n::fmt(tl!("What you typed in a comment isn't saved: {error}"), &[("error", &i18n::reason(&error))]),
                        then,
                        params,
                        document,
                    ));
                }
                Ok(PromptSave::Saved) => true,
                Ok(PromptSave::NotSaved) => false,
                Ok(PromptSave::Later(ticket)) => {
                    let rev = self.session.rev();
                    self.awaiting_save = Some(AwaitingSave { ticket, then, params, document, rev });
                    self.status(tl!("Waiting for the save to finish…"));
                    return Ok(json!({"pending": "save"}));
                }
                Err(error) => return Err(self.save_failed(&error, then, params, document)),
            },
        };
        if !go {
            return Ok(json!({"done": false}));
        }
        self.execute_user(&then, params).map(|r| json!({"done": true, "result": r}))
    }

    /// Whether Save has to ask for a file first: a new document, or one opened from a format that
    /// is only read (a binary Word file, a web archive). Its file is left as it is.
    pub(crate) fn save_needs_name(&self) -> bool {
        if self.services.download.is_some() || self.cloud_target.is_some() {
            return false;
        }
        self.session
            .path
            .as_ref()
            .is_none_or(|p| p.extension().is_some_and(|e| ["doc", "dot", "mht", "mhtml"].iter().any(|read_only| e.eq_ignore_ascii_case(read_only))))
    }

    /// [`WordApp::execute`] for something the user did: a document that turns out to be
    /// password-protected asks for the password (and opens with it) instead of failing (#55).
    pub(crate) fn execute_user(&mut self, id: &str, params: Value) -> Result<Value, String> {
        // A toolbar button supplies no arguments. Use the Print page's current settings
        // and picker, leaving explicit print jobs and automation on the engine path (#6121).
        if id == "file.printPdf"
            && params.as_object().is_some_and(|p| p.is_empty())
            && !cfg!(target_arch = "wasm32")
            && crate::widgets::enabled(self, id)
        {
            return self.pick_print_pdf();
        }
        if id == "file.save" && self.session.path.is_some() && params.as_object().is_some_and(|p| p.is_empty()) && self.save_needs_name() {
            return match self.save_as(file_dialogs::AfterSave::Nothing) {
                file_dialogs::Asked::Done(r) => r,
                file_dialogs::Asked::Pending => Ok(json!({"pending": "saveAs"})),
                file_dialogs::Asked::Busy => Ok(json!({"saved": false})),
            };
        }
        let opens = matches!(id, "file.open" | "file.newFromTemplate");
        let retry = opens.then(|| params.clone());
        // On a File page the refusal belongs on the page: it covers the status bar.
        let page = self.ui.backstage
            && (opens || matches!(id, "file.save" | "file.saveAs" | "file.saveTemplate"))
            && params.get("copy").and_then(Value::as_bool) != Some(true);
        if page {
            self.page_error.clear();
        }
        let r = self.execute(id, params);
        let retry_path = retry.as_ref().and_then(|p| p.get("path")).and_then(Value::as_str).map(str::to_string);
        if let (Err(e), Some(params)) = (&r, retry)
            && doc4me_engine::io::needs_password(e)
        {
            let path = params.get("path").and_then(Value::as_str).unwrap_or("");
            let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
            self.dialog =
                Some(dialogs::Dialog::Password { name, command: id.to_string(), params, password: Default::default(), message: String::new() });
            return Ok(json!({"pending": "password"}));
        }
        if let Err(e) = &r {
            let said = match retry_path.filter(|p| !p.is_empty()) {
                Some(path) => self.report_open_failure(&path, e),
                None => e.clone(),
            };
            if page {
                self.page_error = said;
            }
        }
        r
    }

    /// Say on the status bar which file wouldn't open and why, whatever handed it over (a File
    /// page, the command line, a drop, another program). Returns the message.
    pub fn report_open_failure(&mut self, path: &str, error: &str) -> String {
        log::warn!("{path}: {error}");
        // Some causes begin with the path, which the message has already.
        let cause = error.strip_prefix(path).and_then(|e| e.strip_prefix(": ")).unwrap_or(error);
        let said = i18n::fmt(tl!("Couldn't open {path}: {error}"), &[("path", path), ("error", &i18n::reason(cause))]);
        self.status(said.clone());
        said
    }

    /// Open a file the system handed over: a double-click in the file manager, the command line, a
    /// drop. As in Word a template starts a new document there; File › Open opens the template.
    pub fn open_from_platform(&mut self, path: &str, data: Option<&str>) -> Result<Value, String> {
        let mut params = json!({"path": path});
        if let Some(data) = data {
            params["data"] = json!(data);
        }
        let template = std::path::Path::new(path)
            .extension()
            .and_then(std::ffi::OsStr::to_str)
            .is_some_and(|e| ["dotx", "dotm", "dot"].iter().any(|t| e.eq_ignore_ascii_case(t)));
        if template {
            params["replaceBlank"] = json!(true);
            return self.run("file.newFromTemplate", params);
        }
        self.run("file.open", params)
    }

    /// Open for a file another running copy of the app has: that window comes to the front. Two
    /// windows on one file mix edits up, and the last one saved replaces the other's. `None` opens
    /// the file as usual.
    fn show_open_file(&mut self, id: &str, params: &Value) -> Option<Value> {
        let show = self.services.show_open_file.as_ref()?;
        let path = params.get("path").and_then(Value::as_str).filter(|_| id == "file.open" && params.get("data").is_none())?;
        if params.get("remote").and_then(Value::as_bool) == Some(true) || self.session.find_open(std::path::Path::new(path)).is_some() || !show(path)
        {
            return None;
        }
        self.ui.backstage = false;
        Some(json!({"alreadyOpen": true, "path": path}))
    }

    /// Copy path in the recent documents' menu: the whole path as text, only of a document on the list.
    fn copy_recent_path(&mut self, path: Option<&str>) -> Result<Value, String> {
        let path = path.filter(|p| !p.is_empty()).ok_or("`path` must name a document on the recent list")?;
        if !self.ui.recent.iter().any(|r| r == path) {
            return Err(tl!("The document is no longer on the recent list.").into());
        }
        let Some(ctx) = &self.ctx else { return Err(tl!("Couldn't copy the document path.").into()) };
        ctx.copy_text(path.to_string());
        self.status(tl!("Copied the document path"));
        Ok(json!({"copied": true}))
    }

    /// Save before New/Open/Close (and the mailings that replace the document): true once the
    /// document is safely written. A save in a format that doesn't keep everything (a page
    /// image, plain text) writes a copy and leaves the document unsaved, so it doesn't count:
    /// the command is cancelled and the document stays.
    fn save_for_prompt(&mut self) -> Result<PromptSave, String> {
        let v = self.execute("file.save", json!({}))?;
        if let Some(ticket) = v.get("pendingSave").and_then(Value::as_u64) {
            return Ok(PromptSave::Later(ticket));
        }
        let saved = v.get("saved").and_then(Value::as_bool) == Some(true) || v.get("downloaded").is_some();
        if !self.safely_saved(saved) {
            return Ok(PromptSave::NotSaved);
        }
        Ok(match v.get("pendingSave").and_then(Value::as_u64) {
            Some(ticket) => PromptSave::Later(ticket),
            None => PromptSave::Saved,
        })
    }

    /// Whether a save before New/Open/Close counts: it happened, and kept everything.
    fn safely_saved(&mut self, saved: bool) -> bool {
        if saved && self.session.dirty {
            self.status(tl!("That format doesn't keep everything, so the document is still open. Save it as a Word document (.docx) to go on."));
            return false;
        }
        saved
    }

    /// A browser picker save isn't confirmed until writing and closing has succeeded.
    fn save_unconfirmed(&self) -> bool {
        let document = self.session.document_id();
        self.saves_in_flight.iter().any(|save| save.marked_saved && save.document == document)
    }

    fn prompt_name(&self) -> String {
        self.session.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| self.title_stem())
    }

    fn save_failed(&mut self, error: &str, then: String, params: Value, document: u64) -> String {
        let name = self.prompt_name();
        let message = i18n::fmt(
            tl!("Couldn't save {name}, so it is still open and nothing was lost: {error}"),
            &[("name", &name), ("error", &i18n::reason(error))],
        );
        log::error!("save from the Save Changes prompt failed: {error}");
        self.prompt_again(message, then, params, document)
    }

    fn prompt_again(&mut self, message: String, then: String, params: Value, document: u64) -> String {
        self.status(message.clone());
        if document == self.session.document_id() {
            let name = self.prompt_name();
            self.dialog = Some(dialogs::Dialog::SaveChanges { name, then, params, document, message: message.clone() });
        }
        message
    }

    /// Read saves completed by the browser since the last frame.
    fn settle_async_saves(&mut self) {
        let Some(saves) = self.services.async_saves.clone() else { return };
        for (ticket, outcome) in saves.take_finished() {
            if let Some(i) = self.saves_in_flight.iter().position(|save| save.ticket == ticket) {
                let save = self.saves_in_flight.swap_remove(i);
                match &outcome {
                    async_saves::SaveOutcome::Saved => log::info!("saved {} through the save picker", save.name),
                    async_saves::SaveOutcome::Cancelled | async_saves::SaveOutcome::Failed(_) => {
                        if save.marked_saved {
                            let _ = self.session.with_document(save.document, |s| s.dirty = true);
                        }
                    }
                }
                if let async_saves::SaveOutcome::Failed(error) = &outcome {
                    let msg = i18n::fmt(tl!("Couldn't download {name}: {error}"), &[("name", &save.name), ("error", &i18n::reason(error))]);
                    log::error!("the save picker couldn't save {}: {error}", save.name);
                    self.status(msg);
                }
            }
            let Some(wait) = self.awaiting_save.take_if(|pending| pending.ticket == ticket) else { continue };
            if self.show_document(wait.document).is_err() {
                log::info!("the document a held-back {} was for has been closed; dropped", wait.then);
                continue;
            }
            match outcome {
                async_saves::SaveOutcome::Saved if !self.session.dirty && self.session.rev() == wait.rev && !self.save_unconfirmed() => {
                    if let Err(e) = self.execute_user(&wait.then, wait.params) {
                        self.status(e);
                    }
                }
                async_saves::SaveOutcome::Saved => {
                    let name = self.prompt_name();
                    self.dialog = Some(dialogs::Dialog::SaveChanges {
                        name,
                        then: wait.then,
                        params: wait.params,
                        document: wait.document,
                        message: String::new(),
                    });
                }
                async_saves::SaveOutcome::Cancelled => {
                    let name = self.prompt_name();
                    let message = i18n::fmt(tl!("Saving {name} was cancelled, so it is still open and nothing was lost."), &[("name", &name)]);
                    self.prompt_again(message, wait.then, wait.params, wait.document);
                }
                async_saves::SaveOutcome::Failed(error) => {
                    self.save_failed(&error, wait.then, wait.params, wait.document);
                }
            }
        }
    }

    /// The window's close button (or the system) asked to quit. Returns true to let the window
    /// close; with unsaved changes it asks first and returns false.
    pub fn close_requested(&mut self) -> bool {
        if self.printing.busy() {
            return false;
        }
        panes::flush_comment_drafts(self);
        if self.close_first_window() {
            return false;
        }
        if self.quit_requested || !self.has_unsaved_documents() {
            return true;
        }
        self.ask_before_quit();
        false
    }

    pub fn poll_printing(&mut self, ctx: &egui::Context) {
        self.printing.poll(ctx);
        if self.ui.backstage && self.ui.backstage_page == "print" {
            print_page::update_papers(self, false, Some(ctx));
        }
        if self.print_feedback_seen != self.printing.message {
            self.print_feedback_seen = self.printing.message.clone();
            (self.printing.told, self.printing.old_news) = (false, false);
            let Some(message) = self.printing.message.clone() else { return };
            self.status(printing::feedback(&message, |text| i18n::t(text).to_string()));
            // Once a job is away the document is back, as after Save; a failure stays on the Print
            // page beside the settings that may put it right.
            if matches!(message, printing::Feedback::Submitted(_)) && self.ui.backstage && self.ui.backstage_page == "print" {
                self.ui.backstage = false;
                self.canvas.want_focus = true;
            }
            // The File page hides the status bar.
            self.printing.told = !self.ui.backstage;
        }
    }

    /// Run a command for a pointer gesture on the page: the pointer shows where the user is
    /// working, so the view stays there instead of going to the caret.
    pub(crate) fn run_keep_view(&mut self, id: &str, params: Value) -> Result<Value, String> {
        let before = std::mem::replace(&mut self.canvas.keep_view, true);
        let r = self.run(id, params);
        self.canvas.keep_view = before;
        r
    }

    /// Whether Undo or Redo is about to take back or bring back one pen stroke and nothing else: the
    /// caret stays where it is in the text, so the view stays on the drawing.
    fn steps_over_a_stroke(&self, id: &str, params: &Value) -> bool {
        match id {
            "edit.undo" => self.session.stroke_step_keeps_selection(false),
            "edit.undoTo" if doc4me_engine::p::u64(params, "count") == Some(1) => self.session.stroke_step_keeps_selection(false),
            "edit.redo" => self.session.stroke_step_keeps_selection(true),
            _ => false,
        }
    }

    fn after_command(&mut self, id: &str, stroke_step: bool) {
        options::sync(self);
        self.canvas.caret_visible_since = now_ms();
        if id == "view.outline" {
            self.ui.nav_tab = "headings".into();
        }
        if matches!(id, "view.readColumnWidth" | "view.readTextSize" | "view.readLineSpacing") {
            self.canvas.read_force_reflow = true;
        }
        if id == "view.readMode" {
            self.canvas.read_first_visible = None;
        }
        // Drawing leaves the caret where it was: following it would pull the view off the ink. So
        // do saving, exporting, printing and the document's properties; and with the whole story
        // selected (Select All) its end is not what the user is looking at.
        let whole_story = id == "select.all" || (!self.session.sel.is_collapsed() && self.session.selects_whole_story());
        if self.canvas.keep_view || stroke_step || whole_story {
            self.canvas.scroll_to_caret = false;
        } else if !KEEP_VIEW.contains(&id) && !["ui.", "view.", "document.", "format.state", "draw."].iter().any(|p| id.starts_with(p)) {
            self.canvas.scroll_to_caret = true;
        }
        self.handle_requests();
        if self.ui.remember_recent
            && let Some(p) = self.session.path.as_deref().and_then(recent_files::entry)
            && self.ui.recent.first() != Some(&p)
        {
            self.ui.recent.retain(|r| *r != p);
            self.ui.recent.insert(0, p);
            self.ui.recent.truncate(MAX_RECENT);
        }
        if !self.session.status.is_empty() {
            // Engine messages are English; the catalog translates the ones it knows.
            let s = std::mem::take(&mut self.session.status);
            #[cfg(test)]
            i18n::pseudo::note_status(&s);
            let s = tl!(&s).to_string();
            self.status(s);
        }
        if matches!(id, "table.deleteTable")
            || (self.canvas.table_tool == Some(crate::table_pen::TableTool::Erase) && self.session.sel.focus.path.cell().is_none())
        {
            crate::table_pen::stop(self);
        }
    }

    /// What the commands run since asked of the UI.
    pub(crate) fn handle_requests(&mut self) {
        for req in std::mem::take(&mut self.session.ui_requests) {
            self.handle_request(&req);
        }
    }

    /// Requests commands make of the UI (open a dialog…).
    fn handle_request(&mut self, req: &Value) {
        // Asked for by a document that isn't shown here: it is answered in that document's window,
        // and by no window when it has none. The one shown is left alone.
        if let Some(doc) = req.get("document").and_then(Value::as_u64).filter(|d| *d != self.session.document_id()) {
            self.beside_in_window_of(doc, |app| app.handle_request(req));
            return;
        }
        if let Some(what) = req.get("dictate").and_then(Value::as_str) {
            dictate::request(self, what);
        }
        font_notice::request(self, req);
        // Play Video: the browser, for web addresses only.
        if let Some(url) = req.get("openUrl").and_then(Value::as_str).and_then(doc4me_doc::link::followable_url) {
            self.canvas.open_url = Some(url);
        }
        // Ctrl+F: what is typed next goes to the Navigation pane's search box.
        if req.get("focus").and_then(Value::as_str) == Some("navSearch") {
            self.nav_search.focus = true;
            self.ui.nav_tab = "results".into();
        }
        if let Some(what) = req.get("open").and_then(Value::as_str) {
            match what {
                "openFile" => self.open_dialog(),
                "saveAs" => {
                    self.save_as_dialog();
                }
                "insertPicture" => self.pick_picture(),
                "pagePicture" => self.pick_page_picture(),
                "saveEmbedded" => {
                    // The object the command was given for, which may not be the one selected now.
                    let part = req.get("part").and_then(Value::as_str);
                    let file = part.and_then(|part| doc4me_engine::cmd::objects::embedded_part(&self.session, part));
                    let gone = || tl!("The embedded file isn't in the document any more.").to_string();
                    if let Err(e) = file.ok_or_else(gone).and_then(|file| self.save_embedded_file(file)) {
                        self.status(e);
                    }
                }
                "insertModel3d" => self.pick_model3d(),
                "screenClipping" => screen_clip::start(self),
                "onlinePictures" => online_pictures::open(self),
                "translator" => translator::open(self),
                "getAddins" => get_addins::open(self),
                "addFont" => self.pick_font(),
                "loadSystemFonts" => self.load_system_fonts(),
                "print" => {
                    self.ui.backstage = true;
                    self.ui.backstage_page = "print".into();
                }
                "options" => {
                    self.ui.backstage = true;
                    self.ui.backstage_page = "options".into();
                    if let Some(pane) = req.get("pane").and_then(Value::as_str) {
                        self.ui.options_pane = pane.into();
                    }
                }
                "pasteSpecial" => self.dialog = Some(dialogs::Dialog::paste_special(self, req)),
                other => self.dialog = dialogs::Dialog::open(other, self),
            }
        }
        // (The document stays open in another window it has.)
        if req.get("close").is_some() && windows::close_first(self).is_none() {
            self.close_shown_document();
        }
        if req.get("exit").is_some() {
            // What is still being typed in a comment or as alt text is unsaved work too.
            panes::flush_comment_drafts(self);
            self.ask_before_quit();
        }
        if req.get("ui").and_then(Value::as_str) == Some("collapseRibbon") {
            let rows = req
                .get("rows")
                .and_then(Value::as_u64)
                .filter(|rows| (1..=3).contains(rows))
                .map_or_else(|| if self.ui.ribbon_rows() == 3 { 1 } else { 3 }, |rows| rows as u8);
            self.ui.set_ribbon_rows(rows);
        }
        if let Some(edge) = req.get("caretScreen").and_then(Value::as_str) {
            canvas::caret_to_window_edge(self, edge == "bottom", req.get("extend").and_then(Value::as_bool).unwrap_or(false));
        }
        if let Some(theme) = req.get("interfaceTheme").and_then(Value::as_str) {
            self.ui.theme =
                theme::Appearance::from_code(theme).unwrap_or(if self.ui_is_dark() { theme::Appearance::Light } else { theme::Appearance::Dark });
        }
        if req.get("window").is_some() {
            let kind = req.get("window").and_then(Value::as_str);
            let to = req.get("to").and_then(Value::as_str);
            let documents = match (kind, req.get("other").and_then(Value::as_u64)) {
                (Some("new"), Some(doc)) => self.open_document_window(doc) || self.show_document(doc).is_ok(),
                (Some("arrange"), _) => self.arrange_documents(),
                (Some("switch"), _) if self.windows.others.is_empty() && to.is_some() => self.cycle_document_window(to == Some("previous")),
                _ => compare::request(self, req),
            };
            if !documents {
                windows::request(self, req);
            }
        }
    }

    /// Follow the desktop's light/dark choice while the app runs (Linux, where winit reports no
    /// system theme; see [`desktop_theme`]). The desktop app calls this once at start-up; unit
    /// tests and `ui_shot` don't, so what they draw doesn't depend on the host's desktop theme.
    pub fn watch_desktop_theme(&mut self, ctx: &egui::Context) {
        let ctx = ctx.clone();
        self.desktop_theme = desktop_theme::DesktopTheme::start(move || ctx.request_repaint());
    }

    /// Whether the interface theme setting currently resolves to dark (`System` asks the OS).
    pub fn ui_is_dark(&self) -> bool {
        self.ui.theme.is_dark(self.ctx.as_ref().and_then(|ctx| system_theme(ctx, self.desktop_dark)))
    }

    /// Something has to be answered before the document: a dialog other than Find and its like, the
    /// Colors dialog or the file browser.
    pub(crate) fn modal_open(&self) -> bool {
        self.dialog.as_ref().is_some_and(|d| !d.modeless()) || self.colors.is_some() || self.file_browser_open()
    }

    /// Whether animation effects are on: the Animation effects setting, where `System` follows
    /// what the system last reported (on when it reports nothing), and is off while the processor
    /// draws the window.
    pub fn animations_on(&self) -> bool {
        self.ui.animations.enabled(if self.software_drawing { Some(false) } else { self.system_animations })
    }

    /// Whether the processor draws the window, as the desktop app finds once it knows the graphics
    /// adapter (a virtual machine without a GPU: WARP, llvmpipe). Every frame of an animation costs
    /// it a whole redraw, so animations that follow the system stop (WordCraft #2221); On in
    /// File › Options still animates.
    pub fn set_software_drawing(&mut self, on: bool) {
        self.software_drawing = on;
    }

    /// See [`WordApp::set_software_drawing`].
    pub(crate) fn software_drawing(&self) -> bool {
        self.software_drawing
    }

    /// What the system last said about its animation effects (`None`: it doesn't say).
    pub fn system_animations(&self) -> Option<bool> {
        self.system_animations
    }

    /// Ask the host for the system's animation setting.
    fn read_system_animations(&mut self) {
        self.system_animations = self.services.animations_enabled.as_ref().and_then(|ask| ask());
    }

    /// Commands that live in the UI layer.
    fn ui_command(&mut self, id: &str, p: &Value) -> Option<Result<Value, String>> {
        let s = |k: &str| p.get(k).and_then(Value::as_str);
        Some(Ok(match id {
            "ui.tab" => {
                let tab = s("tab").unwrap_or("Home").to_string();
                if tab == "File" {
                    self.ui.backstage = true;
                } else {
                    self.ui.tab = tab;
                    self.ui.backstage = false;
                }
                json!({"tab": self.ui.tab})
            }
            "ui.backstage" => {
                self.page_error.clear();
                self.ui.backstage = p.get("value").and_then(Value::as_bool).unwrap_or(!self.ui.backstage);
                if let Some(pg) = s("page") {
                    self.ui.backstage_page = pg.into();
                }
                if let Some(pane) = s("pane") {
                    self.ui.options_pane = pane.into();
                }
                json!({"backstage": self.ui.backstage})
            }
            "ui.dialog" if s("name") == Some("colors") => {
                // The font colour's More Colors… (#606); `tab`: standard or custom.
                let target = colors::Target::cmd("format.color").remember(colors::Remember::FontColor);
                let current =
                    self.session.run("format.state", &json!({})).ok().and_then(|st| st.get("color").and_then(Value::as_str).and_then(colors::parse));
                let mut d = colors::ColorsDialog::new(current, target);
                if s("tab") == Some("custom") {
                    d.tab = colors::ColorsTab::Custom;
                }
                self.colors = Some(d);
                json!({"dialog": "colors"})
            }
            "ui.dialog" => {
                self.dialog = dialogs::Dialog::open(s("name").unwrap_or(""), self);
                json!({"dialog": self.dialog.as_ref().map(|d| d.name())})
            }
            "ui.closeDialog" => {
                self.dialog = None;
                self.colors = None;
                json!({})
            }
            "ui.changePicture" => {
                let Some(media) = self.selected_picture_media() else {
                    return Some(Err("select a picture first".into()));
                };
                self.change_picture_target = Some(media);
                self.pick_picture();
                json!({"pending": self.change_picture_target.is_some()})
            }
            "ui.savePicture" => return Some(self.save_picture()),
            // Picture Format › Size and Crop: toggle interactive crop handles for this picture.
            "ui.crop" => match crop::toggle(self) {
                Ok(v) => v,
                Err(e) => return Some(Err(e)),
            },
            "ui.collapseRibbon" => {
                let rows = if let Some(value) = p.get("rows") {
                    let Some(rows) = value.as_u64().filter(|rows| (1..=3).contains(rows)) else {
                        return Some(Err("`rows` must be 1, 2 or 3".into()));
                    };
                    rows as u8
                } else if self.ui.ribbon_rows() == 3 {
                    1
                } else {
                    3
                };
                self.ui.set_ribbon_rows(rows);
                json!({"collapsed": rows == 1, "rows": rows})
            }
            "ui.tocOptions" => {
                if !crate::toc_options::caret_in_toc_control(self) {
                    self.ui.toc_options_open = false;
                    return Some(Err("place the caret inside a Table of Contents content control".into()));
                }
                self.ui.toc_options_open = !self.ui.toc_options_open;
                json!({"open": self.ui.toc_options_open})
            }
            "ui.selectionPane" => {
                self.selection_pane = p.get("value").and_then(Value::as_bool).unwrap_or(!self.selection_pane);
                json!({"open": self.selection_pane})
            }
            "ui.listsPane" => {
                self.lists_pane.open = p.get("value").and_then(Value::as_bool).unwrap_or(!self.lists_pane.open);
                if let Some(kind) = p.get("kind").and_then(Value::as_str) {
                    self.lists_pane.kind = ["contents", "figures", "tables"].iter().position(|k| *k == kind).unwrap_or(self.lists_pane.kind);
                }
                json!({"open": self.lists_pane.open})
            }
            "ui.citationOptions" => {
                if !crate::citation_options::caret_in_citation_content(self) {
                    self.ui.citation_options_open = false;
                    return Some(Err("place the caret in a citation or bibliography".into()));
                }
                self.ui.citation_options_open = !self.ui.citation_options_open;
                json!({"open": self.ui.citation_options_open})
            }
            "ui.keytips" => {
                if let Some(v) = p.get("value") {
                    let Some(enabled) = v.as_bool() else { return Some(Err("`value` must be a boolean".into())) };
                    self.ui.keytips_enabled = enabled;
                    if !enabled {
                        self.ui.keytips = keytips::Phase::Off;
                        self.ui.keytip_prefix.clear();
                    }
                }
                json!({"enabled": self.ui.keytips_enabled})
            }
            "ui.dark" => {
                // A manual Light/Dark switch (toggles what is shown when no value is given).
                let dark = p.get("value").and_then(Value::as_bool).unwrap_or(!self.ui_is_dark());
                self.ui.theme = if dark { theme::Appearance::Dark } else { theme::Appearance::Light };
                json!({"dark": dark, "theme": self.ui.theme.code()})
            }
            "ui.theme" | "view.interfaceTheme" => {
                // `light`, `dark` or `system` (follow the OS appearance); no value reads it.
                if let Some(v) = s("value") {
                    match theme::Appearance::from_code(v) {
                        Some(a) => self.ui.theme = a,
                        None => return Some(Err(format!("unknown theme \"{v}\"; use light, dark or system"))),
                    }
                }
                json!({"theme": self.ui.theme.code(), "dark": self.ui_is_dark()})
            }
            "ui.bandMotif" => {
                if let Some(value) = s("value") {
                    let Some(motif) = theme::BandMotif::from_code(value) else {
                        return Some(Err(format!("unknown motif \"{value}\"; use none, prajamYam, krajang, kanKhod, pikul or phaKhaoMa")));
                    };
                    self.ui.band_motif = motif;
                }
                json!({"motif": self.ui.band_motif.code()})
            }
            "ui.pointer" => {
                if let Some(value) = s("value") {
                    let Some(pointer) = pointer::Pointer::from_code(value) else {
                        return Some(Err(format!(
                            "unknown pointer {value:?}; use system, white, black, gold, large, cat, rabbit, chick or elephant"
                        )));
                    };
                    self.ui.pointer = pointer;
                }
                json!({"pointer": self.ui.pointer.code()})
            }
            "ui.checkUpdates" => {
                if let Some(v) = p.get("value") {
                    let Some(enabled) = v.as_bool() else { return Some(Err("`value` must be a boolean".into())) };
                    self.ui.check_updates = enabled;
                    self.ui.update_asked = true;
                }
                json!({"checkUpdates": self.ui.check_updates})
            }
            "ui.checkForUpdates" => return Some(updates::command(self, &json!({"action": "check"}))),
            "ui.update" => return Some(updates::command(self, p)),
            "ui.contextMenu" => {
                if self.ui.backstage || self.dialog.is_some() {
                    return Some(Err("the document canvas must be visible".into()));
                }
                self.canvas.context_from_keys = true;
                self.canvas.want_focus = true;
                json!({"pending": "contextMenu"})
            }
            "ui.quickAccessToolbar" => {
                self.ui.quick_access_toolbar = match p.get("value") {
                    None => !self.ui.quick_access_toolbar,
                    Some(Value::Bool(show)) => *show,
                    _ => return Some(Err("value must be a boolean".into())),
                };
                json!({"quickAccessToolbar": self.ui.quick_access_toolbar})
            }
            "ui.printPage" => return Some(print_page::command(self, p)),
            "ui.resetInterfaceSize" => {
                self.ui.interface_size = theme::InterfaceSize::default();
                json!({"percent": self.ui.interface_size.percent()})
            }
            "ui.interfaceSize" => {
                // Interface size in percent, 80–200 (clamped); no value reads it. Document zoom is
                // `view.zoom` and stays as it is.
                if let Some(v) = p.get("percent").or_else(|| p.get("value")) {
                    match v.as_f64().and_then(theme::InterfaceSize::from_percent) {
                        Some(size) => self.ui.interface_size = size,
                        None => {
                            return Some(Err(format!(
                                "`percent` must be a number from {} to {}",
                                theme::InterfaceSize::MIN,
                                theme::InterfaceSize::MAX
                            )));
                        }
                    }
                }
                json!({"percent": self.ui.interface_size.percent()})
            }
            "ui.animations" => {
                // `system` (follow the system's animation setting), `on` or `off`; no value reads
                // it. `enabled` is what that comes to now, `system` what the system reports.
                if let Some(v) = s("value") {
                    match theme::Animations::from_code(v) {
                        Some(a) => self.ui.animations = a,
                        None => return Some(Err(format!("unknown animations setting \"{v}\"; use system, on or off"))),
                    }
                }
                self.read_system_animations();
                json!({"animations": self.ui.animations.code(), "enabled": self.animations_on(), "system": self.system_animations})
            }
            "ui.language" => {
                // `auto` (follow the system) or a language code; anything else is an error.
                if let Some(v) = s("value") {
                    match i18n::normalize_pref(v) {
                        Some(code) => self.ui.language = code.to_string(),
                        None => {
                            let codes: Vec<&str> = i18n::Lang::all().map(i18n::Lang::code).collect();
                            return Some(Err(format!("unknown language `{v}`; use auto or one of {}", codes.join(", "))));
                        }
                    }
                }
                let lang = i18n::Lang::from_pref(&self.ui.language);
                json!({"language": self.ui.language, "effective": lang.code(), "available": i18n::Lang::all().map(|l| json!({"code": l.code(), "name": l.name()})).collect::<Vec<_>>()})
            }
            "ui.saveChanges" => {
                let Some(choice) = s("answer").and_then(SaveChoice::parse) else {
                    return Some(Err("`answer` must be save, dontSave or cancel".into()));
                };
                return Some(self.answer_save_changes(choice));
            }
            "ui.highlighter" => {
                if !widgets::enabled(self, id) {
                    return Some(Err(tl!("Editing is disabled").into()));
                }
                self.canvas.want_focus = true;
                let value = match p.get("value") {
                    None => None,
                    Some(value) => match value.as_bool() {
                        Some(on) => Some(on),
                        None => return Some(Err("value must be a boolean".into())),
                    },
                };
                // Turning the mode off needs no colour; anything else refuses one it doesn't know.
                let color = match p.get("color") {
                    _ if value == Some(false) => String::new(),
                    None => self.canvas.last_highlight.clone(),
                    Some(c) => match c.as_str().and_then(doc4me_engine::cmd::format::highlight_color) {
                        Some(h) => h.ooxml().to_string(),
                        None => return Some(Err(format!("unknown highlight colour {c}"))),
                    },
                };
                // A selection is highlighted at once; `value` sets the mode, no `value` toggles it.
                if value.is_none() && self.canvas.highlighter.is_none() && !self.session.sel.is_collapsed() {
                    return Some(self.execute("format.highlight", json!({ "color": color })).map(|_| json!({"active": false})));
                }
                if value.unwrap_or(self.canvas.highlighter.is_none()) {
                    // The mode doesn't turn on where it couldn't highlight.
                    if !self.session.accepts("format.highlight") {
                        return Some(Err(tl!("Editing is disabled").into()));
                    }
                    self.canvas.highlighter = Some(color);
                } else {
                    self.canvas.highlighter = None;
                }
                json!({"active": self.canvas.highlighter.is_some()})
            }
            "ui.recoveryReclaim" => {
                let Some(answer) = s("answer") else {
                    if self.dialog.is_some() || !self.session.recovery_ready() || self.session.recovery_busy() {
                        return Some(Err("recovery is unavailable or busy".into()));
                    }
                    self.dialog = Some(dialogs::Dialog::ReclaimRecovery);
                    return Some(Ok(json!({"pending": "reclaimBackups"})));
                };
                if !matches!(self.dialog, Some(dialogs::Dialog::ReclaimRecovery)) {
                    return Some(Err("no recovery reclaim is pending".into()));
                }
                if answer == "reclaim" {
                    if let Err(error) = self.execute("file.recover", json!({"reclaim": true})) {
                        return Some(Err(error));
                    }
                } else if answer != "cancel" {
                    return Some(Err("`answer` must be reclaim or cancel".into()));
                }
                self.dialog = None;
                json!({"answered": answer})
            }
            "ui.recoveryDiscard" => {
                let Some(answer) = s("answer") else { return Some(Err("`answer` must be discard or cancel".into())) };
                let Some(dialogs::Dialog::DiscardRecovery { id, .. }) = self.dialog.clone() else {
                    return Some(Err("no recovery discard is pending".into()));
                };
                match answer {
                    "cancel" => {
                        self.dialog = None;
                        json!({"discarded": false})
                    }
                    "discard" => {
                        let result = self.execute("file.recover", json!({"discard": id}));
                        if result.is_ok() {
                            self.dialog = None;
                        }
                        return Some(result);
                    }
                    _ => return Some(Err("`answer` must be discard or cancel".into())),
                }
            }
            "ui.recentCopyPath" => return Some(self.copy_recent_path(s("path"))),
            "ui.recentRemove" => {
                let Some(path) = s("path") else { return Some(Err("`path` (string) is required".into())) };
                self.ui.recent.retain(|recent| recent != path);
                json!({"recent": self.ui.recent})
            }
            "ui.recentClear" => {
                self.ui.recent.clear();
                json!({"recent": self.ui.recent})
            }
            "ui.rememberRecent" => {
                match p.get("value") {
                    None => {}
                    Some(Value::Bool(on)) => {
                        self.ui.remember_recent = *on;
                        if !on {
                            self.ui.recent.clear();
                        }
                    }
                    Some(_) => return Some(Err("`value` must be true or false".into())),
                }
                json!({"rememberRecent": self.ui.remember_recent})
            }
            "ui.openFileDialog" => {
                self.open_dialog();
                json!({})
            }
            // The built-in file browser (#576), for when the system's file dialog doesn't show up
            // (desktop only): `purpose` is document (default), picture, recipients or save. A system
            // dialog still waiting for an answer is given up as cancelled.
            #[cfg(not(target_arch = "wasm32"))]
            "ui.fileBrowser" => {
                self.browse_builtin(s("purpose").unwrap_or("document"));
                json!({"open": self.file_browser.open.is_some()})
            }
            // Mailings › Select Recipients › Use an Existing List…: pick a CSV/TSV/text file and
            // load it as the mail-merge recipients. Opens system UI, like `ui.openFileDialog`.
            "ui.openRecipientList" => {
                self.pick_recipient_list();
                json!({"pending": self.recipient_list_pending})
            }
            // Send the document to the system print flow (web, desktop). `file.print` opens the Print
            // page; this is the button on it, and the one programmatic call that opens system UI
            // here, like `ui.openFileDialog` — only when the host can print.
            "ui.printProperties" => return Some(printer_options::command(self, p)),
            "ui.printSettings" => return Some(printing::settings(&mut self.printing, p, self.services.printers.as_ref())),
            "ui.printSubmit" => return Some(printing::submit(self, p)),
            "ui.print" => {
                return Some(if self.services.print_native.is_some() { printing::submit(self, p) } else { self.print_to_system(p) });
            }
            // File › Options › General › Make Doc4Me the default… changes the user's system
            // default apps (Linux) or opens system settings (Windows), so only a click on that
            // button does it ([`WordApp::make_default_app`]); scripts, the control channel and
            // MCP get an error.
            "ui.makeDefaultApp" => {
                return Some(Err(
                    "making Doc4Me the default app needs a click in File › Options › General; scripts and agents can't change system defaults".into(),
                ));
            }
            "ui.caretAnimation" => {
                // File › Options › Advanced › Animation: `value` true or false turns the caret's
                // glide and fading blink on or off; no value reads it.
                match p.get("value") {
                    None => {}
                    Some(Value::Bool(on)) => self.ui.caret_animation = *on,
                    Some(_) => return Some(Err("`value` must be true or false".into())),
                }
                json!({"caretAnimation": self.ui.caret_animation})
            }
            "ui.alignmentGuides" => {
                match p.get("value") {
                    None => {}
                    Some(Value::Bool(on)) => self.ui.alignment_guides = *on,
                    Some(_) => return Some(Err("`value` must be true or false".into())),
                }
                json!({"alignmentGuides": self.ui.alignment_guides})
            }
            // Shape Format › Text › Create Link: the next click on an empty text box links the
            // selected box to it (`shape.link` with that box as the target); Esc cancels.
            "ui.linkTextBox" => {
                let from = doc4me_engine::cmd::objects::text_box_target(&self.session).filter(|_| widgets::enabled(self, "shape.link"));
                let Some((pos, _)) = from else { return Some(Err("select a text box that isn't linked yet first".into())) };
                self.canvas.link_from = Some(pos);
                self.status(tl!("Click the empty text box the text should continue in (Esc cancels)"));
                json!({"pending": "link"})
            }
            _ => return ui_commands::run(self, id, p),
        }))
    }

    /// `ui.print`: export the document to PDF in memory and hand it to the host's print hook.
    /// `p` holds the print settings (`range`, `pages`, `parity`, `copies`, `collate`; see
    /// `file.printPdf`); without any, every page prints once.
    /// An error when the host can't print (File › Print then only saves a PDF).
    fn print_to_system(&mut self, p: &Value) -> Result<Value, String> {
        if self.services.print.is_none() {
            return Err("printing to the system print dialog isn't available here; export a PDF instead".into());
        }
        // File › Options › Display: fields first, and the page colour only when asked for.
        if self.ui.update_fields_before_print
            && let Err(e) = self.session.run("references.updateFields", &json!({}))
        {
            log::warn!("updating fields before printing: {e}");
        }
        let colour = if self.ui.print_backgrounds { None } else { self.session.doc.settings.page_color.take() };
        let picture = if self.ui.print_backgrounds { None } else { self.session.doc.settings.page_picture.take() };
        let pdf = self.session.print_pdf(p).map_err(|e| e.to_string());
        if colour.is_some() {
            self.session.doc.settings.page_color = colour;
        }
        if picture.is_some() {
            self.session.doc.settings.page_picture = picture;
        }
        let result = pdf.and_then(|(bytes, _)| self.services.print.as_ref().map_or(Ok(()), |print| print(&bytes)).map(|()| bytes.len()));
        match result {
            Ok(len) => {
                self.status(tl!("Opening print dialog…"));
                Ok(json!({"printing": true, "bytes": len}))
            }
            Err(e) => {
                log::error!("print failed: {e}");
                let msg = i18n::fmt(tl!("Print failed: {error}"), &[("error", &i18n::reason(&e))]);
                self.status(msg.clone());
                Err(msg)
            }
        }
    }

    /// File › Options › General › Make Doc4Me the default…: hand over to the host's
    /// [`Services::make_default_app`] and say in the status bar what happened. An error when the
    /// host has no hook (web, macOS). Only the button calls this: it is deliberately not a
    /// command, so nothing programmatic (control channel, MCP, macros) can change system defaults.
    pub(crate) fn make_default_app(&mut self) -> Result<Value, String> {
        let Some(hook) = self.services.make_default_app.as_ref() else {
            return Err("Doc4Me can't change the default apps here; use your system's settings".into());
        };
        match hook() {
            Ok(DefaultApp::SettingsOpened) => {
                self.status(tl!("In Default apps, choose Doc4Me for the document types you want it to open."));
                Ok(json!({"settingsOpened": true}))
            }
            Ok(DefaultApp::MadeDefault) => {
                self.status(tl!("Doc4Me is now the default app for Word documents."));
                Ok(json!({"default": true}))
            }
            Err(e) => {
                log::warn!("make default app: {e}");
                let msg = i18n::fmt(tl!("Couldn't make Doc4Me the default: {error}"), &[("error", &i18n::reason(&e))]);
                self.status(msg.clone());
                Err(msg)
            }
        }
    }

    pub fn status(&mut self, s: impl Into<String>) {
        self.status_msg = Some((s.into(), now_ms()));
    }

    /// Media key of the selected picture, if any.
    pub(crate) fn selected_picture_media(&self) -> Option<String> {
        match doc4me_engine::cmd::objects::selected(&self.session) {
            Some((_, doc4me_doc::para::InlineObject::Image { media, .. })) => Some(media),
            _ => None,
        }
    }

    /// Save the selected picture's original bytes as a browser download or to a picked file.
    fn save_picture(&mut self) -> Result<Value, String> {
        let Some((_, bytes)) = doc4me_engine::cmd::objects::selected_picture_file(&self.session) else {
            return Err(tl!("Select a picture first.").to_string());
        };
        let ext = doc4me_engine::cmd::objects::picture_format(&bytes);
        let name = format!("{}.{ext}", tl!("Picture"));
        if let Some(download) = &self.services.download {
            return match download(&name, &bytes) {
                Ok(()) => Ok(json!({"downloaded": name, "bytes": bytes.len()})),
                Err(error) => {
                    let message = i18n::fmt(tl!("Couldn't download {name}: {error}"), &[("name", &name), ("error", &i18n::reason(&error))]);
                    self.status(message.clone());
                    Err(message)
                }
            };
        }
        match self.ask_file(
            file_dialogs::FileDialogRequest::Save { name, dir: None, types: file_dialogs::SaveTypes::Own },
            file_dialogs::AfterPick::SavePicture,
        ) {
            file_dialogs::Asked::Done(result) => result,
            file_dialogs::Asked::Pending => Ok(json!({"pending": "savePicture"})),
            file_dialogs::Asked::Busy => Ok(json!({"done": false})),
        }
    }

    /// Select the picture or icon the person just inserted or pasted, so it shows its handles. The
    /// command leaves the caret after it, which scripts keep so their next typing doesn't replace it.
    pub(crate) fn select_inserted_picture(&mut self, r: &Result<Value, String>) {
        if !r.as_ref().is_ok_and(|v| v.get("media").is_some() && v.get("canvasMember").is_none()) || !self.session.sel.is_collapsed() {
            return;
        }
        let end = self.session.sel.focus.clone();
        let Some(off) = end.off.checked_sub(doc4me_doc::para::OBJ.len_utf8()) else { return };
        let start = doc4me_doc::Pos { off, ..end.clone() };
        if self.session.doc.para_at(&start).and_then(|p| p.object_at(off)).is_some_and(|o| o.is_drawing()) {
            self.session.set_selection(doc4me_engine::Selection { anchor: start, focus: end });
        }
    }

    /// A picked image replaces the pending Change Picture target, else it is inserted.
    fn insert_or_change_picture(&mut self, params: Value) -> Result<Value, String> {
        let target = std::mem::take(&mut self.change_picture_target);
        match (target, self.selected_picture_media()) {
            (Some(t), Some(m)) if t == m => self.run("picture.change", params),
            _ => self.run("insert.picture", params),
        }
    }

    /// Drop a pending Change Picture once the selection moved to another picture.
    fn clear_stale_change_picture(&mut self) {
        let stale = match (&self.change_picture_target, self.selected_picture_media()) {
            (Some(t), Some(m)) => t != &m,
            (Some(_), None) => true,
            _ => false,
        };
        if stale {
            self.change_picture_target = None;
        }
    }

    /// Pick a recipient list (desktop: through the file dialog hook; web: it arrives through the
    /// inbox).
    fn pick_recipient_list(&mut self) {
        if let Some(f) = &self.services.open_async {
            f("recipients");
            self.recipient_list_pending = true;
            return;
        }
        let _ = self.ask_file(file_dialogs::FileDialogRequest::Open { purpose: "recipients".into(), dir: None }, file_dialogs::AfterPick::Recipients);
    }

    /// Load mail-merge recipients and say how many there are. A workbook with several sheets
    /// shows Select Table to choose one first (#334).
    pub(crate) fn load_recipients(&mut self, params: Value) -> Result<Value, String> {
        let r = self.run("mailings.recipients", params.clone());
        if let Ok(v) = &r
            && v.get("chooseSheet").and_then(Value::as_bool) == Some(true)
        {
            let sheets = v
                .get("sheets")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
                .unwrap_or_default();
            self.dialog = Some(dialogs::Dialog::SelectTable { sheets, selected: 0, headers: true, message: String::new(), params });
        } else if let Ok(v) = &r {
            let records = v.get("records").and_then(Value::as_u64).unwrap_or(0).to_string();
            self.status(i18n::fmt(tl!("Recipients: {count}"), &[("count", &records)]));
        }
        r
    }

    /// The name Save suggests: the open file's own Word format (so a .docm keeps its macros),
    /// otherwise .docx.
    fn default_save_name(&self) -> String {
        let ext = self.session.path.as_ref().and_then(|p| p.extension()).map(|e| e.to_string_lossy().to_string());
        let unnamed = self.session.document_info().untitled.is_some();
        let first = || self.session.doc.body.iter().filter_map(|b| b.as_para()).find_map(|p| documents::suggested_stem(&p.plain_text()));
        let stem = unnamed.then(first).flatten().unwrap_or_else(|| self.title_stem());
        // A browser download is always a Word file.
        let markdown = self.services.download.is_none() && self.session.path.as_deref().is_some_and(doc4me_engine::cmd::md_source::is_markdown_file);
        match ext {
            Some(e) if markdown || doc4me_engine::io::is_word_package(&e) => format!("{stem}.{e}"),
            _ => format!("{stem}.docx"),
        }
    }

    /// Document title for the title bar (and the suggested file name). An untitled document is
    /// named in the interface language, as `Document1` is in English.
    pub fn title_stem(&self) -> String {
        documents::display_title(&self.session.document_info())
    }

    /// Start one cloud request through the desktop host. Credentials entered in the Trust Center
    /// are public OAuth client IDs; access and refresh tokens never enter persisted UI state.
    pub(crate) fn request_cloud_drive(&mut self, action: cloud_drive::CloudDriveAction) {
        if !self.ui.online_services {
            self.cloud_drive.error = Some(tl!("Online services are turned off (File › Options › Trust Center).").into());
            return;
        }
        let request = cloud_drive::CloudDriveRequest {
            action,
            google_client_id: self.ui.google_drive_client_id.trim().to_string(),
            onedrive_client_id: self.ui.onedrive_client_id.trim().to_string(),
        };
        self.cloud_drive.start(self.services.cloud_drive.as_ref(), request);
    }

    fn cloud_save_name(file: &cloud_drive::CloudFile) -> Option<String> {
        let extension = std::path::Path::new(&file.remote_name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let google_doc = file.provider == cloud_drive::CloudProvider::GoogleDrive
            && (file.mime_type.as_deref() == Some("application/vnd.google-apps.document") || file.name.to_ascii_lowercase().ends_with(".docx"));
        if google_doc {
            return Some(if file.name.to_ascii_lowercase().ends_with(".docx") { file.name.clone() } else { format!("{}.docx", file.remote_name) });
        }
        match extension.as_str() {
            "docx" => Some(file.remote_name.clone()),
            "doc" => {
                let stem = std::path::Path::new(&file.remote_name).file_stem()?.to_string_lossy();
                Some(format!("{stem}.docx"))
            }
            _ => None,
        }
    }

    fn save_cloud_document(&mut self, params: &Value) -> Result<Value, String> {
        if self.cloud_save.is_some() || self.cloud_drive.pending.is_some() {
            return Err("A cloud file operation is already in progress.".into());
        }
        if params.get("password").is_some_and(|p| !p.is_null()) || self.session.password.is_some() {
            return Err("Save a password-protected copy to your computer; cloud overwrite doesn't support document passwords.".into());
        }
        let target = self.cloud_target.clone().ok_or("There is no cloud document to save.")?;
        let Some(name) = Self::cloud_save_name(&target) else {
            return Err("Save this cloud file as a Word document (.docx) on your computer.".into());
        };
        doc4me_engine::cmd::file::radio_export_warning(&self.session.doc, &name, &json!({}))?;
        doc4me_engine::cmd::md_source::apply(&mut self.session);
        self.session.stamp_save();
        let options = doc4me_engine::cmd::file::export_options(&self.session, params);
        let bytes = doc4me_engine::io::save_bytes_with(&name, &self.session.doc_to_save(), None, &options)?;
        let ticket = self.next_cloud_save_ticket;
        self.next_cloud_save_ticket = self.next_cloud_save_ticket.wrapping_add(1).max(1);
        self.cloud_save = Some(CloudSaveInFlight { ticket, document: self.session.document_id(), revision: self.session.rev(), name: name.clone() });
        self.request_cloud_drive(cloud_drive::CloudDriveAction::Save { file: target, name: name.clone(), bytes });
        if self.cloud_drive.pending.is_none() {
            self.cloud_save = None;
            return Err(self.cloud_drive.error.clone().unwrap_or_else(|| "Cloud saving is unavailable.".into()));
        }
        self.status(i18n::fmt(tl!("Saving {name} to cloud storage…"), &[("name", &name)]));
        Ok(json!({"pendingSave": ticket, "name": name}))
    }

    fn poll_cloud_drive(&mut self) {
        let Some(answer) = self.cloud_drive.poll() else { return };
        match answer {
            Ok(cloud_drive::CloudDriveResponse::Files { provider, files }) => {
                self.cloud_drive.provider = Some(provider);
                self.cloud_drive.files = files;
                self.cloud_drive.error = None;
            }
            Ok(cloud_drive::CloudDriveResponse::Document { name, bytes, target }) => {
                let params = json!({
                    "path": name,
                    "data": doc4me_engine::cmd::insert::base64_encode(&bytes),
                    "remote": true,
                });
                match self.run("file.open", params) {
                    Ok(_) => self.cloud_target = target,
                    Err(error) => self.cloud_drive.error = Some(error),
                }
            }
            Ok(cloud_drive::CloudDriveResponse::Saved { target }) => self.settle_cloud_save(Ok(target)),
            Err(error) if self.cloud_save.is_some() => self.settle_cloud_save(Err(error)),
            Err(error) => self.cloud_drive.error = Some(error),
        }
    }

    /// A cloud save has ended: noted on the document that was saved, whichever one is shown now.
    fn settle_cloud_save(&mut self, result: Result<cloud_drive::CloudFile, String>) {
        let shown = self.shown_document;
        let saved = self.cloud_save.as_ref().map(|s| s.document).filter(|d| *d != shown && self.session.is_open(*d));
        let Some(saved) = saved else {
            self.settle_shown_cloud_save(result);
            return;
        };
        if self.has_window(saved) {
            self.in_window_of(saved, |app| app.settle_shown_cloud_save(result));
            return;
        }
        let dialog = self.dialog.take();
        self.carry_document_state(shown, saved);
        self.settle_shown_cloud_save(result);
        // Back to the document that was shown, with its dialog, unless the Save Changes prompt that
        // waited for this save asks something there.
        if self.dialog.is_none() && self.session.is_open(shown) {
            if self.shown_document != shown {
                self.carry_document_state(self.shown_document, shown);
            }
            self.dialog = dialog;
        }
    }

    fn settle_shown_cloud_save(&mut self, result: Result<cloud_drive::CloudFile, String>) {
        let Some(save) = self.cloud_save.take() else {
            self.cloud_drive.error = Some("Cloud save response didn't match a pending save.".into());
            return;
        };
        let same_document = save.document == self.session.document_id();
        let current_revision = self.session.rev();
        match &result {
            Ok(target) => {
                if same_document {
                    self.cloud_target = Some(target.clone());
                    if target.remote_name.to_ascii_lowercase().ends_with(".docx") {
                        self.session.file_name = std::path::Path::new(&target.remote_name).file_stem().map(|s| s.to_string_lossy().into_owned());
                    }
                    if current_revision == save.revision {
                        self.session.dirty = false;
                    }
                }
                self.cloud_drive.error = None;
            }
            Err(error) => {
                self.cloud_drive.error = Some(error.clone());
                if same_document {
                    self.session.dirty = true;
                }
            }
        }

        let wait = self.awaiting_save.take_if(|pending| pending.ticket == save.ticket);
        if let Some(wait) = wait {
            if wait.document != self.session.document_id() {
                return;
            }
            match result {
                Ok(_) if current_revision == save.revision && wait.rev == save.revision && !self.session.dirty => {
                    if let Err(error) = self.execute_user(&wait.then, wait.params) {
                        self.status(error);
                    }
                }
                Ok(_) => {
                    let message = "The document changed while it was being saved. Save it again before continuing.";
                    self.prompt_again(message.into(), wait.then, wait.params, wait.document);
                }
                Err(error) => {
                    self.save_failed(&error, wait.then, wait.params, wait.document);
                }
            }
            return;
        }

        match result {
            Ok(target) if same_document && current_revision == save.revision => {
                #[cfg(target_arch = "wasm32")]
                let provider = "Google Drive";
                #[cfg(not(target_arch = "wasm32"))]
                let provider = match target.provider {
                    cloud_drive::CloudProvider::GoogleDrive => "Google Drive",
                    cloud_drive::CloudProvider::OneDrive => "OneDrive",
                };
                let name = target.remote_name;
                self.status(i18n::fmt(tl!("Saved {name} to {provider}."), &[("name", &name), ("provider", provider)]));
            }
            Ok(_) if same_document => self.status(tl!("The cloud copy was saved; newer local edits still need saving.")),
            Ok(_) => log::info!("saved a cloud document that is no longer open: {}", save.name),
            Err(error) => {
                let message =
                    i18n::fmt(tl!("Couldn't save {name} to cloud storage: {error}"), &[("name", &save.name), ("error", &i18n::reason(&error))]);
                self.status(message);
            }
        }
    }

    /// Per-frame logic before layout: control requests, screenshots, shortcuts, file drops.
    pub fn logic(&mut self, ctx: &egui::Context) {
        // egui's AccessKit update must carry the focused node in its node list; a frame that drops
        // it panics in `accesskit_consumer` and closes the window (see `a11y::FocusGuard`).
        ctx.add_plugin(a11y::FocusGuard);
        ctx.add_plugin(control_ui::Bridge::default());
        self.frame_start = now_ms();
        widgets::note_escape(ctx);
        field_clipboard::track(self, ctx);
        self.paste_keys.follow(ctx);
        let lang = i18n::Lang::from_pref(&self.ui.language);
        i18n::set_current(lang);
        doc4me_engine::set_reference_error(i18n::tr(i18n::current(), "Error! Reference source not found."));
        doc4me_engine::set_bookmark_error(i18n::tr(i18n::current(), "Error! Bookmark not defined."));
        self.poll_cloud_drive();
        self.poll_printing(ctx);
        // New documents are written in the interface's language when Doc4Me can proof it
        // (a Polish interface: Polish spelling, grammar and hyphenation from the first word).
        if self.applied_editing != Some(lang) {
            self.session.set_editing_language(lang.editing_lang());
            self.applied_editing = Some(lang);
        }
        options::sync(self);
        self.settle_async_saves();
        // Chinese text wants the Chinese face before the Japanese one (one glyph style per line).
        // An installed CJK font is read only once CJK text is shown (#241): never for an English
        // interface that doesn't open the language list.
        let system_cjk = self.fonts_system_cjk || self.want_system_cjk || lang.uses_cjk();
        if !self.styled || lang.prefers_hans() != self.fonts_hans || system_cjk != self.fonts_system_cjk {
            theme::install_fonts_extra(ctx, lang.prefers_hans(), system_cjk, &self.borrowed_faces);
            self.fonts_hans = lang.prefers_hans();
            self.fonts_system_cjk = system_cjk;
            // Mod with -, = and 0 are Word shortcuts (optional hyphen, subscript, paragraph spacing);
            // egui's keyboard zoom would also scale the whole window on them. Zoom is View › Zoom.
            // egui quits on Command-Q, which off the Mac is Ctrl+Q: Word's Reset Paragraph. Only ⌘Q quits.
            ctx.options_mut(|o| {
                o.zoom_with_keyboard = false;
                o.quit_shortcuts = vec![egui::KeyboardShortcut::new(egui::Modifiers::MAC_CMD, egui::Key::Q)];
            });
            self.styled = true;
        }
        if let Some(answer) = self.desktop_theme.take_change() {
            self.desktop_dark = Some(answer);
        }
        // Both palettes are installed and egui picks one: with `System` it follows an OS appearance
        // change live (winit reports it and repaints, #311). Where winit is silent (Linux) the
        // desktop portal's answer fills in instead. The interface follows the Interface theme
        // setting alone; Dark page only changes how pages are drawn (#312).
        let effective = match self.ui.theme {
            theme::Appearance::System if ctx.system_theme().is_none() => match self.desktop_dark {
                Some(true) => theme::Appearance::Dark,
                Some(false) => theme::Appearance::Light,
                None => theme::Appearance::System,
            },
            other => other,
        };
        if self.applied_theme != Some(effective) {
            theme::apply(ctx, effective);
            self.applied_theme = Some(effective);
        }
        // Interface size (#475): egui's zoom factor multiplies the display scale the system reports
        // (native pixels per point), so it adds to it rather than replacing it. Keyboard zoom is
        // off (above), so nothing else changes the factor; `set_zoom_factor` repaints only on change.
        // The input's screen size was measured in the points of the pass before this one.
        let measured = self.pass_zoom.replace(ctx.zoom_factor()).unwrap_or(1.0);
        // All windows share the factor, each on a screen with a scale of its own: the least any of them takes.
        let screens = ctx.input(|i| i.raw.viewports.values().map(|v| (v.native_pixels_per_point.unwrap_or(1.0), v.monitor_size)).collect::<Vec<_>>());
        let zoom = screens
            .into_iter()
            .map(|(native, screen)| {
                let screen = screen.filter(|_| cfg!(not(any(target_os = "android", target_os = "ios", target_arch = "wasm32"))));
                self.ui.interface_size.zoom_factor_on(native, screen.map(|s| s * native * measured))
            })
            .fold(self.ui.interface_size.zoom_factor(), f32::min);
        // Rounding in the screen's size must not make it swing.
        if (ctx.zoom_factor() - zoom).abs() > if zoom == self.ui.interface_size.zoom_factor() { 0.0 } else { 0.005 } {
            ctx.set_zoom_factor(zoom);
        }
        // Animation effects: the host is asked every frame what the system says (it answers from
        // memory), so a change made in the system's settings is followed without a restart.
        self.read_system_animations();
        let animate = self.animations_on();
        if self.applied_animations != Some(animate) {
            theme::apply_animations(ctx, animate);
            self.applied_animations = Some(animate);
        }
        if self.ctx.is_none() {
            self.ctx = Some(ctx.clone());
        }
        self.sync_agents(ctx);
        self.drain_control(ctx);
        self.settle_agent(ctx);
        font_download::tick(self);
        zotero::poll(self, ctx);
        read_aloud::poll(self, ctx);
        screen_clip::poll(self, ctx);
        online_pictures::poll(self, ctx);
        translator::poll(self, ctx);
        get_addins::poll(self, ctx);
        language_packs::poll(self);
        dictate::poll(self, ctx);
        self.clear_stale_change_picture();
        let _ = self.poll_file_dialog();
        self.drain_inbox();
        self.watch_fonts(ctx);
        self.sync_document();
        self.session.recovery_tick();
        if self.session.document_id() != self.shown_document {
            self.sync_document();
            self.ui.backstage = false;
            self.canvas.want_focus = true;
        }
        if !self.recovery_seen && self.session.recovery_ready() {
            self.recovery_seen = true;
            if !self.session.recovery_documents().is_empty() {
                // The copies are found a little after the start: not over a document made, opened
                // or typed in by then.
                if self.session.path.is_none() && !self.session.dirty && !self.chose_document {
                    self.ui.backstage = true;
                    self.ui.backstage_page = "recover".into();
                } else {
                    self.status(tl!("Unsaved copies can be recovered from File › Recover."));
                }
            }
        }
        updates::tick(self);
        if self.updates.pending.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(wait) = self.session.recovery_wait() {
            ctx.request_repaint_after(wait);
        }
        self.autosave_tick(now_ms());
        if self.autosaves() && self.session.dirty {
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        }
        self.collect_screenshots(ctx);
        self.issue_screenshots(ctx);
        if !self.synthetic.is_empty() {
            ctx.request_repaint();
        }
        #[cfg(not(target_arch = "wasm32"))]
        let roots = self.frame_roots();
        #[cfg(not(target_arch = "wasm32"))]
        let dropped = if self.modal_open() { Vec::new() } else { ctx.input(|i| i.raw.dropped_files.clone()) };
        // Several font files dropped at once are added together, with one message.
        #[cfg(not(target_arch = "wasm32"))]
        let (fonts, dropped): (Vec<_>, Vec<_>) =
            dropped.into_iter().partition(|f| doc4me_fonts::is_font_file_name(&f.path().to_string_lossy().to_ascii_lowercase()));
        #[cfg(not(target_arch = "wasm32"))]
        if !fonts.is_empty() {
            let fonts = fonts.iter().map(|f| f.path().to_string_lossy().into_owned()).map(|p| (p.clone(), json!({"path": p}))).collect();
            let _ = agents::confined(roots.as_ref(), || self.add_fonts(fonts));
        }
        #[cfg(not(target_arch = "wasm32"))]
        for f in dropped {
            agents::confined(roots.as_ref(), || {
                let path = f.path().to_string_lossy().to_string();
                let lp = path.to_ascii_lowercase();
                let img = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| lp.ends_with(e));
                let sheet = [".xlsx", ".xlsm", ".ods"].iter().any(|e| lp.ends_with(e));
                let _ = if img {
                    let r = self.run("insert.picture", json!({"path": path}));
                    // Several files dropped at once: the next one goes after this one, not in its place.
                    if r.as_ref().is_ok_and(|v| v.get("media").is_some() && v.get("canvasMember").is_none()) {
                        self.session.set_selection(doc4me_engine::Selection::caret(self.session.sel.focus.clone()));
                    }
                    r
                } else if sheet {
                    // A spreadsheet isn't a document: it's a recipient list (#334).
                    self.load_recipients(json!({"path": path}))
                } else {
                    self.open_from_platform(&path, None)
                };
            });
        }
        self.report_dirty();
    }

    /// Tell the host whether the document has unsaved changes ([`Services::on_dirty`]).
    fn report_dirty(&self) {
        if let Some(f) = &self.services.on_dirty {
            f(self.has_unsaved_documents());
        }
    }

    /// Whether the document's file is one the user saved to in this session, or turned AutoSave
    /// on for.
    pub fn saved_here(&self) -> bool {
        self.session.path.is_some() && self.session.path == self.autosave_file.allowed
    }

    /// Why AutoSave can't cover the document, or `None` when it can: it writes only a file the
    /// user saved to in this session, in a format that keeps everything, and never in the browser
    /// (a page can't write to the user's files; saving there is a download, #176).
    pub fn autosave_block(&self) -> Option<AutoSaveBlock> {
        if self.services.download.is_some() {
            return Some(AutoSaveBlock::Browser);
        }
        let Some(path) = &self.session.path else { return Some(AutoSaveBlock::Unsaved) };
        if !keeps_everything(&path.to_string_lossy()) {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            return Some(AutoSaveBlock::Format { name });
        }
        if !self.saved_here() {
            return Some(AutoSaveBlock::NotSavedHere);
        }
        None
    }

    /// What the AutoSave switch can't lift itself: [`Self::autosave_block`], less that of a file
    /// read from disk here, which turning the switch on is the go-ahead for.
    pub fn autosave_switch_block(&self) -> Option<AutoSaveBlock> {
        self.autosave_block().filter(|b| *b != AutoSaveBlock::NotSavedHere || self.autosave_file.known != self.session.path)
    }

    /// Whether AutoSave covers the document: it is on and nothing blocks it ([`Self::autosave_block`]).
    pub fn autosaves(&self) -> bool {
        self.autosave && !self.autosave_file.off && self.autosave_block().is_none()
    }

    /// `file.autosave` (the AutoSave switch, and scripts): `value` turns AutoSave on or off;
    /// without it, it toggles what the switch shows. Turning it on for a document AutoSave can't
    /// cover is an error that says why, instead of a switch that is on but saves nothing (#196).
    /// For a file only opened here it is the go-ahead a save gives; turning it off withdraws that
    /// for this document.
    fn set_autosave(&mut self, params: &Value) -> Result<Value, String> {
        let on = match params.get("value") {
            None => !self.autosaves(),
            Some(Value::Bool(on)) => *on,
            Some(_) => return Err("`value` must be true or false".into()),
        };
        if on {
            if let Some(block) = self.autosave_switch_block() {
                return Err(block.reason());
            }
            let saved = self.autosave_file.allowed.is_some() && self.autosave_file.allowed == self.session.path;
            if !saved {
                self.autosave_file.allow(self.session.path.as_ref());
                self.autosave_file.by_switch = true;
            }
        } else if self.autosave_file.by_switch {
            self.autosave_file.allowed = None;
            self.autosave_file.by_switch = false;
        }
        self.autosave_file.off = !on;
        self.autosave = on;
        self.session.autosave = on;
        Ok(json!({"value": on}))
    }

    /// AutoSave: write a saved document a couple of seconds after the last change, and at least
    /// every [`AUTOSAVE_MAX_WAIT_MS`] while the changes go on with no pause. A failure is shown in
    /// the status bar and turns AutoSave off for the file until the user saves it again.
    fn autosave_tick(&mut self, now: f64) {
        if !(self.autosaves() && self.session.dirty) {
            self.dirty_since = None;
            return;
        }
        let since = *self.dirty_since.get_or_insert(now);
        let rested = now - self.last_autosave > 2500.0;
        let paused = now - self.canvas.caret_visible_since > 1500.0;
        if rested && (paused || now - since >= AUTOSAVE_MAX_WAIT_MS) {
            self.last_autosave = now;
            self.dirty_since = None;
            // Never over a file another program changed since it was opened or saved here.
            if let Err(e) = self.session.run("file.save", &json!({"ifUnchanged": true})) {
                log::warn!("AutoSave failed: {e}");
                self.autosave_file.allowed = None;
                self.status(i18n::fmt(
                    tl!("AutoSave failed: {error}. Save the document to turn AutoSave back on."),
                    &[("error", &i18n::reason(&e.to_string()))],
                ));
            }
        }
    }

    /// Inject synthetic input events from the control channel, a frame at a time: one pointer
    /// event or node action, or the keys and text up to the next key let go.
    pub fn raw_input_hook(&mut self, raw: &mut egui::RawInput) {
        #[cfg(not(target_arch = "wasm32"))]
        if self.synthetic.is_empty() {
            raw.dropped_files.extend(self.control.drop.drain(..).map(control_ui::dropped));
        }
        if !self.control.hover.is_empty() {
            let over = self.control.hover.iter().map(|p| egui::HoveredFile { path: Some(p.clone()), ..Default::default() });
            raw.hovered_files.extend(over);
        }
        let viewport = self.doc_windows.viewport();
        let elsewhere = viewport != raw.viewport_id;
        if elsewhere && let Some(ctx) = &self.ctx {
            // The window's last input is still waiting for it to be drawn.
            let bridge = ctx.plugin_opt::<control_ui::Bridge>();
            if bridge.as_ref().is_some_and(|b| b.lock().waiting()) {
                self.control.undelivered = self.control.undelivered.saturating_add(1);
                if self.control.undelivered > 60 {
                    self.synthetic.clear();
                    self.control.undelivered = 0;
                    if let Some(b) = bridge {
                        b.lock().drop_input();
                    }
                }
                return;
            }
        }
        self.control.undelivered = 0;
        if self.synthetic.is_empty() {
            return;
        }
        let pointer = |e: &egui::Event| matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. });
        let action = |e: &egui::Event| matches!(e, egui::Event::AccessKitActionRequest(_));
        let touch = matches!(self.synthetic.first(), Some(egui::Event::Touch { .. }));
        let n = match self.synthetic.first() {
            Some(e) if pointer(e) || action(e) => 1,
            _ => {
                let up = self.synthetic.iter().position(|e| matches!(e, egui::Event::Key { pressed: false, .. })).map(|i| i + 1);
                // A finger's pointer events belong to its touch.
                let other = self.synthetic.iter().position(|e| action(e) || (!touch && pointer(e)));
                up.into_iter().chain(other).min().unwrap_or(self.synthetic.len())
            }
        };
        self.automated_at = Some(self.frames);
        let mut events = Vec::new();
        if let Some(egui::Event::PointerMoved(p) | egui::Event::PointerButton { pos: p, .. }) = self.synthetic.first() {
            events.push(egui::Event::PointerMoved(*p));
        }
        let n = n.min(self.synthetic.len());
        events.extend(self.synthetic.drain(..n));
        if elsewhere && let Some(bridge) = self.ctx.as_ref().and_then(|c| c.plugin_opt::<control_ui::Bridge>()) {
            bridge.lock().give(viewport, events);
        } else {
            raw.events.extend(events);
            // Keys reach the page (or the box) that has them inside the window even while another
            // app's window is in front.
            raw.focused = true;
        }
    }

    /// Lay out the window, and the documents' own windows.
    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let roots = self.frame_roots();
        agents::confined(roots.as_ref(), || self.draw_windows(ui));
    }

    /// Whether input from a control channel was played in this frame or just before.
    pub(crate) fn automated(&self) -> bool {
        self.automated_at.is_some_and(|at| at + 2 >= self.frames)
    }

    /// Lay out one window: the active one, or the one being visited.
    pub(crate) fn draw(&mut self, ui: &mut egui::Ui) {
        let t0 = now_ms();
        let ctx = ui.ctx().clone();
        i18n::set_current(i18n::Lang::from_pref(&self.ui.language));
        rtl::sync(&ctx);
        doc4me_engine::set_reference_error(i18n::tr(i18n::current(), "Error! Reference source not found."));
        doc4me_engine::set_bookmark_error(i18n::tr(i18n::current(), "Error! Bookmark not defined."));
        // Animation effects off: egui's scroll areas get a wheel notch whole, not eased in.
        if !self.animations_on() {
            let opts = ctx.options(|o| o.input_options);
            ctx.input_mut(|i| i.smooth_scroll_delta = scroll::unsmoothed_scroll(i, &opts));
        }
        // Fonts installed by `logic` take effect on the next frame.
        if self.fonts_frames < 2 {
            self.fonts_frames += 1;
            ctx.request_repaint();
            return;
        }
        let t = theme::Tokens::get(&ctx);
        // Keytips are read before layout so the frame paints the new state; badges paint after
        // the ribbon so they sit on top of it.
        crate::keytips::logic(self, &ctx);
        crate::keys::field_alt_codes(self, &ctx);
        crate::ribbon_keys::logic(self, &ctx);
        self.canvas.keys_elsewhere = ctx.memory(|m| m.focused()).is_some_and(|id| Some(id) != self.canvas.id)
            && ctx.input(|i| i.key_pressed(egui::Key::Enter) || i.key_pressed(egui::Key::Space));
        if self.ui.backstage {
            backstage::show(self, ui);
        } else {
            self.page_error.clear();
            if !self.session.view.full_screen_view {
                chrome::title_bar(self, ui);
                if ui_commands::ribbon_hidden(self) {
                    ui_commands::focus_strip(self, ui);
                } else {
                    let top = ui.available_rect_before_wrap();
                    ribbon::show(self, ui);
                    let strip = egui::Rect::from_min_max(top.min, egui::pos2(top.max.x, ui.available_rect_before_wrap().min.y));
                    // Turning to the ribbon puts the mini toolbar away, which covers its lists.
                    if ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| strip.contains(p))) {
                        mini_toolbar::put_away(self);
                    }
                }
                if !self.session.view.focus_mode {
                    updates::bar(self, ui);
                }
                chrome::status_bar(self, ui);
                panes::show(self, ui);
            }
            egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.canvas)).show(ui, |ui| {
                if self.session.view.full_screen_view && ui.button(tl!("Exit Full Screen View")).clicked() {
                    let _ = self.run("view.fullScreenView", json!({"value": false}));
                }
                windows::document_area(self, ui);
            });
        }
        content_controls::popup(self, &ctx);
        form_fields::popup(self, &ctx);
        dialogs::show(self, &ctx);
        colors::show(self, &ctx);
        font_pins::sync(&ctx, &mut self.ui.pinned_fonts);
        widgets::remember_recent_fonts(&ctx, &self.ui.recent_fonts);
        // These belong to the app: they show in the active window.
        if !self.doc_windows.visiting && windows::in_front(self, &ctx) {
            #[cfg(not(target_arch = "wasm32"))]
            file_browser::show(self, &ctx);
            zotero::show_alert(self, &ctx);
            read_aloud::show(self, &ctx);
            online_pictures::show(self, &ctx);
            translator::show(self, &ctx);
            get_addins::show(self, &ctx);
            dictate::show(self, &ctx);
        }
        font_notice::show(self, &ctx);
        crate::keytips::show(self, &ctx, ui);
        crate::toc_options::show(self, &ctx);
        ui_commands::poll(self);
        crate::citation_options::show(self, &ctx);
        keys::global_shortcuts(self, &ctx);
        field_names::name_boxes(&ctx);
        windows::show_others(self, ui);
        if let Some(url) = self.canvas.open_url.take() {
            open_in_new_tab(&ctx, url);
        }
        let number = if self.windows.others.is_empty() { String::new() } else { format!(":{}", self.view_window.unwrap_or(1)) };
        let title = format!("{}{number}{} - Doc4Me", self.title_stem(), if self.session.dirty { " •" } else { "" });
        if title != self.sent_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.sent_title = title;
        }
        self.sync_full_screen(&ctx);
        self.frame_ms = now_ms() - t0;
        self.frames += 1;
        // From `logic`'s start when it ran this frame (hosts that don't call it: from `ui`'s).
        let start = if (0.0..1000.0).contains(&(t0 - self.frame_start)) { self.frame_start } else { t0 };
        self.frame_cpu_ms = now_ms() - start;
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { pressed: true, .. }))) {
            self.key_frame_ms = self.frame_cpu_ms;
            self.key_frames += 1;
        }
        // Control-channel input still queued ([`Self::raw_input_hook`] feeds it a frame at a
        // time): draw again for it, instead of waiting for the next request or real input.
        if !self.synthetic.is_empty() {
            ctx.request_repaint();
        }
        crate::ribbon_keys::end_frame(&ctx);
        screen_glyphs::borrow(self, &ctx);
        crate::announce::expose(self, &ctx);
        // Typing and formatting land here, after `logic` has reported.
        self.report_dirty();
        primary_selection::share(self, &ctx);
        // Paint a selected arrow only after every widget has had a chance to request a cursor.
        pointer::paint(&ctx, self.ui.pointer);
    }

    /// Carry View › Full Screen (`view.fullScreen`, F11), Focus and Full Screen View to the window
    /// and follow the OS state: leaving full screen there ends all three.
    fn sync_full_screen(&mut self, ctx: &egui::Context) {
        let seen = ctx.input(|i| i.viewport().fullscreen);
        if seen != self.seen_full_screen {
            self.seen_full_screen = seen;
            if let Some(on) = seen
                && on != self.session.view.fills_screen()
            {
                let v = &mut self.session.view;
                v.full_screen = on;
                if !on {
                    (v.focus_mode, v.full_screen_view) = (false, false);
                }
                self.sent_full_screen = on;
            }
        }
        // A browser gives a page the screen only from its own full screen.
        let want = if cfg!(target_arch = "wasm32") { self.session.view.full_screen } else { self.session.view.fills_screen() };
        if want != self.sent_full_screen {
            ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(want));
            self.sent_full_screen = want;
        }
    }

    /// Files that arrived asynchronously (web picker, drops): documents open, pictures insert,
    /// recipient lists (CSV/TSV, spreadsheets, or a text file asked for as one) load as recipients.
    fn drain_inbox(&mut self) {
        let Some(inbox) = self.services.inbox.clone() else { return };
        let files = std::mem::take(&mut *inbox.lock().unwrap_or_else(|e| e.into_inner()));
        let (fonts, files): (Vec<_>, Vec<_>) = files.into_iter().partition(|(name, _)| {
            !name.starts_with(PAGE_PICTURE_INBOX)
                && !name.starts_with(DIALOG_PICTURE_INBOX)
                && doc4me_fonts::is_font_file_name(&name.to_ascii_lowercase())
        });
        if !fonts.is_empty() {
            let data = |bytes: &[u8]| doc4me_engine::cmd::insert::base64_encode(bytes);
            let fonts = fonts.into_iter().map(|(name, bytes)| (name.clone(), json!({"name": name, "data": data(&bytes)}))).collect();
            if self.add_fonts(fonts).is_ok() {
                self.ui.backstage = false;
            }
        }
        for (name, bytes) in files {
            if let Some(name) = name.strip_prefix(DIALOG_PICTURE_INBOX) {
                self.take_dialog_picture(name, &bytes);
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let img = [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"].iter().any(|e| lower.ends_with(e));
            // Any recipient file ends the pending picker request, so a later .txt drop opens normally.
            let asked = std::mem::take(&mut self.recipient_list_pending);
            let list = lower.ends_with(".csv") || lower.ends_with(".tsv") || (lower.ends_with(".txt") && asked);
            let sheet = [".xlsx", ".xlsm", ".ods"].iter().any(|e| lower.ends_with(e));
            self.recipient_list_pending = asked && !list && !sheet;
            let model = doc4me_engine::model3d::EXTENSIONS.iter().any(|e| lower.ends_with(&format!(".{e}")));
            let r = if name.starts_with(PAGE_PICTURE_INBOX) {
                self.run("design.pagePicture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&bytes)}))
            } else if model {
                self.run("insert.model3d", json!({"name": name, "data": doc4me_engine::cmd::insert::base64_encode(&bytes)}))
            } else if sheet {
                self.load_recipients(json!({"path": name, "data": doc4me_engine::cmd::insert::base64_encode(&bytes)}))
            } else if list {
                self.load_recipients(json!({"csv": doc4me_engine::io::decode_text(&bytes)}))
            } else if img {
                self.insert_or_change_picture(json!({"data": doc4me_engine::cmd::insert::base64_encode(&bytes)}))
            } else if self.ui.backstage {
                // Picked on the File page.
                self.run("file.open", json!({"path": name, "data": doc4me_engine::cmd::insert::base64_encode(&bytes)}))
            } else {
                self.open_from_platform(&name, Some(&doc4me_engine::cmd::insert::base64_encode(&bytes)))
            };
            if r.is_ok() {
                self.ui.backstage = false;
            }
        }
    }

    fn drain_control(&mut self, ctx: &egui::Context) {
        if let Some(req) = control_ui::step(self, ctx) {
            // A request held for the window's tree, or what is left of an agent's.
            let roots = self.frame_roots();
            self.handle_control(ctx, req, roots);
            self.control.tree = None;
        }
        self.drain_scripts(ctx);
        while !self.control.busy()
            && let Some((req, roots)) = self.agent_request()
        {
            if req.start() {
                self.begin_agent(roots.clone());
                self.handle_control(ctx, req, Some(roots));
            }
        }
    }

    /// The requests of the `--control` port.
    fn drain_scripts(&mut self, ctx: &egui::Context) {
        let Some(rx) = self.control_rx.take() else { return };
        // A request waits for the ones before it to have taken effect.
        while !self.control.busy()
            && let Ok(req) = rx.try_recv()
        {
            if !req.start() {
                // The caller timed out while this waited in the queue and was told it did not run.
                log::debug!("control request {} dropped: its caller gave up", req.method);
                continue;
            }
            self.handle_control(ctx, req, None);
        }
        self.control_rx = Some(rx);
    }

    /// Answer a request, confined to `roots` when it is an agent's.
    fn handle_control(
        &mut self,
        ctx: &egui::Context,
        req: ControlRequest,
        roots: Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>,
    ) {
        let reply = req.reply.clone();
        let before = self.session.document_id();
        match agents::confined(roots.as_ref(), || control::handle(self, ctx, &req)) {
            control::Outcome::Done(v) => {
                let queued = control::is_input(&req.method) && control_ui::input_waiting(self, ctx);
                let rest = req.params.get("rest").and_then(Value::as_f64).filter(|r| *r > 0.0);
                if let Some(rest) = rest.filter(|_| req.method == "ui.move" && queued) {
                    self.control.rest(now_ms() + rest.min(10.0) * 1000.0, reply, v);
                } else if queued {
                    self.control.hold_reply(reply, v);
                } else {
                    let _ = reply.send(v);
                }
            }
            control::Outcome::NeedsTree => control_ui::hold(self, ctx, req),
            control::Outcome::Dialog(job) => self.control.start_job(job, reply),
            control::Outcome::Screenshot { path, region } => {
                self.shot_token += 1;
                let token = self.shot_token;
                self.queued_shots.push((token, now_ms() + 120.0, 0));
                self.pending_shots.push(PendingShot { token, path, region, reply, deadline: now_ms() + 8000.0, roots });
            }
        }
        let after = self.session.document_id();
        if after != before {
            font_download::skip(self, after);
        }
        if self.control.busy() {
            ctx.request_repaint();
        }
    }

    fn issue_screenshots(&mut self, ctx: &egui::Context) {
        let now = now_ms();
        self.queued_shots.retain_mut(|(token, at, frames)| {
            *frames += 1;
            if now >= *at && *frames >= 3 {
                let (token, taken, repaint) = (*token, self.taken_shots.clone(), ctx.clone());
                ctx.request_screenshot(move |image| {
                    taken.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((token, image));
                    repaint.request_repaint();
                });
                false
            } else {
                true
            }
        });
        if !self.queued_shots.is_empty() || !self.pending_shots.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    fn collect_screenshots(&mut self, ctx: &egui::Context) {
        if self.pending_shots.is_empty() {
            return;
        }
        let taken = std::mem::take(&mut *self.taken_shots.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for (token, image) in taken {
            if let Some(i) = self.pending_shots.iter().position(|s| s.token == token) {
                let PendingShot { path, region, reply, roots, .. } = self.pending_shots.remove(i);
                let scale = ctx.pixels_per_point();
                let mut v = agents::confined(roots.as_ref(), || match region.map(|r| control::crop(&image, r, scale)) {
                    None => control::save_screenshot(&image, path.as_deref()),
                    Some(Some(part)) => control::save_screenshot(&part, path.as_deref()),
                    Some(None) => json!({"ok": false, "error": "the region is outside the window"}),
                });
                if let Some(o) = v.get_mut("result").and_then(Value::as_object_mut) {
                    o.insert("mime".into(), json!("image/png"));
                    o.insert("pixels_per_point".into(), json!(scale));
                }
                let _ = reply.send(v);
            }
        }
        let now = now_ms();
        self.pending_shots.retain(|PendingShot { reply, deadline, .. }| {
            if now < *deadline {
                return true;
            }
            let _ = reply.send(json!({"ok": false, "error": "no frame was presented (window hidden?); use ui.render"}));
            false
        });
    }
}

/// A screenshot asked for by a control channel, until the window has been drawn.
struct PendingShot {
    token: u64,
    path: Option<String>,
    region: Option<egui::Rect>,
    reply: std::sync::mpsc::Sender<Value>,
    deadline: f64,
    /// The folders of the agent that asked.
    roots: Option<std::sync::Arc<doc4me_engine::file_access::AutomationRoots>>,
}

/// Why AutoSave can't cover the document ([`WordApp::autosave_block`]); the switch is greyed out
/// and its tooltip gives [`AutoSaveBlock::reason`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoSaveBlock {
    /// The web app: saving is a download, there is no file to keep writing to.
    Browser,
    /// A new document that has never been saved.
    Unsaved,
    /// A file in a format that can't keep everything (Markdown, plain text, HTML…), by file name.
    Format { name: String },
    /// A file that was opened but not yet saved in this session.
    NotSavedHere,
}

impl AutoSaveBlock {
    /// What the user (or a script) is told, in the interface language.
    pub fn reason(&self) -> String {
        match self {
            AutoSaveBlock::Browser => {
                tl!("AutoSave isn't available in the browser: it can't write to your files. Save downloads a copy.").to_string()
            }
            AutoSaveBlock::Unsaved => tl!("Save the document to turn on AutoSave").to_string(),
            AutoSaveBlock::Format { name } => i18n::fmt(
                tl!("AutoSave only keeps .docx, .odt and .rtf files; {name} can't keep all formatting. Save as .docx to turn on AutoSave."),
                &[("name", name)],
            ),
            AutoSaveBlock::NotSavedHere => {
                tl!("Save the document to turn on AutoSave (a file you have only opened isn't rewritten until you save it)").to_string()
            }
        }
    }

    /// Whether Save As can lift the block (everywhere but the browser).
    pub fn save_as_helps(&self) -> bool {
        !matches!(self, AutoSaveBlock::Browser)
    }
}

/// What a link followed on the web opens with: its page gets no `window.opener`, with which it could take
/// Doc4Me's tab to another address, and no referrer.
#[cfg(any(target_arch = "wasm32", test))]
const NEW_TAB_FEATURES: &str = "noopener,noreferrer";

/// Open a document's link in the browser. On the web eframe would open it without [`NEW_TAB_FEATURES`].
fn open_in_new_tab(ctx: &egui::Context, url: String) {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = ctx;
        let window = js_sys::global();
        if let Ok(open) = js_sys::Reflect::get(&window, &"open".into()) {
            // A blocked one is ignored, as eframe does.
            let _ = js_sys::Function::from(open).call3(&window, &url.into(), &"_blank".into(), &NEW_TAB_FEATURES.into());
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    ctx.open_url(egui::OpenUrl::new_tab(url));
}

/// Whether saving to `name` keeps the whole document (the formats `file.save` treats as the
/// document's own file, including macro-enabled documents and templates); anything else is a
/// copy that leaves it unsaved. AutoSave writes only these formats.
pub fn keeps_everything(name: &str) -> bool {
    let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "odt" | "ott" | "fodt" | "rtf" | "json" | "xml")
}

/// The dialog a user-run command opens when it lacks the input it needs (scripts and agents get
/// the command's own error or default instead): Select Recipients and Edit Recipient List without
/// data, Insert Merge Field without a field, Find Recipient without text, the If and Skip
/// Record If rules (or Rules with no rule at all) without a field, Table Properties without
/// settings, Symbol and Field without a character or code, and Enclose Characters without a shape.
fn input_dialog(id: &str, params: &Value) -> Option<&'static str> {
    let has = |k: &str| params.get(k).is_some_and(|v| !v.is_null());
    let rule = params.get("rule").and_then(Value::as_str).map(str::to_ascii_uppercase);
    match id {
        "file.rename" if !has("name") => Some("renameDocument"),
        "mailings.rules" if !has("field") => match rule.as_deref() {
            None | Some("IF") => Some("ruleIf"),
            Some("SKIPIF") => Some("ruleSkipIf"),
            _ => None,
        },
        "mailings.recipients" if !["csv", "path", "data", "rows"].into_iter().any(has) => Some("recipientList"),
        "mailings.editRecipients" if !has("rows") => Some("recipientList"),
        // Manage Fields without a change: the fields are edited in the recipient list.
        "mailings.manageFields" if !has("add") && !has("remove") && !has("rename") => Some("recipientList"),
        "mailings.insertField" if !has("field") => Some("insertMergeField"),
        "mailings.findRecipient" if !has("text") => Some("findRecipient"),
        // Symbol without a character and Field without a code show their dialogs (#321).
        "insert.symbol" if !has("char") => Some("symbol"),
        "insert.field" if !has("instr") => Some("field"),
        // Cross-reference and Cell Margins without settings show their dialogs; a script that names
        // the type still gets the list of targets.
        "insert.qrCode" if !has("text") => Some("qrCode"),
        "insert.crossReference" if !has("target") && !has("to") => Some("crossReference"),
        "table.cellMargins" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableCellMargins"),
        // Ink Equation without handwriting shows its writing pad.
        "insert.inkEquation" if !has("strokes") && !has("linear") => Some("inkEquation"),
        // Online Video without an address asks for one.
        "insert.video" if !has("url") => Some("insertVideo"),
        // Edit Field Code shows the selected field's code (#339).
        "fields.setCode" if !has("code") => Some("editFieldCode"),
        // SmartArt without a layout or items shows the layout picker.
        "insert.smartArt" if !has("layout") && !has("items") => Some("insertSmartArt"),
        // Chart without a type shows the gallery; Change Chart Type and Edit Data their dialogs.
        "insert.chart" if !has("type") && !has("data") => Some("insertChart"),
        "chart.type" if !has("type") => Some("changeChartType"),
        "chart.editData" if !["data", "categories", "series"].into_iter().any(has) => Some("chartData"),
        // Table Properties without settings shows the dialog (with settings it applies them).
        "table.properties" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableProperties"),
        // Tabs, Borders and Shading, and Page Borders without settings show their dialogs (#320).
        "para.tabs" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tabs"),
        "para.sort" if params.as_object().is_none_or(|m| m.is_empty()) => Some("paragraphSort"),
        "para.borders" if params.as_object().is_none_or(|m| m.is_empty()) => Some("borders"),
        "design.pageBorders" if params.as_object().is_none_or(|m| m.is_empty()) => Some("pageBorders"),
        // `null` is an answer here: it removes the password.
        "file.encrypt" if params.get("password").is_none() => Some("encryptPassword"),
        // Define New Multilevel List and Track Changes Options without settings show their dialogs.
        "list.define" if params.get("levels").is_none() => Some("defineList"),
        "review.trackingOptions" if params.as_object().is_none_or(|m| m.is_empty()) => Some("trackChangesOptions"),
        // Compare / Combine without a revised document, AutoCorrect / Smart Tags options without
        // settings and Restrict Editing without settings show their dialogs or pane (#412).
        "review.compare" if !has("path") && !has("text") => Some("compare"),
        "review.combine" if !has("path") && !has("text") => Some("combine"),
        "tools.autocorrect" if params.as_object().is_none_or(|m| m.is_empty()) => Some("autoCorrect"),
        "tools.smartTags" if params.as_object().is_none_or(|m| m.is_empty()) => Some("smartTags"),
        "review.restrict" | "file.protect" if params.as_object().is_none_or(|m| m.is_empty()) => Some("restrictEditing"),
        "insert.bookmark" | "insert.deleteBookmark" if !has("name") => Some("bookmark"),
        // Replace without a text to look for: Find and Replace.
        "edit.replace" if !has("text") => Some("replace"),
        // Font Size (Ctrl+Shift+P) without a size, as Font without a name: the Font dialog.
        "format.size" if !has("size") => Some("font"),
        "format.set" | "format.setDefault" if !has("props") => Some("font"),
        "format.spacing" | "format.position" if !has("points") => Some("font"),
        "format.scale" if !has("percent") => Some("font"),
        "format.underlineColor" if !has("color") => Some("font"),
        "para.set" | "para.setDefault" if !has("props") => Some("paragraph"),
        "edit.replaceAll" if !has("text") => Some("replace"),
        "styles.create" if !has("name") => Some("newStyle"),
        "styles.delete" | "styles.setVisibility" if !has("style") => Some("manageStyles"),
        "styles.copyFrom" if !has("path") => Some("organizer"),
        "styles.rename" if !has("style") => Some("organizer"),
        "tools.attachTemplate" if !has("path") => Some("templates"),
        "table.newStyle" if !has("name") => Some("newTableStyle"),
        "references.convertNotes" if !has("to") => Some("noteOptions"),
        "insert.database" if !["csv", "path", "data", "rows"].into_iter().any(has) => Some("insertDatabase"),
        "mailings.headerSource" if !has("path") => Some("createHeaderSource"),
        "format.font" if !has("name") && !has("eastAsia") => Some("font"),
        // Macros, and a table's Formula and Sort, without settings show their dialogs.
        "tools.macros" if !["run", "define", "delete"].into_iter().any(has) => Some("macros"),
        "table.formula" if !has("formula") => Some("tableFormula"),
        "table.sort" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableSort"),
        // Word Count from the keyboard or command search shows its dialog, as the ribbon does.
        "review.wordCount" if params.as_object().is_none_or(|m| m.is_empty()) => Some("wordCount"),
        // Content control Properties without settings shows the dialog.
        "developer.properties" if params.as_object().is_none_or(|m| m.is_empty()) => Some("controlProperties"),
        // Legacy form fields: Form Field without a kind, Options and Help Text without settings.
        "developer.formField" if !has("type") => Some("insertFormField"),
        "developer.formFieldOptions" if params.as_object().is_none_or(|m| m.is_empty()) => Some("formFieldOptions"),
        "developer.formFieldHelp" if params.as_object().is_none_or(|m| m.is_empty()) => Some("formFieldHelp"),
        "review.protectSections" if !has("protected") => Some("sectionProtection"),
        // AutoSummarize without a type asks how to show the summary.
        "tools.autoSummarize" if !has("type") => Some("autoSummarize"),
        // Format Frame without settings: the Frame dialog.
        "format.frame" if params.as_object().is_none_or(|m| m.is_empty()) => Some("formatFrame"),
        // Chinese Conversion without a direction asks which way.
        "review.chineseConversion" if !has("to") => Some("chineseConversion"),
        // Hangul Hanja Conversion without a direction asks which way (and which Hanja).
        "review.hangulHanja" if !has("to") => Some("hangulHanja"),
        // Edit Links to Files without an action lists the links in its dialog.
        "file.editLinks" if !has("action") => Some("editLinks"),
        // Show Repairs lists them in its dialog.
        "file.showRepairs" => Some("showRepairs"),
        // The Japanese Consistency Checker without a spelling to keep lists the spellings.
        "review.consistencyChecker" if !has("to") => Some("consistencyChecker"),
        // Enclose Characters without a shape (null is one: it takes the enclosure away).
        "format.enclose" if params.get("shape").is_none() => Some("enclose"),
        // Asian Layout: Fit Text without a width, Two Lines in One without on or off.
        "format.fitText" if params.get("width").is_none() => Some("fitText"),
        "format.twoLinesInOne" if !has("value") => Some("twoLinesInOne"),
        "format.horizontalInVertical" if !has("value") => Some("horizontalInVertical"),
        // Footnote and Endnote without settings shows its dialog (#385).
        "references.noteOptions" if params.as_object().is_none_or(|m| m.is_empty()) => Some("noteOptions"),
        // References dialogs (#402): Insert Caption, Insert Index, Mark Entry, Manage Sources and
        // Insert Citation without a source.
        "references.caption" | "references.index" if params.as_object().is_none_or(|m| m.is_empty()) => {
            Some(if id == "references.caption" { "caption" } else { "index" })
        }
        "references.markEntry" if !has("entry") => Some("markEntry"),
        "references.markTocEntry" if !has("entry") => Some("markTocEntry"),
        // Insert Table of Figures, Insert Table of Authorities and Mark Citation (Alt+Shift+I).
        "references.tableOfFigures" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableOfFigures"),
        "references.tableOfAuthorities" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableOfAuthorities"),
        "references.markCitation" if !has("entry") => Some("markCitation"),
        "references.sources" if params.as_object().is_none_or(|m| m.is_empty()) => Some("sourceManager"),
        "references.citation" if !has("tag") && !has("source") => Some("createSource"),
        // Templates and Add-ins, and the Organizer without a file to list (#377).
        "tools.templates" => Some("templates"),
        "styles.organizer" if !has("path") => Some("organizer"),
        // Language, Envelopes and Labels without settings show their dialogs (#407).
        "review.language" if params.as_object().is_none_or(|m| m.is_empty()) => Some("language"),
        "mailings.envelopes" if params.as_object().is_none_or(|m| m.is_empty()) => Some("envelopes"),
        "mailings.labels" if params.as_object().is_none_or(|m| m.is_empty()) => Some("labels"),
        // Word's Break, Highlight Changes and List Commands dialogs.
        "layout.break" if !has("kind") => Some("insertBreak"),
        "review.highlightChanges" if params.as_object().is_none_or(|m| m.is_empty()) => Some("highlightChanges"),
        "tools.listCommands" if !has("all") => Some("listCommands"),
        // Drawing Grid, Compatibility Options, Font Substitution, Insert Rows / Cells, Number and
        // Placeholder Name without their input.
        "layout.drawingGrid" | "file.compatibilityOptions" | "table.insertRows" if params.as_object().is_none_or(|m| m.is_empty()) => {
            Some(match id {
                "layout.drawingGrid" => "drawingGrid",
                "file.compatibilityOptions" => "compatibilityOptions",
                _ => "insertRows",
            })
        }
        "file.fontSubstitution" if !has("convert") => Some("fontSubstitution"),
        "table.insertCells" if !has("shift") => Some("insertCells"),
        "table.split" if params.as_object().is_none_or(|m| m.is_empty()) => Some("splitCells"),
        // Convert Text to Table and Convert to Text without settings.
        "table.fromText" if params.as_object().is_none_or(|m| m.is_empty()) => Some("textToTable"),
        "table.toText" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tableToText"),
        "insert.number" if !has("number") => Some("insertNumber"),
        "references.placeholder" if !has("name") => Some("placeholderName"),
        "references.autoCaption" if !has("set") => Some("autoCaption"),
        // Cell Options and Table Positioning.
        "table.cellOptions" if params.as_object().is_none_or(|m| m.is_empty()) => Some("cellOptions"),
        "table.positioning" if params.as_object().is_none_or(|m| m.is_empty()) => Some("tablePositioning"),
        // Layout, Format Picture and Format Shape for the selected object.
        "layout.pageNumberFormat" if params.as_object().is_none_or(|m| m.is_empty()) => Some("pageNumbers"),
        "arrange.layout" if params.as_object().is_none_or(|m| m.is_empty()) => Some("objectLayout"),
        "arrange.rotation" | "shape.rotation" if !has("degrees") => Some("objectSize"),
        "picture.size" | "shape.size" if params.as_object().is_none_or(|m| m.is_empty()) => Some("objectSize"),
        "table.columnWidth" if !has("width") => Some("tableProperties"),
        "table.rowHeight" if !has("height") => Some("tableProperties"),
        "table.altText" if !has("text") && !has("title") => Some("tableProperties"),
        "picture.format" if params.as_object().is_none_or(|m| m.is_empty()) => Some("formatPicture"),
        "shape.format" if params.as_object().is_none_or(|m| m.is_empty()) => Some("formatShape"),
        // Modify Style without a style: the style of the paragraph at the caret.
        "styles.modify" if !has("style") => Some("modifyStyle"),
        // Finish & Merge › Edit Individual Documents and Print Documents (Alt+Shift+N / M): Word's
        // Merge to New Document and Merge to Printer dialogs (which records, blank lines).
        "mailings.finish" | "mailings.print" if params.as_object().is_none_or(|m| m.is_empty()) => {
            Some(if id == "mailings.finish" { "mergeToNew" } else { "mergeToPrinter" })
        }
        _ => None,
    }
}

/// User commands that close the document shown. New, Open, Finish & Merge and the others that make
/// a document open it beside this one, so they discard nothing; `file.closeDocument` with `id` or
/// `force` never asks.
pub(crate) fn discards_document(id: &str, params: &Value) -> bool {
    let given = |k: &str| params.get(k).is_some_and(|v| !v.is_null());
    match id {
        "file.close" => true,
        "file.closeDocument" => !given("id") && !given("force"),
        _ => false,
    }
}

/// Commands that save, export, print, protect or close the document: comment text still being typed
/// is written before them.
fn flushes_comment_drafts(id: &str, params: &Value) -> bool {
    matches!(
        id,
        "file.save"
            | "file.saveAs"
            | "file.saveTemplate"
            | "file.closeDocument"
            | "review.restrict"
            | "file.exportPdf"
            | "file.exportPng"
            | "file.exportJpeg"
            | "file.print"
            | "file.printPdf"
            | "file.share"
            | "ui.print"
            | "ui.printSubmit"
    ) || discards_document(id, params)
}

/// Wall-clock milliseconds since the Unix epoch: the system clock, or the browser's on the web.
pub fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use std::time::{SystemTime, UNIX_EPOCH};
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
    }
    // `SystemTime::now()` panics on wasm32-unknown-unknown, so ask the browser's clock.
    #[cfg(target_arch = "wasm32")]
    {
        let ms = js_sys::Date::now();
        if ms.is_finite() && ms > 0.0 { ms } else { 0.0 }
    }
}

#[cfg(test)]
mod hover_stability;
#[cfg(test)]
mod keep_view_tests;
#[cfg(test)]
mod next_ui_tests;
#[cfg(test)]
mod object_mouse_tests;
#[cfg(test)]
mod table_border_tests;
#[cfg(test)]
mod table_mouse_tests;
#[cfg(test)]
mod tests_perf;
#[cfg(test)]
#[path = "window_tests/app.rs"]
mod window_app;
#[cfg(test)]
#[path = "window_tests/app_chrome.rs"]
mod window_app_chrome;
#[cfg(test)]
#[path = "window_tests/app_ribbon.rs"]
mod window_app_ribbon;
#[cfg(test)]
#[path = "window_tests/context_menu.rs"]
mod window_context_menu;
#[cfg(test)]
#[path = "window_tests/custom_properties.rs"]
mod window_custom_properties;
#[cfg(test)]
#[path = "window_tests/dialog_checks.rs"]
mod window_dialog_checks;
#[cfg(test)]
#[path = "window_tests/dialog_keys.rs"]
mod window_dialog_keys;
#[cfg(test)]
#[path = "window_tests/fields.rs"]
mod window_fields;
#[cfg(test)]
#[path = "window_tests/file_page.rs"]
mod window_file_page;
#[cfg(test)]
#[path = "window_tests/file_pickers.rs"]
mod window_file_pickers;
#[cfg(test)]
#[path = "window_tests/font_dialog.rs"]
mod window_font_dialog;
#[cfg(test)]
#[path = "window_tests/format_shape.rs"]
mod window_format_shape;
#[cfg(test)]
#[path = "window_tests/keeps_place.rs"]
mod window_keeps_place;
#[cfg(test)]
#[path = "window_tests/keyboard_home.rs"]
mod window_keyboard_home;
#[cfg(test)]
#[path = "window_tests/links.rs"]
mod window_links;
#[cfg(test)]
#[path = "window_tests/modal_dialogs.rs"]
mod window_modal_dialogs;
#[cfg(test)]
#[path = "window_tests/narrow_windows.rs"]
mod window_narrow_windows;
#[cfg(test)]
#[path = "window_tests/nav_search.rs"]
mod window_nav_search;
#[cfg(test)]
#[path = "window_tests/page_and_paragraph.rs"]
mod window_page_and_paragraph;
#[cfg(test)]
#[path = "window_tests/page_numbers.rs"]
mod window_page_numbers;
#[cfg(test)]
#[path = "window_tests/page_pointer.rs"]
mod window_page_pointer;
#[cfg(test)]
#[path = "window_tests/ribbon_tips.rs"]
mod window_ribbon_tips;
#[cfg(test)]
#[path = "window_tests/rig.rs"]
mod window_rig;
#[cfg(test)]
#[path = "window_tests/styles_and_shapes.rs"]
mod window_styles_and_shapes;
#[cfg(test)]
#[path = "window_tests/whole_window.rs"]
mod window_whole;

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    fn mod_key(key: egui::Key) -> egui::Event {
        egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }
    }

    /// Issue #14: Mod+- (optional hyphen) also zoomed the whole window out, so it read as "zoom out".
    #[test]
    fn word_shortcuts_do_not_zoom_the_window() {
        let ctx = egui::Context::default();
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default());
        let mut frame = |events: Vec<egui::Event>| {
            let input = egui::RawInput { events, ..Default::default() };
            // No painter here: dropping the font atlas delta unapplied trips an epaint debug assertion.
            ctx.run_ui(input, |ui| app.logic(ui.ctx())).drop_without_applying_deltas();
        };
        frame(Vec::new());
        frame(vec![mod_key(egui::Key::Minus)]);
        frame(vec![mod_key(egui::Key::Minus)]);
        frame(Vec::new());
        assert_eq!(ctx.zoom_factor(), 1.0);
    }

    /// Issue #117: a viewport command schedules a repaint, so resending the title every frame kept
    /// the app redrawing at the monitor's refresh rate while idle.
    #[test]
    fn window_title_is_sent_only_when_it_changes() {
        let ctx = egui::Context::default();
        let mut app = app();
        let titles = |app: &mut WordApp| {
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                app.logic(ui.ctx());
                app.ui(ui);
            });
            let n = out.viewport_output.values().flat_map(|v| v.commands.iter()).filter(|c| matches!(c, egui::ViewportCommand::Title(_))).count();
            out.drop_without_applying_deltas();
            n
        };
        // The first frames only install fonts; the title goes out once, on the first full frame.
        let first: usize = (0..4).map(|_| titles(&mut app)).sum();
        assert_eq!(first, 1);
        assert_eq!(titles(&mut app), 0);
        assert_eq!(titles(&mut app), 0);
        app.session.dirty = true;
        assert_eq!(titles(&mut app), 1);
    }

    fn app() -> WordApp {
        WordApp::new(Session::new(doc4me_doc::Document::new()), Services::default())
    }

    #[test]
    fn highlighter_mode_does_not_change_the_document_when_toggled() {
        let mut app = app();
        assert_eq!(app.execute("ui.highlighter", json!({})).unwrap()["active"], true);
        assert_eq!(app.run("ui.highlighter", json!({})).unwrap()["active"], false);
        assert!(!app.session.dirty);
        app.session.view_only = true;
        assert!(app.run("ui.highlighter", json!({"value": true})).is_err());
    }

    fn cloud_file(provider: cloud_drive::CloudProvider, name: &str, remote_name: &str, mime_type: Option<&str>) -> cloud_drive::CloudFile {
        cloud_drive::CloudFile {
            provider,
            id: "file-id".into(),
            name: name.into(),
            remote_name: remote_name.into(),
            mime_type: mime_type.map(str::to_string),
            parent_id: None,
            drive_id: None,
            e_tag: None,
            version: None,
            resource_key: None,
            share_url: None,
        }
    }

    #[test]
    fn cloud_save_names_legacy_doc_as_docx_and_exports_google_docs_as_docx() {
        for provider in [cloud_drive::CloudProvider::GoogleDrive, cloud_drive::CloudProvider::OneDrive] {
            let legacy = cloud_file(provider, "Report.doc", "Report.doc", None);
            assert_eq!(WordApp::cloud_save_name(&legacy).as_deref(), Some("Report.docx"));
        }

        let google_doc = cloud_file(cloud_drive::CloudProvider::GoogleDrive, "Plan.docx", "Plan", Some("application/vnd.google-apps.document"));
        assert_eq!(WordApp::cloud_save_name(&google_doc).as_deref(), Some("Plan.docx"));

        let onedrive_docx = cloud_file(cloud_drive::CloudProvider::OneDrive, "Report.docx", "Report.docx", None);
        assert_eq!(WordApp::cloud_save_name(&onedrive_docx).as_deref(), Some("Report.docx"));
    }

    /// WordCraft #3634: a NUL in the document's title (from its properties) or file name never
    /// reaches the window title, which X11 turns into a C string.
    #[test]
    fn window_title_never_holds_nul() {
        let mut a = app();
        a.session.doc.core.title = "Re\0port".into();
        assert_eq!(a.title_stem(), "Report");
        a.session.doc.core.title = "\0\0".into();
        assert_eq!(a.title_stem(), tl!("Document1"));
        a.session.path = Some(std::path::PathBuf::from("/tmp/na\0me.docx"));
        assert!(!a.title_stem().contains('\0'));
    }

    /// File › Options › Advanced › Animation: the caret's animation is a UI command, kept between
    /// runs.
    #[test]
    fn caret_animation_is_a_ui_command_and_survives_a_restart() {
        let mut a = app();
        assert_eq!(a.run("ui.caretAnimation", json!({})).unwrap(), json!({"caretAnimation": true}), "on by default; no value reads it");
        assert_eq!(a.run("ui.caretAnimation", json!({"value": false})).unwrap(), json!({"caretAnimation": false}));
        for junk in [json!({"value": "yes"}), json!({"value": 1}), json!({"value": null}), json!({"value": [true]})] {
            assert!(a.run("ui.caretAnimation", junk).is_err());
        }
        assert!(!a.ui.caret_animation, "a rejected value keeps the setting");
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        assert!(saved.contains(r#""caretAnimation":false"#), "{saved}");
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert!(!b.ui.caret_animation);
        // Settings saved before the option existed leave it on.
        let old: UiState = serde_json::from_str(r#"{"tab":"Insert"}"#).unwrap();
        assert!(old.caret_animation && old.tab == "Insert");
        assert_eq!(a.run("ui.caretAnimation", json!({"value": true})).unwrap()["caretAnimation"], true);
    }

    /// Insert › Icons (#309) opens the icon picker from the ribbon; an id inserts without it.
    #[test]
    fn icons_button_opens_the_picker_and_ids_insert_directly() {
        let mut a = app();
        a.run("insert.icon", json!({})).unwrap();
        assert_eq!(a.dialog.as_ref().map(dialogs::Dialog::name), Some("icons"));
        a.dialog = None;
        let r = a.run("insert.icon", json!({"id": "sun", "size": 36})).unwrap();
        assert_eq!(r["icon"], "sun");
        assert!(a.dialog.is_none(), "an id inserts without the dialog");
        assert!(a.selected_picture_media().is_some());
    }

    /// Table Layout › Properties (#44) opens the dialog from the ribbon; OK sends only what
    /// changed, as one `table.properties` step. Scripts with settings never see the dialog.
    #[test]
    fn table_properties_button_opens_the_dialog() {
        let mut a = app();
        a.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
        a.run("table.properties", json!({})).unwrap();
        let Some(dialogs::Dialog::TableProperties { form, basis }) = a.dialog.clone() else { panic!("no dialog: {:?}", a.dialog) };
        assert_eq!(form.changes(&basis), json!({}), "untouched, nothing changes");
        let mut f = (*form).clone();
        f.align = "center".into();
        f.row_height_on = true;
        f.row_height = 0.5;
        f.row_exact = true;
        f.header_row = true;
        let changes = f.changes(&basis);
        assert_eq!(changes, json!({"align": "center", "rowHeight": 36.0, "rowHeightRule": "exact", "headerRow": true}));
        a.dialog = None;
        a.run("table.properties", changes).unwrap();
        assert!(a.dialog.is_none(), "settings apply without the dialog");
        let (tp, _, _) = a.session.sel.focus.path.cell().unwrap();
        let t = a.session.doc.table(a.session.sel.focus.story, &tp).unwrap();
        assert_eq!(t.props.align, Some(doc4me_doc::props::Align::Center));
        assert_eq!((t.rows[0].props.height, t.rows[0].props.header), (Some(36.0), true));
        assert_eq!(dialogs::TableForm::read(&a).unwrap().changes(&f), json!({}), "the dialog reopens with the new values");
        // Table direction (#362) is one more setting of the same step.
        let mut g = dialogs::TableForm::read(&a).unwrap();
        let basis = g.clone();
        g.rtl = true;
        assert_eq!(g.changes(&basis), json!({"rtl": true}));
        // So is keeping the table on the page of what follows it.
        let mut k = basis.clone();
        k.keep_with_next = true;
        assert_eq!(k.changes(&basis), json!({"keepWithNext": true}));
        a.run("table.properties", k.changes(&basis)).unwrap();
        assert!(dialogs::TableForm::read(&a).unwrap().keep_with_next);
    }

    /// Table Properties over several rows: a setting they differ in shows as mixed and stays as it
    /// is when left alone; one click gives it to all of them.
    #[test]
    fn table_properties_of_rows_that_differ() {
        use egui_kittest::kittest::Queryable as _;
        let rows = |a: &WordApp| {
            let (tp, _, _) = a.session.sel.focus.path.cell().unwrap();
            let t = a.session.doc.table(a.session.sel.focus.story, &tp).unwrap();
            t.rows.iter().map(|r| (r.props.cant_split, r.props.height)).collect::<Vec<_>>()
        };
        let mut a = app();
        a.run("insert.table", json!({"rows": 3, "cols": 2})).unwrap();
        a.run("table.properties", json!({"allowBreak": false, "rowHeight": 40.0, "valign": "bottom"})).unwrap();
        a.run("table.selectTable", json!({})).unwrap();
        let form = dialogs::TableForm::read(&a).unwrap();
        assert_eq!(form.mixed, ["allowBreak", "rowHeight", "valign"]);
        assert_eq!(form.changes(&form), json!({}));
        assert_eq!((form.valign.as_str(), form.header_row), ("", false));

        a.run("table.properties", json!({})).unwrap();
        let (before, undo) = (rows(&a), a.session.undo_depth());
        let mut h = window_app::harness(a);
        h.run_steps(3);
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert!(h.state().dialog.is_none());
        assert_eq!((rows(h.state()), h.state().session.undo_depth()), (before, undo), "left alone, nothing changes");

        h.state_mut().run("table.properties", json!({})).unwrap();
        h.run_steps(3);
        h.get_by_label("Allow row to break across pages").click();
        h.run_steps(2);
        // On and off again: no row has a height of its own any more.
        for _ in 0..2 {
            h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Specify height:").click();
            h.run_steps(2);
        }
        h.get_by_label("OK").click();
        h.run_steps(3);
        assert_eq!(rows(h.state()), [(false, None); 3]);
        let form = dialogs::TableForm::read(h.state()).unwrap();
        assert_eq!((form.mixed.as_slice(), form.allow_break), (["valign".to_string()].as_slice(), true));
    }

    /// Home › Font › Enclose Characters (#297): the button opens the dialog on the selected
    /// character; the dialog's OK is `format.enclose`, and it reopens showing the enclosure.
    #[test]
    fn enclose_characters_button_opens_the_dialog() {
        let mut a = app();
        a.run("text.insert", json!({"text": "a 字 b"})).unwrap();
        a.run("select.text", json!({"text": "字"})).unwrap();
        a.run("format.enclose", json!({})).unwrap();
        let Some(dialogs::Dialog::Enclose { style, text, shape }) = a.dialog.clone() else { panic!("no dialog: {:?}", a.dialog) };
        assert_eq!((style.as_str(), text.as_str(), shape.as_str()), ("shrink", "字", "circle"));
        a.dialog = None;
        a.run("format.enclose", json!({"shape": "square", "style": "enlarge", "text": "字"})).unwrap();
        assert!(a.dialog.is_none(), "a shape applies without the dialog");
        a.run("format.enclose", json!({})).unwrap();
        let Some(dialogs::Dialog::Enclose { style, shape, .. }) = a.dialog.clone() else { panic!("no dialog") };
        assert_eq!((style.as_str(), shape.as_str()), ("enlarge", "square"));
    }

    /// Home › Paragraph › Asian Layout: Fit Text and Two Lines in One open their dialogs on the
    /// selected text, which show what it has; a value applies without the dialog.
    #[test]
    fn asian_layout_buttons_open_their_dialogs() {
        let mut a = app();
        a.run("text.insert", json!({"text": "a 東京都 b"})).unwrap();
        a.run("select.text", json!({"text": "東京都"})).unwrap();
        a.run("format.fitText", json!({})).unwrap();
        let Some(dialogs::Dialog::FitText { width, existing }) = a.dialog.clone() else { panic!("no dialog: {:?}", a.dialog) };
        assert_eq!((width, existing), (72.0, false));
        a.dialog = None;
        a.run("format.fitText", json!({"width": 60})).unwrap();
        assert!(a.dialog.is_none(), "a width applies without the dialog");
        a.run("format.fitText", json!({})).unwrap();
        let Some(dialogs::Dialog::FitText { width, existing }) = a.dialog.clone() else { panic!("no dialog") };
        assert_eq!((width, existing), (60.0, true));
        a.dialog = None;
        a.run("format.twoLinesInOne", json!({})).unwrap();
        let Some(dialogs::Dialog::TwoLinesInOne { on, brackets, existing, .. }) = a.dialog.clone() else { panic!("no dialog") };
        assert_eq!((on, brackets.as_str(), existing), (true, "none", false));
        a.dialog = None;
        a.run("format.twoLinesInOne", json!({"value": true, "brackets": "square"})).unwrap();
        a.run("format.twoLinesInOne", json!({})).unwrap();
        let Some(dialogs::Dialog::TwoLinesInOne { brackets, existing, .. }) = a.dialog.clone() else { panic!("no dialog") };
        assert_eq!((brackets.as_str(), existing), ("square", true));
        a.dialog = None;
        a.run("format.horizontalInVertical", json!({})).unwrap();
        let Some(dialogs::Dialog::HorizontalInVertical { value }) = a.dialog.clone() else { panic!("no Horizontal in Vertical dialog") };
        assert!(!value);
        a.dialog = None;
        a.run("format.horizontalInVertical", json!({"value": true})).unwrap();
        assert_eq!(doc4me_engine::cmd::asian_layout::state(&a.session)["horizontalInVertical"], json!(true));
    }

    /// Find Options (Japanese): `edit.fuzzyOptions` without settings opens Advanced Find with its
    /// search options shown; Sounds like (Japanese) is remembered for the next time.
    #[test]
    fn japanese_find_options_open_in_advanced_find() {
        let mut a = app();
        a.run("edit.find", json!({"text": "コーヒー", "fuzzy": true})).unwrap();
        a.run("edit.fuzzyOptions", json!({})).unwrap();
        a.logic(&egui::Context::default());
        let Some(dialogs::Dialog::Find { extra, replace_mode, .. }) = a.dialog.clone() else { panic!("no dialog: {:?}", a.dialog) };
        assert!(extra.more && extra.fuzzy && !replace_mode, "{extra:?}");
    }

    /// Issue #139: Ctrl+wheel over the page didn't zoom.
    #[test]
    fn ctrl_wheel_over_canvas_zooms() {
        let ctx = egui::Context::default();
        let mut a = app();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        // The first frames install fonts; the canvas appears after them.
        for _ in 0..3 {
            frame(&mut a, Vec::new());
        }
        let over_page = a.canvas.canvas_rect.unwrap().center();
        frame(&mut a, vec![egui::Event::PointerMoved(over_page)]);
        let before = a.canvas.scale;
        let wheel = |y: f32| egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, y),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::COMMAND,
        };
        frame(&mut a, vec![wheel(1.0)]);
        for _ in 0..30 {
            frame(&mut a, Vec::new());
        }
        assert!(a.canvas.scale > before * 1.05, "Ctrl+wheel up zooms in: {before} -> {}", a.canvas.scale);
        let zoomed = a.canvas.scale;
        frame(&mut a, vec![wheel(-1.0)]);
        for _ in 0..30 {
            frame(&mut a, Vec::new());
        }
        assert!(a.canvas.scale < zoomed, "Ctrl+wheel down zooms out");
    }

    /// Issue #67: View › Zoom In from a fit mode zoomed *out*: Page Width showed 163% but Zoom In
    /// stepped from the stale manual 100% to 110%.
    #[test]
    fn view_tab_zoom_steps_from_the_shown_zoom_in_fit_modes() {
        let ctx = egui::Context::default();
        let mut a = app();
        a.run("ui.tab", json!({"tab": "View"})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let frame = |a: &mut WordApp| {
            for _ in 0..4 {
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                ctx.run_ui(input, |ui| {
                    a.logic(ui.ctx());
                    a.ui(ui);
                })
                .drop_without_applying_deltas();
            }
            a.canvas.scale / canvas::PX_PER_PT
        };
        let base = frame(&mut a);
        assert!((base - 1.0).abs() < 1e-3);
        for fit in ["view.pageWidth", "view.onePage", "view.multiplePages"] {
            a.run(fit, json!({})).unwrap();
            let fitted = frame(&mut a);
            assert!((fitted - base).abs() > 0.05, "{fit} changes the zoom");
            assert!((a.session.view.zoom - fitted).abs() < 1e-3, "{fit}: session zoom follows the shown zoom");
            a.run("view.zoomIn", json!({})).unwrap();
            let zin = frame(&mut a);
            assert!(zin > fitted, "{fit}: Zoom In zooms in: {fitted} -> {zin}");
            a.run(fit, json!({})).unwrap();
            frame(&mut a);
            a.run("view.zoomOut", json!({})).unwrap();
            let zout = frame(&mut a);
            assert!(zout < fitted, "{fit}: Zoom Out zooms out: {fitted} -> {zout}");
            // The Zoom dialog opens at the shown zoom.
            a.run(fit, json!({})).unwrap();
            frame(&mut a);
            a.run("ui.dialog", json!({"name": "zoom"})).unwrap();
            assert!(matches!(a.dialog, Some(dialogs::Dialog::Zoom { percent }) if (percent - (fitted * 100.0).round()).abs() < 1.0));
            a.dialog = None;
        }
        a.run("view.zoom100", json!({})).unwrap();
        assert!((frame(&mut a) - 1.0).abs() < 1e-3);
    }

    /// Issue #122: touchpad deltas scroll the page 1:1 at once; a wheel notch eases in to about
    /// three lines.
    #[test]
    fn touchpad_scrolls_one_to_one_and_wheel_notches_ease_in() {
        let ctx = egui::Context::default();
        let mut a = app();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 600.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame(&mut a, Vec::new());
        }
        let over_page = a.canvas.canvas_rect.unwrap().center();
        frame(&mut a, vec![egui::Event::PointerMoved(over_page)]);
        let wheel = |unit, y: f32, phase| egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit,
            delta: egui::vec2(0.0, y),
            phase,
            modifiers: egui::Modifiers::NONE,
        };
        let start = a.canvas.scroll_offset.y;
        frame(&mut a, vec![wheel(egui::MouseWheelUnit::Point, -40.0, egui::TouchPhase::Start)]);
        assert_eq!(a.canvas.scroll_offset.y, start + 40.0, "the first touchpad delta lands in the same frame");
        // Fingers lift; the coast after it is left to the unit tests (crate::scroll).
        frame(&mut a, vec![wheel(egui::MouseWheelUnit::Point, 0.0, egui::TouchPhase::End)]);
        a.canvas.wheel = Default::default();
        let at = a.canvas.scroll_offset.y;
        frame(&mut a, vec![wheel(egui::MouseWheelUnit::Line, -1.0, egui::TouchPhase::Move)]);
        let first = a.canvas.scroll_offset.y - at;
        for _ in 0..30 {
            frame(&mut a, Vec::new());
        }
        let notch = crate::scroll::notch_px(a.canvas.scale / crate::canvas::PX_PER_PT);
        assert!(first > 0.0 && first < notch, "a notch eases in: {first}");
        assert!((a.canvas.scroll_offset.y - at - notch).abs() < 0.5, "a notch scrolls {notch}: {}", a.canvas.scroll_offset.y - at);
    }

    /// Reading Mode: reflowed viewport-height columns, horizontal wheel/navigation, exit restores
    /// Print Layout without editing or changing the document's page setup.
    #[test]
    fn reading_mode_columns_wheel_turns_and_navigation() {
        let ctx = egui::Context::default();
        let mut a = app();
        a.run("text.insert", json!({"text": "One readable paragraph in many narrow columns. ".repeat(300)})).unwrap();
        a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
        let original = a.session.doc.settings.clone();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 740.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>, screen| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame(&mut a, vec![], screen);
        }
        a.run("view.readMode", json!({})).unwrap();
        for _ in 0..3 {
            frame(&mut a, vec![], screen);
        }
        let rects = &a.canvas.page_rects;
        assert!(rects.len() > 5, "reading should reflow: {}", rects.len());
        assert_eq!(a.canvas.cols, rects.len(), "one unwrapped row");
        assert!((rects[0].top() - rects[1].top()).abs() < 0.1);
        assert!(rects[1].left() > rects[0].right());
        assert!((rects[0].height() - (a.canvas.canvas_rect.unwrap().height() - 36.0)).abs() < 2.0);
        let initial_width = a.session.view.read_width;
        // A simple mouse click in a later visible column must neither pull that column
        // to the leading edge nor select text under the stationary, held pointer.
        let click = a.canvas.page_rects[2].center();
        assert!(a.canvas.canvas_rect.unwrap().contains(click));
        let initial_scroll = a.canvas.scroll_offset.x;
        let button =
            |pressed| egui::Event::PointerButton { pos: click, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        frame(&mut a, vec![egui::Event::PointerMoved(click), button(true)], screen);
        assert_eq!(a.session.layout().caret_on(&a.session.sel.focus, a.session.page_hint).unwrap().page, 2);
        frame(&mut a, vec![], screen); // mouse is still held at the same coordinates
        assert!((a.canvas.scroll_offset.x - initial_scroll).abs() < 0.5, "click must not scroll a later column to the left");
        assert!(a.session.sel.is_collapsed(), "stationary click must not create a selection");
        frame(&mut a, vec![button(false)], screen);
        frame(&mut a, vec![], screen);
        assert!((a.canvas.scroll_offset.x - initial_scroll).abs() < 0.5);
        assert!(a.session.sel.is_collapsed());
        // An explicit caret move outside the visible columns must still reveal its destination.
        a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 5000)})).unwrap();
        frame(&mut a, vec![], screen);
        assert!(a.canvas.scroll_offset.x > initial_scroll + a.session.view.read_width * a.canvas.scale);
        a.run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
        frame(&mut a, vec![], screen);
        assert!((a.canvas.scroll_offset.x - initial_scroll).abs() < 0.5);
        let over = a.canvas.canvas_rect.unwrap().center();
        frame(&mut a, vec![egui::Event::PointerMoved(over)], screen);
        frame(
            &mut a,
            vec![egui::Event::MouseWheel {
                source: egui::MouseWheelSource::Unknown,
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -65.0),
                phase: egui::TouchPhase::Start,
                modifiers: egui::Modifiers::NONE,
            }],
            screen,
        );
        let step = a.session.view.read_width * a.canvas.scale + 18.0;
        assert!(a.canvas.scroll_offset.x > 0.0 && a.canvas.scroll_offset.x < step, "a wheel turn animates instead of jumping");
        let first = a.canvas.scroll_offset.x;
        frame(&mut a, vec![], screen);
        assert!(a.canvas.scroll_offset.x > first, "smooth motion continues after the wheel event");
        for _ in 0..23 {
            frame(&mut a, vec![], screen);
        }
        assert!((a.canvas.scroll_offset.x - step).abs() < 1.0, "animation settles exactly on column boundary");
        assert_eq!(a.canvas.scroll_offset.y, 0.0);
        canvas::turn_read_page(&mut a, 1.0);
        for _ in 0..25 {
            frame(&mut a, vec![], screen);
        }
        assert!((a.canvas.scroll_offset.x - 2.0 * step).abs() < 1.0);
        let x = a.canvas.scroll_offset.x;
        // A heading navigation request must position its column at the leading edge,
        // not wherever egui's generic scroll_to_rect decides the caret is visible.
        let target = doc4me_doc::Pos::body(0, 5000);
        a.run("view.navigationPane", json!({"value": true})).unwrap();
        a.run("caret.set", json!({"pos": target})).unwrap();
        a.canvas.nav_to_caret = true;
        a.canvas.scroll_to_caret = false;
        frame(&mut a, vec![], screen);
        let page = a.session.layout().caret_on(&a.session.sel.focus, a.session.page_hint).unwrap().page;
        let step = a.session.view.read_width * a.canvas.scale + 18.0;
        assert!((a.canvas.scroll_offset.x - (page as f32 * step)).abs() < 1.0, "heading must align its column beside the navigation pane");
        assert!(a.canvas.scroll_offset.x != x);
        // Resizing changes the content width (reflow), not the zoom or the print paper width.
        let narrow = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(850.0, 630.0));
        let before_resize = a.canvas.scroll_offset.x;
        let before_layout = a.session.layout();
        let anchor = a.canvas.read_first_visible.clone().unwrap();
        frame(&mut a, vec![], narrow);
        assert!(std::sync::Arc::ptr_eq(&before_layout, &a.session.layout()), "resize frames reuse cached pagination");
        assert!((a.canvas.scroll_offset.x - before_resize).abs() < 1.0, "no jump while resize is in progress");
        assert_eq!(a.session.view.read_width, initial_width, "expensive repagination is deferred during resizing");
        for _ in 0..15 {
            frame(&mut a, vec![], narrow);
        }
        assert_ne!(a.session.view.read_width, initial_width);
        assert!(!std::sync::Arc::ptr_eq(&before_layout, &a.session.layout()), "stable viewport commits one repagination");
        let target_page = a.session.layout().caret_on(&anchor, 0).unwrap().page;
        let new_step = a.session.view.read_width * a.canvas.scale + 18.0;
        assert!(
            (a.canvas.scroll_offset.x - target_page as f32 * new_step).abs() < 1.0,
            "resize must preserve visible text anchor, not jump to editing caret"
        );
        assert!((a.canvas.scale - canvas::PX_PER_PT).abs() < 0.01);
        a.run("view.readColumnWidth", json!({"value": "page"})).unwrap();
        frame(&mut a, vec![], narrow);
        assert!(a.session.view.read_width <= 612.0);
        a.run("view.readTextSize", json!({"value": 125})).unwrap();
        frame(&mut a, vec![], narrow);
        assert!((a.canvas.scale / canvas::PX_PER_PT - 1.25).abs() < 0.01);
        // The Edit Document button works even when the navigation pane owns focus.
        a.run("view.printLayout", json!({})).unwrap();
        frame(&mut a, vec![], narrow);
        assert!(!a.session.view.read_mode);
        assert_eq!(a.session.view.mode, doc4me_layout::ViewMode::Print);
        assert_eq!(a.session.doc.settings, original);
    }

    /// An app whose host reports the system's animation setting as `system` holds it.
    fn app_with_system_animations(system: &std::rc::Rc<std::cell::Cell<Option<bool>>>) -> WordApp {
        let system = system.clone();
        let services = Services { animations_enabled: Some(Box::new(move || system.get())), ..Default::default() };
        WordApp::new(Session::new(doc4me_doc::Document::new()), services)
    }

    /// Animation effects: "Use system setting" (the default) follows what the host reports and is
    /// on when it reports nothing; On and Off ignore the system. The choice is kept between runs.
    #[test]
    fn animation_effects_setting_follows_the_system_and_survives_a_restart() {
        use theme::Animations;
        for (setting, system, on) in [
            (Animations::System, None, true),
            (Animations::System, Some(true), true),
            (Animations::System, Some(false), false),
            (Animations::On, Some(false), true),
            (Animations::Off, Some(true), false),
            (Animations::Off, None, false),
        ] {
            assert_eq!(setting.enabled(system), on, "{setting:?} with the system at {system:?}");
        }
        // No host hook (tests, headless screenshots): nothing is reported, so they are on.
        let mut a = app();
        assert_eq!(a.run("ui.animations", json!({})).unwrap(), json!({"animations": "system", "enabled": true, "system": null}));
        // The system has them off, as Windows reports with Animation effects switched off.
        let system = std::rc::Rc::new(std::cell::Cell::new(Some(false)));
        let mut a = app_with_system_animations(&system);
        assert_eq!(a.run("ui.animations", json!({})).unwrap(), json!({"animations": "system", "enabled": false, "system": false}));
        assert_eq!(a.run("ui.animations", json!({"value": "On"})).unwrap()["enabled"], true);
        system.set(Some(true));
        assert_eq!(a.run("ui.animations", json!({"value": "off"})).unwrap(), json!({"animations": "off", "enabled": false, "system": true}));
        assert!(a.run("ui.animations", json!({"value": "sometimes"})).is_err());
        assert_eq!(a.ui.animations, Animations::Off, "a rejected value keeps the setting");
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        assert!(saved.contains(r#""animations":"off""#), "{saved}");
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!(b.ui.animations, Animations::Off);
        assert!(!b.animations_on());
        // Preferences from before the setting, or with a value it doesn't know, follow the system.
        for raw in [r#"{"tab": "Insert"}"#, r#"{"animations": "wobbly", "tab": "Insert"}"#, r#"{"animations": 3, "tab": "Insert"}"#] {
            let ui = UiState::from_json(raw.as_bytes()).unwrap();
            assert_eq!((ui.animations, ui.tab.as_str()), (Animations::System, "Insert"), "{raw}");
        }
    }

    /// With the system's animation effects off (what Windows reports with Settings › Accessibility ›
    /// Visual effects › Animation effects off), a wheel notch scrolls the page its whole distance
    /// in one frame and egui's own fades and scroll glides are off. A change of the system's
    /// setting is followed from the next frame.
    #[test]
    fn wheel_notches_land_at_once_with_animation_effects_off() {
        let ctx = egui::Context::default();
        let system = std::rc::Rc::new(std::cell::Cell::new(Some(false)));
        let mut a = app_with_system_animations(&system);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 600.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame(&mut a, Vec::new());
        }
        assert!(!a.animations_on());
        assert_eq!(ctx.global_style().animation_time, 0.0, "no fades");
        assert_eq!(ctx.global_style().scroll_animation, egui::style::ScrollAnimation::none(), "no glide to the caret");
        let over_page = a.canvas.canvas_rect.unwrap().center();
        frame(&mut a, vec![egui::Event::PointerMoved(over_page)]);
        let notch_down = || egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let notch = crate::scroll::notch_px(a.canvas.scale / crate::canvas::PX_PER_PT);
        let at = a.canvas.scroll_offset.y;
        frame(&mut a, vec![notch_down()]);
        let landed = a.canvas.scroll_offset.y;
        assert!((landed - at - notch).abs() < 0.5, "the whole notch ({notch}) lands in its frame: {}", landed - at);
        for _ in 0..30 {
            frame(&mut a, Vec::new());
        }
        assert_eq!(a.canvas.scroll_offset.y, landed, "nothing is left to ease in");
        // Animation effects are switched back on in the system's settings: the next frame has it.
        system.set(Some(true));
        frame(&mut a, Vec::new());
        assert!(a.animations_on());
        assert_eq!(ctx.global_style().animation_time, egui::Style::default().animation_time);
        assert_eq!(ctx.global_style().scroll_animation, egui::Style::default().scroll_animation);
        frame(&mut a, vec![notch_down()]);
        let first = a.canvas.scroll_offset.y - landed;
        assert!(first > 0.0 && first < notch, "a notch eases in again: {first}");
    }

    /// With animation effects off a zoom step is finished in its own frame: Ctrl+wheel zooms the
    /// notch's whole step at once, the page is already placed and drawn as it will stay, and the
    /// status bar's zoom readout follows in the very next frame. Turns that arrive in small pieces
    /// (a touchpad pinch on Windows) add up to a step first rather than each zooming a little.
    #[test]
    fn zoom_steps_land_finished_with_animation_effects_off() {
        let ctx = egui::Context::default();
        let system = std::rc::Rc::new(std::cell::Cell::new(Some(false)));
        let mut a = app_with_system_animations(&system);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut t = 0.0;
        // One frame; returns how soon it asked to be drawn again.
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            let out = ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            });
            let again = out.viewport_output.values().map(|v| v.repaint_delay).min();
            out.drop_without_applying_deltas();
            again
        };
        for _ in 0..3 {
            frame(&mut a, Vec::new());
        }
        let over_page = a.canvas.canvas_rect.unwrap().center();
        frame(&mut a, vec![egui::Event::PointerMoved(over_page)]);
        frame(&mut a, Vec::new());
        let ctrl_wheel = |notches: f32| egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, notches),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::COMMAND,
        };
        let opts = egui::InputOptions::default();
        let notch_zoom = (opts.scroll_zoom_speed * opts.line_scroll_speed).exp();
        let before = a.canvas.scale;
        frame(&mut a, vec![ctrl_wheel(1.0)]);
        let (scale, pages) = (a.canvas.scale, a.canvas.page_rects.clone());
        assert!((scale / before - notch_zoom).abs() < 1e-3, "the whole notch in its frame: {before} -> {scale}");
        for _ in 0..30 {
            frame(&mut a, Vec::new());
            assert_eq!(a.canvas.scale, scale, "nothing is left to ease in");
            assert_eq!(a.canvas.page_rects, pages, "the page was already where and how it stays");
        }
        // Quarter notches: a step of about 10% with every second one, nothing in between.
        frame(&mut a, vec![ctrl_wheel(-0.25)]);
        assert_eq!(a.canvas.scale, scale, "a quarter notch isn't a step yet");
        frame(&mut a, vec![ctrl_wheel(-0.25)]);
        let stepped = a.canvas.scale;
        assert!((stepped / scale - (-0.1_f32).exp()).abs() < 1e-3, "{scale} -> {stepped}");
        for _ in 0..30 {
            frame(&mut a, Vec::new());
        }
        assert_eq!(a.canvas.scale, stepped);
        // Zoom Out (the status bar's minus, View › Zoom Out): the page changes in that frame, and
        // the frame asks for another at once so the readout beside the slider isn't left behind.
        assert_ne!(frame(&mut a, Vec::new()), Some(std::time::Duration::ZERO), "idle: nothing to redraw at once");
        a.run("view.zoomOut", json!({})).unwrap();
        assert_eq!(frame(&mut a, Vec::new()), Some(std::time::Duration::ZERO));
        let (scale, pages) = (a.canvas.scale, a.canvas.page_rects.clone());
        assert!(scale < stepped);
        frame(&mut a, Vec::new());
        assert_eq!((a.canvas.scale, &a.canvas.page_rects), (scale, &pages));
    }

    /// Issue #688: dragging a selection past the viewport's bottom edge scrolls on, and the
    /// selection keeps growing as the content moves under the stationary pointer.
    #[test]
    fn dragging_a_selection_past_the_viewport_edge_auto_scrolls() {
        let ctx = egui::Context::default();
        let mut a = app();
        // A few pages of text, so there is content below the fold.
        a.run("text.insert", json!({"text": "lorem ipsum dolor sit amet consectetur ".repeat(1200)})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 600.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp, events: Vec<egui::Event>| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { events, time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame(&mut a, Vec::new());
        }
        let (Some(vp), Some(page)) = (a.canvas.viewport, a.canvas.page_rects.first()) else { panic!("the canvas laid out") };
        let start = page.left_top() + egui::vec2(120.0, 150.0);
        frame(&mut a, vec![egui::Event::PointerMoved(start)]);
        frame(
            &mut a,
            vec![egui::Event::PointerButton { pos: start, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() }],
        );
        assert!(a.canvas.drag_selecting(), "the press started a drag-select");
        let base = a.session.sel.focus.clone();
        // Hold the pointer just past the viewport's bottom edge and let the frames run.
        let below = egui::pos2(vp.center().x, vp.max.y + 40.0);
        for _ in 0..30 {
            frame(&mut a, vec![egui::Event::PointerMoved(below)]);
        }
        assert!(a.canvas.scroll_offset.y > 0.0, "the view scrolled toward later content");
        assert!(a.session.sel.focus > base, "the selection followed the content");
        // The pointer never moves; the content keeps scrolling under it, so the selection must
        // keep growing.
        let grown = a.session.sel.focus.clone();
        for _ in 0..15 {
            frame(&mut a, vec![egui::Event::PointerMoved(below)]);
        }
        assert!(a.session.sel.focus > grown, "the selection keeps growing under a stationary pointer");
        frame(
            &mut a,
            vec![egui::Event::PointerButton { pos: below, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() }],
        );
        assert!(!a.canvas.drag_selecting());
        assert!(!a.session.sel.is_collapsed(), "the drag left a selection");
    }

    /// Issue #123: zoomed out, pages sit side by side, and clicks map to the page under the pointer.
    #[test]
    fn zoomed_out_pages_sit_side_by_side_and_clicks_land_on_them() {
        let ctx = egui::Context::default();
        let mut a = app();
        for _ in 0..3 {
            a.run("insert.pageBreak", json!({})).unwrap();
        }
        a.run("text.insert", json!({"text": "Last page"})).unwrap();
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        for _ in 0..3 {
            frame(&mut a);
        }
        let rects = a.canvas.page_rects.clone();
        assert_eq!(rects.len(), 4);
        assert!(rects[1].top() > rects[0].bottom(), "100%: one page per row");
        a.run("view.zoom", json!({"value": 30})).unwrap();
        for _ in 0..3 {
            frame(&mut a);
        }
        let rects = a.canvas.page_rects.clone();
        assert_eq!(a.canvas.cols, 4, "30%: all four pages fit across: {rects:?}");
        assert!((rects[3].top() - rects[0].top()).abs() < 1.0 && rects[3].left() > rects[2].right(), "{rects:?}");
        // A click inside the last page's text puts the caret on that page.
        let p = canvas::page_to_screen(&mut a, 3, 100.0, 80.0).unwrap();
        assert!(rects[3].contains(p), "{p:?} in {:?}", rects[3]);
        let pos = canvas::pos_from_screen(&mut a, p).unwrap();
        let caret = a.session.layout().caret_on(&pos, 3).unwrap();
        assert_eq!(caret.page, 3);
    }

    /// Issue #768: after One Page, zooming out (Zoom Out, the Zoom box, Ctrl + wheel) keeps one page per row.
    #[test]
    fn zoom_after_one_page_keeps_one_page_per_row() {
        let ctx = egui::Context::default();
        let mut a = app();
        for _ in 0..3 {
            a.run("insert.pageBreak", json!({})).unwrap();
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let mut t = 0.0;
        let mut frame = |a: &mut WordApp| {
            t += 1.0 / 60.0;
            let input = egui::RawInput { time: Some(t), screen_rect: Some(screen), ..Default::default() };
            ctx.run_ui(input, |ui| {
                a.logic(ui.ctx());
                a.ui(ui);
            })
            .drop_without_applying_deltas();
        };
        a.run("view.onePage", json!({})).unwrap();
        for _ in 0..3 {
            frame(&mut a);
        }
        assert_eq!(a.canvas.cols, 1);
        a.run("view.zoom", json!({"value": 30})).unwrap();
        for _ in 0..3 {
            frame(&mut a);
        }
        assert_eq!(a.canvas.cols, 1, "30% after One Page: still one page per row");
        a.run("view.multiplePages", json!({})).unwrap();
        a.run("view.zoom", json!({"value": 30})).unwrap();
        for _ in 0..3 {
            frame(&mut a);
        }
        assert_eq!(a.canvas.cols, 4, "30% after Multiple Pages: all four pages fit across");
    }

    #[test]
    fn user_name_survives_restart() {
        let mut first = app();
        first.run("file.setAuthor", json!({"name": "Ada Lovelace"})).unwrap();
        let saved = serde_json::to_vec(&first.prefs()).unwrap();

        let mut second = app();
        second.apply_prefs(serde_json::from_slice(&saved).unwrap());
        assert_eq!(second.session.author, "Ada Lovelace");

        // A later rename is what gets saved next, not the name loaded at startup.
        second.run("file.setAuthor", json!({"name": "Grace Hopper"})).unwrap();
        assert_eq!(second.prefs().author.as_deref(), Some("Grace Hopper"));
    }

    const UNSAVED: &str = "My unsaved novel chapter";

    /// An app whose new document has unsaved typing.
    fn typed() -> WordApp {
        let mut a = app();
        a.run("text.insert", json!({"text": UNSAVED})).unwrap();
        assert!(a.session.dirty);
        a
    }

    fn body_text(a: &WordApp) -> String {
        a.session.doc.plain_text(doc4me_doc::StoryRef::Body)
    }

    fn prompt(a: &WordApp) -> Option<&'static str> {
        a.dialog.as_ref().map(|d| d.name())
    }

    /// A fresh scratch folder for one test.
    fn scratch(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("doc4me-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A .docx on disk that the app didn't write.
    fn docx_on_disk(dir: &std::path::Path, text: &str) -> std::path::PathBuf {
        let path = dir.join("contract.docx");
        let mut s = Session::new(doc4me_doc::Document::from_text(text));
        s.run("file.save", &json!({"path": path.to_string_lossy()})).unwrap();
        path
    }

    /// New opens beside unsaved work, which stays open: nothing is asked, nothing is lost.
    #[test]
    fn new_keeps_unsaved_work_open() {
        let mut a = typed();
        let first = a.session.document_id();
        a.run("file.new", json!({"template": "letter"})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(!body_text(&a).contains(UNSAVED) && !body_text(&a).trim().is_empty(), "the template the user picked was used");
        assert!(!a.session.dirty);
        a.run("view.switchWindows", json!({"id": first})).unwrap();
        assert!(body_text(&a).contains(UNSAVED));
        assert!(a.session.dirty);
    }

    /// #55: a password-protected document asks for its password instead of
    /// opening blank; scripts get the error instead of a dialog; Encrypt with Password asks for one.
    #[test]
    fn password_protected_documents_ask_for_the_password() {
        let dir = scratch("password");
        let path = dir.join("locked.docx");
        let mut s = Session::new(doc4me_doc::Document::from_text("Locked away"));
        s.run("file.save", &json!({"path": path.to_string_lossy(), "password": "sesame"})).unwrap();

        let mut a = typed();
        assert!(a.execute("file.open", json!({"path": path.to_string_lossy()})).is_err(), "a script gets the error");
        assert_eq!(prompt(&a), None);
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(prompt(&a), Some("password"));
        assert!(body_text(&a).contains(UNSAVED), "nothing opens until the password fits");
        let state = serde_json::to_string(&a.dialog).unwrap();
        assert!(state.contains("locked.docx") && !state.contains("sesame"));

        let mut b = app();
        b.run("file.encrypt", json!({})).unwrap();
        assert_eq!(prompt(&b), Some("encryptPassword"));
        b.dialog = None;
        b.run("file.encrypt", json!({"password": null})).unwrap();
        assert_eq!(prompt(&b), None, "null removes the password without asking");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Open (after the file is picked), recent files and dropped files all go through `file.open`.
    #[test]
    fn open_keeps_unsaved_work_open() {
        let dir = scratch("open");
        let path = docx_on_disk(&dir, "Signed contract");
        let mut a = typed();
        let first = a.session.document_id();
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(body_text(&a).contains("Signed contract"));
        assert_eq!(a.session.path.as_deref(), Some(path.as_path()));
        a.show_document(first).unwrap();
        assert!(body_text(&a).contains(UNSAVED));
        assert!(a.session.dirty && a.session.path.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Mod+O without a path only shows the file picker, so it doesn't ask yet.
    #[test]
    fn open_without_a_path_only_shows_the_picker() {
        let mut a = typed();
        a.run("file.open", json!({})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(body_text(&a).contains(UNSAVED));
    }

    /// Mod+W ran `file.close`, which quit at once.
    #[test]
    fn close_asks_before_quitting() {
        let mut a = typed();
        a.run("file.close", json!({})).unwrap();
        assert_eq!(prompt(&a), Some("saveChanges"));
        assert!(!a.quit_requested);
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        assert!(!a.quit_requested);

        a.run("file.close", json!({})).unwrap();
        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        assert!(a.quit_requested);

        // A clean document closes straight away.
        let mut clean = app();
        clean.run("file.close", json!({})).unwrap();
        assert_eq!(prompt(&clean), None);
        assert!(clean.quit_requested);
    }

    /// The window's close button quit at once; now it asks (the host cancels the close on false).
    #[test]
    fn window_close_asks_first() {
        assert!(app().close_requested(), "a clean document closes");

        let mut a = typed();
        assert!(!a.close_requested());
        assert_eq!(prompt(&a), Some("saveChanges"));
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        assert!(!a.close_requested(), "asked again on the next click");

        a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
        assert!(a.quit_requested);
        assert!(a.close_requested(), "the close that follows goes ahead");
        assert!(body_text(&a).contains(UNSAVED), "nothing was replaced on the way out");
    }

    /// Enter activates the focused prompt button; it means Save only when no button has focus.
    /// (Enter on a focused Cancel or Don't Save used to be overridden by a blanket Enter → Save.)
    #[test]
    fn enter_answers_with_the_focused_button() {
        use egui_kittest::kittest::Queryable;
        for (focus, quits, saves) in [(Some("Cancel"), false, false), (Some("Don't Save"), true, false), (None, true, true)] {
            let dir = scratch(&format!("enter-{}", focus.map_or(0, str::len)));
            let path = docx_on_disk(&dir, "Draft");
            let before = std::fs::read(&path).unwrap();
            let mut a = app();
            a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
            a.run("text.insert", json!({"text": "Revised "})).unwrap();
            a.run("file.close", json!({})).unwrap();
            assert_eq!(prompt(&a), Some("saveChanges"));
            // The dialog's theme fonts are installed on the first frame and usable from the next.
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().build_ui_state(
                move |ui, app: &mut WordApp| {
                    let ctx = ui.ctx().clone();
                    if fonts {
                        dialogs::show(app, &ctx);
                    } else {
                        theme::install_fonts_for(&ctx, false);
                        fonts = true;
                    }
                },
                a,
            );
            for _ in 0..3 {
                h.step();
            }
            if let Some(label) = focus {
                h.get_by_label(label).focus();
                h.step();
                assert!(h.get_by_label(label).is_focused(), "{label} has focus");
            }
            h.key_press(egui::Key::Enter);
            for _ in 0..3 {
                h.step();
            }
            let a = h.state();
            assert_eq!(prompt(a), None, "{focus:?}: answered");
            assert_eq!(a.quit_requested, quits, "{focus:?}: quit");
            assert_eq!(std::fs::read(&path).unwrap() != before, saves, "{focus:?}: file written");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// #861: the save prompt answers from the keyboard alone. Save has focus when it opens, and
    /// Left/Right move the focus between Save, Don't Save and Cancel (stopping at the ends).
    #[test]
    fn arrow_keys_choose_the_save_prompt_answer() {
        use egui_kittest::kittest::Queryable;
        for (arrows, focused, quits, saves) in [
            (vec![egui::Key::ArrowLeft], "Save", true, true),
            (vec![egui::Key::ArrowRight], "Don't Save", true, false),
            (vec![egui::Key::ArrowRight, egui::Key::ArrowRight, egui::Key::ArrowRight], "Cancel", false, false),
            (vec![egui::Key::ArrowRight, egui::Key::ArrowRight, egui::Key::ArrowLeft], "Don't Save", true, false),
        ] {
            let dir = scratch(&format!("arrows-{}-{}", arrows.len(), focused.len()));
            let path = docx_on_disk(&dir, "Draft");
            let before = std::fs::read(&path).unwrap();
            let mut a = app();
            a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
            a.run("text.insert", json!({"text": "Revised "})).unwrap();
            a.run("file.close", json!({})).unwrap();
            assert_eq!(prompt(&a), Some("saveChanges"));
            let mut fonts = false;
            let mut h = egui_kittest::Harness::builder().build_ui_state(
                move |ui, app: &mut WordApp| {
                    let ctx = ui.ctx().clone();
                    if fonts {
                        dialogs::show(app, &ctx);
                    } else {
                        theme::install_fonts_for(&ctx, false);
                        fonts = true;
                    }
                },
                a,
            );
            for _ in 0..3 {
                h.step();
            }
            assert!(h.get_by_label("Save").is_focused(), "Save has focus when the prompt opens");
            for key in &arrows {
                h.key_press(*key);
                h.step();
            }
            assert!(h.get_by_label(focused).is_focused(), "{arrows:?}: {focused} has focus");
            h.key_press(egui::Key::Enter);
            for _ in 0..3 {
                h.step();
            }
            let a = h.state();
            assert_eq!(prompt(a), None, "{arrows:?}: answered");
            assert_eq!(a.quit_requested, quits, "{arrows:?}: quit");
            assert_eq!(std::fs::read(&path).unwrap() != before, saves, "{arrows:?}: file written");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// `ui.print` hands the document's PDF to the host's print hook, and is an error (with
    /// nothing printed) when the host has none.
    #[test]
    fn ui_print_needs_the_hosts_print_hook() {
        let mut a = typed();
        assert!(a.run("ui.print", json!({})).is_err(), "no print hook: an error");

        let got = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = got.clone();
        a.services.print = Some(Box::new(move |bytes| {
            seen.borrow_mut().push(bytes.to_vec());
            Ok(())
        }));
        let r = a.run("ui.print", json!({})).unwrap();
        assert_eq!(r["printing"], true);
        assert_eq!(got.borrow().len(), 1, "printed once");
        assert!(got.borrow().first().is_some_and(|b| b.starts_with(b"%PDF")), "the hook got a PDF");
        assert!(a.session.dirty, "printing is not a save");

        a.services.print = Some(Box::new(|_| Err("blocked by the browser".into())));
        a.status_msg = None;
        let e = a.run("ui.print", json!({})).unwrap_err();
        assert!(e.contains("blocked by the browser"), "{e}");
        assert!(a.status_msg.as_ref().is_some_and(|(m, _)| m.contains("blocked by the browser")), "the status bar says why");
    }

    /// Make Doc4Me the default… (#295) goes through the host's hook and reports the outcome in
    /// the status bar; without a hook (web, macOS) it's an error and nothing runs.
    #[test]
    fn make_default_app_needs_the_hosts_hook_and_reports_the_outcome() {
        let mut a = app();
        assert!(a.make_default_app().is_err(), "no hook: an error");

        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = calls.clone();
        a.services.make_default_app = Some(Box::new(move || {
            seen.set(seen.get() + 1);
            Ok(DefaultApp::MadeDefault)
        }));
        assert_eq!(a.make_default_app().unwrap()["default"], true);
        assert_eq!(calls.get(), 1);
        assert!(a.status_msg.as_ref().is_some_and(|(m, _)| m.contains("now the default")), "{:?}", a.status_msg);

        a.services.make_default_app = Some(Box::new(|| Ok(DefaultApp::SettingsOpened)));
        assert_eq!(a.make_default_app().unwrap()["settingsOpened"], true);
        assert!(a.status_msg.as_ref().is_some_and(|(m, _)| m.contains("Default apps")), "{:?}", a.status_msg);

        a.services.make_default_app = Some(Box::new(|| Err("xdg-mime isn't installed".into())));
        let e = a.make_default_app().unwrap_err();
        assert!(e.contains("xdg-mime isn't installed"), "{e}");
        assert!(a.status_msg.as_ref().is_some_and(|(m, _)| m.contains("xdg-mime isn't installed")), "the status bar says why");
        assert!(!a.session.dirty, "the document is untouched");
    }

    /// Changing the system's default apps needs the user's click: `ui.makeDefaultApp` through
    /// `run` (what the control channel, MCP and macros use) is refused and never reaches the hook.
    #[test]
    fn programmatic_calls_cannot_change_the_default_apps() {
        let mut a = app();
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let seen = calls.clone();
        a.services.make_default_app = Some(Box::new(move || {
            seen.set(seen.get() + 1);
            Ok(DefaultApp::MadeDefault)
        }));
        let e = a.run("ui.makeDefaultApp", json!({})).unwrap_err();
        assert!(e.contains("click"), "{e}");
        assert_eq!(calls.get(), 0, "the hook never ran");
    }

    /// The print settings reach the hook: bad ones print nothing, `copies` repeats the pages.
    #[test]
    fn ui_print_honours_the_print_settings() {
        let mut a = typed();
        let sizes = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let seen = sizes.clone();
        a.services.print = Some(Box::new(move |bytes| {
            seen.borrow_mut().push(bytes.len());
            Ok(())
        }));
        assert!(a.run("ui.print", json!({"pages": "7-9"})).is_err(), "page 7 doesn't exist");
        assert!(a.run("ui.print", json!({"range": "nope"})).is_err());
        assert!(sizes.borrow().is_empty(), "nothing was sent");
        a.run("ui.print", json!({"range": "current", "copies": 3})).unwrap();
        assert_eq!(sizes.borrow().len(), 1);
    }

    /// The Print page shows the Print button only when the host can print, and the button
    /// prints through `ui.print`.
    #[test]
    fn the_print_button_shows_only_with_a_print_hook() {
        use egui_kittest::kittest::Queryable;
        for hook in [false, true] {
            let printed = std::rc::Rc::new(std::cell::Cell::new(0));
            let mut a = app();
            if hook {
                let seen = printed.clone();
                a.services.print = Some(Box::new(move |_| {
                    seen.set(seen.get() + 1);
                    Ok(())
                }));
            }
            a.run("file.print", json!({})).unwrap();
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
                |ui, app: &mut WordApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                a,
            );
            for _ in 0..4 {
                h.step();
            }
            assert!(h.state().ui.backstage && h.state().ui.backstage_page == "print", "the Print page is open");
            let explanation = if hook {
                "The printer, two-sided printing and pages per sheet are chosen in that dialog."
            } else {
                "Printing goes through a PDF you can print from any viewer."
            };
            assert!(h.query_by_label(explanation).is_some(), "hook {hook}: the Print page explains the available print flow");
            assert_eq!(
                h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::CheckBox).label("Print Markup")).count(),
                1,
                "hook {hook}: Print Markup has one control in the settings panel",
            );
            assert!(
                h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::ComboBox).value("Word document (*.docx)")).next().is_some(),
                "hook {hook}: the page rendered its Save a copy as picker",
            );
            if hook {
                // Enter prints too, once.
                h.key_press(egui::Key::Enter);
                h.step();
                h.step();
                assert_eq!(printed.get(), 1, "Enter printed");
                printed.set(0);
                h.state_mut().run("file.print", json!({})).unwrap();
                for _ in 0..4 {
                    h.step();
                }
                // The page's own Print button (the backstage list has a Print entry too): the last.
                let buttons: Vec<_> = h.query_all(egui_kittest::kittest::By::new().role(egui::accesskit::Role::Button).label("Print")).collect();
                buttons.last().expect("a Print button").click();
                h.step();
                h.step();
                assert_eq!(printed.get(), 1, "the button printed");
            }
        }
    }

    /// File › Options shows Make Doc4Me the default… only when the host can do it (#295), and
    /// the button runs the host's hook.
    #[test]
    fn the_default_app_button_shows_only_with_the_hosts_hook() {
        use egui_kittest::kittest::Queryable;
        const LABEL: &str = "Make Doc4Me the default for Word documents…";
        for hook in [false, true] {
            let calls = std::rc::Rc::new(std::cell::Cell::new(0));
            let mut a = app();
            if hook {
                let seen = calls.clone();
                a.services.make_default_app = Some(Box::new(move || {
                    seen.set(seen.get() + 1);
                    Ok(DefaultApp::MadeDefault)
                }));
            }
            a.run("ui.backstage", json!({"value": true, "page": "options"})).unwrap();
            let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
                |ui, app: &mut WordApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                a,
            );
            h.run_steps(4);
            assert!(h.query_by_label("Dark page (white text on black)").is_some(), "hook {hook}: the Options page rendered");
            assert_eq!(h.query_by_label(LABEL).is_some(), hook, "hook {hook}: the button");
            if hook {
                h.get_by_label(LABEL).click();
                h.run_steps(2);
                assert_eq!(calls.get(), 1, "the button ran the hook");
            }
        }
    }

    /// A prompt about document A never outlives an agent opening B: Don't Save would run the pending
    /// Close against B, throwing away B's edits under a question naming A.
    #[test]
    fn a_prompt_is_dropped_when_another_document_is_shown() {
        let dir = scratch("stale");
        let path = docx_on_disk(&dir, "Agent document");
        let ctx = egui::Context::default();
        let mut a = typed();
        a.run("file.close", json!({})).unwrap();
        assert_eq!(prompt(&a), Some("saveChanges"));
        let asked = a.dialog.clone();
        for command in [
            json!({"command": "file.open", "params": {"path": path.to_string_lossy(), "force": true}}),
            json!({"command": "text.insert", "params": {"text": "Edited "}}),
        ] {
            let (req, _reply) = ControlRequest::new("engine.execute", command);
            control::handle(&mut a, &ctx, &req);
        }
        assert_eq!(prompt(&a), None, "the question was about a document that isn't shown");

        // An answer that arrives anyway (a click in that frame, an agent) doesn't touch B.
        a.dialog = asked;
        assert!(a.run("ui.saveChanges", json!({"answer": "dontSave"})).is_err());
        assert!(body_text(&a).contains("Edited Agent document"));
        assert_eq!(a.session.path.as_deref(), Some(path.as_path()));
        assert!(a.session.dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A control call can't answer the Save Changes prompt, so one that would close or
    /// quit over unsaved work is refused unless it says `force: true` (a real boolean).
    #[test]
    fn the_control_channel_refuses_to_discard_unsaved_work() {
        let ctx = egui::Context::default();
        let mut a = typed();
        assert!(a.session.dirty);
        let call = |a: &mut WordApp, method: &str, params: Value| {
            let (req, _reply) = ControlRequest::new(method, params);
            match control::handle(a, &ctx, &req) {
                control::Outcome::Done(v) => v.get("error").and_then(Value::as_str).map(str::to_string),
                _ => None,
            }
        };
        for command in ["file.closeDocument", "file.close", "file.exit"] {
            let e = call(&mut a, "engine.execute", json!({"command": command}));
            assert!(e.is_some_and(|e| e.contains("unsaved")), "{command} is refused");
            let e = call(&mut a, "engine.execute", json!({"command": command, "params": {"force": "true"}}));
            assert!(e.is_some(), "only a real boolean true forces {command}");
            assert!(a.session.dirty, "{command} changed nothing");
        }
        // A method name that is a command id is held to the same guard.
        assert!(call(&mut a, "file.close", json!({})).is_some_and(|e| e.contains("unsaved")));
        assert!(a.session.dirty);
        assert!(call(&mut a, "app.quit", json!({})).is_some_and(|e| e.contains("unsaved")));
        assert!(!a.quit_requested);
        assert!(call(&mut a, "app.quit", json!({"force": true})).is_none());
        assert!(a.quit_requested);
        a.quit_requested = false;
        // Another document discards nothing, but quitting still counts the one behind it.
        let first = a.session.document_id();
        assert!(call(&mut a, "engine.execute", json!({"command": "file.new"})).is_none());
        assert!(!a.session.dirty);
        assert!(call(&mut a, "app.quit", json!({})).is_some_and(|e| e.contains("unsaved")));
        assert!(call(&mut a, "engine.execute", json!({"command": "file.exit"})).is_some_and(|e| e.contains("unsaved")));
        // Forced, the command goes through.
        assert!(call(&mut a, "engine.execute", json!({"command": "file.closeDocument", "params": {"id": first, "force": true}})).is_none());
        assert!(!a.session.is_open(first));
        assert!(call(&mut a, "app.quit", json!({})).is_none(), "nothing unsaved is left");
    }

    /// The web shell's leave-page guard learned about unsaved changes only after `logic`, but
    /// typing lands in `ui`, so a tab closed right after the first keystroke left without asking.
    #[test]
    fn the_host_hears_about_edits_made_while_drawing() {
        let reported = std::rc::Rc::new(std::cell::Cell::new(None));
        let mut a = app();
        let seen = reported.clone();
        a.services.on_dirty = Some(Box::new(move |d| seen.set(Some(d))));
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
        assert!(h.state().canvas.focused, "the page has keyboard focus");
        assert_eq!(reported.get(), Some(false));
        h.event(egui::Event::Text("x".into()));
        h.step();
        assert!(h.state().session.dirty, "the keystroke reached the document");
        assert_eq!(reported.get(), Some(true), "the host was told before the frame ended");
    }

    #[test]
    fn paragraph_alignment_keeps_the_canvas_focused_for_typing() {
        use doc4me_doc::Align;

        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            typed(),
        );
        for _ in 0..6 {
            h.step();
        }

        for (label, alignment, text) in
            [("Align Left", Align::Left, " left"), ("Center", Align::Center, " center"), ("Align Right", Align::Right, " right")]
        {
            h.get_by_role_and_label(egui::accesskit::Role::Button, label).click();
            h.step();

            assert!(h.state().canvas.focused, "{label}: the canvas keeps keyboard focus");
            let paragraph = h.state().session.doc.para_at(&h.state().session.sel.focus).expect("the caret remains in its paragraph");
            assert_eq!(h.state().session.doc.styles.resolve_para(&paragraph.props).align, alignment);

            h.event(egui::Event::Text(text.into()));
            h.step();
            assert!(body_text(h.state()).ends_with(text), "{label}: typing continues in the document");
        }

        // Every command button does the same, not only alignment: Bold, then type.
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Bold").click();
        h.step();
        assert!(h.state().canvas.focused, "Bold: the canvas keeps keyboard focus");
        h.event(egui::Event::Text(" bold".into()));
        h.step();
        assert!(body_text(h.state()).ends_with(" bold"), "Bold: typing continues in the document");
    }

    /// #330: Word's shortcuts work from the keyboard — Ctrl+Alt+1 (⌘⌥1) applies Heading 1, and
    /// an Alt shortcut doesn't also type the character its key would produce.
    #[test]
    fn word_shortcuts_run_from_the_keyboard() {
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app(),
        );
        for _ in 0..6 {
            h.step();
        }
        let key = |key, modifiers| egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers };
        h.event(egui::Event::Text("Kilns".into()));
        h.step();
        h.event(key(egui::Key::Num1, egui::Modifiers::COMMAND | egui::Modifiers::ALT));
        h.step();
        let style =
            |h: &egui_kittest::Harness<WordApp>| h.state().session.doc.para_at(&doc4me_doc::Pos::body(0, 0)).and_then(|p| p.props.style.clone());
        assert_eq!(style(&h).as_deref(), Some("Heading1"));
        // Alt+F7 (next misspelling) can come with key text on some platforms; none is typed.
        h.event(key(egui::Key::F7, egui::Modifiers::ALT));
        h.event(egui::Event::Text("x".into()));
        h.step();
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), "Kilns");
    }

    /// Save writes the document first, then carries on with what the user asked for.
    #[test]
    fn save_then_continue() {
        let dir = scratch("save");
        let path = docx_on_disk(&dir, "Draft");
        let mut a = app();
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        a.run("text.insert", json!({"text": "Revised "})).unwrap();
        a.run("file.close", json!({})).unwrap();
        assert_eq!(prompt(&a), Some("saveChanges"));
        a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(a.quit_requested);
        let saved = doc4me_engine::io::open_path(&path).unwrap();
        assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains("Revised Draft"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Save As to a format that doesn't keep everything (a .png of page 1, plain text) reports
    /// `saved` but leaves the document unsaved; the prompt took that as saved and closed it.
    #[test]
    fn a_save_that_drops_content_does_not_continue() {
        for ext in ["png", "txt"] {
            let dir = scratch(&format!("lossy-{ext}"));
            let picked = dir.join(format!("novel.{ext}")).to_string_lossy().to_string();
            let mut a = typed();
            a.services.pick_save = Some(Box::new(move |_| Some(picked.clone())));
            a.run("file.close", json!({})).unwrap();
            a.status_msg = None;
            let r = a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
            assert_eq!(r["done"], false, "{ext}: the Close was cancelled");
            assert!(dir.join(format!("novel.{ext}")).exists(), "{ext}: the copy was written");
            assert_eq!(prompt(&a), None);
            assert!(body_text(&a).contains(UNSAVED), "{ext}: the document is kept");
            assert!(a.session.dirty);
            assert!(a.status_msg.is_some(), "{ext}: the status bar says why");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Web: a download in a format that doesn't keep everything marked the document saved, so
    /// the prompt and the leave-page guard let it go.
    #[test]
    fn web_downloads_that_drop_content_leave_the_document_unsaved() {
        for name in ["novel.png", "novel.txt", "novel.md"] {
            let mut a = typed();
            a.services.download = Some(Box::new(|_, _| Ok(())));
            a.execute("file.saveAs", json!({"path": name})).unwrap();
            assert!(a.session.dirty, "{name}");
        }
        for name in ["novel.docx", "novel.docm", "novel.DOTX", "novel.dotm", "novel.odt", "novel.rtf"] {
            let mut a = typed();
            a.services.download = Some(Box::new(|_, _| Ok(())));
            a.execute("file.saveAs", json!({"path": name})).unwrap();
            assert!(!a.session.dirty, "{name}");
        }
    }

    /// Macro-enabled documents and templates keep everything (#172), so once saved in this
    /// session AutoSave covers them like a .docx.
    #[test]
    fn autosave_covers_macro_enabled_documents_and_templates() {
        for ext in ["docm", "dotx", "dotm"] {
            let dir = scratch(&format!("autosave-{ext}"));
            let path = dir.join(format!("novel.{ext}"));
            let mut a = typed();
            a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
            assert!(a.autosaves(), "{ext}");
            a.run("text.insert", json!({"text": "More "})).unwrap();
            a.autosave_tick(now_ms() + 10_000.0);
            assert!(!a.session.dirty, "{ext}: AutoSave wrote the file");
            let saved = doc4me_engine::io::open_path(&path).unwrap();
            assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains("More "), "{ext}");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Typing that never pauses long enough for AutoSave still reaches the file within 30 s.
    #[test]
    fn autosave_saves_within_half_a_minute_while_typing_goes_on() {
        let dir = scratch("autosave-typing");
        let path = dir.join("long.docx");
        let mut a = typed();
        a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
        assert!(a.autosaves());
        let t0 = now_ms() + 10_000.0;
        let mut first_save = None;
        for second in 0..45 {
            let now = t0 + f64::from(second) * 1000.0;
            a.run("text.insert", json!({"text": "x"})).unwrap();
            // The caret moved with the letter just typed: no pause.
            a.canvas.caret_visible_since = now;
            a.autosave_tick(now);
            if !a.session.dirty && first_save.is_none() {
                first_save = Some(second);
            }
        }
        assert_eq!(first_save, Some(30), "saved 30 s after the first unsaved change, not before");
        let saved = doc4me_engine::io::open_path(&path).unwrap().plain_text(doc4me_doc::StoryRef::Body);
        assert!(saved.contains(&"x".repeat(31)), "{saved}");
        // A pause still saves at once, as before.
        a.run("text.insert", json!({"text": "y"})).unwrap();
        let later = t0 + 60_000.0;
        a.canvas.caret_visible_since = later - 2_000.0;
        a.autosave_tick(later);
        assert!(!a.session.dirty);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Web: the download callback couldn't report a failure, so Save marked the document saved
    /// and the prompt went ahead even when no download started.
    #[test]
    fn a_failed_download_is_not_a_save() {
        let mut a = typed();
        a.services.download = Some(Box::new(|_, _| Err("blocked by the browser".into())));
        assert!(a.execute("file.save", json!({})).is_err());
        assert!(a.session.dirty);

        a.run("file.close", json!({})).unwrap();
        a.status_msg = None;
        let r = a.run("ui.saveChanges", json!({"answer": "save"}));
        assert!(r.is_err(), "the failed Save must cancel Close");
        assert!(body_text(&a).contains(UNSAVED));
        assert!(a.session.dirty);
        let msg = a.status_msg.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
        assert!(msg.contains("blocked by the browser"), "the status bar says why: {msg:?}");
    }

    /// A new document has no path: Save goes through Save As, and cancelling that cancels the Close.
    #[test]
    fn save_as_cancelled_keeps_the_document() {
        let mut a = typed();
        a.services.pick_save = Some(Box::new(|_| None));
        a.run("file.close", json!({})).unwrap();
        a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(!a.quit_requested);
        assert!(body_text(&a).contains(UNSAVED));
        assert!(a.session.dirty);
    }

    #[test]
    fn save_as_picked_saves_then_continues() {
        let dir = scratch("saveas");
        let path = dir.join("novel.docx");
        let picked = path.to_string_lossy().to_string();
        let mut a = typed();
        a.services.pick_save = Some(Box::new(move |_| Some(picked.clone())));
        a.run("file.close", json!({})).unwrap();
        a.run("ui.saveChanges", json!({"answer": "save"})).unwrap();
        assert!(a.quit_requested);
        let saved = doc4me_engine::io::open_path(&path).unwrap();
        assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains(UNSAVED));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Scripts and agents (control channel, MCP bridge) are never asked anything: with unsaved
    /// work they must say `force`, and then the document closes without a prompt.
    #[test]
    fn programmatic_commands_never_prompt() {
        let ctx = egui::Context::default();
        let mut a = typed();
        let (req, _reply) = ControlRequest::new("engine.execute", json!({"command": "file.closeDocument", "params": {"force": true}}));
        control::handle(&mut a, &ctx, &req);
        assert_eq!(prompt(&a), None);
        assert!(!body_text(&a).contains(UNSAVED));
    }

    const MAILINGS: [&str; 3] = ["mailings.envelopes", "mailings.labels", "mailings.finish"];

    /// What the user gave: Envelopes and Labels without anything open their dialogs (#407).
    fn mailing(id: &str) -> Value {
        match id {
            "mailings.envelopes" => json!({"delivery": "Ada"}),
            "mailings.labels" => json!({"text": "Ada"}),
            // What the Merge to New Document dialog sends.
            _ => json!({"blankLines": false}),
        }
    }

    /// Envelopes, Labels and Finish & Merge make another document; the one merged from stays open
    /// with its unsaved work and its recipients, so nothing is asked.
    #[test]
    fn mailings_keep_the_unsaved_document_open() {
        for id in MAILINGS {
            let mut a = typed();
            a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            let document = a.session.document_id();
            a.run(id, mailing(id)).unwrap();
            assert_eq!(prompt(&a), None, "{id}");
            assert_ne!(a.session.document_id(), document, "{id}");
            assert!(a.session.path.is_none() && a.session.dirty, "{id}");
            a.show_document(document).unwrap();
            assert!(body_text(&a).contains(UNSAVED), "{id}");
            assert!(a.session.dirty);
            assert_eq!(a.session.merge.rows.len(), 1, "{id}: still connected to its recipients");
        }
        // A `path` that isn't text merges into a new document, like no path at all.
        let mut a = typed();
        a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
        a.run("mailings.finish", json!({"path": null})).unwrap();
        assert_eq!(a.session.documents().len(), 2);
    }

    #[test]
    fn close_document_preserves_unsaved_work_on_cancel() {
        let mut a = typed();
        let document = a.session.document_id();
        a.run("file.closeDocument", json!({})).unwrap();
        assert_eq!(prompt(&a), Some("saveChanges"));
        a.run("ui.saveChanges", json!({"answer": "cancel"})).unwrap();
        assert_eq!(a.session.document_id(), document);
        assert!(body_text(&a).contains(UNSAVED));
        assert!(a.session.dirty);
        assert!(!a.quit_requested);
    }

    /// A result opens as another document at once; a merge written to a file (`mailings.finish`
    /// with `path`) opens nothing.
    #[test]
    fn mailings_on_a_clean_document_or_into_a_file_do_not_ask() {
        let dir = scratch("merge-to-file");
        for id in MAILINGS {
            let mut a = app();
            a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            a.run("file.save", json!({"path": dir.join("saved.docx").to_string_lossy()})).unwrap();
            assert!(!a.session.dirty);
            let document = a.session.document_id();
            a.run(id, mailing(id)).unwrap();
            assert_eq!(prompt(&a), None, "{id}");
            assert_ne!(a.session.document_id(), document, "{id}");
        }
        let out = dir.join("merged.docx");
        let mut a = typed();
        a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
        a.run("mailings.finish", json!({"path": out.to_string_lossy()})).unwrap();
        assert_eq!(prompt(&a), None);
        assert!(out.exists());
        assert!(body_text(&a).contains(UNSAVED));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The result is a new, untitled document: Save, AutoSave and the title never point at the
    /// file the original came from, even after switching between the two.
    #[test]
    fn mailings_results_never_save_over_the_original() {
        for id in MAILINGS {
            let dir = scratch(&format!("mailings-{}", id.len()));
            let path = docx_on_disk(&dir, "Signed contract");
            let mut a = app();
            a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
            a.run("text.insert", json!({"text": "Revised "})).unwrap();
            a.run("file.save", json!({})).unwrap();
            assert!(a.autosaves());
            a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            a.run("text.insert", json!({"text": "Again "})).unwrap();
            let original = a.session.document_id();
            a.run(id, mailing(id)).unwrap();
            assert_eq!(prompt(&a), None);
            let result = a.session.document_id();
            assert_ne!(result, original);
            a.show_document(original).unwrap();
            assert!(!a.session.dirty, "{id}: AutoSave wrote the document as it was left");
            a.show_document(result).unwrap();
            let saved = std::fs::read(&path).unwrap();
            assert!(
                doc4me_engine::io::open_path(&path).unwrap().plain_text(doc4me_doc::StoryRef::Body).contains("Revised Again Signed"),
                "{id}: with everything typed"
            );

            assert_eq!(a.session.path, None, "{id}");
            assert!(!a.saved_here() && !a.autosaves(), "{id}: AutoSave doesn't cover the result");
            assert_ne!(a.title_stem(), "contract", "{id}: titled as a new document");
            a.run("text.insert", json!({"text": "Note "})).unwrap();
            a.autosave_tick(now_ms() + 10_000.0);
            a.run("file.save", json!({})).unwrap();
            a.run("edit.undo", json!({})).unwrap();
            a.run("edit.undo", json!({})).unwrap();
            a.run("file.save", json!({})).unwrap();
            a.autosave_tick(now_ms() + 20_000.0);
            assert_eq!(std::fs::read(&path).unwrap(), saved, "{id}: the original file is never overwritten");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Scripts and agents (control channel, MCP bridge) make the new document without a
    /// question; `force` is accepted and changes nothing.
    #[test]
    fn programmatic_mailings_never_prompt() {
        let ctx = egui::Context::default();
        for id in MAILINGS {
            let mut a = typed();
            a.execute("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            let document = a.session.document_id();
            let (req, _reply) = ControlRequest::new("engine.execute", json!({"command": id, "params": {"force": true}}));
            control::handle(&mut a, &ctx, &req);
            assert_eq!(prompt(&a), None, "{id}");
            assert_ne!(a.session.document_id(), document, "{id}");
            assert_eq!(a.session.path, None, "{id}");
        }
    }

    /// Review finding: with undo kept across the swap, an agent's Undo brought document A back
    /// under the id of the mailing result B while a prompt about B was up, and Don't Save then
    /// threw away A. The history starts afresh instead, so the prompt only ever discards B.
    #[test]
    fn undo_after_a_mailing_cannot_redirect_a_pending_prompt() {
        for id in MAILINGS {
            let mut a = typed();
            a.execute("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            a.execute(id, json!({})).unwrap();
            let result = body_text(&a);
            let b = a.session.document_id();
            assert!(a.session.dirty, "{id}: the result is unsaved");
            a.run("file.close", json!({})).unwrap();
            assert_eq!(prompt(&a), Some("saveChanges"), "{id}");

            a.execute("edit.undo", json!({})).unwrap();
            assert_eq!(a.session.document_id(), b, "{id}");
            assert_eq!(body_text(&a), result, "{id}: nothing from before the mailing comes back");
            a.run("ui.saveChanges", json!({"answer": "dontSave"})).unwrap();
            assert!(!a.session.is_open(b), "{id}: Don't Save discarded the document it asked about");
            assert!(body_text(&a).contains(UNSAVED), "{id}: and only that one");
        }
    }

    /// Review finding: with undo kept across the swap, Undo → Save As → Redo put the mailing result
    /// under the saved file, and Save or AutoSave then wrote it there.
    #[test]
    fn redo_after_a_mailing_cannot_put_the_result_under_a_saved_file() {
        for id in MAILINGS {
            let dir = scratch(&format!("mailings-redo-{}", id.len()));
            let path = docx_on_disk(&dir, "Signed contract");
            let copy = dir.join("copy.docx");
            let on_file = |p: &std::path::Path| doc4me_engine::io::open_path(p).unwrap().plain_text(doc4me_doc::StoryRef::Body);
            let mut a = app();
            a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
            a.run("mailings.recipients", json!({"csv": "Name\nAda"})).unwrap();
            a.run("file.save", json!({})).unwrap();
            a.run(id, mailing(id)).unwrap();
            assert_eq!(prompt(&a), None, "{id}: the document was saved");
            let result = body_text(&a);

            a.run("edit.undo", json!({})).unwrap();
            assert_eq!(body_text(&a), result, "{id}: history starts afresh, like New");
            a.run("file.saveAs", json!({"path": copy.to_string_lossy()})).unwrap();
            let written = on_file(&copy);
            a.run("edit.redo", json!({})).unwrap();
            assert_eq!(body_text(&a), result, "{id}: nothing to redo");
            a.run("file.save", json!({})).unwrap();
            a.autosave_tick(now_ms() + 10_000.0);
            assert_eq!(on_file(&copy), written, "{id}");
            assert!(on_file(&path).contains("Signed contract"), "{id}: the original is untouched");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Surfaces finding 3: AutoSave rewrote any opened .docx ~2.5 s after the first keystroke,
    /// deleting whatever the reader doesn't model (content controls, charts, macros…).
    #[test]
    fn opened_files_are_not_autosaved_until_the_user_saves() {
        let dir = scratch("autosave");
        let path = docx_on_disk(&dir, "Original");
        let before = std::fs::read(&path).unwrap();
        let mut a = app();
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        a.run("text.insert", json!({"text": "Typed "})).unwrap();
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(std::fs::read(&path).unwrap() == before, "an opened file is never rewritten behind the user's back");
        assert!(a.session.dirty);

        // After an explicit save, later changes are saved automatically.
        a.run("file.save", json!({})).unwrap();
        a.run("text.insert", json!({"text": "More "})).unwrap();
        assert!(a.session.dirty);
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(!a.session.dirty);
        let saved = doc4me_engine::io::open_path(&path).unwrap();
        assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains("Typed More Original"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An opened file isn't rewritten until the user says so; turning the AutoSave switch on for it
    /// says so, without Save As.
    #[test]
    fn turning_autosave_on_covers_a_file_only_opened_here() {
        let dir = scratch("autosave-opened");
        let path = docx_on_disk(&dir, "Original");
        let mut a = app();
        a.run("file.open", json!({"path": path.to_string_lossy()})).unwrap();
        assert_eq!(a.autosave_block(), Some(AutoSaveBlock::NotSavedHere));
        assert_eq!(a.autosave_switch_block(), None, "the switch lifts it itself");
        a.run("text.insert", json!({"text": "Typed "})).unwrap();
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(a.session.dirty, "opening alone never rewrites the file");
        assert!(a.run("file.autosave", json!({"value": "false"})).is_err());
        assert!(!a.autosaves(), "a value that isn't a bool grants nothing");
        chrome::press_autosave(&mut a);
        assert!(a.autosaves());
        a.autosave_tick(now_ms() + 20_000.0);
        assert!(!a.session.dirty, "AutoSave wrote the opened file");
        a.run("file.autosave", json!({"value": false})).unwrap();
        assert!(!a.autosaves());

        // Off for this document: on for another one, this one is still left alone.
        let first = a.session.document_id();
        let other = dir.join("other.docx");
        a.run("file.new", json!({})).unwrap();
        a.run("file.saveAs", json!({"path": other.to_string_lossy()})).unwrap();
        a.run("file.autosave", json!({"value": true})).unwrap();
        assert!(a.autosaves());
        a.show_document(first).unwrap();
        assert!(a.autosave && !a.autosaves(), "turned off for this one");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `file.open` with `data` only names the file: the switch mustn't let AutoSave write a file of
    /// that name, which may hold something else.
    #[test]
    fn the_autosave_switch_refuses_a_document_opened_from_bytes() {
        let dir = scratch("autosave-bytes");
        let path = docx_on_disk(&dir, "Original");
        let on_disk = std::fs::read(&path).unwrap();
        let mut a = app();
        let data = doc4me_engine::cmd::insert::base64_encode(&on_disk);
        a.run("file.open", json!({"path": path.to_string_lossy(), "data": data})).unwrap();
        assert_eq!(a.autosave_switch_block(), Some(AutoSaveBlock::NotSavedHere), "the switch shows the block");
        assert!(a.run("file.autosave", json!({"value": true})).is_err());
        a.run("text.insert", json!({"text": "Bytes "})).unwrap();
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(a.session.dirty);
        assert!(std::fs::read(&path).unwrap() == on_disk, "the named file is untouched");
        // Open without a path only asks for the picker: it isn't a read of the shown file.
        a.services.pick_open = Some(Box::new(|_| None));
        let _ = a.run("file.open", json!({"path": null}));
        assert!(a.run("file.autosave", json!({"value": true})).is_err(), "the picker request grants nothing");
        // Saving is the way: then AutoSave covers the file.
        a.run("file.save", json!({})).unwrap();
        assert!(a.autosaves());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #196: a saved .md file showed AutoSave on, but AutoSave writes only formats that keep
    /// everything, so edits stayed unsaved. The switch is now off and blocked with a reason, and
    /// scripts turning it on get that reason as an error; a .docx saved here is covered.
    #[test]
    fn autosave_is_blocked_with_a_reason_for_files_it_cannot_keep() {
        let dir = scratch("autosave-md");
        let md = dir.join("notes.md");
        std::fs::write(&md, "# Notes\n\nSome text\n").unwrap();
        let mut a = app();
        assert_eq!(a.autosave_block(), Some(AutoSaveBlock::Unsaved), "a new document has no file yet");
        a.run("file.open", json!({"path": md.to_string_lossy()})).unwrap();
        a.run("text.insert", json!({"text": "Typed "})).unwrap();
        a.run("file.save", json!({})).unwrap();
        assert!(a.autosave, "the preference stays on");
        assert_eq!(a.autosave_block(), Some(AutoSaveBlock::Format { name: "notes.md".into() }));
        assert!(!a.autosaves(), "the switch shows off");
        let why = a.autosave_block().map(|b| b.reason()).unwrap_or_default();
        assert!(why.contains("notes.md") && why.contains(".docx"), "{why}");
        let err = a.run("file.autosave", json!({"value": true})).unwrap_err();
        assert_eq!(err, why, "scripts are told why");
        assert!(a.run("file.autosave", json!({"value": false})).is_ok(), "turning it off always works");
        (a.autosave, a.autosave_file.off) = (true, false);

        // Save As .docx (what the greyed switch offers) lifts the block.
        let docx = dir.join("notes.docx");
        a.run("file.saveAs", json!({"path": docx.to_string_lossy()})).unwrap();
        assert_eq!(a.autosave_block(), None);
        assert!(a.autosaves());
        a.run("text.insert", json!({"text": "More "})).unwrap();
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(!a.session.dirty, "AutoSave wrote the .docx");
        assert_eq!(a.run("file.autosave", json!({})).unwrap(), json!({"value": false}), "toggling turns it off");
        assert!(!a.autosaves());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// #176: in the browser saving is a download, so AutoSave can't keep a file up to date; the
    /// switch is blocked with a reason instead of being on while nothing is saved.
    #[test]
    fn autosave_is_unavailable_in_the_browser() {
        let services = Services { download: Some(Box::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
        let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
        a.run("text.insert", json!({"text": "Hello"})).unwrap();
        a.run("file.save", json!({"path": "draft.docx"})).unwrap();
        assert_eq!(a.autosave_block(), Some(AutoSaveBlock::Browser));
        assert!(!a.autosaves());
        let err = a.run("file.autosave", json!({"value": true})).unwrap_err();
        assert!(err.contains("browser"), "{err}");
    }

    /// Cancelling the Open picker (Mod+O) left the document as it was but turned AutoSave off.
    #[test]
    fn cancelling_open_keeps_autosave() {
        let dir = scratch("autosave-open");
        let path = dir.join("novel.docx");
        let mut a = typed();
        a.services.pick_open = Some(Box::new(|_| None));
        a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
        assert!(a.autosaves());
        a.run("file.open", json!({})).unwrap();
        assert!(a.autosaves(), "the picker was cancelled; nothing was replaced");

        a.run("text.insert", json!({"text": " continues"})).unwrap();
        a.autosave_tick(now_ms() + 10_000.0);
        assert!(!a.session.dirty);
        let saved = doc4me_engine::io::open_path(&path).unwrap();
        assert!(saved.plain_text(doc4me_doc::StoryRef::Body).contains("chapter continues"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A failing AutoSave used to be silent (`let _ =`) and retried every 2.5 s.
    #[test]
    fn autosave_failures_are_reported_once() {
        let dir = scratch("autosave-fail");
        let path = dir.join("gone").join("novel.docx");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut a = typed();
        a.run("file.save", json!({"path": path.to_string_lossy()})).unwrap();
        // The folder disappears (unplugged drive, network share gone).
        std::fs::remove_dir_all(path.parent().unwrap()).unwrap();
        a.run("text.insert", json!({"text": "More "})).unwrap();
        a.status_msg = None;
        a.autosave_tick(now_ms() + 10_000.0);
        let msg = a.status_msg.as_ref().map(|(m, _)| m.clone()).unwrap_or_default();
        assert!(msg.contains("AutoSave"), "the failure shows in the status bar: {msg:?}");
        assert!(a.session.dirty);

        // Not retried until the user saves again.
        a.status_msg = None;
        a.autosave_tick(now_ms() + 20_000.0);
        assert!(a.status_msg.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Web Save of an opened .docm downloads a .docm, so its macros stay (Codex review, docm lane).
    #[test]
    fn web_save_keeps_the_opened_word_format() {
        let mut doc = doc4me_doc::Document::new();
        doc.passthrough.insert("word/vbaProject.bin".into(), std::sync::Arc::new(vec![0xD0, 0xCF, 0x11, 0xE0, 1, 2, 3]));
        doc.passthrough.insert("word/vbaData.xml".into(), std::sync::Arc::new(b"<wne:vbaSuppData/>".to_vec()));
        // The docx reader's list of parts the project relates to (doc4me_docx VBA_RELATED).
        let related = "http://schemas.microsoft.com/office/2006/relationships/wordVbaData\tword/vbaData.xml\tapplication/vnd.ms-word.vbaData+xml\n";
        doc.passthrough.insert("doc4me:vbaProject.related".into(), std::sync::Arc::new(related.as_bytes().to_vec()));
        let got: std::rc::Rc<std::cell::RefCell<Vec<(String, Vec<u8>)>>> = Default::default();
        let sink = got.clone();
        let services = Services {
            download: Some(Box::new(move |n: &str, b: &[u8]| {
                sink.borrow_mut().push((n.to_string(), b.to_vec()));
                Ok(())
            })),
            ..Default::default()
        };
        let mut a = WordApp::new(Session::new(doc), services);
        for (opened, expect) in
            [("m.docm", "m.docm"), ("t.DOTM", "t.DOTM"), ("t.dotx", "t.dotx"), ("notes.odt", "notes.docx"), ("readme.txt", "readme.docx")]
        {
            a.session.path = Some(opened.into());
            a.run("file.save", json!({})).unwrap();
            let (name, bytes) = got.borrow_mut().pop().unwrap();
            assert_eq!(name, expect);
            let back = doc4me_engine::io::open_bytes(&name, &bytes).unwrap();
            let macros = name.to_ascii_lowercase().ends_with('m');
            for part in ["word/vbaProject.bin", "word/vbaData.xml"] {
                assert_eq!(back.passthrough.contains_key(part), macros, "{opened}: {part}");
            }
        }
        // Save As with an explicit name is a conversion: a .docx can't hold macros.
        a.session.path = Some("m.docm".into());
        a.run("file.saveAs", json!({"path": "m.docx"})).unwrap();
        let (name, bytes) = got.borrow_mut().pop().unwrap();
        assert_eq!(name, "m.docx");
        assert!(!doc4me_engine::io::open_bytes(&name, &bytes).unwrap().passthrough.contains_key("word/vbaProject.bin"));
    }

    #[test]
    fn dark_page_survives_restart() {
        let mut first = app();
        assert!(!first.session.view.dark_mode);
        first.run("view.darkMode", json!({"value": true})).unwrap();
        let saved = serde_json::to_vec(&first.prefs()).unwrap();

        let mut second = app();
        second.apply_prefs(serde_json::from_slice(&saved).unwrap());
        assert!(second.session.view.dark_mode);
    }

    #[test]
    fn ribbon_rows_compact_hide_restore_and_survive_restart() {
        let mut first = app();
        assert_eq!(first.ui.ribbon_rows(), 3);
        assert_eq!(first.run("ui.collapseRibbon", json!({"rows": 2})).unwrap()["rows"], 2);
        assert_eq!(first.ui.ribbon_rows(), 2);
        assert!(first.run("ui.collapseRibbon", json!({"rows": 0})).is_err());
        assert_eq!(first.ui.ribbon_rows(), 2, "an invalid row count leaves the setting alone");

        let saved = serde_json::to_vec(&first.prefs()).unwrap();
        let mut second = app();
        second.apply_prefs(UiState::from_json(&saved).unwrap());
        assert_eq!(second.ui.ribbon_rows(), 2);

        assert_eq!(second.run("ui.collapseRibbon", json!({"rows": 1})).unwrap()["collapsed"], true);
        assert_eq!(second.ui.ribbon_rows(), 1, "one row keeps the tabs and hides the command area");
        assert_eq!(second.run("ui.collapseRibbon", json!({})).unwrap()["rows"], 3);
        assert_eq!(second.ui.ribbon_rows(), 3, "the legacy toggle restores all three rows");

        let legacy: UiState = serde_json::from_str(r#"{"ribbonCollapsed": true}"#).unwrap();
        assert_eq!(legacy.ribbon_rows(), 1, "older saved ribbon preferences remain readable");
    }

    #[test]
    fn prefs_without_user_name_keep_default() {
        let mut a = app();
        let default = a.session.author.clone();
        a.apply_prefs(serde_json::from_str(r#"{"dark": true, "backstage": true}"#).unwrap());
        assert_eq!(a.session.author, default);
        assert_eq!(a.ui.theme, theme::Appearance::Dark);
        assert!(!a.ui.backstage);
        a.apply_prefs(serde_json::from_str(r#"{"author": "   "}"#).unwrap());
        assert_eq!(a.session.author, default);
        a.session.author.clear();
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!(b.session.author, "", "a name cleared on purpose stays cleared");
    }

    /// #115: the old dark-mode switch migrates to Light/Dark; a saved System stays System, and the
    /// old key is never written back.
    #[test]
    fn interface_theme_migrates_and_survives_a_restart() {
        use theme::Appearance;
        for (saved, want) in [(r#"{"dark": false}"#, Appearance::Light), (r#"{"dark": true}"#, Appearance::Dark), ("{}", Appearance::Light)] {
            let mut a = app();
            a.apply_prefs(serde_json::from_str(saved).unwrap());
            assert_eq!(a.ui.theme, want, "{saved}");
        }
        let mut a = app();
        a.run("ui.theme", json!({"value": "System"})).unwrap();
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        assert!(saved.contains(r#""theme":"system""#) && !saved.contains(r#""dark":"#), "{saved}");
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!(b.ui.theme, Appearance::System);
        // An unknown saved value keeps the rest of the preferences.
        let odd: UiState = serde_json::from_str(r#"{"theme": "sepia", "tab": "Insert"}"#).unwrap();
        assert_eq!((odd.theme, odd.tab.as_str()), (Appearance::Light, "Insert"));
    }

    /// Ctrl+Page Down and Up go from match to match while a search has any, and from page to page
    /// otherwise, as in Word.
    #[test]
    fn ctrl_page_keys_browse_the_matches_of_a_search() {
        let mut a = crate::window_app::app();
        a.autosave = false;
        a.run("text.insert", json!({"text": "lamp one lamp two lamp"})).unwrap();
        a.run("insert.pageBreak", json!({})).unwrap();
        a.run("text.insert", json!({"text": "second page"})).unwrap();
        a.run("caret.docStart", json!({})).unwrap();
        a.run("edit.find", json!({"text": "lamp"})).unwrap();
        let mut h = crate::window_app::harness(a);
        h.run_steps(4);
        let press = |h: &mut egui_kittest::Harness<'static, WordApp>, key: egui::Key| {
            h.state_mut().canvas.want_focus = true;
            h.run_steps(3);
            h.key_press_modifiers(egui::Modifiers::COMMAND, key);
            h.run_steps(3);
        };
        let at = |h: &egui_kittest::Harness<'static, WordApp>| h.state().session.sel.focus.off;
        let first = at(&h);
        press(&mut h, egui::Key::PageDown);
        assert_eq!(h.state().session.selected_text(), "lamp");
        assert!(at(&h) > first, "the next match");
        press(&mut h, egui::Key::PageUp);
        assert_eq!((h.state().session.selected_text().as_str(), at(&h)), ("lamp", first), "and back");
        h.state_mut().session.clear_find_results();
        press(&mut h, egui::Key::PageDown);
        assert!(h.state().session.sel.is_collapsed(), "no match is selected: the top of the next page");
    }

    /// #475: the interface size is kept between runs; junk saved values read as 100 % and
    /// out-of-range ones are clamped, without losing the other preferences.
    /// Ctrl+Shift+0 returns to the usual interface size, unless it is bound to something else or
    /// typed with AltGr.
    #[test]
    fn ctrl_shift_0_resets_the_interface_size() {
        let press = |h: &mut egui_kittest::Harness<'static, WordApp>, modifiers: egui::Modifiers| {
            let key = |pressed| egui::Event::Key { key: egui::Key::Num0, physical_key: Some(egui::Key::Num0), pressed, repeat: false, modifiers };
            h.event(key(true));
            h.event(key(false));
            h.run_steps(3);
        };
        let shift = egui::Modifiers { ctrl: true, command: true, shift: true, ..Default::default() };
        let mut h = crate::window_app::harness(crate::window_app::app());
        h.state_mut().run("ui.interfaceSize", json!({"percent": 150})).unwrap();
        h.run_steps(3);
        press(&mut h, egui::Modifiers { alt: true, shift: false, ..shift });
        assert_eq!(h.state().ui.interface_size.percent(), 150, "AltGr+0 types a character");
        press(&mut h, shift);
        assert_eq!(h.state().ui.interface_size.percent(), 100);
        h.state_mut().run("ui.interfaceSize", json!({"percent": 150})).unwrap();
        {
            let session = &mut h.state_mut().session;
            let registry = session.registry.clone();
            session.keymap.assign(&registry, "view.focus", "Mod+Shift+0").unwrap();
        }
        h.run_steps(3);
        press(&mut h, shift);
        assert_eq!(h.state().ui.interface_size.percent(), 150, "the person's own shortcut wins");
        assert!(h.state().session.view.focus_mode);
    }

    #[test]
    fn interface_size_survives_a_restart_and_clamps_junk() {
        let mut a = app();
        assert_eq!(a.run("ui.interfaceSize", json!({})).unwrap()["percent"], 100);
        assert_eq!(a.run("ui.interfaceSize", json!({"percent": 150})).unwrap()["percent"], 150);
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        assert!(saved.contains(r#""interfaceSize":150"#), "{saved}");
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert_eq!(b.ui.interface_size.percent(), 150);
        for (raw, want) in [("1000", 200), ("10", 80), ("-5", 80), ("124.6", 125), (r#""big""#, 100), ("null", 100), ("[1]", 100)] {
            let ui: UiState = serde_json::from_str(&format!(r#"{{"interfaceSize": {raw}, "tab": "Insert"}}"#)).unwrap();
            assert_eq!((ui.interface_size.percent(), ui.tab.as_str()), (want, "Insert"), "{raw}");
        }
        assert_eq!(a.run("ui.interfaceSize", json!({"percent": 500})).unwrap()["percent"], 200);
        assert!(a.run("ui.interfaceSize", json!({"percent": "huge"})).is_err());
        assert!(a.run("ui.interfaceSize", json!({"percent": null})).is_err());
        assert_eq!(a.ui.interface_size.percent(), 200, "a rejected value keeps the setting");
    }

    /// #475: the interface size multiplies the display scale the system reports (egui's zoom
    /// factor) and leaves document zoom alone.
    #[test]
    fn interface_size_scales_on_top_of_the_system_scale() {
        let ctx = egui::Context::default();
        let mut a = app();
        let doc_zoom = a.session.view.zoom;
        a.run("ui.interfaceSize", json!({"percent": 150})).unwrap();
        let frame = |a: &mut WordApp, native: f32| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(egui::ViewportId::ROOT).or_default().native_pixels_per_point = Some(native);
            ctx.run_ui(input, |ui| a.logic(ui.ctx())).drop_without_applying_deltas();
        };
        // The new factor applies from the next pass.
        frame(&mut a, 2.0);
        frame(&mut a, 2.0);
        assert_eq!((ctx.zoom_factor(), ctx.pixels_per_point()), (1.5, 3.0));
        a.run("ui.interfaceSize", json!({"percent": 80})).unwrap();
        frame(&mut a, 1.0);
        frame(&mut a, 1.0);
        assert_eq!((ctx.zoom_factor(), ctx.pixels_per_point()), (0.8, 0.8));
        assert_eq!(a.session.view.zoom, doc_zoom, "document zoom is a separate setting");
    }

    /// A system that reports a huge scale on a small screen doesn't draw the interface larger than
    /// the screen has room for; a chosen size and a scale that fits stay as they are.
    #[test]
    fn a_huge_system_scale_leaves_room_for_the_window() {
        use theme::InterfaceSize;
        let at = |native: f32, w: f32, h: f32| InterfaceSize::DEFAULT.zoom_factor_on(native, Some(egui::vec2(w, h)));
        for (native, w, h) in [(1.0, 1366.0, 768.0), (1.5, 1366.0, 768.0), (1.5, 1920.0, 1080.0), (2.0, 3840.0, 2160.0), (1.0, 640.0, 480.0)] {
            assert_eq!(at(native, w, h), 1.0, "{native} on {w}x{h}");
        }
        assert!((at(3.0, 1366.0, 768.0) * 3.0 - 1366.0 / 900.0).abs() < 0.001);
        assert_eq!(at(3.0, 640.0, 480.0) * 3.0, 1.0, "never below one pixel per point");
        assert_eq!(InterfaceSize::DEFAULT.zoom_factor_on(3.0, None), 1.0);
        for junk in [f32::NAN, f32::INFINITY, 0.0, -5.0] {
            assert_eq!((at(junk, 1366.0, 768.0), at(3.0, junk, 768.0), at(3.0, 1366.0, junk)), (1.0, 1.0, 1.0));
        }
        assert_eq!(InterfaceSize::from_percent(150.0).unwrap().zoom_factor_on(3.0, Some(egui::vec2(1366.0, 768.0))), 1.5);

        // Through the app: the screen's size comes in the points of the pass before, and the zoom
        // settles instead of swinging.
        let ctx = egui::Context::default();
        let mut a = app();
        let mut seen = Vec::new();
        for _ in 0..6 {
            let mut input = egui::RawInput::default();
            let v = input.viewports.entry(egui::ViewportId::ROOT).or_default();
            v.native_pixels_per_point = Some(3.0);
            v.monitor_size = Some(egui::vec2(1366.0, 768.0) / (3.0 * ctx.zoom_factor()));
            ctx.run_ui(input, |ui| a.logic(ui.ctx())).drop_without_applying_deltas();
            seen.push(ctx.pixels_per_point());
        }
        assert!(seen[2..].iter().all(|p| (p - 1366.0 / 900.0).abs() < 0.01), "{seen:?}");
        // A second window on the small screen, the first one on a large screen: the factor they share fits both.
        let ctx = egui::Context::default();
        let mut seen = Vec::new();
        for _ in 0..6 {
            let mut input = egui::RawInput::default();
            let small = egui::ViewportId::from_hash_of("second");
            for (id, native, size) in [(egui::ViewportId::ROOT, 1.0, egui::vec2(3840.0, 2160.0)), (small, 3.0, egui::vec2(1366.0, 768.0))] {
                let v = input.viewports.entry(id).or_default();
                v.native_pixels_per_point = Some(native);
                v.monitor_size = Some(size / (native * ctx.zoom_factor()));
            }
            ctx.run_ui(input, |ui| a.logic(ui.ctx())).drop_without_applying_deltas();
            seen.push(ctx.zoom_factor() * 3.0);
        }
        assert!(seen[2..].iter().all(|p| (p - 1366.0 / 900.0).abs() < 0.01), "{seen:?}");
        assert_eq!(a.run("ui.interfaceSize", json!({})).unwrap()["percent"], 100, "the setting itself stays");
    }

    /// #115: System follows the OS appearance (light when unknown); the manual choices ignore it.
    #[test]
    fn interface_theme_resolves_against_the_os_appearance() {
        use egui::Theme::{Dark, Light};
        use theme::Appearance;
        let cases = [(Appearance::System, None, false), (Appearance::System, Some(Light), false), (Appearance::System, Some(Dark), true)];
        for (setting, os, dark) in cases.into_iter().chain([(Appearance::Light, Some(Dark), false), (Appearance::Dark, Some(Light), true)]) {
            assert_eq!(setting.is_dark(os), dark, "{setting:?} with the OS at {os:?}");
        }
        let mut a = app();
        assert!(a.run("ui.theme", json!({"value": "purple"})).is_err());
        assert_eq!(a.run("ui.theme", json!({"value": "dark"})).unwrap()["theme"], "dark");
        assert_eq!(a.run("ui.dark", json!({})).unwrap()["theme"], "light", "ui.dark toggles the manual choice");
        assert_eq!(a.run("ui.theme", json!({})).unwrap()["theme"], "light");
    }

    /// One app frame with the OS appearance egui reports; returns the window commands it sent.
    fn theme_frame(ctx: &egui::Context, a: &mut WordApp, os: Option<egui::Theme>) -> Vec<egui::ViewportCommand> {
        let input = egui::RawInput { system_theme: os, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| a.logic(ui.ctx()));
        let commands = out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default();
        out.drop_without_applying_deltas();
        commands
    }

    /// #311: with System, egui's theme preference stays System, so the native window is never
    /// pinned to a concrete appearance (macOS would stop reporting OS changes), and our palette
    /// follows each OS appearance egui reports.
    #[test]
    fn system_theme_follows_the_os_without_pinning_the_window() {
        use egui::{SystemTheme, Theme, ThemePreference, ViewportCommand};
        let ctx = egui::Context::default();
        let mut a = app();
        a.run("ui.theme", json!({"value": "system"})).unwrap();
        let mut sent = Vec::new();
        for (os, dark) in [(Some(Theme::Light), false), (Some(Theme::Dark), true), (Some(Theme::Light), false), (None, false)] {
            sent.extend(theme_frame(&ctx, &mut a, os));
            assert_eq!(ctx.options(|o| o.theme_preference), ThemePreference::System, "OS at {os:?}");
            let want = if dark { theme::Tokens::dark() } else { theme::Tokens::light() };
            assert_eq!(theme::Tokens::get(&ctx).dark, dark, "OS at {os:?}");
            // Our palette, not egui's default style for that theme.
            assert_eq!(ctx.global_style().visuals.panel_fill, want.ribbon, "OS at {os:?}");
            assert_eq!(a.ui_is_dark(), dark, "OS at {os:?}");
        }
        assert!(sent.contains(&ViewportCommand::SetTheme(SystemTheme::SystemDefault)), "{sent:?}");
        assert!(!sent.iter().any(|c| matches!(c, ViewportCommand::SetTheme(SystemTheme::Light | SystemTheme::Dark))), "{sent:?}");
        // A manual choice pins the window, whatever the OS says.
        a.run("ui.theme", json!({"value": "dark"})).unwrap();
        let sent = theme_frame(&ctx, &mut a, Some(Theme::Light));
        assert!(sent.contains(&ViewportCommand::SetTheme(SystemTheme::Dark)), "{sent:?}");
        assert!(theme::Tokens::get(&ctx).dark);
    }

    /// #537: where winit reports no OS theme (Linux), System follows the desktop portal's answer
    /// and pins the window to it, so GNOME's client-side title bar matches the interface and
    /// follows a theme switch made while the app runs.
    #[test]
    fn system_theme_pins_the_title_bar_to_the_desktop_answer() {
        use egui::{SystemTheme, ViewportCommand};
        let ctx = egui::Context::default();
        let mut a = app();
        a.run("ui.theme", json!({"value": "system"})).unwrap();
        for dark in [false, true, false] {
            a.desktop_dark = Some(dark);
            let sent = theme_frame(&ctx, &mut a, None);
            let want = if dark { SystemTheme::Dark } else { SystemTheme::Light };
            assert!(sent.contains(&ViewportCommand::SetTheme(want)), "desktop dark {dark}: {sent:?}");
            assert_eq!(theme::Tokens::get(&ctx).dark, dark);
        }
    }

    /// #312: Dark page darkens only the pages; the interface keeps following its own setting.
    #[test]
    fn dark_page_leaves_the_interface_theme_alone() {
        use egui::Theme::{Dark, Light};
        for (setting, os, dark) in [
            ("system", Some(Light), false),
            ("system", None, false),
            ("light", Some(Dark), false),
            ("system", Some(Dark), true),
            ("dark", Some(Light), true),
        ] {
            let ctx = egui::Context::default();
            let mut a = app();
            a.run("ui.theme", json!({"value": setting})).unwrap();
            a.run("view.darkMode", json!({"value": true})).unwrap();
            theme_frame(&ctx, &mut a, os);
            assert!(a.session.view.dark_mode, "{setting} with the OS at {os:?}");
            assert_eq!(theme::Tokens::get(&ctx).dark, dark, "{setting} with the OS at {os:?}");
            assert_eq!(a.run("ui.theme", json!({})).unwrap()["dark"], dark, "{setting} with the OS at {os:?}");
        }
    }

    #[test]
    fn word_count_setting_survives_a_restart() {
        let mut a = app();
        a.session.run("review.wordCount", &json!({"includeTextBoxes": false})).unwrap();
        let saved = serde_json::to_string(&a.prefs()).unwrap();
        assert!(saved.contains(r#""editing":{"countNotes":false,"#), "{saved}");
        let mut b = app();
        b.apply_prefs(serde_json::from_str(&saved).unwrap());
        assert!(!b.session.prefs.count_notes);
    }

    #[test]
    fn prefs_without_editing_keep_its_defaults() {
        let mut a = app();
        a.apply_prefs(serde_json::from_str(r#"{"tab": "Insert", "dark": true}"#).unwrap());
        // The app starts on Home, whatever tab it was closed with.
        assert_eq!((a.ui.tab.as_str(), a.ui.theme), ("Home", theme::Appearance::Dark));
        assert!(a.session.prefs.count_notes, "text boxes and notes count by default");
    }

    fn png_bytes(c: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_fn(20, 10, |_, _| image::Rgba(c));
        let mut b = Vec::new();
        image::DynamicImage::ImageRgba8(img).write_to(&mut std::io::Cursor::new(&mut b), image::ImageFormat::Png).unwrap();
        b
    }

    fn insert_picture(a: &mut WordApp, c: [u8; 4]) {
        let data = doc4me_engine::cmd::insert::base64_encode(&png_bytes(c));
        a.session.run("insert.picture", &json!({"data": data})).unwrap();
    }

    fn object_count(a: &mut WordApp) -> usize {
        a.session.run("arrange.selectionPane", &json!({})).unwrap().as_array().map(|x| x.len()).unwrap_or(0)
    }

    /// A pending Change Picture replaces the selected image instead of inserting (#147).
    #[test]
    fn change_picture_replaces_instead_of_inserting() {
        let mut a = app();
        a.services.inbox = Some(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        insert_picture(&mut a, [200, 30, 30, 255]);
        assert_eq!(object_count(&mut a), 1);
        let before = a.selected_picture_media().unwrap();
        a.change_picture_target = a.selected_picture_media();
        a.services.inbox.as_ref().unwrap().lock().unwrap().push(("new.png".into(), png_bytes([30, 200, 30, 255])));
        a.drain_inbox();
        assert_eq!(object_count(&mut a), 1);
        assert_ne!(a.selected_picture_media().unwrap(), before);
        assert!(a.change_picture_target.is_none());
    }

    /// Without a pending change, inbox images insert; stale targets clear on selection change.
    #[test]
    fn insert_without_pending_adds_and_stale_target_clears() {
        let mut a = app();
        a.services.inbox = Some(std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        insert_picture(&mut a, [200, 30, 30, 255]);
        a.session.run("select.collapse", &json!({"end": true})).unwrap();
        a.services.inbox.as_ref().unwrap().lock().unwrap().push(("second.png".into(), png_bytes([30, 30, 200, 255])));
        a.drain_inbox();
        assert_eq!(object_count(&mut a), 2);
        // Stale target (another picture's key) clears instead of replacing the new selection.
        a.change_picture_target = Some("m0000-gone.png".into());
        a.clear_stale_change_picture();
        assert!(a.change_picture_target.is_none());
    }

    /// `ui.changePicture` needs a selected picture; cancelling the picker clears the target.
    #[test]
    fn change_picture_guards_and_cancel_clears() {
        let mut a = app();
        assert!(a.run("ui.changePicture", json!({})).is_err());
        assert!(a.change_picture_target.is_none());
        insert_picture(&mut a, [200, 30, 30, 255]);
        // No pickers in tests, so the picker "cancels" and the target clears.
        assert!(a.run("ui.changePicture", json!({})).is_ok());
        assert!(a.change_picture_target.is_none());
    }

    /// Any unrelated action cancels a pending Change Picture (#147 web-picker cancel case).
    #[test]
    fn unrelated_command_clears_change_picture_target() {
        let mut a = app();
        insert_picture(&mut a, [200, 30, 30, 255]);
        a.change_picture_target = a.selected_picture_media();
        assert!(a.change_picture_target.is_some());
        let _ = a.run("format.bold", json!({}));
        assert!(a.change_picture_target.is_none());
    }

    fn dialog_name(a: &WordApp) -> Option<&'static str> {
        a.dialog.as_ref().map(dialogs::Dialog::name)
    }

    /// #240: Select Recipients needs data, so clicking it opens the recipient list instead of
    /// reporting missing parameters; scripts and agents still get the error.
    #[test]
    fn select_recipients_opens_the_recipient_list() {
        let mut a = app();
        let r = a.run("mailings.recipients", json!({})).unwrap();
        assert_eq!(r, json!({"pending": "recipientList"}));
        assert_eq!(dialog_name(&a), Some("recipientList"));
        assert!(a.status_msg.is_none(), "no error in the status bar: {:?}", a.status_msg);
        let Some(dialogs::Dialog::RecipientList { fields, rows, .. }) = &a.dialog else { panic!() };
        assert_eq!(fields.len(), dialogs::NEW_LIST_FIELDS.len());
        assert_eq!(rows.len(), 1, "a new list starts with one empty entry");
        // Edit Recipient List opens the same dialog, showing the current list.
        a.dialog = None;
        a.run("mailings.recipients", json!({"csv": "Name,City\nAda,London"})).unwrap();
        a.run("mailings.editRecipients", json!({})).unwrap();
        let Some(dialogs::Dialog::RecipientList { fields, rows, .. }) = &a.dialog else { panic!() };
        assert_eq!((fields.clone(), rows.clone()), (vec!["Name".to_string(), "City".into()], vec![vec!["Ada".to_string(), "London".into()]]));
        // With a filter set the dialog lists every record, and OK keeps them all and the filter.
        a.dialog = None;
        a.run("mailings.recipients", json!({"csv": "Name,City\nAda,London\nAlan,Wilmslow\nGrace,London"})).unwrap();
        a.run("mailings.query", json!({"filter": [{"field": "City", "op": "eq", "value": "London"}]})).unwrap();
        a.run("mailings.editRecipients", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(900.0, 700.0)).build_ui_state(
            |ui, a: &mut WordApp| {
                let ctx = ui.ctx().clone();
                a.logic(&ctx);
                a.ui(ui);
            },
            a,
        );
        h.run_steps(3);
        {
            use egui_kittest::kittest::Queryable;
            let removes = |h: &egui_kittest::Harness<'_, WordApp>| h.query_all_by_label("Remove recipient").count();
            let all = removes(&h);
            h.get_by_label("Show only records that will be merged").click();
            h.run_steps(3);
            assert_eq!(all - removes(&h), 1, "Alan is not merged");
            h.get_by_label("Show only records that will be merged").click();
            h.run_steps(2);
            h.get_by_label("OK").click();
            h.run_steps(3);
        }
        let a = &mut *h.state_mut();
        assert!(a.dialog.is_none());
        assert_eq!(a.session.merge.all_rows.as_ref().map(Vec::len), Some(3), "nobody is lost");
        assert_eq!(a.session.merge.rows.len(), 2, "and the filter stays");
        a.run("mailings.query", json!({"clear": true})).unwrap();
        // Manage Fields without a change: the fields are edited in the same dialog.
        a.dialog = None;
        assert_eq!(a.run("mailings.manageFields", json!({})).unwrap(), json!({"pending": "recipientList"}));
        assert_eq!(dialog_name(a), Some("recipientList"));
        a.run("mailings.manageFields", json!({"add": "Phone"})).unwrap();
        assert_eq!(a.session.merge.headers, vec!["Name", "City", "Phone"]);
        assert_eq!(a.session.merge.rows.len(), 3);
        // Type a New List… always starts fresh.
        a.run("ui.dialog", json!({"name": "newRecipientList"})).unwrap();
        let Some(dialogs::Dialog::RecipientList { fields, .. }) = &a.dialog else { panic!() };
        assert_eq!(fields[0], dialogs::NEW_LIST_FIELDS[0]);
        // Insert Merge Field without a field opens its dialog too.
        assert_eq!(a.run("mailings.insertField", json!({})).unwrap(), json!({"pending": "insertMergeField"}));
        // Programmatic calls never open dialogs.
        let mut b = app();
        assert!(b.execute("mailings.recipients", json!({})).is_err());
        assert!(b.dialog.is_none());
    }

    /// #339: Ctrl+F9 opens the Field dialog (#321) and Edit Field… shows the selected field's code;
    /// scripts and agents get an error instead of a dialog.
    #[test]
    fn field_code_dialogs_open_for_users_only() {
        let mut a = app();
        assert_eq!(a.run("insert.field", json!({})).unwrap(), json!({"pending": "field"}));
        a.dialog = None;
        a.run("insert.field", json!({"instr": "PAGE"})).unwrap();
        a.run("caret.docStart", json!({})).unwrap();
        assert_eq!(a.run("fields.setCode", json!({})).unwrap(), json!({"pending": "editFieldCode"}));
        let Some(dialogs::Dialog::FieldCode { code, edit: true, .. }) = &a.dialog else { panic!("{:?}", a.dialog) };
        assert_eq!(code, "PAGE");
        let mut b = app();
        assert!(b.execute("insert.field", json!({})).is_err());
        assert!(b.execute("fields.setCode", json!({})).is_err());
        assert!(b.dialog.is_none());
    }

    /// Rules › If…Then…Else… asks for its condition and inserts the IF field it describes; Next
    /// Record has nothing to ask. Match Fields and Check for Errors show what they found.
    #[test]
    fn merge_rules_and_reports_open_dialogs() {
        let mut a = app();
        a.run("mailings.recipients", json!({"csv": "First Name,City\nAda,London"})).unwrap();
        assert_eq!(a.run("mailings.rules", json!({"rule": "IF"})).unwrap(), json!({"pending": "ruleIf"}));
        let Some(mut d) = a.dialog.take() else { panic!("no dialog") };
        let dialogs::Dialog::MergeRule { field, value, then, els, .. } = &mut d else { panic!("{d:?}") };
        assert_eq!(field, "First Name", "the list's first field is picked");
        (*field, *value, *then, *els) = ("City".into(), "London".into(), "Local".into(), "Away".into());
        let params = dialogs::rule_params(&d).unwrap();
        a.run("mailings.rules", params).unwrap();
        assert!(a.dialog.is_none());
        let fields = |a: &WordApp| -> Vec<String> {
            let (doc, body) = (&a.session.doc, doc4me_doc::StoryRef::Body);
            let paras = doc.para_paths(body).into_iter().filter_map(|p| doc.para(body, &p).cloned());
            paras
                .flat_map(|p| p.objects)
                .filter_map(|o| if let doc4me_doc::para::InlineObject::Field { instr, .. } = o { Some(instr) } else { None })
                .collect()
        };
        assert_eq!(fields(&a), vec![r#"IF { MERGEFIELD City } = "London" "Local" "Away""#]);
        // Next Record inserts directly; Skip Record If asks.
        assert!(a.run("mailings.rules", json!({"rule": "NEXT"})).unwrap().get("pending").is_none());
        assert_eq!(fields(&a).last().map(String::as_str), Some("NEXT"));
        assert_eq!(a.run("mailings.rules", json!({"rule": "skipif"})).unwrap(), json!({"pending": "ruleSkipIf"}));
        a.dialog = None;
        a.run("mailings.matchFields", json!({})).unwrap();
        let Some(dialogs::Dialog::MatchFields { address, .. }) = &a.dialog else { panic!() };
        assert_eq!(address["firstName"], "First Name");
        a.run("mailings.checkErrors", json!({})).unwrap();
        let Some(dialogs::Dialog::CheckErrors { unknown, records }) = &a.dialog else { panic!() };
        assert_eq!((unknown.len(), *records), (0, 1));
        // Scripts and agents get the data or the default rule, never a dialog.
        let mut b = app();
        b.execute("mailings.checkErrors", json!({})).unwrap();
        b.execute("mailings.rules", json!({})).unwrap();
        assert!(b.dialog.is_none());
    }

    /// Desktop: Use an Existing List… picks a file and loads it as recipients, not as a document.
    #[test]
    fn an_existing_list_picked_on_the_desktop_loads_recipients() {
        let dir = scratch("recipients");
        let csv = dir.join("people.csv");
        std::fs::write(&csv, "First Name,City\nAda,London\nAlan,Wilmslow\n").unwrap();
        let mut a = typed();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let (seen, path) = (asked.clone(), csv.to_string_lossy().to_string());
        a.services.pick_open = Some(Box::new(move |purpose| {
            *seen.borrow_mut() = purpose.to_string();
            Some(path.clone())
        }));
        a.run("ui.openRecipientList", json!({})).unwrap();
        assert_eq!(*asked.borrow(), "recipients", "the host can offer CSV files");
        assert_eq!(a.session.merge.headers, vec!["First Name", "City"]);
        assert_eq!(a.session.merge.rows.len(), 2);
        assert!(body_text(&a).contains(UNSAVED), "the document stays open");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Add Font… (#582), web: the picker asks for fonts, the picked file arrives through the
    /// inbox and is added, listed in the font menu and kept in the browser; removing it forgets it.
    #[test]
    fn a_font_picked_on_the_web_is_added_listed_and_kept() {
        const FAMILY: &str = "Uifont Sans 3";
        let mut font = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/fonts/SourceSans3-Regular.ttf")).unwrap();
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_be_bytes).collect::<Vec<u8>>();
        for (from, to) in [(utf16("Source Sans 3"), utf16(FAMILY)), (b"Source Sans 3".to_vec(), FAMILY.as_bytes().to_vec())] {
            let mut i = 0;
            while let Some(at) = font[i..].windows(from.len()).position(|w| w == from) {
                font[i + at..i + at + to.len()].copy_from_slice(&to);
                i += at + to.len();
            }
        }
        let mut a = typed();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let seen = asked.clone();
        a.services.open_async = Some(Box::new(move |purpose| *seen.borrow_mut() = purpose.to_string()));
        let kept = std::rc::Rc::new(std::cell::RefCell::new(Vec::<(String, usize)>::new()));
        let (k1, k2) = (kept.clone(), kept.clone());
        a.services.store_font = Some(Box::new(move |name, bytes| k1.borrow_mut().push((name.to_string(), bytes.len()))));
        a.services.forget_font = Some(Box::new(move |name| k2.borrow_mut().retain(|(n, _)| n != name)));
        let inbox: Inbox = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        a.services.inbox = Some(inbox.clone());
        let ctx = egui::Context::default();
        assert!(!a.previews.families().iter().any(|f| f == FAMILY));
        a.run("font.add", json!({})).unwrap();
        assert_eq!(*asked.borrow(), "font");
        inbox.lock().unwrap().push(("Uifont-Regular.ttf".into(), font.clone()));
        a.drain_inbox();
        a.watch_fonts(&ctx);
        assert!(a.previews.families().iter().any(|f| f == FAMILY), "listed in the font menu at once");
        assert_eq!(*kept.borrow(), vec![("Uifont-Regular.ttf".to_string(), font.len())]);
        assert!(body_text(&a).contains(UNSAVED), "the document stays open");
        // Junk named like a font is refused, and nothing is kept.
        inbox.lock().unwrap().push(("junk.woff2".into(), b"wOF2junk".to_vec()));
        a.drain_inbox();
        assert_eq!(kept.borrow().len(), 1);
        a.run("font.remove", json!({"family": FAMILY})).unwrap();
        a.watch_fonts(&ctx);
        assert!(kept.borrow().is_empty());
        assert!(!a.previews.families().iter().any(|f| f == FAMILY));
    }

    /// Web: the picked file arrives through the inbox and loads as recipients, even as .txt; a
    /// CSV dropped on the page does too. Anything else afterwards opens as before.
    #[test]
    fn an_existing_list_picked_on_the_web_loads_recipients() {
        let mut a = typed();
        let asked = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
        let seen = asked.clone();
        a.services.open_async = Some(Box::new(move |purpose| *seen.borrow_mut() = purpose.to_string()));
        let inbox: Inbox = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        a.services.inbox = Some(inbox.clone());
        assert_eq!(a.run("ui.openRecipientList", json!({})).unwrap(), json!({"pending": true}));
        assert_eq!(*asked.borrow(), "recipients");
        inbox.lock().unwrap().push(("people.txt".into(), b"Name\tCity\nAda\tLondon\n".to_vec()));
        a.drain_inbox();
        assert_eq!(a.session.merge.headers, vec!["Name", "City"]);
        assert!(!a.recipient_list_pending);
        assert!(body_text(&a).contains(UNSAVED), "the document stays open");
        inbox.lock().unwrap().push(("more.csv".into(), b"Name\nBo\nCy\n".to_vec()));
        a.drain_inbox();
        assert_eq!(a.session.merge.rows.len(), 2);
        // A CSV picked through the picker must not turn the next .txt drop into recipients.
        a.run("ui.openRecipientList", json!({})).unwrap();
        inbox.lock().unwrap().push(("people.csv".into(), b"Name,City\nAda,London\n".to_vec()));
        a.drain_inbox();
        assert!(!a.recipient_list_pending);
        inbox.lock().unwrap().push(("notes.txt".into(), b"A plain text document.\nAnother line.\n".to_vec()));
        let first = a.session.document_id();
        a.drain_inbox();
        assert!(body_text(&a).contains("A plain text document."), "the TXT opens like any document");
        assert!(a.session.merge.headers.is_empty(), "with no recipients of its own");
        a.show_document(first).unwrap();
        assert_eq!(a.session.merge.headers, vec!["Name", "City"], "the recipients stay");
        // A cancelled picker leaves nothing pending once the user does something else.
        a.run("ui.openRecipientList", json!({})).unwrap();
        a.run("format.bold", json!({})).unwrap();
        assert!(!a.recipient_list_pending);
    }

    /// Issue #859: lifting the pen jumped the view back to the caret, usually on page 1. Drawing
    /// leaves the caret where it was, so the view stays on the ink; typing still follows the caret.
    #[test]
    fn drawing_ink_keeps_the_view_where_it_is() {
        let mut a = typed();
        let keeps_view = |a: &mut WordApp, id: &str, params: Value| {
            a.canvas.scroll_to_caret = false;
            let r = a.run(id, params);
            assert!(r.is_ok(), "{id}: {r:?}");
            assert!(!a.canvas.scroll_to_caret, "{id} scrolled to the caret");
        };
        keeps_view(&mut a, "draw.stroke", json!({"page": 0, "points": [[100, 300], [200, 320]], "tool": "pen"}));
        keeps_view(&mut a, "draw.lasso", json!({"page": 0, "points": [[80, 280], [220, 280], [220, 340], [80, 340]]}));
        keeps_view(&mut a, "draw.lassoMove", json!({"dx": 10, "dy": 10}));
        keeps_view(&mut a, "draw.stroke", json!({"page": 0, "points": [[300, 500], [400, 500]], "tool": "pencil"}));
        keeps_view(&mut a, "draw.erase", json!({"page": 0, "x": 350, "y": 500}));
        a.canvas.scroll_to_caret = false;
        a.run("text.insert", json!({"text": "x"})).unwrap();
        assert!(a.canvas.scroll_to_caret, "typing still brings the caret into view");
    }

    /// `ui.render` and `ui.screenshot` without a `path` return the PNG in the reply instead of
    /// writing a fixed name into the shared temporary folder, where another user could have
    /// planted a link to one of this user's files.
    #[test]
    fn render_and_screenshot_without_a_path_reply_with_the_png() {
        let ctx = egui::Context::default();
        let mut a = typed();
        let (req, _reply) = ControlRequest::new("ui.render", json!({"page": 1, "scale": 0.5}));
        let control::Outcome::Done(v) = control::handle(&mut a, &ctx, &req) else { panic!("ui.render replies at once") };
        assert_eq!(v["ok"], true, "{v}");
        assert!(v["result"].get("path").is_none(), "no file: {v}");
        let png = doc4me_engine::cmd::insert::base64_decode(v["result"]["png"].as_str().expect("png")).expect("base64");
        assert_eq!(&png[..4], b"\x89PNG", "{v}");
        assert!(v["result"]["width"].as_u64().unwrap() > 0 && v["result"]["pages"].as_u64().unwrap() >= 1, "{v}");

        let image = egui::ColorImage::from_rgba_unmultiplied([2, 1], &[255, 0, 0, 255, 0, 0, 255, 255]);
        let v = control::save_screenshot(&image, None);
        assert_eq!(v["ok"], true, "{v}");
        assert!(v["result"].get("path").is_none(), "no file: {v}");
        let png = doc4me_engine::cmd::insert::base64_decode(v["result"]["png"].as_str().expect("png")).expect("base64");
        assert_eq!(&png[..4], b"\x89PNG");
        assert_eq!(v["result"]["width"], 2, "{v}");
        assert_eq!(v["result"]["height"], 1, "{v}");
    }

    /// #3734: `ui.resize` refuses sizes that aren't positive and clamps the rest to a window the
    /// GPU can draw, replying with the size it asked for.
    #[test]
    fn control_resize_rejects_bad_sizes_and_clamps_huge_ones() {
        let ctx = egui::Context::default();
        let mut a = app();
        let mut resize = |params: Value| {
            let (req, _reply) = ControlRequest::new("ui.resize", params);
            let mut reply = Value::Null;
            let out = ctx.run_ui(egui::RawInput::default(), |ui| {
                let control::Outcome::Done(v) = control::handle(&mut a, ui.ctx(), &req) else { panic!("ui.resize replies at once") };
                reply = v;
            });
            let sent: Vec<egui::Vec2> = out
                .viewport_output
                .values()
                .flat_map(|v| v.commands.iter())
                .filter_map(|c| if let egui::ViewportCommand::InnerSize(s) = c { Some(*s) } else { None })
                .collect();
            out.drop_without_applying_deltas();
            (reply, sent)
        };
        // 1e300 is past f32: infinite once read, so refused too.
        for bad in [
            json!({"width": -5, "height": 600}),
            json!({"width": 0, "height": 0}),
            json!({"width": 1200, "height": -1}),
            json!({"width": 1e300, "height": 600}),
        ] {
            let (v, sent) = resize(bad.clone());
            assert_eq!(v["ok"], false, "{bad} is refused: {v}");
            assert!(sent.is_empty(), "{bad} sends no size: {sent:?}");
        }
        let max = ctx.input(|i| i.max_texture_side) as f32 / ctx.pixels_per_point();
        let (v, sent) = resize(json!({"width": 1e9, "height": 600}));
        assert_eq!(sent, [egui::vec2(max, 600.0)], "{v}");
        assert_eq!(v["result"], json!({"width": max, "height": 600.0}));
        let (v, sent) = resize(json!({"width": 10, "height": 10}));
        assert_eq!(sent, [window_geometry::MIN_SIZE], "{v}");
        let (v, sent) = resize(json!({"width": 1200, "height": 800}));
        assert_eq!(sent, [egui::vec2(1200.0, 800.0)]);
        assert_eq!(v["result"], json!({"width": 1200.0, "height": 800.0}));
    }
}
