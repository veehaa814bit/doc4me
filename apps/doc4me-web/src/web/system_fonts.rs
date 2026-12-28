//! Load System Installed Fonts in the browser, through the Local Font Access API
//! (`queryLocalFonts`), which asks the user first. The fonts last until the tab is closed.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;

use doc4me_fonts::{FontDb, MAX_FONT_FILE_BYTES, UserFontError};
use doc4me_ui_egui::i18n;
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::JsFuture;

use crate::local_fonts::{Budget, Outcome, outcome, reading_order};

/// What the next frame says in the status bar.
pub(super) type Messages = Rc<RefCell<Vec<String>>>;

/// Most fonts that couldn't be read named in the log.
const MAX_EXAMPLES: usize = 3;

/// The `load_system_fonts` hook: adds the fonts that the user lets the page read.
pub(super) fn load(ctx: egui::Context, messages: Messages, preferred: BTreeSet<String>) {
    wasm_bindgen_futures::spawn_local(async move {
        let message = match list().await {
            Ok(fonts) => read(&fonts, &preferred).await,
            Err(message) => message.to_string(),
        };
        messages.borrow_mut().push(message);
        ctx.request_repaint();
    });
}

/// The fonts the browser lists, or what to tell the user.
async fn list() -> Result<js_sys::Array, &'static str> {
    let unsupported = || i18n::t("Local font access is not supported by your browser.");
    let denied = |e: JsValue| {
        log::warn!("queryLocalFonts: {e:?}");
        i18n::t("Local font access was denied.")
    };
    let window = web_sys::window().ok_or_else(unsupported)?;
    let query = get(&window, "queryLocalFonts").and_then(|f| f.dyn_into::<js_sys::Function>().ok()).ok_or_else(unsupported)?;
    let promise = query.call0(&window).map_err(denied)?;
    let fonts = JsFuture::from(js_sys::Promise::resolve(&promise)).await.map_err(denied)?;
    Ok(js_sys::Array::from(&fonts))
}

fn get(object: &JsValue, name: &str) -> Option<JsValue> {
    js_sys::Reflect::get(object, &JsValue::from_str(name)).ok()
}

/// The font file behind one listed font, as far as `budget` has room for it.
async fn font_bytes(font: &JsValue, budget: &Budget) -> Result<Vec<u8>, String> {
    let js = |e: JsValue| format!("{e:?}");
    let blob = get(font, "blob").and_then(|f| f.dyn_into::<js_sys::Function>().ok()).ok_or("no blob()")?;
    let promise = blob.call0(font).map_err(js)?;
    let blob = JsFuture::from(js_sys::Promise::resolve(&promise)).await.map_err(js)?.dyn_into::<web_sys::Blob>().map_err(js)?;
    // Before reading it: a face too large on its own, or for what is left.
    let size = blob.size();
    if !(0.0..=MAX_FONT_FILE_BYTES as f64).contains(&size) || !budget.has_room_for(size as usize) {
        return Err(format!("too large ({size} bytes)"));
    }
    let buffer = JsFuture::from(blob.array_buffer()).await.map_err(js)?;
    let bytes = js_sys::Uint8Array::new(&buffer).to_vec();
    if bytes.len() > MAX_FONT_FILE_BYTES { Err("too large".into()) } else { Ok(bytes) }
}

async fn read(fonts: &js_sys::Array, preferred: &BTreeSet<String>) -> String {
    let order = reading_order(fonts.length(), preferred, |i| get(&fonts.get(i), "family").and_then(|family| family.as_string()));
    let mut budget = Budget::default();
    let (mut examined, mut skipped, mut examples) = (0u32, 0usize, Vec::new());
    for i in order {
        if budget.is_spent() {
            log::warn!("local fonts: stopped after {} fonts ({} bytes)", budget.fonts, budget.bytes);
            break;
        }
        examined += 1;
        let font = fonts.get(i);
        let error = match font_bytes(&font, &budget).await {
            Ok(bytes) => {
                let name = get(&font, "postscriptName").and_then(|v| v.as_string()).unwrap_or_else(|| format!("local-font-{i}"));
                let result = FontDb::global().install_font(&format!("{name}.ttf"), &bytes);
                budget.record(bytes.len(), &result);
                match result {
                    Ok(_) | Err(UserFontError::AlreadyAvailable(_)) => continue,
                    Err(e) => e.to_string(),
                }
            }
            Err(e) => e,
        };
        skipped += 1;
        if examples.len() < MAX_EXAMPLES {
            examples.push(format!("font {i}: {error}"));
        }
    }
    if skipped > 0 {
        log::warn!("local fonts: passed over {skipped}, e.g. {}", examples.join("; "));
    }
    match outcome(fonts.length(), examined, budget.fonts, skipped) {
        Outcome::Loaded(count) => i18n::fmt(i18n::t("Loaded {count} system fonts."), &[("count", &count.to_string())]),
        Outcome::NoneLoaded => i18n::t("No system fonts were loaded; some failed or were skipped.").to_string(),
        Outcome::NoneFound => i18n::t("No system fonts were found.").to_string(),
        Outcome::AllAvailable => i18n::t("All system fonts are already available.").to_string(),
    }
}
