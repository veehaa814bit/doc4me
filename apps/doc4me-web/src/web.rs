//! The browser shell: web `Services`, drag-and-drop, the unsaved-changes guard and the eframe
//! web runner.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use doc4me_engine::Session;
use doc4me_ui_egui::{
    Inbox, Services, WordApp,
    async_saves::{AsyncSaves, SaveOutcome},
};
use wasm_bindgen::{JsCast as _, closure::Closure};

use crate::copy_formats::{Copy, Writes};

const DOC_EXTS: &[&str] =
    &["docx", "docm", "dotx", "dotm", "doc", "dot", "odt", "rtf", "txt", "md", "html", "htm", "mht", "mhtml", "tex", "json", "xml"];
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "wmf", "emf"];
const RECIPIENT_EXTS: &[&str] = &["csv", "tsv", "txt", "xlsx", "xlsm", "ods"];
mod cloud_drive;
mod fetch;
mod font_store;
mod system_fonts;
const CANVAS_ID: &str = "doc4me_canvas";
const LOADING_ID: &str = "doc4me_loading";
const CLOUD_SETTINGS_KEY: &str = "doc4me-cloud-settings-v1";
const LEGAL_FOOTER_STORAGE_KEY: &str = "doc4me-legal-footer-hidden-v1";
const PAGES_GOOGLE_CLIENT_ID: &str = match option_env!("DOC4ME_WEB_GOOGLE_CLIENT_ID") {
    Some(value) => value,
    None => "",
};

pub fn start() {
    eframe::WebLogger::init(log::LevelFilter::Info).ok();
    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("no document");
            return;
        };
        setup_legal_footer(&document);
        let Some(canvas) = document.get_element_by_id(CANVAS_ID).and_then(|e| e.dyn_into::<web_sys::HtmlCanvasElement>().ok()) else {
            log::error!("missing <canvas id=\"{CANVAS_ID}\">");
            return;
        };
        let dirty = Rc::new(Cell::new(false));
        let saves = AsyncSaves::default();
        if let Err(e) = guard_unload(dirty.clone(), saves.clone()) {
            log::error!("no unsaved-changes guard: {e}");
        }
        let mut options = eframe::WebOptions::default();
        if query().contains("webgl")
            && let eframe::egui_wgpu::WgpuSetup::CreateNew(create) = &mut options.wgpu_options.wgpu_setup
        {
            create.instance_descriptor.backends = eframe::wgpu::Backends::GL;
        }
        let result = eframe::WebRunner::new()
            .start(
                canvas,
                options,
                Box::new(move |cc| {
                    if let Some(rs) = &cc.wgpu_render_state {
                        log::info!("doc4me-web: wgpu backend {:?}", rs.adapter.get_info().backend);
                    }
                    // Fonts the user added on an earlier visit (#582); the app notices them arrive.
                    font_store::load_all(cc.egui_ctx.clone());
                    let inbox: Inbox = Inbox::default();
                    if let Err(e) = listen_for_pasted_pictures(inbox.clone(), cc.egui_ctx.clone()) {
                        log::error!("pasting pictures is unavailable: {e}");
                    }
                    let session = if query().contains("sample") {
                        Session::new(doc4me_engine::sample::sample_document())
                    } else {
                        Session::new_blank_in(doc4me_ui_egui::i18n::system_region())
                    };
                    let messages = system_fonts::Messages::default();
                    let mut app = WordApp::new(session, services(inbox.clone(), cc.egui_ctx.clone(), dirty, saves.clone(), messages.clone()));
                    let cloud_settings = restore_cloud_settings(&mut app);
                    app.session.normal_store = Some(std::sync::Arc::new(NormalStore));
                    if !query().contains("sample") {
                        let doc = app.session.normal_document();
                        app.replace_startup_document(doc);
                    }
                    app.autosave = false;
                    Ok(Box::new(WebShell { app, messages, inbox, cloud_settings }))
                }),
            )
            .await;
        if let Some(el) = document.get_element_by_id(LOADING_ID) {
            match result {
                Ok(()) => el.remove(),
                Err(e) => el.set_inner_html(&format!("<p>Doc4Me failed to start: {e:?}</p><p>A browser with WebGPU or WebGL2 is required.</p>")),
            }
        }
    });
}

/// The Normal template under a `localStorage` key of its own, as base64.
struct NormalStore;

const NORMAL_KEY: &str = "doc4me.normal";

fn local_storage() -> Option<web_sys::Storage> {
    web_sys::window().and_then(|w| w.local_storage().ok().flatten())
}

impl doc4me_engine::normal_template::NormalStore for NormalStore {
    fn load(&self) -> Result<Option<Vec<u8>>, String> {
        let Some(store) = local_storage() else { return Ok(None) };
        let Some(text) = store.get_item(NORMAL_KEY).map_err(|e| format!("{e:?}"))? else { return Ok(None) };
        if text.len() / 4 * 3 > doc4me_engine::normal_template::MAX_TEMPLATE_BYTES {
            return Err("the stored Normal template is too large".into());
        }
        // Not base64: damaged, which the next Set As Default replaces.
        Ok(Some(doc4me_engine::cmd::insert::base64_decode(&text).unwrap_or_else(|| text.into_bytes())))
    }

    fn save(&self, bytes: &[u8]) -> Result<(), String> {
        let store = local_storage().ok_or("browser storage is unavailable")?;
        store.set_item(NORMAL_KEY, &doc4me_engine::cmd::insert::base64_encode(bytes)).map_err(|e| format!("browser storage refused it: {e:?}"))
    }

    fn reset(&self) -> Result<(), String> {
        let store = local_storage().ok_or("browser storage is unavailable")?;
        store.remove_item(NORMAL_KEY).map_err(|e| format!("{e:?}"))
    }
}

fn query() -> String {
    web_sys::window().and_then(|w| w.location().search().ok()).unwrap_or_default()
}

/// Let readers reclaim the full viewport while keeping a small control to restore the legal links.
/// The preference belongs to this browser and never leaves localStorage.
fn setup_legal_footer(document: &web_sys::Document) {
    let hidden = web_sys::window()
        .and_then(|window| window.local_storage().ok().flatten())
        .and_then(|storage| storage.get_item(LEGAL_FOOTER_STORAGE_KEY).ok().flatten())
        .is_some_and(|value| value == "hidden");
    set_legal_footer_hidden(document, hidden);

    for (button_id, hide) in [("doc4me_hide_legal_footer", true), ("doc4me_show_legal_footer", false)] {
        let Some(button) = document.get_element_by_id(button_id) else {
            log::error!("missing footer control {button_id}");
            continue;
        };
        let document = document.clone();
        let callback = Closure::<dyn FnMut(web_sys::Event)>::new(move |event: web_sys::Event| {
            event.prevent_default();
            set_legal_footer_hidden(&document, hide);
        });
        if let Err(error) = button.add_event_listener_with_callback("click", callback.as_ref().unchecked_ref()) {
            log::error!("couldn't install footer control {button_id}: {error:?}");
            continue;
        }
        callback.forget();
    }
}

fn set_legal_footer_hidden(document: &web_sys::Document, hidden: bool) {
    let value = if hidden { "hidden" } else { "shown" };
    if let Some(body) = document.body()
        && let Err(error) = body.set_attribute("data-doc4me-legal-footer", value)
    {
        log::error!("couldn't update the legal footer display: {error:?}");
    }
    if let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        && let Err(error) = storage.set_item(LEGAL_FOOTER_STORAGE_KEY, value)
    {
        log::warn!("couldn't save the legal footer preference: {error:?}");
    }
}

/// Wraps the app to read dropped files asynchronously (browsers can't read them synchronously)
/// and feed them through the inbox.
struct WebShell {
    app: WordApp,
    /// What work that finished since the last frame has to say.
    messages: system_fonts::Messages,
    inbox: Inbox,
    cloud_settings: String,
}

impl eframe::App for WebShell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dropped = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
        for f in dropped {
            let inbox = self.inbox.clone();
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                let name = f.path().file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "dropped".into());
                match f.bytes_async().await {
                    Ok(bytes) => {
                        inbox.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
                        ctx.request_repaint();
                    }
                    Err(e) => log::error!("couldn't read dropped file {name}: {e}"),
                }
            });
        }
        for message in std::mem::take(&mut *self.messages.borrow_mut()) {
            self.app.status(message);
        }
        if COPY_FAILED.replace(false) {
            self.app.status(doc4me_ui_egui::i18n::t("Couldn't copy to the clipboard. Try again; after a Cut, undo it first.").to_string());
        }
        self.app.logic(ctx);
        persist_cloud_settings(&self.app, &mut self.cloud_settings);
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.app.raw_input_hook(raw);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.app.ui(ui);
    }
}

thread_local! {
    static WRITES: RefCell<Writes> = RefCell::default();
    /// Set when the last copy reached the clipboard in no form: the next frame tells the user ([`WebShell::logic`]).
    static COPY_FAILED: Cell<bool> = const { Cell::new(false) };
    /// The HTML of the browser's last paste event and when it came: the Paste that event starts takes it.
    static PASTED_HTML: RefCell<Option<(f64, String)>> = const { RefCell::new(None) };
}

/// How long (ms) the HTML of a paste event waits for the Paste it belongs to.
const PASTED_HTML_MS: f64 = 1000.0;

/// Copy and Paste with formatting: a copy goes out as text with its HTML beside it, and Paste gets the HTML the
/// browser's paste event brought.
fn system_clipboard(ctx: egui::Context) -> doc4me_ui_egui::system_clipboard::SystemClipboard {
    doc4me_ui_egui::system_clipboard::SystemClipboard {
        formats: Default::default(),
        set: Box::new(move |clip| copy_out(&ctx, clip)),
        get: Box::new(|| {
            let pasted = PASTED_HTML.with_borrow_mut(Option::take);
            let html = pasted.filter(|(at, _)| (0.0..PASTED_HTML_MS).contains(&(js_sys::Date::now() - at))).map(|(_, html)| html);
            doc4me_ui_egui::system_clipboard::RichClipboard { html, rtf: None }
        }),
    }
}

/// Puts a copy on the browser's clipboard. A browser without clipboard items gets the text from eframe (the error
/// says so to the caller). One that refuses the item gets the text written on its own; if that is refused too, the
/// status bar says so, and the user tries again (a new gesture is allowed to write).
fn copy_out(ctx: &egui::Context, clip: &doc4me_engine::clip_transfer::SystemClip) -> Result<(), String> {
    let copy = crate::copy_formats::browser_copy(clip);
    if !WRITES.with_borrow_mut(|w| w.start(&copy)) {
        return Ok(());
    }
    // Started here, while the copy event or the click still allows it.
    let mut write = match write_item(&copy) {
        Ok(write) => write,
        Err(e) => {
            WRITES.with_borrow_mut(Writes::ended);
            return Err(format!("{e:?}"));
        }
    };
    let ctx = ctx.clone();
    let mut written = copy;
    wasm_bindgen_futures::spawn_local(async move {
        loop {
            let mut result = wasm_bindgen_futures::JsFuture::from(write).await;
            if let Err(e) = &result {
                log::error!("couldn't copy the item: {e:?}");
                // Still the copy under way, so that a newer one waits for the text and is written after it.
                let text = write_text(&written.text).unwrap_or_else(|e| js_sys::Promise::reject(&e));
                result = wasm_bindgen_futures::JsFuture::from(text).await;
            }
            let next = WRITES.with_borrow_mut(Writes::ended);
            // A newer copy replaces this one, whatever became of it.
            if let (Err(e), None) = (&result, &next) {
                log::error!("couldn't copy the text: {e:?}");
                COPY_FAILED.set(true);
                ctx.request_repaint();
            }
            let Some(next) = next else { return };
            write = write_item(&next).unwrap_or_else(|e| js_sys::Promise::reject(&e));
            written = next;
        }
    });
    Ok(())
}

/// The page's clipboard, where the browser gives it one (a page served over HTTPS or from this computer).
fn clipboard() -> Result<web_sys::Clipboard, wasm_bindgen::JsValue> {
    let window = web_sys::window().filter(web_sys::Window::is_secure_context).ok_or("the page has no clipboard access")?;
    Ok(window.navigator().clipboard())
}

/// Asks the browser to write `text` alone. An error means that the write did not start.
fn write_text(text: &str) -> Result<js_sys::Promise, wasm_bindgen::JsValue> {
    Ok(clipboard()?.write_text(text))
}

/// Asks the browser to write `copy` as one clipboard item. An error means that the write did not start.
fn write_item(copy: &Copy) -> Result<js_sys::Promise, wasm_bindgen::JsValue> {
    let clipboard = clipboard()?;
    let formats = js_sys::Object::new();
    for (mime, data) in [("text/plain", Some(&copy.text)), ("text/html", copy.html.as_ref())] {
        let Some(data) = data else { continue };
        let options = web_sys::BlobPropertyBag::new();
        options.set_type(mime);
        let blob = web_sys::Blob::new_with_str_sequence_and_options(&js_sys::Array::of1(&data.into()), &options)?;
        js_sys::Reflect::set(&formats, &mime.into(), &blob)?;
    }
    let item = web_sys::ClipboardItem::new_with_record_from_str_to_blob_promise(&formats)?;
    Ok(clipboard.write(&js_sys::Array::of1(&item)))
}

/// Largest picture pasted from the browser's clipboard (as `insert.picture` allows).
const MAX_PASTED_BYTES: f64 = (200u32 << 20) as f64;
/// Most pictures one paste inserts.
const MAX_PASTED_PICTURES: u32 = 20;

/// Pasting a picture (#45): eframe's paste handler only reads text, so a clipboard holding just
/// pictures (a screenshot, a browser's Copy Image) is read here and the pictures arrive through
/// the inbox like dropped ones. A clipboard with text is left to eframe; its HTML is kept for the
/// Paste that follows ([`system_clipboard`]), so this runs before eframe's handler.
fn listen_for_pasted_pictures(inbox: Inbox, ctx: egui::Context) -> Result<(), String> {
    let document = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let on_paste = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::ClipboardEvent)>::new(move |e: web_sys::ClipboardEvent| {
        let Some(data) = e.clipboard_data() else { return };
        if !data.get_data("text").unwrap_or_default().is_empty() {
            let html = data.get_data("text/html").ok().filter(|html| !html.trim().is_empty());
            PASTED_HTML.with_borrow_mut(|kept| *kept = html.map(|html| (js_sys::Date::now(), html)));
            return;
        }
        let Some(files) = data.files() else { return };
        for i in 0..files.length().min(MAX_PASTED_PICTURES) {
            let Some(file) = files.get(i) else { continue };
            if !file.type_().starts_with("image/") {
                continue;
            }
            if file.size() > MAX_PASTED_BYTES {
                log::warn!("pasted picture is larger than 200 MB; not inserted");
                continue;
            }
            let inbox = inbox.clone();
            let ctx = ctx.clone();
            wasm_bindgen_futures::spawn_local(async move {
                match wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await {
                    Ok(buf) => {
                        let bytes = js_sys::Uint8Array::new(&buf).to_vec();
                        // The inbox inserts files named like pictures; the engine reads the format from the bytes.
                        inbox.lock().unwrap_or_else(|e| e.into_inner()).push(("pasted.png".into(), bytes));
                        ctx.request_repaint();
                    }
                    Err(e) => log::error!("couldn't read the pasted picture: {e:?}"),
                }
            });
        }
    });
    document.add_event_listener_with_callback_and_bool("paste", on_paste.as_ref().unchecked_ref(), true).map_err(|e| format!("{e:?}"))?;
    // The listener lives as long as the page.
    on_paste.forget();
    Ok(())
}

/// `dirty` is the flag the `beforeunload` guard reads ([`guard_unload`]).
fn services(inbox: Inbox, ctx: egui::Context, dirty: Rc<Cell<bool>>, saves: AsyncSaves, messages: system_fonts::Messages) -> Services {
    let font_ctx = ctx.clone();
    let open_inbox = inbox.clone();
    let save_ctx = ctx.clone();
    let fetch_ctx = ctx.clone();
    let cloud_ctx = ctx.clone();
    let async_saves = saves.clone();
    let copy_ctx = ctx.clone();
    Services {
        open_async: Some(Box::new(move |purpose: &str| {
            let inbox = open_inbox.clone();
            let ctx = ctx.clone();
            // A picked page background is told from a picture to insert by a folder in its name,
            // which a browser's file names never have.
            let page_picture = purpose == "pagePicture";
            let dialog_picture = purpose == "dialogPicture";
            let dialog = if purpose == "picture" || page_picture || dialog_picture {
                rfd::AsyncFileDialog::new().add_filter("Pictures", IMAGE_EXTS)
            } else if purpose == "model3d" {
                rfd::AsyncFileDialog::new().add_filter("3D Models", doc4me_engine::model3d::EXTENSIONS)
            } else if purpose == "font" {
                rfd::AsyncFileDialog::new().add_filter("Fonts", doc4me_fonts::FONT_FILE_EXTS)
            } else if purpose == "recipients" {
                rfd::AsyncFileDialog::new().add_filter("Recipient lists", RECIPIENT_EXTS)
            } else {
                rfd::AsyncFileDialog::new().add_filter("Documents", DOC_EXTS)
            };
            wasm_bindgen_futures::spawn_local(async move {
                let Some(file) = dialog.pick_file().await else {
                    return;
                };
                let bytes = file.read().await;
                let folder = match () {
                    () if page_picture => doc4me_ui_egui::PAGE_PICTURE_INBOX,
                    () if dialog_picture => doc4me_ui_egui::DIALOG_PICTURE_INBOX,
                    () => "",
                };
                let name = format!("{folder}{}", file.file_name());
                inbox.lock().unwrap_or_else(|e| e.into_inner()).push((name, bytes));
                ctx.request_repaint();
            });
        })),
        // Exports ask for a name; the browser decides where the download goes.
        pick_save: Some(Box::new(|name: &str| Some(name.to_string()))),
        download: Some(Box::new(move |path: &str, bytes: &[u8]| download(&saves, &save_ctx, path, bytes))),
        async_saves: Some(async_saves),
        print: Some(Box::new(print_pdf)),
        inbox: Some(inbox),
        on_dirty: Some(Box::new(move |d| dirty.set(d))),
        animations_enabled: Some(animations_enabled()),
        fetch: Some(fetch::hook(fetch_ctx)),
        cloud_drive: Some(cloud_drive::hook(&cloud_ctx)),
        load_system_fonts: Some(Box::new(move |preferred| system_fonts::load(font_ctx.clone(), messages.clone(), preferred))),
        store_font: Some(Box::new(font_store::store)),
        forget_font: Some(Box::new(font_store::forget)),
        system_clipboard: Some(system_clipboard(copy_ctx)),
        ..Default::default()
    }
}

/// Keep only the public client IDs and online-services preference between browser visits. OAuth
/// access tokens stay in memory and are deliberately absent from this browser storage record.
fn restore_cloud_settings(app: &mut WordApp) -> String {
    // The GitHub Pages workflow's configured Google ID is authoritative so an old browser
    // preference cannot silently select a different OAuth application. Standalone Web App builds
    // leave it empty and continue to restore the ID entered in the Trust Center.
    app.ui.google_drive_client_id_managed = !PAGES_GOOGLE_CLIENT_ID.is_empty();
    app.ui.google_drive_client_id = PAGES_GOOGLE_CLIENT_ID.to_string();
    app.ui.onedrive_client_id_managed = false;
    app.ui.onedrive_client_id.clear();
    let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten()) else { return String::new() };
    let Ok(Some(saved)) = storage.get_item(CLOUD_SETTINGS_KEY) else { return String::new() };
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&saved) {
        if PAGES_GOOGLE_CLIENT_ID.is_empty()
            && let Some(client_id) = value.get("googleClientId").and_then(serde_json::Value::as_str).filter(|id| !id.trim().is_empty())
        {
            app.ui.google_drive_client_id = client_id.to_string();
        }
        app.ui.online_services = value.get("onlineServices").and_then(serde_json::Value::as_bool).unwrap_or(true);
    }
    saved
}

fn persist_cloud_settings(app: &WordApp, last_saved: &mut String) {
    let snapshot = serde_json::json!({
        "googleClientId": app.ui.google_drive_client_id,
        "onlineServices": app.ui.online_services,
    })
    .to_string();
    if snapshot == *last_saved {
        return;
    }
    if let Some(storage) = web_sys::window().and_then(|window| window.local_storage().ok().flatten())
        && storage.set_item(CLOUD_SETTINGS_KEY, &snapshot).is_ok()
    {
        *last_saved = snapshot;
    }
}

/// Whether the system has animation effects on, as the browser passes it on: off while the
/// `prefers-reduced-motion: reduce` media query matches. `None` when the browser can't say. The
/// query is made once and asked every frame; it follows the system's setting by itself.
fn animations_enabled() -> Box<dyn Fn() -> Option<bool>> {
    let reduce = web_sys::window().and_then(|w| w.match_media("(prefers-reduced-motion: reduce)").ok().flatten());
    Box::new(move || reduce.as_ref().map(|query| !query.matches()))
}

/// Closing, reloading or leaving the tab with unsaved changes asks first. Browsers show their own
/// confirmation (a page can only ask for it), so there is no Save button: Cancel, then File › Save.
fn guard_unload(dirty: Rc<Cell<bool>>, saves: AsyncSaves) -> Result<(), String> {
    let window = web_sys::window().ok_or("no window")?;
    let on_unload = wasm_bindgen::closure::Closure::<dyn FnMut(web_sys::BeforeUnloadEvent)>::new(move |e: web_sys::BeforeUnloadEvent| {
        // A save still in the browser's picker hasn't written anything yet.
        if dirty.get() || saves.pending() > 0 {
            e.prevent_default();
            // Older browsers ask only when `returnValue` is set.
            e.set_return_value("unsaved changes");
        }
    });
    window.add_event_listener_with_callback("beforeunload", on_unload.as_ref().unchecked_ref()).map_err(|e| format!("{e:?}"))?;
    // The listener lives as long as the page.
    on_unload.forget();
    Ok(())
}

/// Trigger a browser save dialog or download of `bytes` named after the last component of `path`.
fn download(saves: &AsyncSaves, ctx: &egui::Context, path: &str, bytes: &[u8]) -> Result<(), String> {
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "document".into());
    let window = web_sys::window().ok_or("no window")?;

    // On browsers supporting the File System Access API (Chromium: Chrome, Edge, etc.),
    // `showSaveFilePicker` lets the user choose the save location and filename natively.
    if let Ok(picker_val) = js_sys::Reflect::get(&window, &wasm_bindgen::JsValue::from_str("showSaveFilePicker"))
        && let Ok(picker_fn) = picker_val.dyn_into::<js_sys::Function>()
    {
        match trigger_save_file_picker(saves, ctx, &window, &picker_fn, &name, bytes) {
            Ok(()) => return Ok(()),
            Err(e) => {
                log::warn!("showSaveFilePicker failed: {e}; falling back to anchor download");
            }
        }
    }

    // Fallback for browsers without showSaveFilePicker (e.g. Firefox, Safari):
    trigger_anchor_download(&window, &name, bytes)
}

fn trigger_save_file_picker(
    saves: &AsyncSaves,
    ctx: &egui::Context,
    window: &web_sys::Window,
    picker_fn: &js_sys::Function,
    name: &str,
    bytes: &[u8],
) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let ext = std::path::Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("docx").to_ascii_lowercase();
    let dot_ext = format!(".{ext}");
    let mime = mime_for(name);

    let accept_obj = js_sys::Object::new();
    let exts_arr = js_sys::Array::new();
    exts_arr.push(&wasm_bindgen::JsValue::from_str(&dot_ext));
    let _ = js_sys::Reflect::set(&accept_obj, &wasm_bindgen::JsValue::from_str(mime), &exts_arr);

    // Our own neutral description: the format's name, as its extension says it.
    let type_desc = match ext.as_str() {
        "htm" => "HTML".to_string(),
        "txt" => "Text".to_string(),
        e if !e.is_empty() && e.len() <= 8 && e.chars().all(|c| c.is_ascii_alphanumeric()) => e.to_ascii_uppercase(),
        _ => "Document".to_string(),
    };

    let type_obj = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&type_obj, &wasm_bindgen::JsValue::from_str("description"), &wasm_bindgen::JsValue::from_str(&type_desc));
    let _ = js_sys::Reflect::set(&type_obj, &wasm_bindgen::JsValue::from_str("accept"), &accept_obj);

    let types_arr = js_sys::Array::new();
    types_arr.push(&type_obj);

    let picker_opts = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&picker_opts, &wasm_bindgen::JsValue::from_str("suggestedName"), &wasm_bindgen::JsValue::from_str(name));
    let _ = js_sys::Reflect::set(&picker_opts, &wasm_bindgen::JsValue::from_str("types"), &types_arr);

    // Call showSaveFilePicker synchronously while transient user activation is active:
    let prom_val = picker_fn.call1(window, &picker_opts).map_err(js)?;
    let prom: js_sys::Promise = prom_val.dyn_into().map_err(|_| "not a promise".to_string())?;

    let bytes_vec = bytes.to_vec();
    let saves = saves.clone();
    let ctx = ctx.clone();
    let name = name.to_string();
    let ticket = saves.start();
    wasm_bindgen_futures::spawn_local(async move {
        // The document counts as saved only once the file is written and closed.
        let outcome = match wasm_bindgen_futures::JsFuture::from(prom).await {
            Ok(handle_val) => match write_file_handle(&handle_val, &bytes_vec).await {
                Ok(()) => {
                    log::info!("saved {name} through the save picker");
                    SaveOutcome::Saved
                }
                Err(e) => {
                    log::error!("couldn't write {name}: {e}");
                    SaveOutcome::Failed(e)
                }
            },
            Err(e) => {
                let err_name =
                    js_sys::Reflect::get(&e, &wasm_bindgen::JsValue::from_str("name")).ok().and_then(|v| v.as_string()).unwrap_or_default();
                if err_name == "AbortError" {
                    log::debug!("save picker cancelled");
                    SaveOutcome::Cancelled
                } else {
                    log::error!("showSaveFilePicker error: {e:?}");
                    SaveOutcome::Failed(format!("{e:?}"))
                }
            }
        };
        saves.finish(ticket, outcome);
        ctx.request_repaint();
    });
    Ok(())
}

async fn write_file_handle(handle: &wasm_bindgen::JsValue, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let create_fn: js_sys::Function = js_sys::Reflect::get(handle, &wasm_bindgen::JsValue::from_str("createWritable"))
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "createWritable is not a function".to_string())?;
    let stream_prom: js_sys::Promise = create_fn.call0(handle).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    let stream = wasm_bindgen_futures::JsFuture::from(stream_prom).await.map_err(js)?;

    let write_fn: js_sys::Function = js_sys::Reflect::get(&stream, &wasm_bindgen::JsValue::from_str("write"))
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "write is not a function".to_string())?;
    let uint8 = js_sys::Uint8Array::from(bytes);
    let write_prom: js_sys::Promise = write_fn.call1(&stream, &uint8).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    wasm_bindgen_futures::JsFuture::from(write_prom).await.map_err(js)?;

    let close_fn: js_sys::Function = js_sys::Reflect::get(&stream, &wasm_bindgen::JsValue::from_str("close"))
        .map_err(js)?
        .dyn_into()
        .map_err(|_| "close is not a function".to_string())?;
    let close_prom: js_sys::Promise = close_fn.call0(&stream).map_err(js)?.dyn_into().map_err(|_| "not a promise".to_string())?;
    wasm_bindgen_futures::JsFuture::from(close_prom).await.map_err(js)?;
    Ok(())
}

fn trigger_anchor_download(window: &web_sys::Window, name: &str, bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let document = window.document().ok_or("no document")?;
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime_for(name));
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;
    let a: web_sys::HtmlAnchorElement = document.create_element("a").map_err(js)?.dyn_into().map_err(|_| "not an anchor".to_string())?;
    a.set_href(&url);
    a.set_download(name);
    a.style().set_property("display", "none").map_err(js)?;
    let body = document.body().ok_or("no body")?;
    body.append_child(&a).map_err(js)?;
    a.click();
    a.remove();
    // Revoke after the click has been dispatched; the download keeps its own reference.
    let revoke = wasm_bindgen::closure::Closure::once_into_js(move || {
        web_sys::Url::revoke_object_url(&url).ok();
    });
    window.set_timeout_with_callback_and_timeout_and_arguments_0(revoke.unchecked_ref(), 10_000).map_err(js)?;
    Ok(())
}

/// The hidden iframe the last print loaded its PDF into.
const PRINT_FRAME_ID: &str = "doc4me-print-frame";

/// Opens `bytes` (a PDF) as an object URL in a hidden iframe and calls the
/// iframe's own `print()` once it has finished loading — this is the
/// standard way to drive the browser's native print dialog on a PDF without
/// a download or a popup window the browser might block. The previous
/// print's iframe and object URL are removed first, so only one copy of the
/// document's PDF stays in the page (the last one may still be printing).
fn print_pdf(bytes: &[u8]) -> Result<(), String> {
    let js = |e: wasm_bindgen::JsValue| format!("{e:?}");
    let window = web_sys::window().ok_or("no window")?;
    let document = window.document().ok_or("no document")?;

    if let Some(old) = document.get_element_by_id(PRINT_FRAME_ID) {
        if let Ok(frame) = old.clone().dyn_into::<web_sys::HtmlIFrameElement>() {
            let src = frame.src();
            if src.starts_with("blob:") {
                web_sys::Url::revoke_object_url(&src).ok();
            }
        }
        old.remove();
    }

    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type("application/pdf");
    let blob = web_sys::Blob::new_with_u8_array_sequence_and_options(&parts, &opts).map_err(js)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob).map_err(js)?;

    let iframe: web_sys::HtmlIFrameElement =
        match document.create_element("iframe").map_err(js).and_then(|e| e.dyn_into().map_err(|_| "not an iframe".to_string())) {
            Ok(f) => f,
            Err(e) => {
                web_sys::Url::revoke_object_url(&url).ok();
                return Err(e);
            }
        };
    iframe.set_id(PRINT_FRAME_ID);
    let attached = iframe
        .style()
        .set_property("display", "none")
        .map_err(js)
        .and_then(|()| document.body().ok_or_else(|| "no body".to_string()))
        .and_then(|body| body.append_child(&iframe).map_err(js));
    if let Err(e) = attached {
        iframe.remove();
        web_sys::Url::revoke_object_url(&url).ok();
        return Err(e);
    }

    // `onload` fires once the PDF has actually rendered inside the iframe;
    // printing before that would show a blank page. Set the handler BEFORE
    // `src` so a fast/cached load can't fire before we're listening.
    let iframe_for_load = iframe.clone();
    let on_load = wasm_bindgen::closure::Closure::once_into_js(move || {
        if let Some(w) = iframe_for_load.content_window() {
            // Ignore errors: some browsers (notably Firefox with a built-in
            // PDF viewer) print fine but report a benign cross-origin-style
            // error back on this call.
            let _ = w.print();
        }
    });
    iframe.set_onload(Some(on_load.unchecked_ref()));
    iframe.set_src(&url);
    Ok(())
}

fn mime_for(name: &str) -> &'static str {
    match name.rsplit('.').next().map(str::to_ascii_lowercase).as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("pdf") => "application/pdf",
        Some("docx") => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        Some("odt") => "application/vnd.oasis.opendocument.text",
        Some("rtf") => "application/rtf",
        Some("html") => "text/html",
        Some("md" | "txt") => "text/plain",
        Some("tex") => "application/x-tex",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        _ => "application/octet-stream",
    }
}
