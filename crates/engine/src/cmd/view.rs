//! View tab and status bar: views, zoom, show/hide, panes.

use doc4me_doc::{Zoom, ZoomFit};
use doc4me_layout::{NumeralMode, ViewMode};
use serde_json::{Value, json};

use super::sel_result;
use crate::session::{ReadLayout, ReadPageColor};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

fn toggle(s: &mut Session, v: &Value, f: fn(&mut crate::ViewState) -> &mut bool) -> CmdResult {
    let cur = *f(&mut s.view);
    *f(&mut s.view) = p::bool(v, "value").unwrap_or(!cur);
    Ok(json!({"value": *f(&mut s.view)}))
}

/// Show or hide the horizontal (`horizontal`) or the vertical ruler; the rulers show while
/// either is chosen. While the rulers are hidden neither counts as shown, so ticking one shows
/// that one alone.
fn one_ruler(s: &mut Session, v: &Value, horizontal: bool) -> CmdResult {
    if !s.view.ruler {
        s.view.ruler_horizontal = false;
        s.view.ruler_vertical = false;
    }
    let r = if horizontal { toggle(s, v, |x| &mut x.ruler_horizontal) } else { toggle(s, v, |x| &mut x.ruler_vertical) };
    s.view.ruler = s.view.ruler_horizontal || s.view.ruler_vertical;
    r
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("view.marks", "Show/Hide ¶", "Home › Paragraph", |s, v| {
            let r = toggle(s, v, |x| &mut x.marks);
            s.relayout();
            r
        })
        .key("Mod+Shift+8 / Mod+8")
        .pure(),
        CommandSpec::new("view.printLayout", "Print Layout", "View › Views", |s, _| mode(s, ViewMode::Print, false)).key("Mod+Alt+P").pure(),
        CommandSpec::new("view.webLayout", "Web Layout", "View › Views", |s, _| mode(s, ViewMode::Web, false)).pure(),
        CommandSpec::new("view.draft", "Draft", "View › Views", |s, _| mode(s, ViewMode::Draft, false)).key("Mod+Alt+N").pure(),
        // The body as an outline of its headings, with the Outlining tab (`outline.*`).
        CommandSpec::new("view.outline", "Outline", "View › Views", |s, _| mode(s, ViewMode::Outline, false)).key("Mod+Alt+O").pure(),
        CommandSpec::new("view.readMode", "Read Mode", "View › Views", |s, _| mode(s, ViewMode::Print, true)).pure(),
        CommandSpec::new("view.readColumnWidth", "Reading Column Width", "Reading › Layout", read_column_width)
            .params(r#"{"value": "auto" | "narrow" | "medium" | "wide" | "page"}"#)
            .pure(),
        CommandSpec::new("view.readTextSize", "Reading Text Size", "Reading › Layout", read_text_size)
            .params(r#"{"value": percent (75–150)}"#)
            .pure(),
        CommandSpec::new("view.readLineSpacing", "Reading Line Spacing", "Reading › Layout", read_line_spacing)
            .params(r#"{"value": "document" | 1.0 | 1.25 | 1.5 | 2.0}"#)
            .pure(),
        CommandSpec::new("view.readPageColor", "Page Color", "Reading › Layout", read_page_color)
            .params(r#"{"value": "none" | "sepia" | "inverse"}"#)
            .pure(),
        CommandSpec::new("view.readLayout", "Layout", "Reading › Layout", read_layout).params(r#"{"value": "columns" | "onePage"}"#).pure(),
        // Print Layout: hide the white space (margins, headers, footers) between pages. Screen only.
        CommandSpec::new("view.hideWhiteSpace", "Hide White Space", "View › Show", |s, v| toggle(s, v, |x| &mut x.hide_white_space))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.focus", "Focus", "View › Immersive", |s, v| {
            let result = toggle(s, v, |x| &mut x.focus_mode);
            if s.view.focus_mode {
                s.view.full_screen_view = false;
            }
            result
        })
        .params(r#"{"value"?: bool (default: switch it)}"#)
        .pure(),
        CommandSpec::new("view.ruler", "Ruler", "View › Show", |s, v| {
            let r = toggle(s, v, |x| &mut x.ruler);
            if s.view.ruler && !s.view.ruler_horizontal && !s.view.ruler_vertical {
                (s.view.ruler_horizontal, s.view.ruler_vertical) = (true, true);
            }
            r
        })
        .pure(),
        // One ruler on its own. Ticking one shows it; unticking the last hides both.
        CommandSpec::new("view.rulerHorizontal", "Horizontal Ruler", "View › Show", |s, v| one_ruler(s, v, true))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.rulerVertical", "Vertical Ruler", "View › Show", |s, v| one_ruler(s, v, false))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        // The drawing grid over the page (screen only; never printed or exported).
        CommandSpec::new("view.gridlines", "Gridlines", "View › Show", |s, v| toggle(s, v, |x| &mut x.gridlines))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.textBoundaries", "Text Boundaries", "View › Show", |s, v| toggle(s, v, |x| &mut x.text_boundaries))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        // Outlines of table cells (screen only; never printed or exported).
        CommandSpec::new("table.viewGridlines", "View Gridlines", "Table Layout › Table", |s, v| toggle(s, v, |x| &mut x.table_gridlines))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.navigationPane", "Navigation Pane", "View › Show", |s, v| toggle(s, v, |x| &mut x.nav_pane)).pure(),
        CommandSpec::new("view.formatPane", "Formatting Pane", "View › Panes", |s, v| toggle(s, v, |x| &mut x.format_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.tablePane", "Table Pane", "View › Panes", |s, v| toggle(s, v, |x| &mut x.table_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.objectPane", "Object Pane", "View › Panes", |s, v| toggle(s, v, |x| &mut x.object_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.formatShapePane", "Format Shape Pane", "Shape Format › Shape Styles", |s, v| toggle(s, v, |x| &mut x.object_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.zoom", "Zoom", "View › Zoom", zoom)
            .params(r#"{"value": percent (10-500) | "pageWidth" | "onePage" | "multiplePages"}"#)
            .pure(),
        CommandSpec::new("view.zoom100", "100%", "View › Zoom", |s, _| zoom(s, &json!({"value": 100}))).key("Mod+0").pure(),
        CommandSpec::new("view.zoomIn", "Zoom In", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 + 0.1).min(5.0);
            zoom(s, &json!({"value": z * 100.0}))
        })
        .key("Mod+=")
        .pure(),
        CommandSpec::new("view.zoomOut", "Zoom Out", "View › Zoom", |s, _| {
            let z = ((s.view.zoom * 10.0).round() / 10.0 - 0.1).max(0.1);
            zoom(s, &json!({"value": z * 100.0}))
        })
        .key("Mod+-")
        .pure(),
        CommandSpec::new("view.onePage", "One Page", "View › Zoom", |s, _| zoom(s, &json!({"value": "onePage"}))).pure(),
        CommandSpec::new("view.multiplePages", "Multiple Pages", "View › Zoom", |s, _| zoom(s, &json!({"value": "multiplePages"}))).pure(),
        // Multiple Pages like an open book: the cover alone on the right, then facing pairs.
        CommandSpec::new("view.bookPages", "Book Pages", "View › Zoom", |s, _| {
            let out = zoom(s, &json!({"value": "multiplePages"}))?;
            s.view.book_pages = true;
            Ok(out)
        })
        .pure(),
        CommandSpec::new("view.pageWidth", "Page Width", "View › Zoom", |s, _| zoom(s, &json!({"value": "pageWidth"}))).pure(),
        CommandSpec::new("view.darkMode", "Switch Modes", "View › Dark Mode", |s, v| toggle(s, v, |x| &mut x.dark_mode)).pure(),
        CommandSpec::new("view.stylesPane", "Styles Pane", "Home › Styles", |s, v| toggle(s, v, |x| &mut x.styles_pane)).pure(),
        CommandSpec::new("view.stylesPaneDock", "Styles Pane Position", "Home › Styles", |s, v| {
            if let Some(dock) = v.get("dock") {
                match dock.as_str() {
                    Some(d @ ("left" | "right" | "float")) => s.view.styles_pane_dock = Some(d.into()),
                    _ => return Err(CmdError::Params("dock must be left, right or float".into())),
                }
            }
            Ok(json!({"dock": s.view.styles_pane_dock.as_deref().unwrap_or("right")}))
        })
        .params(r#"{"dock"?: "left|right|float"}"#)
        .pure(),
        CommandSpec::new("view.textSmoothing", "Screen Text Smoothing", "View › Display", |s, v| {
            match p::str(v, "value") {
                Some("system") => s.prefs.screen_text_smoothing = None,
                Some(mode @ ("grayscale" | "subpixel")) => s.prefs.screen_text_smoothing = Some(mode.into()),
                _ => return Err(CmdError::Params("text smoothing must be system, grayscale or subpixel".into())),
            }
            Ok(json!({"textSmoothing": s.prefs.screen_text_smoothing.as_deref().unwrap_or("system")}))
        })
        .params(r#"{"value": "system|grayscale|subpixel"}"#)
        .pure(),
        CommandSpec::new("view.paperColor", "Screen Paper Color", "View › Display", |s, v| {
            match p::str(v, "value") {
                Some("document") => s.prefs.screen_paper = None,
                Some(color @ ("green" | "cream" | "gray")) => {
                    s.prefs.screen_paper = Some(color.into());
                    s.view.dark_mode = false;
                }
                _ => return Err(CmdError::Params("paper color must be document, green, cream or gray".into())),
            }
            Ok(json!({"paperColor": s.prefs.screen_paper.as_deref().unwrap_or("document")}))
        })
        .params(r#"{"value": "document|green|cream|gray"}"#)
        .pure(),
        CommandSpec::new("view.commentsPane", "Comments Pane", "Review › Comments", |s, v| toggle(s, v, |x| &mut x.comments_pane)).pure(),
        // Review › Reviewing Pane: every revision and comment in a list; Alt+Shift+C closes it.
        CommandSpec::new("view.reviewingPane", "Reviewing Pane", "Review › Tracking", |s, v| toggle(s, v, |x| &mut x.track_changes_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        CommandSpec::new("view.closeReviewingPane", "Close Reviewing Pane", "Review › Tracking", |s, _| {
            toggle(s, &json!({"value": false}), |x| &mut x.track_changes_pane)
        })
        .key("Alt+Shift+C")
        .pure(),
        CommandSpec::new("view.accessibilityPane", "Accessibility Pane", "Review › Accessibility", |s, v| {
            toggle(s, v, |x| &mut x.accessibility_pane)
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.altTextPane", "Alt Text Pane", "Review › Accessibility", |s, v| toggle(s, v, |x| &mut x.alt_text_pane))
            .params(r#"{"value"?: bool}"#)
            .pure(),
        // View › Window acts on the app's windows: the commands ask the interface.
        // The session can't paint: this asks the app for the theme, which it keeps per user.
        CommandSpec::new("view.interfaceTheme", "Interface Theme", "File › Options", |s, v| {
            let value = match v.get("value") {
                None | Some(Value::Null) => "toggle",
                Some(Value::String(x)) if matches!(x.as_str(), "light" | "dark" | "system") => x.as_str(),
                Some(_) => return Err(CmdError::Params("`value` must be light, dark or system".into())),
            };
            s.push_ui_request(json!({"interfaceTheme": value}));
            Ok(json!({"value": value}))
        })
        .params(r#"{"value"?: "light|dark|system"} (none: light and dark in turn; in the app, reads the theme → {"theme", "dark"})"#)
        .pure(),
        CommandSpec::new("view.newWindow", "New Window", "View › Window", |s, v| {
            let document = other_document(s, v)?;
            window(s, json!({"window": "new", "other": document}))
        })
        .params(r#"{"document"?: n (another open document, which gets a window of its own where the system opens several, else is shown; default a second window on this one)}"#)
        .pure(),
        CommandSpec::new("view.split", "Split", "View › Window", |s, v| window(s, json!({"window": "split", "value": v.get("value")})))
            .key("Mod+Alt+S")
            .params(r#"{"value"?: bool} (omit to toggle)"#)
            .pure(),
        CommandSpec::new("view.arrangeAll", "Arrange All", "View › Window", |s, _| window(s, json!({"window": "arrange"}))).when(needs_windows).pure(),
        // The app window: Ctrl+F10 maximizes it or puts it back, Alt+F5 puts it back (Word).
        CommandSpec::new("view.maximizeWindow", "Maximize", "View › Window", |s, _| window(s, json!({"window": "maximize"}))).key("Mod+F10").when(needs_windows).pure(),
        // The window fills the screen, OS-level full screen. F11 as in browsers and most desktop apps.
        CommandSpec::new("view.fullScreen", "Full Screen", "View › Window", |s, v| toggle(s, v, |x| &mut x.full_screen))
            .params(r#"{"value"?: bool}"#)
            .key(super::mac_or("Mod+Ctrl+F / F11", "F11"))
            .when(full_screen_available)
            .pure(),
        CommandSpec::new("view.fullScreenView", "Full Screen View", "View › Immersive", |s, v| {
            let result = toggle(s, v, |x| &mut x.full_screen_view);
            if s.view.full_screen_view {
                s.view.focus_mode = false;
            }
            result
        })
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("view.restoreWindow", "Restore Down", "View › Window", |s, _| window(s, json!({"window": "restore"})))
            .key(super::non_mac("Alt+F5"))
            .when(needs_windows).pure(),
        CommandSpec::new("view.sideBySide", "View Side by Side", "View › Window", |s, v| {
            let document = other_document(s, v)?;
            window(s, json!({"window": "sideBySide", "value": v.get("value"), "with": v.get("window"), "beside": document}))
        })
        .params(r#"{"value"?: bool (omit to toggle), "document"?: n (the open document to show beside this one; default the one opened before it), "window"?: n (this document's window to compare with; with one document open the default is the next one, and a second opens if there is none)}"#)
        .when(needs_windows).pure(),
        CommandSpec::new("view.syncScroll", "Synchronous Scrolling", "View › Window", |s, v| {
            window(s, json!({"window": "syncScroll", "value": v.get("value")}))
        })
        .params(r#"{"value"?: bool} (omit to toggle; scrolls the windows shown side by side together)"#)
        .when(needs_windows).pure(),
        CommandSpec::new("view.switchWindows", "Switch Windows", "View › Window", |s, v| {
            if let Some(id) = v.get("id").filter(|x| !x.is_null()) {
                s.activate(id.as_u64().ok_or_else(|| CmdError::Params("`id` must be an open document's id".into()))?)?;
            }
            if let Some(n) = v.get("window").filter(|x| !x.is_null()) {
                n.as_u64().ok_or_else(|| CmdError::Params("`window` must be a window's number".into()))?;
                window(s, json!({"window": "switch", "to": v.get("window")}))?;
            }
            Ok(json!({"active": s.document_id(), "documents": documents(s)}))
        })
        .params(r#"{"window"?: n (1 is the first window; New Window opens 2, 3…), "id"?: n (an open document: it is shown, and commands work on it)} → {"active": id, "documents": [{"id", "title", "path", "dirty", "active"}]}, in the order they were opened"#)
        .pure(),
        CommandSpec::new("view.nextWindow", "Next Window", "View › Window", |s, _| window(s, json!({"window": "switch", "to": "next"})))
            .key("Mod+F6")
            .when(needs_windows).pure(),
        CommandSpec::new("view.previousWindow", "Previous Window", "View › Window", |s, _| {
            window(s, json!({"window": "switch", "to": "previous"}))
        })
        .key("Mod+Shift+F6")
        .when(needs_windows).pure(),
        CommandSpec::new("view.collapseRibbon", "Collapse the Ribbon", "View", |s, _| {
            s.push_ui_request(json!({"ui": "collapseRibbon"}));
            sel_result(s)
        })
        .key("Mod+F1")
        .pure(),
        CommandSpec::new("view.state", "View State", "View", |s, _| serde_json::to_value(&s.view).map_err(|e| CmdError::Failed(e.to_string())))
            .pure(),
        // Word › File › Options › Advanced › Numeral: how digits look on screen (display
        // only; the document text keeps the typed codepoints).
        CommandSpec::new("view.numeral", "Numerals", "File › Options › Advanced", |s, v| match v.get("value") {
            None => Ok(json!({"value": s.view.numeral})),
            Some(Value::String(name)) => {
                let Some(mode) = NumeralMode::parse(name) else {
                    return Err(CmdError::Params("numeral mode: arabic|hindi|context|system".into()));
                };
                s.view.numeral = mode;
                s.relayout();
                Ok(json!({"value": s.view.numeral}))
            }
            Some(_) => Err(CmdError::Params("numeral mode: arabic|hindi|context|system".into())),
        })
        .params(r#"{"value"?: "arabic|hindi|context|system"}"#)
        .pure(),
    ]
}

/// Browsers reserve F11 for their own full screen; the web app cannot request it.
fn full_screen_available(_: &Session) -> Option<&'static str> {
    cfg!(target_arch = "wasm32").then_some("Use the browser's full screen (F11)")
}

fn mode(s: &mut Session, m: ViewMode, read: bool) -> CmdResult {
    if read && !s.view.read_mode {
        // Reading controls are session-only, and reset on each entry to the view.
        s.view.read_column_width = None;
        s.view.read_zoom = 1.0;
        s.view.read_line_spacing = None;
        s.view.read_page_color = ReadPageColor::None;
        s.view.read_layout = ReadLayout::Columns;
    }
    s.view.mode = m;
    s.view.read_mode = read;
    s.relayout();
    Ok(json!({"mode": m, "readMode": read}))
}

fn read_column_width(s: &mut Session, v: &Value) -> CmdResult {
    let width = match v.get("value").and_then(Value::as_str) {
        Some("auto") => None,
        Some("narrow") => Some(180.0),
        Some("medium") => Some(240.0),
        Some("wide") => Some(350.0),
        Some("page") => Some(612.0),
        _ => return Err(CmdError::Params("column width must be auto, narrow, medium, wide, or page".into())),
    };
    s.view.read_column_width = width;
    Ok(json!({"width": width}))
}

fn read_page_color(s: &mut Session, v: &Value) -> CmdResult {
    let color = match v.get("value").and_then(Value::as_str) {
        Some("none") => ReadPageColor::None,
        Some("sepia") => ReadPageColor::Sepia,
        Some("inverse") => ReadPageColor::Inverse,
        _ => return Err(CmdError::Params("page color must be none, sepia, or inverse".into())),
    };
    s.view.read_page_color = color;
    Ok(json!({"pageColor": color}))
}

fn read_layout(s: &mut Session, v: &Value) -> CmdResult {
    let layout = match v.get("value").and_then(Value::as_str) {
        Some("columns") => ReadLayout::Columns,
        Some("onePage") => ReadLayout::OnePage,
        _ => return Err(CmdError::Params("reading layout must be columns or onePage".into())),
    };
    s.view.read_layout = layout;
    Ok(json!({"layout": layout}))
}

fn read_text_size(s: &mut Session, v: &Value) -> CmdResult {
    let Some(pct) = v.get("value").and_then(Value::as_f64) else {
        return Err(CmdError::Params("reading text size must be a percentage".into()));
    };
    if !pct.is_finite() || !(75.0..=150.0).contains(&pct) {
        return Err(CmdError::Params("reading text size must be 75–150%".into()));
    }
    s.view.read_zoom = pct as f32 / 100.0;
    Ok(json!({"percent": pct}))
}

fn read_line_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let value = v.get("value");
    let spacing = match value {
        Some(Value::String(s)) if s == "document" => None,
        Some(Value::Number(n)) if matches!(n.as_f64(), Some(1.0 | 1.25 | 1.5 | 2.0)) => n.as_f64().map(|n| n as f32),
        _ => return Err(CmdError::Params("reading line spacing must be document, 1, 1.25, 1.5, or 2".into())),
    };
    s.view.read_line_spacing = spacing;
    Ok(json!({"spacing": spacing}))
}

/// The zoom a document is saved with: the fit mode, else the percentage; `None` at 100%.
pub(crate) fn saved_zoom(v: &crate::ViewState) -> Option<Zoom> {
    let fit = match v.fit.as_str() {
        "onePage" => Some(ZoomFit::OnePage),
        "pageWidth" => Some(ZoomFit::PageWidth),
        "textWidth" => Some(ZoomFit::TextWidth),
        _ => None,
    };
    let percent = if v.zoom.is_finite() { (v.zoom * 100.0).round().clamp(10.0, 500.0) as u32 } else { 100 };
    Some(Zoom { percent, fit }).filter(|z| z.percent != 100 || z.fit.is_some())
}

/// Show an opened document at the zoom it was saved with.
pub(crate) fn restore_zoom(s: &mut Session, z: Zoom) {
    let fit = match z.fit {
        Some(ZoomFit::OnePage) => "onePage",
        Some(ZoomFit::PageWidth) => "pageWidth",
        Some(ZoomFit::TextWidth) => "textWidth",
        None => "",
    };
    s.view.zoom = z.percent.clamp(10, 500) as f32 / 100.0;
    s.view.fit = fit.into();
    s.view.multi_page = false;
    s.view.book_pages = false;
    s.view.single_column = fit == "onePage" || fit == "pageWidth";
}

fn zoom(s: &mut Session, v: &Value) -> CmdResult {
    match v.get("value") {
        Some(Value::String(f)) if ["pageWidth", "onePage", "multiplePages", "textWidth"].contains(&f.as_str()) => {
            s.view.fit = f.clone();
            s.view.multi_page = f == "multiplePages";
            s.view.book_pages = false;
            s.view.single_column = f == "onePage" || f == "pageWidth";
        }
        Some(x) => {
            let pct = x.as_f64().ok_or_else(|| CmdError::Params("zoom percent or fit mode".into()))? as f32;
            if !(10.0..=500.0).contains(&pct) {
                return Err(CmdError::Params("zoom must be 10–500%".into()));
            }
            s.view.zoom = pct / 100.0;
            s.view.fit.clear();
            s.view.multi_page = false;
            s.view.book_pages = false;
        }
        None => {
            s.push_ui_request(json!({"open": "zoom"}));
        }
    }
    Ok(json!({"zoom": s.view.zoom, "fit": s.view.fit}))
}

/// A View › Window request for the interface; headless, nothing to show.
fn needs_windows(s: &Session) -> Option<&'static str> {
    (!s.has_windows).then_some("only the app has windows to arrange")
}

fn window(s: &mut Session, req: Value) -> CmdResult {
    s.push_ui_request(req);
    sel_result(s)
}

/// `document`: the id of an open document other than the active one.
fn other_document(s: &Session, v: &Value) -> Result<Option<u64>, CmdError> {
    let Some(d) = v.get("document").filter(|x| !x.is_null()) else { return Ok(None) };
    let other = d.as_u64().filter(|d| s.is_open(*d) && *d != s.document_id());
    other.map(Some).ok_or_else(|| CmdError::Params("`document` must be another open document's id (view.switchWindows lists them)".into()))
}

/// The open documents as `view.switchWindows` and `file.closeDocument` list them.
pub(crate) fn documents(s: &Session) -> Value {
    s.documents().iter().map(crate::DocInfo::json).collect()
}
