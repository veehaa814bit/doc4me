//! Doc4Me desktop app.
//!
//! Usage: `doc4me [--control <port>] [--sample] [files…]`
//!
//! `--control <port>` (or `DOC4ME_CONTROL_PORT`) starts a localhost JSON-lines control server:
//! `{"id":1,"key":"…","method":"engine.execute","params":{"command":"text.insert","params":{"text":"Hi"}}}`.
//! Every request needs the key the app writes to `<settings>/control-key.<instance>` (mode 0600,
//! removed on exit). See `docs/control-protocol.md`.
#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod animations;
#[cfg(target_os = "macos")]
mod apple_events;
mod cloud_drive;
mod control_server;
mod default_apps;
#[cfg(not(target_arch = "wasm32"))]
mod dictate;
mod fetch;
mod file_dialogs;
mod gpu_limits;
#[cfg(any(target_os = "windows", test))]
mod graphics;
mod logging;
#[cfg(not(target_arch = "wasm32"))]
mod open_with;
mod print;
mod print_spooler;
mod region;
mod screen_clip;
mod shared_prefs;
mod start_failure;
mod system_clipboard;
#[cfg(all(unix, not(target_os = "macos")))]
mod x11_offer;

use doc4me_engine::Session;
use doc4me_ui_egui::{
    Services, UiState, WordApp,
    paste_picture::ClipboardPicture,
    window_geometry::{MIN_SIZE, WindowGeometry, take_rescue},
};

const DESKTOP_GOOGLE_CLIENT_ID: &str = match option_env!("DOC4ME_DESKTOP_GOOGLE_DRIVE_CLIENT_ID") {
    Some(value) => value,
    None => "",
};
const DESKTOP_ONEDRIVE_CLIENT_ID: &str = match option_env!("DOC4ME_DESKTOP_ONEDRIVE_CLIENT_ID") {
    Some(value) => value,
    None => "",
};

/// Shared with the Open command ([`Services::show_open_file`]); borrowed only for single calls.
type SharedOpenFiles = std::rc::Rc<std::cell::RefCell<Option<doc4me_open_files::OpenFiles>>>;

/// State owned by the native app shell.
struct App {
    word: WordApp,
    rescue: Option<WindowGeometry>,
    key_file: Option<control_server::KeyFile>,
    /// The agent settings as last saved: a change is saved at once, for `doc4me-cli mcp` to see and
    /// so that turning agents off survives a crash.
    agents_saved: AgentsPrefs,
    dialogs: file_dialogs::Launcher,
    /// The files this copy of the app has open, for the other copies to see (File › Options ›
    /// General › Open each file in one window only).
    open_files: SharedOpenFiles,
    /// Starting that was tried since the setting was last off.
    open_files_asked: bool,
    #[cfg(target_os = "macos")]
    apple_events: fmv_macos_events::Inbox,
    window_fit: WindowFit,
}

/// Fits the window on first launch and after a display size/scale change. A user resize or an OS
/// snap/tile layout disables fitting until the display changes again.
struct WindowFit {
    auto_fit: bool,
    monitor: Option<egui::Vec2>,
    scale: Option<f32>,
    last_size: Option<egui::Vec2>,
    expected_size: Option<egui::Vec2>,
    expected_frames: u8,
    initialized: bool,
    last_maximized: bool,
}

impl WindowFit {
    fn new(restored: Option<WindowGeometry>) -> Self {
        Self {
            auto_fit: restored.map(|g| g.auto_fit).unwrap_or(true),
            monitor: restored.and_then(|g| g.monitor.map(egui::Vec2::from)),
            scale: restored.and_then(|g| g.monitor_pixels_per_point),
            last_size: restored.map(|g| egui::vec2(g.width, g.height)),
            expected_size: None,
            expected_frames: 0,
            initialized: false,
            last_maximized: false,
        }
    }

    /// Applies a fitted size when needed. The returned position from a one-time monitor rescue is
    /// used as the origin before recentering the resized window.
    fn update(
        &mut self,
        ctx: &egui::Context,
        info: &egui::ViewportInfo,
        current_size: egui::Vec2,
        pixels_per_point: f32,
        rescued_position: Option<egui::Pos2>,
    ) {
        if info.minimized == Some(true) || info.fullscreen == Some(true) {
            return;
        }
        let monitor = info.monitor_size.filter(|s| s.is_finite() && s.x > 0.0 && s.y > 0.0);
        let scale = (pixels_per_point.is_finite() && pixels_per_point > 0.0).then_some(pixels_per_point);
        let display_changed = match (self.monitor, self.scale, monitor, scale) {
            (Some(old), old_scale, Some(now), now_scale) => {
                let logical_changed = (old - now).length() > 1.0;
                let physical_changed = match (old_scale, now_scale) {
                    (Some(a), Some(b)) => (old * a - now * b).length() > 1.0,
                    _ => false,
                };
                logical_changed || physical_changed
            }
            _ => false,
        };

        let maximized = info.maximized == Some(true) && !cfg!(target_os = "macos");
        let current_size = (current_size.is_finite() && current_size.x > 0.0 && current_size.y > 0.0).then_some(current_size);
        let changed_size = !maximized && !self.last_maximized && self.last_size.zip(current_size).is_some_and(|(a, b)| (a - b).length() > 2.0);
        let expected_matches = self.expected_size.zip(current_size).is_some_and(|(a, b)| (a - b).length() <= 2.0);

        if expected_matches {
            self.expected_size = None;
            self.expected_frames = 0;
        } else if self.expected_size.is_some() {
            self.expected_frames = self.expected_frames.saturating_sub(1);
            if self.expected_frames == 0 {
                self.expected_size = None;
            }
            if changed_size && self.expected_size.is_none() {
                self.auto_fit = false;
            }
        } else if self.initialized && changed_size && !maximized {
            self.auto_fit = false;
        }

        // A physical or logical display change requires a fresh fit, even if the user had resized
        // the window before. Ordinary resize and snap/tile events never reach this branch.
        let should_fit = !maximized && monitor.is_some() && ((self.auto_fit && !self.initialized) || display_changed);
        if should_fit && let Some(target) = monitor.and_then(WindowGeometry::fit_size) {
            let minimum = MIN_SIZE.min(target);
            ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(minimum));
            if current_size.is_none_or(|size| (size - target).length() > 2.0) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
                self.expected_size = Some(target);
                self.expected_frames = 8;
                let old_size = current_size.or(self.last_size).unwrap_or(target);
                let old_min = rescued_position.or_else(|| info.outer_rect.map(|r| r.min)).or_else(|| info.inner_rect.map(|r| r.min));
                if let Some(pos) = old_min {
                    let centered = pos + (old_size - target) * 0.5;
                    ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(centered));
                }
            }
            self.auto_fit = true;
        }

        if let Some(monitor) = monitor {
            self.monitor = Some(monitor);
            self.scale = scale;
        }
        if let Some(current_size) = current_size {
            self.last_size = Some(current_size);
        }
        self.initialized = monitor.is_some();
        self.last_maximized = maximized;
    }
}

impl App {
    /// While a file opens in one window only: list this copy's documents, and come to the front
    /// with the one another copy was asked to open.
    fn share_open_files(&mut self, ctx: &egui::Context) {
        if !self.word.ui.one_window_per_file {
            self.open_files.replace(None);
            self.open_files_asked = false;
            return;
        }
        if self.open_files.borrow().is_none() {
            // Turned on just now. (A start that failed is tried again only after a change.)
            if self.open_files_asked || !prefs_enabled() {
                return;
            }
            self.open_files_asked = true;
            let Some(open) = doc4me_control_key::settings_dir().and_then(|dir| doc4me_open_files::OpenFiles::start(&dir)) else { return };
            let ctx = ctx.clone();
            open.on_request(move || ctx.request_repaint());
            self.open_files.replace(Some(open));
        }
        // Not borrowed any longer when the documents below are activated: Open borrows it too.
        let asked = match &mut *self.open_files.borrow_mut() {
            Some(open) => {
                open.set(self.word.session.document_paths());
                open.requested()
            }
            None => return,
        };
        for path in &asked {
            // Open here already, so this only makes it the active document.
            if self.word.session.find_open(path).is_some() {
                let _ = self.word.open_from_platform(&path.to_string_lossy(), None);
            }
        }
        if !asked.is_empty() {
            // Focus skips a minimized window.
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        #[cfg(target_os = "macos")]
        apple_events::poll(&self.apple_events, &mut self.word, ctx);
        self.word.logic(ctx);
        self.share_open_files(ctx);
        let agents = agents_prefs(&self.word);
        if agents != self.agents_saved {
            self.agents_saved = agents;
            save_prefs(&self.word);
        }
        self.dialogs.show(frame);
        let prev = self.word.ui.window;
        let pixels_per_point = ctx.pixels_per_point();
        let (info, size, rescue) = ctx.input(|i| {
            let info = i.viewport().clone();
            let size = info.inner_rect.map_or_else(|| i.viewport_rect().size(), |r| r.size());
            let rescue = take_rescue(&mut self.rescue, &info, pixels_per_point);
            (info, size, rescue)
        });
        self.window_fit.update(ctx, &info, size, pixels_per_point, rescue);
        self.word.ui.window = WindowGeometry::track(prev, &info, size, pixels_per_point).map(|mut g| {
            g.auto_fit = self.window_fit.auto_fit;
            g
        });
        if let Some(pos) = rescue {
            // The resize command also recentres from this rescue position. When no fit is needed,
            // keep the existing off-screen-window recovery behavior.
            if self.window_fit.expected_size.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            }
        }
        // The window's close button: with unsaved changes, ask first (`WordApp::close_requested`).
        let closing = info.close_requested();
        if closing && !self.word.close_requested() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        } else if closing || self.word.quit_requested {
            // On macOS, letting eframe drop the window inside `-[NSApplication run]` aborts in
            // `-[_NSTouchBarFinderObservation invalidate]`. Command-Q calls `terminate:`. Once
            // the close is allowed, take that path instead of dropping the window on this turn.
            #[cfg(target_os = "macos")]
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.word.quit_requested = false;
                self.word.session.finish_recovery();
                self.word.stop_agents();
                schedule_macos_terminate(&self.word, self.key_file.as_ref());
            }
            #[cfg(not(target_os = "macos"))]
            if self.word.quit_requested {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.word.raw_input_hook(raw);
    }
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.word.ui(ui);
        self.dialogs.show(frame);
    }
    fn on_exit(&mut self) {
        #[cfg(not(target_arch = "wasm32"))]
        print_spooler::finish_pending_jobs();
        self.word.session.finish_recovery();
        self.word.stop_agents();
        save_prefs(&self.word);
        if let Some(key_file) = &self.key_file {
            key_file.remove();
        }
    }
}

/// Quit the way Command-Q does, on the next turn of the main queue.
///
/// Called when the window is closing. Doing it on the next turn lets the close
/// button's display cycle finish while the window still exists; `terminate:`
/// then ends the process. Preferences are written and the control key file is
/// removed first, as `on_exit` does, because a fallback [`std::process::exit`]
/// skips `on_exit`. A second close while a quit is already scheduled is ignored.
#[cfg(target_os = "macos")]
fn schedule_macos_terminate(app: &WordApp, key_file: Option<&control_server::KeyFile>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static QUIT: AtomicBool = AtomicBool::new(false);
    if QUIT.swap(true, Ordering::Relaxed) {
        return;
    }
    log::info!("window close: quitting");
    save_prefs(app);
    if let Some(key_file) = key_file {
        key_file.remove();
    }
    dispatch2::DispatchQueue::main().exec_async(|| {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            objc2_app_kit::NSApplication::sharedApplication(mtm).terminate(None);
        }
        // `terminate:` does not return when it succeeds. If it did, leave anyway:
        // staying up after the close was cancelled would trap the user in the window.
        std::process::exit(0);
    });
}

/// `ui.json` in the settings folder, which the MCP bridge also uses to find the control key.
fn prefs_path() -> Option<std::path::PathBuf> {
    doc4me_control_key::settings_dir().map(|b| b.join("ui.json"))
}

/// Where the log files live: `logs` in the preferences folder (see `logging`).
fn log_dir() -> Option<std::path::PathBuf> {
    Some(prefs_path()?.parent()?.join("logs"))
}

/// Runs without preferences (`DOC4ME_NO_PREFS`, agents' test runs) neither read nor write them.
fn prefs_enabled() -> bool {
    std::env::var_os("DOC4ME_NO_PREFS").is_none()
}

/// `Normal.dotx` in the settings folder: the formatting new documents start with.
fn normal_store() -> Option<std::sync::Arc<dyn doc4me_engine::normal_template::NormalStore>> {
    let dir = doc4me_control_key::settings_dir().filter(|_| prefs_enabled())?;
    Some(doc4me_engine::normal_template::FileStore::in_dir(&dir))
}

fn load_prefs(app: &mut WordApp) {
    if !prefs_enabled() {
        return;
    }
    if let Some(p) = prefs_path()
        && let Ok(bytes) = std::fs::read(&p)
        && let Some(ui) = UiState::from_json(&bytes)
    {
        app.apply_prefs(ui);
    }
    if let Ok(ours) = serde_json::to_value(app.prefs()) {
        shared_prefs::loaded(ours);
    }
}

/// Fonts the user added (#582) live in `fonts` in the settings folder: load them, and store fonts
/// added later there. Runs without preferences neither read nor keep them.
fn load_user_fonts() {
    if !prefs_enabled() {
        return;
    }
    let Some(dir) = doc4me_control_key::settings_dir().map(|d| d.join("fonts")) else { return };
    let (loaded, skipped) = doc4me_fonts::FontDb::global().load_user_fonts(&dir);
    if !loaded.is_empty() || !skipped.is_empty() {
        log::info!("user fonts: {} loaded, {} skipped from {}", loaded.len(), skipped.len(), dir.display());
    }
}

/// The saved window geometry, read before the window opens (`load_prefs` runs after).
fn saved_window() -> Option<WindowGeometry> {
    saved_ui()?.window?.sanitized()
}

/// The saved preferences, for what is needed before the window opens.
fn saved_ui() -> Option<UiState> {
    if !prefs_enabled() {
        return None;
    }
    UiState::from_json(&std::fs::read(prefs_path()?).ok()?)
}

/// Whether to run through X11: File › Options › Advanced decides, except that `DOC4ME_WAYLAND`
/// always asks for Wayland. `x11`: there is an X server.
#[cfg(all(unix, not(target_os = "macos")))]
fn use_x11(choice: doc4me_ui_egui::ui_commands::DisplayServer, x11: bool, force_wayland: bool) -> bool {
    x11 && !force_wayland && choice != doc4me_ui_egui::ui_commands::DisplayServer::Wayland
}

/// The display the app asks for, with the input-method variables (`unset` when missing or empty) for the log: XIM can
/// swallow keys under X11, and a bug report needs to say which one is in use.
#[cfg(all(unix, not(target_os = "macos")))]
fn display_line(x11: bool, env: impl Fn(&str) -> Option<std::ffi::OsString>) -> String {
    let im = |name: &str| env(name).filter(|v| !v.is_empty()).map_or_else(|| "unset".to_string(), |v| v.to_string_lossy().into_owned());
    let display = if x11 { "X11" } else { "the desktop's own" };
    format!("{display}; input method: XMODIFIERS={}, GTK_IM_MODULE={}, QT_IM_MODULE={}", im("XMODIFIERS"), im("GTK_IM_MODULE"), im("QT_IM_MODULE"))
}

type AgentsPrefs = (bool, String, String, doc4me_ui_egui::agents::WhenClosed);

fn agents_prefs(app: &WordApp) -> AgentsPrefs {
    let ui = &app.ui;
    (ui.agents_allowed, ui.agents_read_folder.clone(), ui.agents_write_folder.clone(), ui.agents_when_closed)
}

fn save_prefs(app: &WordApp) {
    if !prefs_enabled() {
        return;
    }
    if let Some(p) = prefs_path()
        && let Ok(ours) = serde_json::to_value(app.prefs())
        && let Err(e) = shared_prefs::save(&p, ours)
    {
        log::warn!("settings not saved: {e}");
    }
}

/// Native file dialogs, shown without blocking the window (`file_dialogs`, #94), File › Print
/// through the system's PDF viewer (`print`, #15), pictures on the system clipboard (#45), the
/// system's screen clipping (`screen_clip`), web requests for the online features (`fetch`), the system's animation setting (`animations`), and
/// making Doc4Me the default app for Word documents (`default_apps`, #295).
fn services(file_dialog: file_dialogs::Hook, ctx: &egui::Context) -> Services {
    Services {
        file_dialog: Some(file_dialog),
        print: Some(print::hook()),
        printers: Some(print_spooler::discover()),
        print_papers: Some(print_spooler::papers),
        printer_options: (!craft_print::HAS_PRINTER_PREFERENCES).then_some(print_spooler::options),
        printer_window: craft_print::HAS_PRINTER_PREFERENCES.then_some(print_spooler::open_window),
        print_native: Some(print_spooler::submit()),
        open_with: open_with::hook(ctx),
        clipboard_picture: Some(Box::new(clipboard_picture)),
        screen_clip: screen_clip::hook(ctx),
        fetch: Some(fetch::hook(ctx)),
        language_pack_root: prefs_enabled().then(doc4me_control_key::settings_dir).flatten(),
        templates_dir: prefs_enabled().then(doc4me_control_key::settings_dir).flatten().map(|d| d.join("Templates")),
        cloud_drive: Some(cloud_drive::hook(ctx)),
        dictate: Some(dictate::hook(ctx)),
        make_default_app: default_apps::hook(),
        animations_enabled: Some(animations::hook(ctx)),
        clipboard_text: Some(Box::new(|| arboard::Clipboard::new().ok()?.get_text().ok())),
        system_clipboard: Some(system_clipboard::service()),
        #[cfg(all(not(target_os = "windows"), not(target_os = "macos")))]
        set_primary_text: Some(Box::new(system_clipboard::set_primary)),
        ..Default::default()
    }
}

/// The picture on the system clipboard (#45): copied files, else image pixels. The UI checks the
/// sizes before inserting anything.
fn clipboard_picture() -> Option<ClipboardPicture> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| log::warn!("clipboard: {e}")).ok()?;
    if let Ok(files) = clipboard.get().file_list()
        && !files.is_empty()
    {
        return Some(ClipboardPicture::Files(files));
    }
    match clipboard.get_image() {
        Ok(image) => Some(ClipboardPicture::Pixels { width: image.width, height: image.height, rgba: image.bytes.into_owned() }),
        // No picture there, or a clipboard that never has any.
        Err(arboard::Error::ContentNotAvailable | arboard::Error::ClipboardNotSupported) => None,
        Err(e) => Some(ClipboardPicture::Unreadable(e.to_string())),
    }
}

/// Window, Dock and taskbar icon.
fn app_icon() -> Option<egui::IconData> {
    #[cfg(target_os = "macos")]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/doc4me-macos-512.png");
    #[cfg(not(target_os = "macos"))]
    let png: &[u8] = include_bytes!("../../../assets/app-icon/hicolor/256x256/apps/io.github.chatraweechai.doc4me.png");
    eframe::icon_data::from_png_bytes(png).map_err(|e| log::warn!("app icon: {e}")).ok()
}

fn main() -> eframe::Result {
    // Before anything else: on Linux this may restart the program in place.
    doc4me_engine::malloc_tuning::apply();
    // First, so the panic hook and every start-up warning are recorded (`logging`).
    let logger = logging::install();
    logging::install_panic_hook();
    let mut control_port: Option<u16> = std::env::var("DOC4ME_CONTROL_PORT").ok().and_then(|p| p.parse().ok());
    let mut files = Vec::new();
    let mut sample = false;
    let mut bad_control: Option<Option<String>> = None;
    // Not `std::env::args`, which panics on an argument that isn't valid Unicode (a Latin-1 file
    // name on Linux, WordCraft #1440): such a name is taken lossily and its open fails with a
    // warning instead of the app not starting.
    let mut args = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).peekable();
    while let Some(a) = args.next() {
        match a.as_str() {
            // A flag after `--control` stays a flag; a bad or missing port is an error (#1426).
            "--control" => {
                let port = args.next_if(|p| p.strip_prefix('-').is_none_or(|n| n.starts_with(|c: char| c.is_ascii_digit())));
                match port.as_deref().and_then(|p| p.parse::<std::num::NonZeroU16>().ok()) {
                    Some(p) => control_port = Some(p.get()),
                    None => bad_control = Some(port),
                }
            }
            "--sample" => sample = true,
            "--version" => {
                println!("doc4me {}", doc4me_engine::build_info::describe());
                return Ok(());
            }
            _ => files.push(a),
        }
    }
    // After the loop, so `--version` later on the line still wins. Unlike `eprintln!`, never panics.
    if let Some(port) = bad_control {
        let got = port.map(|p| format!(", got {p:?}")).unwrap_or_default();
        let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("doc4me: --control needs a port number from 1 to 65535{got}\n"));
        std::process::exit(2);
    }
    // The log file lives in the settings directory, next to the preferences; opened after the
    // arguments, so `--version` leaves no file behind. Records logged until now are written to it
    // first. Runs without preferences (agents' test runs) log to standard error only, so they
    // don't rotate away the user's own logs.
    if let Some(logger) = logger {
        match log_dir().filter(|_| prefs_enabled()) {
            Some(dir) => match logger.attach_dir(&dir) {
                Ok(path) => log::info!("Doc4Me {}, log file {}", doc4me_engine::build_info::describe(), path.display()),
                // Standard error only by now (`attach_dir` gave up on the file); unlike `eprintln!`, never panics.
                Err(e) => log::warn!("no log file: {e}"),
            },
            None => logger.no_file(),
        }
    }
    let mut options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Doc4Me")
            .with_app_id("io.github.chatraweechai.doc4me")
            .with_inner_size([1440.0, 920.0])
            .with_min_inner_size([480.0, 320.0])
            .with_drag_and_drop(true)
            .with_fullsize_content_view(true)
            .with_titlebar_shown(false)
            .with_title_shown(false),
        ..Default::default()
    };
    if let Some(icon) = app_icon() {
        options.viewport = options.viewport.with_icon(icon);
    }
    // Before eframe creates the wgpu instance: default Windows to DirectX 12 only, or OpenGL when
    // DirectX 12 has no GPU driver or this is a 32-bit build, and compile DirectX 12 shaders with
    // FXC, which needs no DLL of ours (#603; see graphics.rs).
    #[cfg(target_os = "windows")]
    graphics::configure(&mut options, eframe::wgpu::Backends::from_env());
    // After `graphics::configure`: a small GPU is asked for no more than it has.
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = &mut options.wgpu_options.wgpu_setup {
        gpu_limits::keep_within_adapter(setup);
    }
    // A file another copy of the app has open is shown there, and this copy ends before it opens a
    // window, when the user wants one window per file.
    let mut open_files = if saved_ui().is_some_and(|ui| ui.one_window_per_file) {
        doc4me_control_key::settings_dir().and_then(|dir| doc4me_open_files::OpenFiles::start(&dir))
    } else {
        None
    };
    if let Some(open) = &mut open_files
        && !files.is_empty()
    {
        files.retain(|f| !open.claim(std::path::Path::new(f)));
        if files.is_empty() && !sample {
            log::info!("already open in another window");
            return Ok(());
        }
    }
    load_user_fonts();
    let restored = saved_window();
    if let Some(window) = restored {
        options.viewport = window.apply(options.viewport);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    // winit has no file drag-and-drop on Wayland (only on X11), so dropping files from the file
    // manager showed a "no" cursor. Run through XWayland when it's there; DOC4ME_WAYLAND=1
    // keeps the native Wayland backend.
    let x11 = use_x11(
        saved_ui().map(|ui| ui.display_server).unwrap_or_default(),
        std::env::var_os("DISPLAY").is_some(),
        std::env::var_os("DOC4ME_WAYLAND").is_some(),
    );
    #[cfg(all(unix, not(target_os = "macos")))]
    log::info!("display: {}", display_line(x11, |name| std::env::var_os(name)));
    #[cfg(all(unix, not(target_os = "macos")))]
    if x11 {
        options.event_loop_builder = Some(Box::new(|b| {
            use winit::platform::x11::EventLoopBuilderExtX11;
            b.with_x11();
        }));
    }
    // Registered before the event loop starts, so it catches the Finder event that launched us as
    // well as later ones. Lives until the event loop returns; the app creator only borrows it.
    #[cfg(target_os = "macos")]
    let apple_events = apple_events::AppleEvents::install();
    #[cfg(target_os = "macos")]
    let apple_events = &apple_events;
    let result = eframe::run_native(
        "Doc4Me",
        options,
        Box::new(move |cc| {
            let session = if sample { Session::new(doc4me_engine::sample::sample_document()) } else { Session::new_blank_in(region::system()) };
            let (file_dialog, dialogs) = file_dialogs::hook(&cc.egui_ctx);
            let mut app = WordApp::new(session, services(file_dialog, &cc.egui_ctx));
            if let Some(open) = &open_files {
                let ctx = cc.egui_ctx.clone();
                open.on_request(move || ctx.request_repaint());
            }
            let open_files_asked = open_files.is_some();
            let open_files: SharedOpenFiles = std::rc::Rc::new(std::cell::RefCell::new(open_files));
            let shared = open_files.clone();
            app.services.show_open_file = Some(Box::new(move |path| {
                shared.try_borrow().is_ok_and(|open| open.as_ref().is_some_and(|open| open.show_elsewhere(std::path::Path::new(path))))
            }));
            app.tell_about_font_downloads();
            load_prefs(&mut app);
            app.session.normal_store = normal_store();
            app.session.adopt_saved_defaults();
            apply_built_cloud_client_ids(&mut app);
            if !sample && (app.session.prefs.region.is_some() || app.session.normal_store.is_some()) {
                let doc = app.session.normal_document();
                app.replace_startup_document(doc);
            }
            if prefs_enabled()
                && let Some(dir) = doc4me_control_key::settings_dir()
            {
                let ctx = cc.egui_ctx.clone();
                if let Err(e) = app.session.enable_recovery(dir.join("recovery"), std::sync::Arc::new(move || ctx.request_repaint())) {
                    log::warn!("local recovery unavailable: {e}");
                }
            }
            app.watch_desktop_theme(&cc.egui_ctx);
            // Drawn by the processor (a virtual machine without a graphics card), animations that follow the system stop.
            if let Some(state) = &cc.wgpu_render_state {
                let info = state.adapter.get_info();
                let software = info.device_type == eframe::wgpu::DeviceType::Cpu;
                if software {
                    log::info!("drawing in software on {}: animations that follow the system are off", info.name);
                }
                app.set_software_drawing(software);
            }
            app.ui.window = restored;
            app.integrated_titlebar = cfg!(target_os = "macos");
            let mut key_file = None;
            if let Some(port) = control_port
                && let Some((rx, file)) = control_server::start(port, cc.egui_ctx.clone(), doc4me_control_key::settings_dir().as_deref())
            {
                app = app.with_control(rx);
                key_file = file;
            }
            // AI agents come in only while the person lets them (File › Options › Agents).
            if prefs_enabled()
                && let Some(dir) = doc4me_control_key::settings_dir()
            {
                let start = move |ctx: &egui::Context| control_server::start_agents(ctx, &dir);
                app = app.with_agents(doc4me_ui_egui::agents::Agents::new(Box::new(start), doc4me_control_key::agents::default_agent_folder()));
            }
            let agents_saved = agents_prefs(&app);
            // Without a document, File › Home first, when the user wants it.
            if app.ui.start_screen && files.is_empty() && !sample {
                let _ = app.run("ui.backstage", serde_json::json!({"value": true, "page": "home"}));
            }
            for f in files {
                // A refusal is logged and on the status bar already.
                let _ = app.open_from_platform(&f, None);
            }
            Ok(Box::new(App {
                word: app,
                rescue: restored,
                key_file,
                agents_saved,
                dialogs,
                open_files_asked,
                open_files,
                #[cfg(target_os = "macos")]
                apple_events: apple_events.connect(&cc.egui_ctx),
                window_fit: WindowFit::new(restored),
            }))
        }),
    );
    system_clipboard::leave();
    // Say why instead of exiting silently (`start_failure`).
    if let Err(e) = &result {
        start_failure::report(e);
    }
    result
}

fn apply_built_cloud_client_ids(app: &mut WordApp) {
    if !DESKTOP_GOOGLE_CLIENT_ID.is_empty() {
        app.ui.google_drive_client_id = DESKTOP_GOOGLE_CLIENT_ID.to_string();
        app.ui.google_drive_client_id_managed = true;
    }
    if !DESKTOP_ONEDRIVE_CLIENT_ID.is_empty() {
        app.ui.onedrive_client_id = DESKTOP_ONEDRIVE_CLIENT_ID.to_string();
        app.ui.onedrive_client_id_managed = true;
    }
}

#[cfg(all(test, unix, not(target_os = "macos")))]
mod tests {
    #[test]
    fn the_display_line_names_the_input_method_environment() {
        let line = super::display_line(true, |name| (name == "XMODIFIERS").then(|| "@im=ibus".into()));
        assert_eq!(line, "X11; input method: XMODIFIERS=@im=ibus, GTK_IM_MODULE=unset, QT_IM_MODULE=unset");
    }
}
