//! Window commands shared by the Options page, the status bar, the context menu and agents:
//! scrolling speed, what the status bar counts, start-up, the Linux display server, embedded
//! files, Save as Template, Focus's ribbon, task panes, cancelling a print job and quitting.

use std::sync::mpsc::{Receiver, TryRecvError};

use doc4me_engine::cmd::objects::selected_embedded_file;
use egui::{Stroke, Ui, vec2};
use serde_json::{Value, json};

use crate::scroll::ScrollSpeed;
use crate::theme::{Tokens, medium};
use crate::{WordApp, dialogs, panes};

/// See [`crate::Services::open_with`].
pub type OpenWith = Box<dyn Fn(String, Vec<u8>) -> Receiver<Result<(), String>>>;

/// What the status bar's live count shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum StatusCount {
    #[default]
    Words,
    Characters,
    CharactersNoSpaces,
}

impl StatusCount {
    pub const ALL: [Self; 3] = [Self::Words, Self::Characters, Self::CharactersNoSpaces];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Words => "words",
            Self::Characters => "characters",
            Self::CharactersNoSpaces => "charactersNoSpaces",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code() == code)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Words => "Words",
            Self::Characters => "Characters (with spaces)",
            Self::CharactersNoSpaces => "Characters (no spaces)",
        }
    }

    /// The status bar's text for the whole document.
    pub(crate) const fn total(self) -> &'static str {
        match self {
            Self::Words => "{words} words",
            _ => "{words} characters",
        }
    }

    /// The status bar's text for a selection.
    pub(crate) const fn selected(self) -> &'static str {
        match self {
            Self::Words => "{selected} of {words} words",
            _ => "{selected} of {words} characters",
        }
    }

    pub(crate) fn count(self, text: &str) -> usize {
        match self {
            Self::Words => doc4me_doc::count_words(text),
            Self::Characters => text.chars().filter(|c| !c.is_control() && *c != '\u{fffc}').count(),
            Self::CharactersNoSpaces => text.chars().filter(|c| !c.is_control() && !c.is_whitespace() && *c != '\u{fffc}').count(),
        }
    }
}

impl From<String> for StatusCount {
    fn from(code: String) -> Self {
        Self::from_code(&code).unwrap_or_default()
    }
}

impl From<StatusCount> for &'static str {
    fn from(c: StatusCount) -> Self {
        c.code()
    }
}

/// Which display server the desktop app uses on Linux, read when it starts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(from = "String", into = "&'static str")]
pub enum DisplayServer {
    /// X11 (through XWayland) when there is one, so files can be dropped on the window.
    #[default]
    Auto,
    Wayland,
    X11,
}

impl DisplayServer {
    pub const ALL: [Self; 3] = [Self::Auto, Self::Wayland, Self::X11];

    pub const fn code(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Wayland => "wayland",
            Self::X11 => "x11",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|d| d.code() == code)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::Wayland => "Wayland",
            Self::X11 => "X11",
        }
    }
}

impl From<String> for DisplayServer {
    fn from(code: String) -> Self {
        Self::from_code(&code).unwrap_or_default()
    }
}

impl From<DisplayServer> for &'static str {
    fn from(d: DisplayServer) -> Self {
        d.code()
    }
}

/// Reads or sets a choice: no `value` reads it, an unknown one is refused and changes nothing.
fn pick<T: Copy>(p: &Value, slot: &mut T, from: impl Fn(&str) -> Option<T>, choices: &str) -> Result<T, String> {
    if let Some(v) = p.get("value").filter(|v| !v.is_null()) {
        *slot = v.as_str().and_then(from).ok_or_else(|| format!("`value` must be {choices}"))?;
    }
    Ok(*slot)
}

/// The window commands of this module; `None` for any other id.
pub(crate) fn run(app: &mut WordApp, id: &str, p: &Value) -> Option<Result<Value, String>> {
    Some(match id {
        "ui.statusCount" => pick(p, &mut app.ui.status_count, StatusCount::from_code, "words, characters or charactersNoSpaces")
            .map(|c| json!({"statusCount": c.code()})),
        "ui.scrollSpeed" => pick(p, &mut app.ui.scroll_speed, ScrollSpeed::from_code, "slow, normal or fast")
            .map(|s| json!({"scrollSpeed": s.code(), "factor": s.factor()})),
        "ui.touchpadScrollSpeed" => pick(p, &mut app.ui.touchpad_scroll_speed, ScrollSpeed::from_code, "slow, normal or fast")
            .map(|s| json!({"touchpadScrollSpeed": s.code(), "factor": s.factor()})),
        "ui.displayServer" => {
            pick(p, &mut app.ui.display_server, DisplayServer::from_code, "auto, wayland or x11").map(|d| json!({"displayServer": d.code()}))
        }
        "ui.startScreen" => match p.get("value") {
            None => Ok(()),
            Some(Value::Bool(on)) => {
                app.ui.start_screen = *on;
                Ok(())
            }
            Some(_) => Err("`value` must be true or false".to_string()),
        }
        .map(|()| json!({"startScreen": app.ui.start_screen})),
        "ui.oneWindowPerFile" => match p.get("value") {
            None => Ok(()),
            Some(Value::Bool(on)) => {
                app.ui.one_window_per_file = *on;
                Ok(())
            }
            Some(_) => Err("`value` must be true or false".to_string()),
        }
        .map(|()| json!({"oneWindowPerFile": app.ui.one_window_per_file})),
        "ui.commentMarkers" => match p.get("value") {
            None => Ok(()),
            Some(Value::Bool(on)) => {
                app.ui.comment_markers = *on;
                Ok(())
            }
            Some(_) => Err("`value` must be true or false".to_string()),
        }
        .map(|()| json!({"commentMarkers": app.ui.comment_markers})),
        // Citations come from Zotero; choosing it changes nothing in the document.
        "ui.citations.provider" => match p.get("value").and_then(Value::as_str) {
            None | Some("zotero") if p.get("value").is_none_or(Value::is_string) => Ok(json!({"provider": "zotero", "providers": ["zotero"]})),
            _ => Err("`value` must be \"zotero\", the only citation provider".into()),
        },
        // Doc4Me has no Discord server; WordCraft's belongs to another product.
        "ui.discord" => Err("Doc4Me has no Discord community".into()),
        "ui.focusRibbon" => {
            let focus = focus(app);
            match p.get("value") {
                None => app.ribbon_dropped = focus && !app.ribbon_dropped,
                Some(Value::Bool(on)) => app.ribbon_dropped = focus && *on,
                Some(_) => return Some(Err("`value` must be true or false".into())),
            }
            Ok(json!({"focusRibbon": app.ribbon_dropped}))
        }
        "ui.paneDock" => panes::dock_command(app, p),
        "ui.printCancel" => match app.printing.cancel() {
            Ok(cancelled) => {
                app.status(if cancelled {
                    tl!("Printing cancelled. Nothing was sent to the printer.")
                } else {
                    tl!("The printer already has this job. Cancel it in the system's print queue.")
                });
                Ok(json!({"cancelled": cancelled}))
            }
            Err(e) => Err(e.into()),
        },
        "ui.quit" => match crate::control::quit_refused(app, p) {
            Some(why) => Err(why.into()),
            None if app.printing.busy() => Err("a print job is being submitted; wait for it or cancel it with ui.printCancel".into()),
            None => {
                app.quit_requested = true;
                Ok(json!({"quit": true}))
            }
        },
        "ui.saveAsTemplate" => app.save_as_template_dialog(),
        "ui.embeddedFile" => embedded_file(app, p),
        "ui.openEmbeddedWith" => {
            let file = selected_embedded_file(&app.session).map_err(str::to_string);
            file.and_then(|file| open_embedded_with(app, file))
        }
        _ => return None,
    })
}

/// What the control channel and MCP list for these commands.
pub(crate) fn commands(app: &WordApp) -> Vec<Value> {
    let embedded = selected_embedded_file(&app.session).is_ok();
    let speed = r#"{"value"?: "slow|normal|fast"} (no value reads it)"#;
    [
        ("ui.statusCount", "Status Bar Count", "File › Options › Advanced", r#"{"value"?: "words|characters|charactersNoSpaces"}"#, true),
        ("ui.scrollSpeed", "Mouse Wheel Speed", "File › Options › Advanced", speed, true),
        ("ui.touchpadScrollSpeed", "Touchpad Speed", "File › Options › Advanced", speed, true),
        ("ui.displayServer", "Linux Display Server", "File › Options › Advanced", r#"{"value"?: "auto|wayland|x11"} (used from the next start)"#, true),
        ("ui.startScreen", "Start with File › Home", "File › Options › General", r#"{"value"?: bool}"#, true),
        ("ui.oneWindowPerFile", "Open each file in one window only", "File › Options › General", r#"{"value"?: bool} (a file another running copy has open is shown there; off by default)"#, true),
        ("ui.commentMarkers", "Show comments as markers when the page and the comments don't fit side by side", "File › Options › Display", r#"{"value"?: bool} (off by default: the balloons keep their place beside the page)"#, true),
        ("ui.citations.provider", "Citation Provider", "Citations", r#"{"value"?: "zotero"}"#, true),
        ("ui.focusRibbon", "Show the Ribbon in Focus", "View › Immersive", r#"{"value"?: bool}"#, app.session.view.focus_mode),
        (
            "ui.paneDock",
            "Move a Task Pane",
            "View › Show",
            r#"{"pane": key, "dock"?: "left|right|float", "before"?: another pane's key | null (last)} → {"pane", "dock"}"#,
            true,
        ),
        ("ui.selectionPane", "Selection Pane", "Layout › Arrange", r#"{"value"?: bool} (without it, opens or closes the pane)"#, true),
        ("ui.quit", "Quit", "File", r#"{"force"?: bool (discard unsaved changes)}"#, true),
        ("ui.saveAsTemplate", "Save as Word Template", "File › Save As", "opens the Save dialog in the personal templates folder", true),
        (
            "ui.embeddedFile",
            "Embedded File",
            "Object › Context Menu",
            r#"{"answer"?: "openWith|saveAs|cancel"} — asks what to do with the selected object's file, or answers"#,
            embedded,
        ),
        ("ui.openEmbeddedWith", "Open Embedded File With", "Object › Context Menu", "", embedded),
    ]
    .into_iter()
    .map(|(id, label, location, params, enabled)| json!({"id": id, "label": label, "location": location, "shortcut": null, "params": params, "enabled": enabled}))
    .collect()
}

/// Why the selected object's file can't be opened with another app; `None` when it can.
fn open_with_refusal(app: &WordApp, name: &str, bytes: &[u8]) -> Option<String> {
    if app.services.open_with.is_none() {
        return Some(tl!("Embedded files can't be opened on this system yet. Save a copy instead.").to_string());
    }
    if !doc4me_engine::cmd::embedded::openable(name, bytes) {
        return Some(tl!("This kind of file can only be saved, not opened from the document.").to_string());
    }
    // The copy is a write like any other: an agent may only write inside its folders.
    doc4me_engine::file_access::check_write(&std::env::temp_dir().to_string_lossy()).err()
}

fn embedded_file(app: &mut WordApp, p: &Value) -> Result<Value, String> {
    let Some(answer) = p.get("answer").filter(|a| !a.is_null()) else {
        let file = selected_embedded_file(&app.session)?;
        if app.dialog.is_some() {
            return Err("another dialog is open".into());
        }
        let open_with = open_with_refusal(app, &file.name, &file.bytes).is_none();
        app.dialog = Some(dialogs::Dialog::EmbeddedFile { name: file.name.clone(), part: file.part, open_with });
        return Ok(json!({"pending": "embeddedFile", "name": file.name, "openWith": open_with}));
    };
    let Some(dialogs::Dialog::EmbeddedFile { part, .. }) = &app.dialog else {
        return Err("no embedded file question is open".into());
    };
    // The object the question was about, which may not be the one selected now.
    let file = doc4me_engine::cmd::objects::embedded_part(&app.session, part);
    let gone = || "the object the question was about is no longer in the document".to_string();
    match answer.as_str() {
        Some("cancel") => app.dialog = None,
        // Refused here, the question stays open for the other answers.
        Some("openWith") => {
            open_embedded_with(app, file.ok_or_else(gone)?)?;
            app.dialog = None;
        }
        Some("saveAs") => {
            app.dialog = None;
            app.save_embedded_file(file.ok_or_else(gone)?)?;
        }
        _ => return Err("`answer` must be openWith, saveAs or cancel".into()),
    }
    Ok(json!({"answered": answer}))
}

fn open_embedded_with(app: &mut WordApp, file: doc4me_engine::cmd::objects::EmbeddedFile) -> Result<Value, String> {
    if let Some(why) = open_with_refusal(app, &file.name, &file.bytes) {
        app.status(why.clone());
        return Err(why);
    }
    let Some(open) = &app.services.open_with else { return Err("no app chooser here".into()) };
    let answer = open(file.name.clone(), file.bytes.to_vec());
    app.open_with.push(answer);
    app.status(tl!("Choose an app to open the file with."));
    Ok(json!({"choosing": true, "name": file.name}))
}

/// Every frame: say when an app chooser couldn't be shown.
pub(crate) fn poll(app: &mut WordApp) {
    let mut failed = Vec::new();
    app.open_with.retain(|rx| match rx.try_recv() {
        Err(TryRecvError::Empty) => true,
        Ok(Ok(())) | Err(TryRecvError::Disconnected) => false,
        Ok(Err(e)) => {
            failed.push(e);
            false
        }
    });
    if !failed.is_empty() {
        app.status(crate::i18n::fmt(tl!("Couldn't show the app chooser: {error}"), &[("error", &failed.join("; "))]));
    }
}

/// Focus (View › Immersive), not the Immersive Reader, which has a toolbar of its own.
fn focus(app: &WordApp) -> bool {
    app.session.view.focus_mode && !app.session.view.read_mode
}

/// Focus hides the ribbon until it is asked for: with the "⋯" strip, `ui.focusRibbon`, or the
/// keyboard (KeyTips need the tabs).
pub(crate) fn ribbon_hidden(app: &mut WordApp) -> bool {
    if !focus(app) {
        app.ribbon_dropped = false;
        return false;
    }
    !app.ribbon_dropped && app.ui.keytips == crate::keytips::Phase::Off
}

/// The strip in the hidden ribbon's place: click it to bring the ribbon back for now.
pub(crate) fn focus_strip(app: &mut WordApp, ui: &mut Ui) {
    let t = Tokens::get(ui.ctx());
    egui::Panel::top("focus_strip")
        .exact_size(20.0)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.fill(t.panel).stroke(Stroke::new(1.0, t.border)))
        .show(
            ui,
            crate::rtl::inside(|ui| {
                ui.centered_and_justified(|ui| {
                    let button = egui::Button::new(egui::RichText::new(tl!("Show Ribbon")).font(medium(11.0)).color(t.text_dim))
                        .frame(false)
                        .min_size(vec2(120.0, 18.0));
                    if ui.add(button).clicked() {
                        app.ribbon_dropped = true;
                    }
                });
                // Focus hides the button that turned it on: a way out for the mouse, over the strip's end.
                let end =
                    crate::rtl::flip(ui.max_rect(), egui::Rect::from_center_size(ui.max_rect().right_center() - vec2(44.0, 0.0), vec2(72.0, 18.0)));
                let exit = egui::Button::new(egui::RichText::new(tl!("Exit")).font(medium(11.0)).color(t.text_dim)).frame(false);
                if ui.put(end, exit).on_hover_text(format!("{} (Esc)", tl!("Exit"))).clicked() {
                    let _ = app.run("view.focus", json!({"value": false}));
                }
            }),
        );
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use doc4me_doc::{Document, InlineObject};
    use doc4me_engine::Session;

    use super::*;
    use crate::{Services, UiState};

    fn app(text: &str) -> WordApp {
        WordApp::new(Session::new(Document::from_text(text)), Services::default())
    }

    /// A file another running copy has open isn't opened here: Open stays on this document.
    #[test]
    fn open_shows_the_other_window_that_has_the_file() {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("mine")), Default::default());
        assert_eq!(a.run("ui.oneWindowPerFile", json!({})).unwrap(), json!({"oneWindowPerFile": false}), "off by default");
        assert!(a.run("ui.oneWindowPerFile", json!({"value": 1})).is_err());
        a.run("ui.oneWindowPerFile", json!({"value": true})).unwrap();
        assert!(a.ui.one_window_per_file);
        a.services.show_open_file = Some(Box::new(|p: &str| p == "/elsewhere/report.docx"));
        a.ui.backstage = true;
        let r = a.run("file.open", json!({"path": "/elsewhere/report.docx"})).unwrap();
        assert_eq!(r, json!({"alreadyOpen": true, "path": "/elsewhere/report.docx"}));
        assert!(!a.ui.backstage);
        assert_eq!(a.session.documents().len(), 1);
        // Any other file opens as usual (this one doesn't exist).
        assert!(a.run("file.open", json!({"path": "/elsewhere/other.docx"})).is_err() || a.session.documents().len() == 1);
    }

    #[test]
    fn choices_read_set_refuse_and_are_saved() {
        let mut a = app("one two");
        for (id, key, good) in [
            ("ui.statusCount", "statusCount", "charactersNoSpaces"),
            ("ui.scrollSpeed", "scrollSpeed", "fast"),
            ("ui.touchpadScrollSpeed", "touchpadScrollSpeed", "slow"),
            ("ui.displayServer", "displayServer", "wayland"),
        ] {
            assert_ne!(a.run(id, json!({})).unwrap()[key], good);
            assert_eq!(a.run(id, json!({"value": good})).unwrap()[key], good);
            for bad in [json!("nope"), json!(3), json!([])] {
                assert!(a.run(id, json!({"value": bad})).is_err(), "{id}");
            }
            assert_eq!(a.run(id, json!({})).unwrap()[key], good, "{id}: a refused value changes nothing");
        }
        a.run("ui.startScreen", json!({"value": true})).unwrap();
        assert!(a.run("ui.startScreen", json!({"value": 1})).is_err());
        a.run("ui.paneDock", json!({"pane": "navigation", "dock": "right"})).unwrap();
        let saved = serde_json::to_vec(&a.prefs()).unwrap();
        let ui = UiState::from_json(&saved).unwrap();
        assert_eq!(
            (ui.status_count, ui.scroll_speed, ui.touchpad_scroll_speed),
            (StatusCount::CharactersNoSpaces, ScrollSpeed::Fast, ScrollSpeed::Slow)
        );
        assert_eq!((ui.display_server, ui.start_screen), (DisplayServer::Wayland, true));
        assert_eq!(ui.pane_docks.get("navigation").map(String::as_str), Some("right"));
        // Values from another version read as the defaults and don't lose the rest.
        let ui = UiState::from_json(br#"{"scrollSpeed": "warp", "statusCount": "vowels", "displayServer": "mir", "startScreen": true}"#).unwrap();
        assert!(
            ui.scroll_speed == ScrollSpeed::Normal
                && ui.status_count == StatusCount::Words
                && ui.display_server == DisplayServer::Auto
                && ui.start_screen
        );
    }

    #[test]
    fn status_count_follows_the_setting() {
        let mut a = app("ab cd\nกข");
        assert_eq!(a.cached_status_count(), a.cached_word_count());
        a.run("ui.statusCount", json!({"value": "charactersNoSpaces"})).unwrap();
        assert_eq!(a.cached_status_count(), 6);
        a.run("ui.statusCount", json!({"value": "characters"})).unwrap();
        assert_eq!(a.cached_status_count(), 7);
        a.run("text.insert", json!({"text": "x"})).unwrap();
        assert_eq!(a.cached_status_count(), 8);
        assert_eq!((StatusCount::Characters.count("a b\u{fffc}"), StatusCount::CharactersNoSpaces.count("a b\u{fffc}")), (3, 2));
    }

    #[test]
    fn quitting_never_loses_work() {
        let mut a = app("x");
        a.run("text.insert", json!({"text": "y"})).unwrap();
        assert!(a.run("ui.quit", json!({})).is_err() && !a.quit_requested);
        a.run("ui.quit", json!({"force": true})).unwrap();
        assert!(a.quit_requested);
        assert!(app("x").run("ui.quit", json!({})).is_ok());
    }

    #[test]
    fn providers_and_communities() {
        let mut a = app("x");
        assert_eq!(a.run("ui.citations.provider", json!({"value": "zotero"})).unwrap()["provider"], "zotero");
        assert!(a.run("ui.citations.provider", json!({"value": "other"})).is_err());
        assert!(a.run("ui.citations.provider", json!({"value": 5})).is_err());
        assert!(a.run("ui.discord", json!({})).is_err() && a.canvas.open_url.is_none());
        assert!(!a.session.dirty);
    }

    #[test]
    fn focus_hides_the_ribbon_until_asked() {
        let mut a = app("x");
        assert!(!ribbon_hidden(&mut a));
        assert_eq!(a.run("ui.focusRibbon", json!({"value": true})).unwrap()["focusRibbon"], false, "nothing to drop outside Focus");
        a.run("view.focus", json!({"value": true})).unwrap();
        assert!(ribbon_hidden(&mut a));
        a.run("ui.focusRibbon", json!({})).unwrap();
        assert!(!ribbon_hidden(&mut a));
        assert!(a.run("ui.focusRibbon", json!({"value": "x"})).is_err());
        a.run("ui.focusRibbon", json!({"value": false})).unwrap();
        assert!(ribbon_hidden(&mut a));
        a.ui.keytips = crate::keytips::Phase::Tabs;
        assert!(!ribbon_hidden(&mut a), "KeyTips need the tabs");
        a.ui.keytips = crate::keytips::Phase::Off;
        a.run("view.focus", json!({"value": false})).unwrap();
        assert!(!ribbon_hidden(&mut a) && !a.ribbon_dropped);
        // The Immersive Reader keeps its own toolbar.
        a.run("view.immersive", json!({})).unwrap();
        assert!(!ribbon_hidden(&mut a));
    }

    #[test]
    fn panes_move_and_keep_their_order() {
        let mut a = app("x");
        assert_eq!(a.run("ui.paneDock", json!({"pane": "navigation"})).unwrap()["dock"], "left");
        assert_eq!(a.run("ui.paneDock", json!({"pane": "comments"})).unwrap()["dock"], "right");
        a.run("ui.paneDock", json!({"pane": "styles", "dock": "float"})).unwrap();
        assert_eq!(a.session.view.styles_pane_dock.as_deref(), Some("float"));
        for bad in [
            json!({}),
            json!({"pane": "x"}),
            json!({"pane": "styles", "dock": "top"}),
            json!({"pane": "styles", "before": "styles"}),
            json!({"pane": "styles", "before": 1}),
        ] {
            assert!(a.run("ui.paneDock", bad.clone()).is_err(), "{bad}");
        }
        a.run("ui.paneDock", json!({"pane": "comments", "before": "navigation"})).unwrap();
        let at = |a: &WordApp, k: &str| a.ui.pane_order.iter().position(|x| x == k).unwrap();
        assert_eq!(at(&a, "comments") + 1, at(&a, "navigation"));
        a.run("ui.paneDock", json!({"pane": "comments", "before": null})).unwrap();
        assert_eq!(a.ui.pane_order.last().map(String::as_str), Some("comments"));
        // Every pane draws in every place, junk saved places included.
        for dock in ["left", "right", "float"] {
            let mut a = app("Heading\ntext");
            for (id, v) in [("view.navigationPane", true), ("view.commentsPane", true), ("view.stylesPane", true), ("view.formatPane", true)] {
                a.run(id, json!({"value": v})).unwrap();
            }
            for pane in ["navigation", "comments", "styles", "formatting"] {
                a.run("ui.paneDock", json!({"pane": pane, "dock": dock})).unwrap();
            }
            a.ui.pane_order = vec!["ghost".into(), "styles".into(), "styles".into()];
            a.ui.pane_docks.insert("clipboard".into(), "ceiling".into());
            let mut h = egui_kittest::Harness::builder().with_size(vec2(1600.0, 900.0)).build_ui_state(
                |ui, app: &mut WordApp| {
                    let ctx = ui.ctx().clone();
                    app.logic(&ctx);
                    app.ui(ui);
                },
                a,
            );
            h.run_steps(4);
            assert!(h.state().session.view.nav_pane);
        }
    }

    /// A floating pane comes back where it was left after Doc4Me starts again, inside the window
    /// even if that is smaller now; places that make no sense are ignored.
    #[test]
    fn a_floating_pane_comes_back_where_it_was_left() {
        use crate::window_rig::BuildApp as _;
        let open = |ui: crate::UiState, size: egui::Vec2| {
            let mut a = app("Heading\ntext");
            a.ui = ui;
            a.run("view.navigationPane", json!({"value": true})).unwrap();
            a.run("ui.paneDock", json!({"pane": "navigation", "dock": "float"})).unwrap();
            let mut h = crate::window_rig::builder().with_size(size).build_app(a);
            h.run_steps(5);
            h
        };
        let place = |h: &egui_kittest::Harness<'static, WordApp>| h.state().ui.pane_rects["navigation"];
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1.5);
        let big = vec2(1440.0, 900.0);
        let first = open(crate::UiState::default(), big);
        let usual = place(&first);

        let mut ui = first.state().ui.clone();
        ui.pane_rects.insert("navigation".into(), [700.0, 300.0, 340.0, 480.0]);
        let ui = crate::UiState::from_json(&serde_json::to_vec(&ui).unwrap()).unwrap();
        let again = open(ui.clone(), big);
        assert!(near(place(&again), [700.0, 300.0, 340.0, 480.0]), "{:?}", place(&again));
        let twice = open(again.state().ui.clone(), big);
        assert_eq!(place(&twice), place(&again), "it doesn't creep from start to start");

        let [x, y, w, h] = place(&open(ui, vec2(900.0, 600.0)));
        assert!(x >= 0.0 && y >= 0.0 && x + w <= 901.0 && y + h <= 601.0, "{x} {y} {w} {h}");

        for bad in [[f32::NAN, 0.0, 300.0, 400.0], [10.0, 10.0, -5.0, 400.0]] {
            let mut ui = crate::UiState::default();
            ui.pane_rects.insert("navigation".into(), bad);
            assert!(near(place(&open(ui, big)), usual), "{bad:?}");
        }
    }

    fn with_embedded(part: &str, bytes: &[u8]) -> WordApp {
        let mut a = app("");
        let png = {
            let mut out = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(2, 2).write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png)})).unwrap();
        let path = a.session.doc.para_paths(doc4me_doc::StoryRef::Body)[0].clone();
        let para = a.session.doc.para_mut(doc4me_doc::StoryRef::Body, &path).unwrap();
        for o in &mut para.objects {
            if let InlineObject::Image { ole, .. } = o {
                *ole = Some(Arc::new(doc4me_doc::graphic::Embedded {
                    refs: vec![doc4me_doc::graphic::EmbeddedRef {
                        id: "rId1".into(),
                        kind: "http://x/relationships/package".into(),
                        target: part.into(),
                        external: false,
                    }],
                    ..Default::default()
                }));
            }
        }
        para.touch();
        a.session.doc.passthrough.insert(part.into(), Arc::new(bytes.to_vec()));
        a.run("select.range", json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 3}})).unwrap();
        a
    }

    #[test]
    fn embedded_files_open_only_with_the_users_app() {
        let mut none = app("x");
        assert!(none.run("ui.embeddedFile", json!({})).is_err() && none.run("ui.openEmbeddedWith", json!({})).is_err());

        let mut a = with_embedded("word/embeddings/data.csv", b"1,2");
        assert!(a.run("ui.openEmbeddedWith", json!({})).is_err(), "no chooser on this host");
        let seen: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let log = seen.clone();
        a.services.open_with = Some(Box::new(move |name, _| {
            log.borrow_mut().push(name);
            let (tx, rx) = std::sync::mpsc::channel();
            tx.send(Err("no portal".into())).unwrap();
            rx
        }));
        assert_eq!(a.run("ui.embeddedFile", json!({})).unwrap()["openWith"], true);
        assert!(a.run("ui.embeddedFile", json!({"answer": "burn"})).is_err());
        a.run("ui.embeddedFile", json!({"answer": "openWith"})).unwrap();
        assert_eq!(*seen.borrow(), ["data.csv"]);
        assert!(a.dialog.is_none());
        poll(&mut a);
        assert!(a.open_with.is_empty());
        assert!(a.run("ui.embeddedFile", json!({"answer": "cancel"})).is_err(), "nothing is asked any more");

        // A program is never handed on.
        let mut a = with_embedded("word/embeddings/run.exe", b"MZ");
        a.services.open_with = Some(Box::new(|_, _| std::sync::mpsc::channel().1));
        assert_eq!(a.run("ui.embeddedFile", json!({})).unwrap()["openWith"], false);
        assert!(a.run("ui.embeddedFile", json!({"answer": "openWith"})).is_err());
        assert!(a.dialog.is_some(), "the question stays for Save As");
        a.run("ui.embeddedFile", json!({"answer": "cancel"})).unwrap();
    }

    #[test]
    fn embedded_files_and_templates_ask_where_to_save() {
        use crate::file_dialogs::{FileDialogAnswer, FileDialogRequest};
        let dir = std::env::temp_dir().join(format!("doc4me-ui-embedded-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut a = with_embedded("word/embeddings/data.csv", b"1,2");
        let target = dir.clone();
        a.services.file_dialog = Some(Box::new(move |req| {
            let (tx, rx) = std::sync::mpsc::channel();
            let FileDialogRequest::Save { name, .. } = req else { panic!("a Save dialog") };
            let answer: FileDialogAnswer = Ok(vec![target.join(name).to_string_lossy().into_owned()]);
            tx.send(answer).unwrap();
            rx
        }));
        assert_eq!(a.run("object.saveEmbedded", json!({})).unwrap()["saved"], false);
        for _ in 0..3 {
            a.poll_file_dialog();
        }
        assert_eq!(std::fs::read(dir.join("data.csv")).unwrap(), b"1,2");
        a.run("ui.saveAsTemplate", json!({})).unwrap();
        for _ in 0..3 {
            a.poll_file_dialog();
        }
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|f| f.path().extension().is_some_and(|e| e == "dotx")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_print_job_is_cancelled_or_sent_but_never_both() {
        use crate::printing::Handover;
        let h = Handover::default();
        assert!(h.cancel() && !h.send() && !h.cancel());
        let h = Handover::default();
        assert!(h.send() && !h.cancel());

        let mut a = app("x");
        assert!(a.run("ui.printCancel", json!({})).is_err(), "nothing is printing");
        let (tx, rx) = std::sync::mpsc::channel::<Result<String, String>>();
        a.printing.begin(rx).unwrap();
        assert_eq!(a.run("ui.printCancel", json!({})).unwrap()["cancelled"], true);
        assert!(!a.printing.busy() && tx.send(Ok("late".into())).is_err());
        // The text is as it was.
        assert!(!a.session.dirty);
    }

    #[test]
    fn print_settings_carry_sheets_and_paper() {
        let mut a = app("x");
        a.run("ui.printPage", json!({"pagesPerSheet": 4, "paper": "A5"})).unwrap();
        let p = a.ui.print.params();
        assert_eq!((p["pagesPerSheet"].as_u64(), p["paper"].as_str()), (Some(4), Some("A5")));
        assert!(a.session.run("file.printPdf", &p).is_ok() || a.session.print_pdf(&p).is_ok());
        // Every size offered is one the job can be made for.
        for (name, _, _) in doc4me_geom::PAPER_SIZES {
            assert_eq!(a.run("ui.printPage", json!({"paper": name})).unwrap()["paper"], *name);
            assert!(a.session.print_pdf(&a.ui.print.params()).is_ok(), "{name}");
        }
        a.run("ui.printPage", json!({"pagesPerSheet": "booklet", "paper": "none"})).unwrap();
        assert_eq!(a.ui.print.params()["pagesPerSheet"], "booklet");
        assert!(a.run("ui.printPage", json!({"pagesPerSheet": 5})).is_err() && a.run("ui.printPage", json!({"paper": "Napkin"})).is_err());
    }
}
