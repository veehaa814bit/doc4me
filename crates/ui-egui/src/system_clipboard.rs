//! Copy, Cut and Paste through the system clipboard with more than text.
//!
//! egui's clipboard only carries text, so pictures, shapes, text boxes, tables, charts and the
//! like reached other programs (and Doc4Me in another window) as their text, or not at all. The
//! host gives a [`SystemClipboard`]: after every Copy and Cut the UI hands it the formats
//! [`doc4me_engine::clip_transfer::export`] makes (HTML with the lossless copy, RTF, a picture,
//! text), and Paste reads the clipboard's HTML and RTF back and passes them to the engine, which
//! tells our own copy, another Doc4Me window's and another program's apart.
//!
//! Without the service (the web) Copy puts the text on the clipboard through egui, as before.

use serde_json::Value;

use doc4me_engine::clip_transfer::{ExportOptions, SystemClip};

use crate::WordApp;

/// What the host read from the system clipboard besides text and pictures.
#[derive(Clone, Debug, Default)]
pub struct RichClipboard {
    pub html: Option<String>,
    pub rtf: Option<String>,
}

/// The host's system clipboard (desktop).
pub struct SystemClipboard {
    /// The formats this system's clipboard takes besides HTML and text.
    pub formats: ExportOptions,
    /// Replace the clipboard's content with these formats at once. An error means nothing was
    /// set; the UI then puts the text there through egui.
    pub set: Box<dyn Fn(&SystemClip) -> Result<(), String>>,
    /// The clipboard's HTML and RTF, if any.
    pub get: Box<dyn Fn() -> RichClipboard>,
}

/// After Copy or Cut: hand the copy to the system clipboard (every format, or the text alone).
pub(crate) fn publish(app: &mut WordApp) {
    let formats = app.services.system_clipboard.as_ref().map(|c| c.formats);
    if let Some(formats) = formats
        && let Some(clip) = doc4me_engine::clip_transfer::export(&mut app.session, formats)
        && let Some(c) = &app.services.system_clipboard
    {
        match (c.set)(&clip) {
            Ok(()) => return,
            Err(e) => log::warn!("clipboard: couldn't offer the copy in every format ({e}); copying its text"),
        }
    }
    let text = app.session.clipboard_text.clone();
    if let Some(ctx) = &app.ctx {
        // An object alone has no text: still replace what another program left there, so a
        // later Paste doesn't bring that back instead of our copy.
        ctx.copy_text(text);
    }
}

/// Before Paste: add the clipboard's HTML and RTF to the params (unless a caller passed them).
/// True when the HTML carries a Doc4Me copy, which then comes before a picture on the clipboard.
pub(crate) fn add_rich(app: &WordApp, params: &mut Value) -> bool {
    let Some(c) = &app.services.system_clipboard else { return false };
    let Some(o) = params.as_object_mut() else { return false };
    let rich_given = o.contains_key("html") || o.contains_key("rtf");
    // Text that isn't the clipboard's: a paste event whose clipboard has been replaced since (a
    // program that types through the clipboard puts the old one back), or a script's own. The
    // formats there now are not that text's.
    let current = |given: &str| app.services.clipboard_text.as_ref().is_none_or(|f| f().is_some_and(|live| same_text(&live, given)));
    if !rich_given && !o.get("text").and_then(Value::as_str).is_none_or(current) {
        return false;
    }
    if !rich_given {
        let rich = (c.get)();
        if let Some(h) = rich.html.filter(|h| !h.trim().is_empty() && h.len() <= doc4me_engine::clip_transfer::MAX_HTML_BYTES) {
            o.insert("html".into(), Value::String(h));
        }
        if let Some(r) = rich.rtf.filter(|r| !r.trim().is_empty() && r.len() <= doc4me_engine::cmd::paste::MAX_PASTE_BYTES) {
            o.insert("rtf".into(), Value::String(r));
        }
    }
    let marker = format!("<!--{} ", doc4me_engine::clip_transfer::MARKER);
    o.get("html").and_then(Value::as_str).is_some_and(|h| h.contains(&marker))
}

/// Whether two readings of the clipboard's text are the same but for how lines end.
fn same_text(a: &str, b: &str) -> bool {
    a == b || a.replace("\r\n", "\n") == b.replace("\r\n", "\n")
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use doc4me_engine::Session;
    use serde_json::json;

    use super::*;
    use crate::Services;
    use crate::paste_picture::ClipboardPicture;

    /// A system clipboard shared by two windows (two apps) and the picture another program put
    /// beside it.
    #[derive(Clone, Default)]
    struct FakeSystem {
        clip: Rc<RefCell<Option<SystemClip>>>,
        sets: Rc<RefCell<usize>>,
    }

    impl FakeSystem {
        fn app(&self, doc: doc4me_doc::Document) -> WordApp {
            let (put, sets, got) = (self.clip.clone(), self.sets.clone(), self.clip.clone());
            let services = Services {
                system_clipboard: Some(SystemClipboard {
                    formats: ExportOptions { rtf: true, png: true },
                    set: Box::new(move |c| {
                        *put.borrow_mut() = Some(c.clone());
                        *sets.borrow_mut() += 1;
                        Ok(())
                    }),
                    get: Box::new(move || RichClipboard { html: got.borrow().as_ref().map(|c| c.html.clone()), rtf: None }),
                }),
                // Our copy's picture is on the clipboard too (Windows): Paste must not take it.
                clipboard_picture: Some(Box::new(|| Some(ClipboardPicture::Pixels { width: 2, height: 2, rgba: vec![9; 16] }))),
                ..Default::default()
            };
            WordApp::new(Session::new(doc), services)
        }
    }

    fn shape_kinds(a: &WordApp) -> Vec<&'static str> {
        a.session
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .flat_map(|p| &p.objects)
            .filter_map(|o| match o {
                doc4me_doc::InlineObject::Shape { .. } => Some("shape"),
                doc4me_doc::InlineObject::Image { .. } => Some("image"),
                _ => None,
            })
            .collect()
    }

    /// Copy and Cut (keys, ribbon and menus all go through `run`) put every format on the system
    /// clipboard; another window pastes the shape itself, not the picture beside it.
    #[test]
    fn a_shape_copied_in_one_window_pastes_as_a_shape_in_another() {
        let system = FakeSystem::default();
        let mut one = system.app(doc4me_doc::Document::new());
        one.run("insert.shape", json!({"kind": "star"})).unwrap();
        one.run("select.all", json!({})).unwrap();
        one.run("edit.copy", json!({})).unwrap();
        assert_eq!(*system.sets.borrow(), 1);
        let clip = system.clip.borrow().clone().unwrap();
        assert!(clip.html.contains(doc4me_engine::clip_transfer::MARKER));
        assert!(clip.png.is_some(), "a picture for picture programs");
        let mut two = system.app(doc4me_doc::Document::new());
        two.run("edit.paste", json!({})).unwrap();
        assert_eq!(shape_kinds(&two), vec!["shape"]);
        // In the same window too (our own copy).
        one.run("caret.docEnd", json!({})).unwrap();
        one.run("edit.paste", json!({})).unwrap();
        assert_eq!(shape_kinds(&one), vec!["shape", "shape"]);
        // Cut publishes as well; Copy with nothing selected leaves the clipboard alone.
        one.run("select.all", json!({})).unwrap();
        one.run("edit.cut", json!({})).unwrap();
        assert_eq!(*system.sets.borrow(), 2);
        assert!(one.run("edit.copy", json!({})).is_err());
        assert_eq!(*system.sets.borrow(), 2);
        one.run("edit.paste", json!({})).unwrap();
        assert_eq!(shape_kinds(&one), vec!["shape", "shape"]);
    }

    /// Another program's HTML (no Doc4Me copy) with its text: pasted with its formatting.
    #[test]
    fn another_programs_html_pastes_formatted() {
        let services = Services {
            clipboard_text: Some(Box::new(|| Some("ตัวหนา".to_string()))),
            system_clipboard: Some(SystemClipboard {
                formats: ExportOptions::default(),
                set: Box::new(|_| Err("no clipboard".into())),
                get: Box::new(|| RichClipboard { html: Some("<p><b>ตัวหนา</b></p>".into()), rtf: None }),
            }),
            ..Default::default()
        };
        let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
        a.run("edit.paste", json!({})).unwrap();
        let p = a.session.doc.body[0].as_para().unwrap();
        assert_eq!(p.text, "ตัวหนา");
        assert_eq!(p.runs[0].props.bold, Some(true));
        // Merge Formatting keeps the emphasis, Keep Text Only nothing.
        for (id, bold) in [("edit.pasteMerge", Some(true)), ("edit.pasteNestedTable", Some(true)), ("edit.pasteText", None)] {
            a.run("document.setText", json!({"text": ""})).unwrap();
            a.run(id, json!({})).unwrap();
            let p = a.session.doc.body[0].as_para().unwrap();
            assert_eq!((p.text.as_str(), p.runs[0].props.bold), ("ตัวหนา", bold), "{id}");
        }
        // Text the clipboard no longer holds (a paste event, a script) doesn't take what is there now.
        for (text, bold) in [("ตัวหนา", Some(true)), ("อื่น", None)] {
            a.run("document.setText", json!({"text": ""})).unwrap();
            a.run("edit.paste", json!({"text": text})).unwrap();
            let p = a.session.doc.body[0].as_para().unwrap();
            assert_eq!((p.text.as_str(), p.runs[0].props.bold), (text, bold));
        }
        // HTML or RTF a caller gives is what it wants pasted, whatever the clipboard holds.
        a.run("document.setText", json!({"text": ""})).unwrap();
        a.run("edit.paste", json!({"html": "<i>ของตัวเอง</i>"})).unwrap();
        let p = a.session.doc.body[0].as_para().unwrap();
        assert_eq!((p.text.as_str(), p.runs[0].props.italic), ("ของตัวเอง", Some(true)));
        // A failing clipboard still copies (the text goes through egui).
        a.run("select.all", json!({})).unwrap();
        assert!(a.run("edit.copy", json!({})).is_ok());
    }

    /// What is pasted when a picture is on the clipboard with other formats beside it.
    #[test]
    fn a_copied_picture_wins_over_formats_that_only_name_it() {
        let png = crate::paste_picture::png_from_rgba(4, 3, vec![120; 48]).unwrap();
        let hex: String = png.iter().map(|b| format!("{b:02x}")).collect();
        let picture_rtf = format!(r"{{\rtf1\ansi {{\pict\pngblip\picw4\pich3\picwgoal1440\pichgoal1080 {hex}}}}}");
        let paste = |id: &str, html: Option<&str>, rtf: Option<&str>, text: Option<&str>, before: &[(&str, serde_json::Value)]| {
            let (html, rtf, text) = (html.map(str::to_string), rtf.map(str::to_string), text.map(str::to_string));
            let services = Services {
                clipboard_text: Some(Box::new(move || text.clone())),
                clipboard_picture: Some(Box::new(|| Some(ClipboardPicture::Pixels { width: 4, height: 4, rgba: vec![200; 64] }))),
                system_clipboard: Some(SystemClipboard {
                    formats: ExportOptions::default(),
                    set: Box::new(|_| Ok(())),
                    get: Box::new(move || RichClipboard { html: html.clone(), rtf: rtf.clone() }),
                }),
                ..Default::default()
            };
            let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
            for (id, params) in before {
                a.run(id, params.clone()).unwrap();
            }
            a.run(id, json!({})).unwrap();
            a
        };
        let text_of = |a: &WordApp| crate::window_app::body_text(a).trim().to_string();
        let url = "https://example.test/picture.png";
        let img = format!(r#"<img src="{url}" alt="A cat">"#);
        // Copy Image in a browser: the picture, alone or with its address or description as text.
        for id in ["edit.paste", "edit.pasteMerge"] {
            for text in [None, Some(url), Some("A cat")] {
                let a = paste(id, Some(&img), None, text, &[]);
                assert_eq!((shape_kinds(&a), a.session.doc.media.len()), (vec!["image"], 1), "{id} {text:?}");
                assert!(!text_of(&a).contains("cat") && !text_of(&a).contains("http"), "{}", text_of(&a));
            }
        }
        // A formatted selection isn't replaced by its picture, with or without plain text.
        for text in [None, Some("fallback")] {
            let a = paste("edit.paste", Some(&format!(r#"<p><b>fallback</b><img src="{url}"></p>"#)), None, text, &[]);
            assert_eq!(text_of(&a), "fallback");
            assert_eq!(a.session.doc.body[0].as_para().unwrap().runs[0].props.bold, Some(true), "{text:?}");
        }
        let a = paste("edit.paste", None, Some(r"{\rtf1\ansi {\b rtf-only}}"), None, &[]);
        assert_eq!((text_of(&a).as_str(), shape_kinds(&a).len()), ("rtf-only", 0));
        // RTF that carries the picture keeps the size it was shown in.
        let a = paste("edit.paste", Some(&img), Some(&picture_rtf), None, &[]);
        assert_eq!(shape_kinds(&a), vec!["image"]);
        let width = a.session.doc.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects).find_map(|o| match o {
            doc4me_doc::InlineObject::Image { w, .. } => Some(*w),
            _ => None,
        });
        assert_eq!(width, Some(72.0));
        // Pasted while an equation is edited: after it, as text is.
        for id in ["edit.paste", "edit.pasteMerge"] {
            let a = paste(id, None, None, None, &[("insert.equation", json!({"linear": "abc"}))]);
            assert!(a.session.math.is_none(), "{id} leaves the equation");
            let para = a.session.doc.para_at(&a.session.sel.focus).unwrap();
            let kinds: Vec<bool> = para.objects.iter().map(|o| matches!(o, doc4me_doc::InlineObject::Image { .. })).collect();
            assert_eq!(kinds, [false, true], "{id}: the equation, then the picture");
        }
    }
}
