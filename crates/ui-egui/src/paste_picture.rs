//! Pasting a picture from the system clipboard (#45).
//!
//! egui's paste event only carries text, so a clipboard holding just a picture (a screenshot, a
//! browser's Copy Image) or a copied picture file used to paste nothing. The host reads the
//! clipboard through [`crate::Services::clipboard_picture`]; this module checks what it got — the
//! clipboard comes from other programs, so sizes are hostile — and inserts it with
//! `insert.picture`, one undoable step like any inserted picture.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::WordApp;

/// What the host found on the system clipboard.
pub enum ClipboardPicture {
    /// Straight (not premultiplied) RGBA8 pixels, row by row.
    Pixels { width: usize, height: usize, rgba: Vec<u8> },
    /// Copied files (a file manager's Copy); the pictures among them are inserted.
    Files(Vec<PathBuf>),
    /// A picture file's bytes (PNG, JPEG…), as a screen clipping tool saved it.
    Encoded(Vec<u8>),
    /// There is a picture, but it couldn't be read, and why.
    Unreadable(String),
}

/// Longest side of a pasted picture, in pixels.
pub const MAX_SIDE: usize = 16_000;
/// Most pixels in a pasted picture (200 MB of RGBA).
pub const MAX_PIXELS: usize = 50_000_000;
/// Largest picture file pasted (as `insert.picture` allows).
pub const MAX_FILE_BYTES: u64 = 200 << 20;
/// Most picture files one paste inserts.
const MAX_FILES: usize = 20;
pub(crate) const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "tif", "tiff", "wmf", "emf"];

/// PNG bytes for clipboard pixels, or why they can't be pasted.
pub fn png_from_rgba(width: usize, height: usize, rgba: Vec<u8>) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 {
        return Err("the clipboard picture is empty".into());
    }
    let pixels = width.checked_mul(height).filter(|&n| width <= MAX_SIDE && height <= MAX_SIDE && n <= MAX_PIXELS);
    let Some(pixels) = pixels else {
        return Err(format!("the clipboard picture is too large to paste ({width} × {height} pixels)"));
    };
    if Some(rgba.len()) != pixels.checked_mul(4) {
        return Err("the clipboard picture is damaged (its size doesn't match its pixels)".into());
    }
    let (Ok(w), Ok(h)) = (u32::try_from(width), u32::try_from(height)) else {
        return Err("the clipboard picture is too large to paste".into());
    };
    let img = image::RgbaImage::from_raw(w, h, rgba).ok_or("the clipboard picture is damaged")?;
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| format!("couldn't read the clipboard picture: {e}"))?;
    Ok(png)
}

fn is_picture_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| IMAGE_EXTS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Pasted text that is only paths or `file://` addresses of picture files — what file managers
/// put on the clipboard as text when files are copied.
pub fn names_picture_files(text: &str) -> bool {
    if text.len() > 64 << 10 {
        return false;
    }
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).peekable();
    lines.peek().is_some()
        && lines.take(MAX_FILES + 1).enumerate().all(|(i, l)| {
            let path = l.strip_prefix("file://").unwrap_or(l);
            i < MAX_FILES && (l.starts_with("file://") || Path::new(path).is_absolute()) && is_picture_file(Path::new(path))
        })
}

/// Paste the picture on the system clipboard. `None` when there is none (or no clipboard
/// service): the caller pastes as usual.
pub(crate) fn paste(app: &mut WordApp) -> Option<Result<Value, String>> {
    let picture = app.services.clipboard_picture.as_ref()?()?;
    insert(app, picture)
}

/// Insert a picture from another program (the clipboard, a screen clipping) at the selection.
/// `None` when it holds no picture.
pub(crate) fn insert(app: &mut WordApp, picture: ClipboardPicture) -> Option<Result<Value, String>> {
    let r = match picture {
        ClipboardPicture::Pixels { width, height, rgba } => match png_from_rgba(width, height, rgba) {
            Ok(png) => app.execute("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png)})),
            Err(e) => {
                log::warn!("clipboard picture: {e}");
                app.status(e.clone());
                Err(e)
            }
        },
        ClipboardPicture::Unreadable(why) => {
            log::warn!("clipboard picture: {why}");
            let e = crate::i18n::fmt(tl!("Couldn't read the picture on the clipboard: {error}"), &[("error", &crate::i18n::reason(&why))]);
            app.status(e.clone());
            Err(e)
        }
        ClipboardPicture::Files(files) => {
            let files: Vec<PathBuf> = files.into_iter().filter(|p| is_picture_file(p)).take(MAX_FILES).collect();
            if files.is_empty() {
                return None;
            }
            let mut r = Err(String::new());
            for path in files {
                // A clipboard path can name a pipe or device that reports no length and never ends.
                let md = std::fs::metadata(&path).ok();
                let size = md.as_ref().map_or(0, |m| m.len());
                r = if md.as_ref().is_some_and(|m| !m.is_file()) {
                    let e = format!("{} is not a regular file", path.display());
                    app.status(e.clone());
                    Err(e)
                } else if size > MAX_FILE_BYTES {
                    let e = format!("{} is larger than 200 MB", path.display());
                    app.status(e.clone());
                    Err(e)
                } else {
                    app.execute("insert.picture", json!({"path": path.to_string_lossy()}))
                };
                if r.is_err() {
                    break;
                }
            }
            r
        }
        ClipboardPicture::Encoded(bytes) if bytes.len() as u64 > MAX_FILE_BYTES => {
            let e = "the picture is larger than 200 MB".to_string();
            app.status(e.clone());
            Err(e)
        }
        ClipboardPicture::Encoded(bytes) => app.execute("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&bytes)})),
    };
    // Selected once, after the last picture: a selected picture is replaced by the next one.
    app.select_inserted_picture(&r);
    Some(r)
}

/// Paste text naming copied picture files: insert the pictures when the clipboard holds those
/// files. False leaves the text to the usual paste.
pub(crate) fn paste_named_files(app: &mut WordApp, text: &str) -> bool {
    paste_named(app, text).is_some()
}

/// Inserts the copied picture files that `text` names: by their paths, or (Finder) by their names
/// alone. `None` for any other text, which is text to paste.
pub(crate) fn paste_named(app: &mut WordApp, text: &str) -> Option<Result<Value, String>> {
    if names_picture_files(text) {
        return match app.services.clipboard_picture.as_ref()?()? {
            // The files aren't there as files: their names are text to paste.
            ClipboardPicture::Unreadable(_) => None,
            picture => insert(app, picture),
        };
    }
    // The clipboard's files are asked for only when every line ends like a picture's name or is short
    // enough to be one: any other text is far too common to look each time.
    let names: Vec<&str> = text.split(['\r', '\n']).filter(|l| !l.trim().is_empty()).take(MAX_FILES + 1).collect();
    if names.is_empty() || names.len() > MAX_FILES || names.iter().any(|n| n.len() > 255 || n.contains(['/', '\\'])) {
        return None;
    }
    let picture = app.services.clipboard_picture.as_ref()?()?;
    let ClipboardPicture::Files(files) = &picture else { return None };
    if !names_files(&names, files) {
        return None;
    }
    // All or nothing: when one of the pictures can't go in, those before it are taken back (from a
    // macro being recorded too) and the names are pasted as the text they are.
    let undo = app.session.undo_depth();
    let steps = app.session.recording.as_ref().map(|(_, steps)| steps.len());
    let status = app.status_msg.clone();
    let done = insert(app, picture)?;
    if done.is_ok() {
        return Some(done);
    }
    while app.session.undo_depth() > undo && app.session.undo() {}
    if let (Some(n), Some((_, steps))) = (steps, app.session.recording.as_mut()) {
        steps.truncate(n);
    }
    app.status_msg = status;
    None
}

/// Whether `names` are the names of `files`, one each and in any order, with or without their
/// extension (Finder can hide it). On macOS the text is that of the first file alone.
fn names_files(names: &[&str], files: &[PathBuf]) -> bool {
    let fits = |name: &str, file: &Path| {
        [name, name.trim()].into_iter().any(|n| {
            let n = Some(std::ffi::OsStr::new(n));
            file.file_name() == n || file.file_stem() == n
        })
    };
    // All or nothing: a file that can't go in leaves the names to be pasted as text.
    if files.is_empty() || files.len() > MAX_FILES || !files.iter().all(|f| is_picture_file(f) && f.is_file()) {
        return false;
    }
    if let ([name], [first, _, ..]) = (names, files) {
        return fits(name, first);
    }
    // Full names first, so a bare name isn't given the file another line names in full.
    let mut left: Vec<&PathBuf> = files.iter().collect();
    let mut bare = Vec::new();
    for name in names {
        match left.iter().position(|f| f.file_name() == Some(std::ffi::OsStr::new(name.trim())) || f.file_name() == Some(std::ffi::OsStr::new(name)))
        {
            Some(i) => drop(left.swap_remove(i)),
            None => bare.push(*name),
        }
    }
    names.len() == files.len()
        && bare.into_iter().all(|name| match left.iter().position(|f| fits(name, f)) {
            Some(i) => {
                left.swap_remove(i);
                true
            }
            None => false,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copied_files_are_known_by_their_names_alone() {
        let dir = std::env::temp_dir().join(format!("doc4me-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let files: Vec<PathBuf> = ["shot.png", "shot.jpg", "a b.gif"].iter().map(|n| dir.join(n)).collect();
        for f in &files {
            std::fs::write(f, b"x").unwrap();
        }
        let yes = |names: &[&str], n: usize| names_files(names, &files[..n]);
        assert!(yes(&["shot"], 1) && yes(&["shot.png"], 1) && yes(&["shot", "shot.png"], 2) && yes(&["a b", "shot.jpg", "shot"], 3));
        assert!(yes(&["shot.png"], 3), "macOS gives the first name alone");
        assert!(!yes(&["see shot.png"], 1) && !yes(&["shot", "other"], 2) && !yes(&["shot.png", "shot.png"], 2));
        assert!(!names_files(&["gone"], &[dir.join("gone.png")]));
        let _ = std::fs::remove_dir_all(&dir);
    }
    use crate::Services;
    use doc4me_engine::Session;

    fn app_with(picture: impl Fn() -> Option<ClipboardPicture> + 'static) -> WordApp {
        let services = Services { clipboard_picture: Some(Box::new(picture)), ..Default::default() };
        WordApp::new(Session::new(doc4me_doc::Document::new()), services)
    }

    fn pictures(a: &mut WordApp) -> usize {
        a.session.run("arrange.selectionPane", &json!({})).unwrap().as_array().map(|x| x.len()).unwrap_or(0)
    }

    /// A picture that is there but can't be read says so; text beside it is pasted instead.
    #[test]
    fn a_picture_that_cant_be_read_is_not_an_empty_clipboard() {
        let mut a = app_with(|| Some(ClipboardPicture::Unreadable("malformed bitmap".into())));
        let undo = a.session.undo_depth();
        let error = a.run("edit.paste", json!({})).unwrap_err();
        assert!(error.contains("malformed bitmap"), "{error}");
        assert_eq!(a.status_msg.as_ref().map(|(text, _)| text.as_str()), Some(error.as_str()));
        assert_eq!((a.session.undo_depth(), pictures(&mut a)), (undo, 0));

        let mut a = app_with(|| None);
        let error = a.run("edit.paste", json!({})).unwrap_err();
        assert!(error.contains("nothing on the clipboard"), "{error}");

        for text in ["usable text", "/tmp/gone/shot.png"] {
            let services = Services {
                clipboard_text: Some(Box::new(move || Some(text.to_string()))),
                clipboard_picture: Some(Box::new(|| Some(ClipboardPicture::Unreadable("malformed bitmap".into())))),
                ..Default::default()
            };
            let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
            a.run("edit.paste", json!({})).unwrap();
            assert_eq!(a.session.doc.plain_text(doc4me_doc::StoryRef::Body).trim(), text);
            assert_eq!(pictures(&mut a), 0);
        }
    }

    /// Names pasted for files of which one is no picture after all: the names go in as text, and
    /// nothing is left of the pictures before it.
    #[test]
    fn copied_names_match_files_one_to_one() {
        let dir = std::env::temp_dir().join(format!("doc4me-names-1-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = png_from_rgba(4, 4, vec![200; 64]).unwrap();
        let (a_png, a_jpg, spaced, broken) = (dir.join("a.png"), dir.join("a.jpg"), dir.join(" shot.png"), dir.join("broken.png"));
        for f in [&a_png, &a_jpg, &spaced] {
            std::fs::write(f, &png).unwrap();
        }
        std::fs::write(&broken, b"not a picture").unwrap();
        let ab = vec![a_png.clone(), a_jpg];
        let cases = [
            (ab.clone(), "a.png\na.jpg", 2),
            (ab.clone(), "a\na", 2),
            (ab, "a\ncaption", 0),
            (vec![spaced], " shot.png", 1),
            (vec![broken.clone()], "broken.png", 0),
            (vec![a_png, broken], "a.png\nbroken.png", 0),
        ];
        for (files, text, want) in cases {
            let services = Services {
                clipboard_text: Some(Box::new(move || Some(text.to_string()))),
                clipboard_picture: Some(Box::new(move || Some(ClipboardPicture::Files(files.clone())))),
                ..Default::default()
            };
            let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
            a.status("earlier message");
            a.session.recording = Some(("macro".into(), Vec::new()));
            a.run("edit.paste", json!({})).unwrap();
            let body = a.session.doc.plain_text(doc4me_doc::StoryRef::Body);
            let as_text = body.contains(text.lines().last().unwrap().trim());
            assert_eq!((pictures(&mut a), as_text), (want, want == 0), "{text:?}");
            let recorded = a.session.recording.iter().flat_map(|(_, steps)| steps).any(|(id, _)| id == "insert.picture");
            assert_eq!(recorded, want > 0, "a macro doesn't replay a picture that was taken back: {text:?}");
            if want == 0 {
                assert_eq!(a.status_msg.as_ref().map(|(m, _)| m.as_str()), Some("earlier message"), "{text:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Paste with only a picture on the clipboard inserts it at its natural size, one undo step.
    #[test]
    fn paste_inserts_clipboard_pixels() {
        let mut a = app_with(|| Some(ClipboardPicture::Pixels { width: 40, height: 20, rgba: vec![200; 40 * 20 * 4] }));
        let r = a.run("edit.paste", json!({})).unwrap();
        // 96 ppi: 40 × 20 px is 30 × 15 pt.
        assert_eq!((r["width"].as_f64(), r["height"].as_f64()), (Some(30.0), Some(15.0)));
        assert_eq!(pictures(&mut a), 1);
        let media = a.session.doc.media.values().next().unwrap();
        assert_eq!(doc4me_render::image_size(media), Some((40, 20)));
        a.run("edit.undo", json!({})).unwrap();
        assert_eq!(pictures(&mut a), 0);
        // Pasted text that names picture files only becomes pictures when files were copied.
        // `/tmp/…` has no drive, so it isn't absolute on Windows.
        let abs = if cfg!(windows) { r"C:\tmp\b.JPG" } else { "/tmp/b.JPG" };
        assert!(names_picture_files(&format!("file:///home/me/shot%201.png\n{abs}\n")));
        assert!(names_picture_files("file:///home/me/scan.tif\nfile:///home/me/Scan%202.TIFF"));
        assert!(!names_picture_files("see /tmp/b.png") && !names_picture_files("notes.txt") && !names_picture_files(""));
    }

    /// Hostile clipboard sizes are refused without inserting anything (or allocating for them).
    #[test]
    fn hostile_clipboard_pictures_are_refused() {
        assert!(png_from_rgba(100_000, 1, vec![0; 400_000]).is_err());
        assert!(png_from_rgba(usize::MAX, 2, Vec::new()).is_err());
        assert!(png_from_rgba(10_000, 10_000, Vec::new()).is_err());
        assert!(png_from_rgba(4, 4, vec![0; 63]).is_err());
        assert!(png_from_rgba(0, 4, Vec::new()).is_err());
        let mut a = app_with(|| Some(ClipboardPicture::Pixels { width: 1 << 40, height: 1 << 40, rgba: Vec::new() }));
        assert!(a.run("edit.paste", json!({})).is_err());
        assert_eq!(pictures(&mut a), 0);
        // Copied files that aren't pictures leave Paste to the usual clipboard.
        let mut a = app_with(|| Some(ClipboardPicture::Files(vec![PathBuf::from("/tmp/notes.txt")])));
        assert_eq!(a.run("edit.paste", json!({})).unwrap_err(), "There is nothing on the clipboard that can be pasted here.");
    }

    /// The ribbon and context-menu Paste commands send no text; the system clipboard's text is
    /// pasted, as Ctrl+V pastes it, even with a picture copied alongside (#584).
    #[test]
    fn paste_without_text_reads_the_system_clipboard() {
        let services = Services {
            clipboard_text: Some(Box::new(|| Some("outside".to_string()))),
            clipboard_picture: Some(Box::new(|| Some(ClipboardPicture::Pixels { width: 4, height: 4, rgba: vec![200; 4 * 4 * 4] }))),
            ..Default::default()
        };
        let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
        a.run("edit.paste", json!({})).unwrap();
        a.run("edit.pasteText", json!({})).unwrap();
        a.run("edit.pasteMerge", json!({})).unwrap();
        assert_eq!(pictures(&mut a), 0);
        let focus = a.session.sel.focus.clone();
        assert_eq!(a.session.doc.para_at(&focus).map(|p| p.text.clone()), Some("outside".repeat(3)));
        // Paste Special offers the clipboard's text too.
        let r = a.run("edit.pasteSpecial", json!({})).unwrap();
        assert!(r["formats"].as_array().is_some_and(|f| f.iter().any(|x| x["id"] == "text")), "{r}");
    }

    /// Ribbon Paste after copying a picture file in a file manager inserts the picture, not its
    /// path, as Ctrl+V does.
    #[test]
    fn ribbon_paste_of_copied_picture_files_inserts_them() {
        let path = std::env::temp_dir().join(format!("wc-ribbon-paste-{}.png", std::process::id()));
        std::fs::write(&path, png_from_rgba(4, 4, vec![200; 4 * 4 * 4]).unwrap()).unwrap();
        let (text, file) = (path.to_string_lossy().into_owned(), path.clone());
        let services = Services {
            clipboard_text: Some(Box::new(move || Some(text.clone()))),
            clipboard_picture: Some(Box::new(move || Some(ClipboardPicture::Files(vec![file.clone()])))),
            ..Default::default()
        };
        let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), services);
        let r = a.run("edit.paste", json!({}));
        let _ = std::fs::remove_file(&path);
        r.unwrap();
        assert_eq!(pictures(&mut a), 1);
        let focus = a.session.sel.focus.clone();
        assert_eq!(a.session.doc.para_at(&focus).map(|p| p.text.contains("wc-ribbon-paste")), Some(false));
    }
}
