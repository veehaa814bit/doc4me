//! File tab (Backstage): new, open, save, export, print, properties; document inspection.

use doc4me_doc::{Block, Document, StoryRef};
use serde_json::{Value, json};

use super::{pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Longest user name kept, in characters; longer names are cut, not refused.
pub const MAX_AUTHOR_CHARS: usize = 255;

/// Sets the user name that new tracked changes and comments are recorded under. The name is
/// trimmed, stripped of control characters (they can't go into the saved XML) and cut to
/// [`MAX_AUTHOR_CHARS`]; a blank name is refused so revisions always carry an author.
pub(crate) fn set_author(s: &mut Session, v: &Value) -> CmdResult {
    super::protect::check_not_enforced(s, "changing the user name")?;
    let name: String = p::req_str(v, "name")?.trim().chars().filter(|c| !c.is_control()).take(MAX_AUTHOR_CHARS).collect();
    // Dropping control characters can leave spaces at either end.
    let name = name.trim();
    if name.is_empty() {
        return Err(CmdError::Params("`name` must not be blank".into()));
    }
    s.author = name.to_string();
    let mut r = sel_result(s)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("name".into(), json!(s.author));
    }
    Ok(r)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("file.rename", "Rename Document", "File › Info", rename)
            .params(r#"{"name": string (document name; its extension is kept, so the name may be given with or without it)}"#)
            .pure(),
        CommandSpec::new("file.new", "New", "File", new).key("Mod+N")
            .params(r#"{"template"?: "blank|sample|letter|resume|report|memo|external-letter", "replaceBlank"?: bool (in place of a blank document nobody has used)} — another document opens and becomes the active one; the others stay open (view.switchWindows)"#)
            .pure(),
        CommandSpec::new("file.open", "Open", "File", open)
            .key("Mod+O / Mod+F12 / Mod+Alt+F2")
            .params(r#"{"path": string, "data"?: base64 (the file's bytes; `path` then only names it), "password"?: string (for a password-protected Word document), "remote"?: bool (the source is a cloud download; Save asks where to keep a local copy)} — opens beside the open documents, in place of a blank one nobody has used; a file that is open already becomes the active document ("alreadyOpen": true)"#)
            .pure(),
        CommandSpec::new("file.letterWizard", "Letter Wizard", "File › New", letter_wizard)
            .params(r#"{"senderName"?, "returnAddress"?, "date"?, "mailingInstructions"?, "recipientName"?, "recipientAddress"?, "attention"?, "subject"?, "salutation"?, "body"?, "closing"?, "senderJobTitle"?, "senderCompany"?, "senderInitials"?, "enclosures"?, "cc"?: string (lines separated by \n)} → a new letter from these; none of them opens the Letter Wizard"#)
            .pure(),
        CommandSpec::new("file.showRepairs", "Show Repairs", "File", show_repairs)
            .params(r#"{} → {"repairs": [{"message": string with {what}, "what": string}]}: what opening the document had to repair or leave out (opening a damaged file shows them)"#)
            .pure(),
        CommandSpec::new("file.save", "Save", "File", save)
            .key("Mod+S / Shift+F12 / Alt+Shift+F2")
            .params(r#"{"path"?: string, "password"?: string (encrypt this and later saves with it, as file.encrypt does), "markup"?: bool (Print Markup for a PDF, PNG, HTML, Markdown or text copy: comments shown; default file.printMarkup), "format"?: "wordml2003" (an .xml file as a Word 2003 XML Document) | "flatopc" (as a Word XML Document, the default; saving over a Word 2003 XML file keeps that format), "strict"?: bool (a .pdf or .png only: refuse, writing nothing, if a character can't be drawn or a picture is missing; see file.strictReport), "metricFontNotices"?: bool (.pdf: include [core family, drawn family] pairs in the result), "flattenRadioControls"?: bool (a Word document copy only: a document with radio groups, which Word and RTF files cannot keep editable, is refused unless this and `copy` are both set; the copy then holds locked labels), "copy"?: bool (write a copy at `path`: the document keeps its own file, unsaved changes and save stamps; not with `password`), "ifUnchanged"?: bool (refuse, writing nothing, if the document's own file was changed or removed by another program since it was opened or saved here; AutoSave uses it)}"#)
            .pure(),
        CommandSpec::new("file.saveAs", "Save As", "File", save_as).key(super::mac_or("F12 / Mod+Shift+S", "F12 / Alt+F2")).params(r#"{"path": string, "password"?: string, "markup"?: bool, "format"?: string, "strict"?: bool, "metricFontNotices"?: bool, "flattenRadioControls"?: bool (as file.save), "copy"?: bool (all as file.save)}"#).pure(),
        // Pure: the password must not land in Repeat or a recorded macro, and it isn't an edit
        // to undo; it marks the document as changed itself.
        CommandSpec::new("file.encrypt", "Encrypt with Password", "File › Info › Protect Document", encrypt)
            .params(r#"{"password": string (Word packages and OpenDocument text files (.odt, .ott) are saved encrypted with it; a save in another format is refused, a `copy` is not) | null or "" (saved unencrypted)}"#)
            .pure(),
        CommandSpec::new("file.strictReport", "Strict Export Report", "File › Export", strict_report)
            .params(r#"{"page"?: n (1-based), "markup"?: bool} — reports missing glyphs and unreadable pictures"#)
            .pure(),
        CommandSpec::new("file.exportPdf", "Export PDF", "File › Export", |s, v| {
            let path = p::req_str(v, "path")?;
            let path = if path.to_ascii_lowercase().ends_with(".pdf") { path.to_string() } else { format!("{path}.pdf") };
            let opts = export_options(s, v);
            if p::bool(v, "strict") == Some(true) {
                require_strict(s, opts.clone(), None)?;
            }
            crate::io::save_path_with(std::path::Path::new(&path), &s.doc, None, &opts).map_err(CmdError::Failed)?;
            Ok(json!({"path": path, "markup": opts.markup}))
        })
        .params(r#"{"path": string, "strict"?: bool, "markup"?: bool (Print Markup: tracked changes marked up and each page scaled down beside the comments in balloons; default file.printMarkup)}"#)
        .pure(),
        CommandSpec::new("file.exportPng", "Export Page as PNG", "File › Export", export_png)
            .params(r#"{"path": string, "page"?: n (1-based), "scale"?: px per pt, "strict"?: bool, "markup"?: bool (the page with its comments in balloons beside it; default file.printMarkup)}"#)
            .pure(),
        CommandSpec::new("file.exportJpeg", "Export Page as JPEG", "File › Export", export_jpeg)
            .params(
                r#"{"path": string (.jpg is added unless it ends in .jpg or .jpeg), "page"?: n (1-based), "scale"?: px per pt, "quality"?: 1-100 (default 90), "markup"?: bool (the page with its comments in balloons beside it; default file.printMarkup)}"#,
            )
            .pure(),
        // A print setting, like Word's: not part of the document, so no undo step.
        CommandSpec::new("file.printMarkup", "Print Markup", "File › Print", |s, v| {
            s.prefs.print_markup = p::bool(v, "value").unwrap_or(!s.prefs.print_markup);
            Ok(json!({"value": s.prefs.print_markup}))
        })
        .params(r#"{"value"?: bool (omit to toggle)} — PDFs, prints and copies show comments (balloons beside each page; a list at the end of HTML, Markdown and text) and tracked changes"#)
        .pure(),
        CommandSpec::new("file.printPdf", "Print to PDF", "File › Print", crate::print::print_pdf_to_file)
            .params(
                r#"{"path": string, "range"?: "all" | "current" | "selection" (the pages the selection touches) | "custom", "pages"?: "1-3,5" (implies custom), "parity"?: "all" | "odd" | "even", "copies"?: 1-999, "collate"?: bool (default true), "pagesPerSheet"?: 1 | 2 | 4 | 6 | 9 | 16 | "booklet" | "bookletReverse", "paper"?: "none" | Layout › Size name | [width, height] in points (scale every page to this paper, centred; the document keeps its size), "orientation"?: "auto" | "portrait" | "landscape" (the sheet, with pagesPerSheet), "compress"?: bool (default true: compress the PDF's content streams)}"#,
            )
            .pure(),
        CommandSpec::new("file.print", "Print", "File", |s, _| {
            s.push_ui_request(json!({"open": "print"}));
            sel_result(s)
        })
        .key("Mod+P / Mod+Shift+F12 / Mod+F2 / Mod+Alt+I")
        .pure(),
        // Options › Advanced › Compatibility options: the layout options of this document that
        // Doc4Me's layout follows.
        CommandSpec::new("file.compatibilityOptions", "Compatibility Options", "File › Options › Advanced", |s, v| {
            let mut changed = false;
            for (k, f) in [("doNotUseHtmlParagraphAutoSpacing", 0), ("splitPageBreakAndParagraphMark", 1)] {
                if let Some(b) = p::bool(v, k) {
                    let x = if f == 0 { &mut s.doc.settings.add_para_spacing } else { &mut s.doc.settings.split_page_break_mark };
                    changed |= *x != b;
                    *x = b;
                }
            }
            if changed {
                s.relayout();
            }
            Ok(json!({
                "mode": s.doc.settings.compat_mode,
                "doNotUseHtmlParagraphAutoSpacing": s.doc.settings.add_para_spacing,
                "splitPageBreakAndParagraphMark": s.doc.settings.split_page_break_mark,
            }))
        })
        .params(r#"{"doNotUseHtmlParagraphAutoSpacing"?: bool (space after and before add up instead of the larger winning), "splitPageBreakAndParagraphMark"?: bool (a page break ending a paragraph takes its mark to the next page)} → the options and the compatibility mode (15: Word 2013 and later)"#),
        CommandSpec::new("file.privacyOptions", "Privacy Options", "File › Options › Save", |s, v| {
            let personal = p::bool(v, "removePersonalInfo");
            let date_time = p::bool(v, "removeDateTime");
            if personal.is_none() && date_time.is_none() {
                return Err(CmdError::Params("give removePersonalInfo or removeDateTime (file.privacy reads them)".into()));
            }
            if let Some(on) = personal {
                s.doc.settings.remove_personal_info = on;
            }
            if let Some(on) = date_time {
                s.doc.settings.remove_date_time = on;
            }
            Ok(privacy(s))
        })
        .params(r#"{"removePersonalInfo"?: bool (save comment and revision authors as "Author", no creator or last-modified-by), "removeDateTime"?: bool (save comments and tracked changes without dates)} — at least one; the open document keeps its real names and dates"#),
        CommandSpec::new("file.privacy", "Privacy Settings", "File › Options › Save", |s, _| Ok(privacy(s)))
            .params(r#"{} → {"removePersonalInfo": bool, "removeDateTime": bool} (file.privacyOptions changes them)"#)
            .pure(),
        CommandSpec::new("file.embedFonts", "Embed Fonts in the File", "File › Options › Save", |s, v| {
            let embed = p::bool(v, "embed");
            let subset = p::bool(v, "subset");
            let system = p::bool(v, "systemFonts");
            if embed.is_none() && subset.is_none() && system.is_none() {
                return Err(CmdError::Params("give embed, subset or systemFonts (file.fontEmbedding reads them)".into()));
            }
            let st = &mut s.doc.settings;
            if let Some(on) = embed { st.embed_fonts = on; }
            if let Some(on) = subset { st.embed_subset = on; }
            if let Some(on) = system { st.embed_system_fonts = on; }
            Ok(font_embedding(s))
        })
        .params(r#"{"embed"?: bool, "subset"?: bool, "systemFonts"?: bool} — embeds used fonts in Word files and respects each font's embedding licence"#),
        CommandSpec::new("file.fontEmbedding", "Font Embedding Settings", "File › Options › Save", |s, _| Ok(font_embedding(s)))
            .params(r#"{} → {"embed": bool, "subset": bool, "systemFonts": bool} (file.embedFonts changes these options)"#)
            .pure(),
        // Options › Advanced › Font Substitution: the fonts the document names that aren't
        // installed, each with the font shown instead; `convert` puts that font in their place.
        CommandSpec::new("file.fontSubstitution", "Font Substitution", "File › Options › Advanced", font_substitution)
            .params(r#"{"convert"?: [font name] (replace these missing fonts with their substitutes, Convert Permanently)} → {"fonts": [{"font", "substitute"}], "converted"}"#),
        // F1: open Doc4Me's offline command help.
        CommandSpec::new("help.show", "Help", "Help", |s, _| {
            s.push_ui_request(json!({"open": "wordPerfectHelp"}));
            sel_result(s)
        })
        .key("F1")
        .pure(),
        CommandSpec::new("file.close", "Close", "File", close)
            .params(r#"{"save"?: bool (save the document first; an error, and it stays open, when it has no file), "force"?: bool (discard unsaved changes; without save or force the app asks, and its control channel refuses)}"#)
        .key("Mod+W / Mod+F4")
        .pure(),
        CommandSpec::new("file.closeDocument", "Close Document", "File", close_document)
            .params(r#"{"id"?: n (an open document, see view.switchWindows; default the active one), "force"?: bool (discard unsaved changes; without it a document with unsaved changes is an error and stays open)} → {"closed": id, "active": id, "documents": [{"id", "title", "path", "dirty", "active"}]}: the document opened before it becomes active; closing the last one leaves a new blank document"#)
        .pure(),
        // Alt+F4: Word's Exit. Every open document closes; the app asks first about each one with
        // unsaved changes.
        CommandSpec::new("file.exit", "Exit", "File", |s, _| {
            s.push_ui_request(json!({"exit": true}));
            sel_result(s)
        })
        .key(super::non_mac("Alt+F4"))
        .pure(),
        CommandSpec::new("file.properties", "Properties", "File › Info", properties)
            .params(r#"{"title"?, "subject"?, "author"?, "keywords"?, "comments"?, "category"?, "custom"?: {name: string | {"value": string, "linkTarget"?: string | null} | null (removes)}}; text values and bookmark targets are at most 1 MiB; a string keeps an existing target, an object replaces it (omitted/null target unlinks)"#),
        CommandSpec::new("file.info", "Info", "File", info).pure(),
        CommandSpec::new("file.setAuthor", "User Name", "File › Options › General", set_author)
            .params(r#"{"name": string (author of new tracked changes and comments)}"#)
            .pure(),
        CommandSpec::new("document.inspect", "Inspect Document", "Agents", inspect).params(r#"{"text"?: bool}"#).pure(),
        CommandSpec::new("document.text", "Document Text", "Agents", |s, v| {
            let story = super::story_param(s, v);
            Ok(json!({"text": s.doc.final_text(story)}))
        })
        .params(r#"{"story"?: Story} → {"text": the story as it reads with tracked deletions left out}"#)
        .pure(),
        CommandSpec::new("document.paragraph", "Paragraph Details", "Agents", paragraph).params(r#"{"path": [n], "story"?: Story} → {"paragraph", "resolved", "revisionSpans"?: [{"start": byte, "end": byte, "ins"?: revision id, "del"?: revision id}]} (half-open UTF-8 byte ranges of paragraph.text; an inline object is three bytes)"#).pure(),
        CommandSpec::new("document.selection", "Selection", "Agents", |s, _| {
            let mut r = sel_result(s)?;
            if let Some(o) = r.as_object_mut() {
                o.insert("text".into(), json!(s.selected_text()));
                o.insert("format".into(), super::format::state(s));
            }
            Ok(r)
        })
        .pure(),
        CommandSpec::new("document.layout", "Layout Summary", "Agents", layout_summary).pure(),
        CommandSpec::new("document.setText", "Replace Document Text", "Agents", |s, v| {
            let text = p::req_str(v, "text")?;
            let d = Document::from_text(text);
            s.doc.body = d.body;
            s.sel = crate::Selection::caret(s.doc.start_of(StoryRef::Body));
            sel_result(s)
        })
        .params(r#"{"text": string}"#),
    ]
}

/// The document's privacy settings, as `file.privacy` and `file.privacyOptions` return them.
fn privacy(s: &Session) -> Value {
    json!({
        "removePersonalInfo": s.doc.settings.remove_personal_info,
        "removeDateTime": s.doc.settings.remove_date_time,
    })
}

fn font_embedding(s: &Session) -> Value {
    let st = &s.doc.settings;
    json!({"embed": st.embed_fonts, "subset": st.embed_subset, "systemFonts": st.embed_system_fonts})
}

/// Rename the current file in its directory, or name a document before its first save.
fn rename(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?.trim();
    if name.is_empty()
        || name.chars().count() > 200
        || name.ends_with(['.', ' '])
        || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|'))
        || matches!(name, "." | "..")
    {
        return Err(CmdError::Params("Enter a valid document name (up to 200 characters, without path separators).".into()));
    }
    if let Some(path) = &s.path {
        let mut destination = path.with_file_name(name);
        // Keep the format, including macro/template formats. A name that already ends in that
        // extension is the whole file name; the extension alone (".docx") is a stem.
        if let Some(ext) = path.extension() {
            let ext = ext.to_string_lossy();
            let given = name.rsplit_once('.').is_some_and(|(stem, suffix)| !stem.is_empty() && suffix.eq_ignore_ascii_case(ext.as_ref()));
            destination.set_file_name(if given { name.to_string() } else { format!("{name}.{ext}") });
        }
        if destination != *path {
            #[cfg(not(target_arch = "wasm32"))]
            crate::io::rename_file(path, &destination).map_err(CmdError::Failed)?;
            if cfg!(target_arch = "wasm32") {
                return Err(CmdError::Failed("Files are renamed through the browser on the web.".into()));
            }
            s.path = Some(destination);
        }
    } else {
        s.file_name = Some(name.to_string());
    }
    Ok(json!({"name": name, "path": s.path}))
}

/// A new blank document as File › New gives: in the editing language and default direction.
pub(crate) fn new_blank(s: &mut Session) -> doc4me_doc::Document {
    let mut d = crate::session::blank_document(&s.region());
    if let Err(e) = super::defaults::apply_new(s, &mut d) {
        super::defaults::report_unreadable(s, &e);
    }
    if s.prefs.default_language.is_none()
        && let Some(lang) = &s.editing_lang
    {
        std::sync::Arc::make_mut(&mut d.styles).default_chr.lang = Some(lang.clone());
    }
    // Options › Advanced › Bidirectional text › Default direction: right to left.
    if s.prefs.rtl_default {
        std::sync::Arc::make_mut(&mut d.styles).default_para.bidi = Some(true);
    }
    d
}

/// Opens `doc` as a new untitled document beside the others, or, with `replaceBlank`, in place of
/// a blank document nobody has used.
pub(super) fn add_new(s: &mut Session, doc: doc4me_doc::Document, v: &Value) -> Result<(), CmdError> {
    if p::bool(v, "replaceBlank") == Some(true) && s.is_untouched_blank() {
        s.set_document(doc);
    } else {
        s.add_document(doc)?;
    }
    Ok(())
}

fn new(s: &mut Session, v: &Value) -> CmdResult {
    let template = p::str(v, "template").unwrap_or("blank");
    let doc = match template {
        "sample" => crate::sample::sample_document(),
        "letter" => crate::sample::letter(),
        "resume" => crate::sample::resume(),
        "report" => crate::sample::report(),
        "memo" | "external-letter" => {
            crate::sample::docx_template(template).ok_or_else(|| CmdError::Failed("bundled template could not be opened".into()))?
        }
        _ => new_blank(s),
    };
    add_new(s, doc, v)?;
    sel_result(s)
}

/// Applies the opening-zoom preference only to the newly opened document.
fn open(s: &mut Session, v: &Value) -> CmdResult {
    let Some(path) = p::str(v, "path") else {
        s.push_ui_request(json!({"open": "openFile"}));
        return sel_result(s);
    };
    let remote = p::bool(v, "remote").unwrap_or(false);
    if !remote
        && p::str(v, "data").is_none()
        && let Some(id) = s.find_open(std::path::Path::new(path))
    {
        s.activate(id)?;
        return Ok(json!({
            "path": s.path.as_ref().map(|p| p.to_string_lossy()),
            "paragraphs": s.doc.paragraph_count(),
            "words": s.word_count(),
            "encrypted": s.password.is_some(),
            "alreadyOpen": true,
            "id": id,
        }));
    }
    let password = p::str(v, "password");
    let region = s.region();
    // How the file looks before it is read (none for bytes passed in): one another program
    // replaces meanwhile then no longer matches, and AutoSave leaves it alone.
    let disk_stamp = if p::str(v, "data").is_none() && !remote { crate::io::file_stamp(std::path::Path::new(path)) } else { None };
    let (mut doc, encrypted) = if let Some(data) = p::str(v, "data") {
        let bytes = super::insert::base64_decode(data).ok_or_else(|| CmdError::Params("bad base64".into()))?;
        // An empty file opens as a blank document that saves back to it.
        if bytes.is_empty() { (new_blank(s), false) } else { crate::io::open_bytes_in(path, &bytes, password, &region).map_err(CmdError::Failed)? }
    } else if !remote && crate::io::is_empty_file(std::path::Path::new(path)) {
        (new_blank(s), false)
    } else {
        crate::io::open_path_in(std::path::Path::new(path), password, &region).map_err(CmdError::Failed)?
    };
    // Plain text and Markdown carry no language: they are in the editing language.
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    if let Some(lang) = &s.editing_lang
        && matches!(ext.as_str(), "txt" | "text" | "md" | "markdown")
    {
        std::sync::Arc::make_mut(&mut doc.styles).default_chr.lang = Some(lang.clone());
    }
    if matches!(ext.as_str(), "txt" | "text" | "md" | "markdown")
        && let Err(e) = super::defaults::apply_import(s, &mut doc)
    {
        super::defaults::report_unreadable(s, &e);
    }
    let id = s.add_opened_document(doc)?;
    // The zoom the document was saved at; one that keeps none opens at 100%, unless a fit mode
    // is on, which stays.
    if !s.apply_document_zoom() && s.view.fit.is_empty() {
        super::view::restore_zoom(s, doc4me_doc::Zoom { percent: 100, fit: None });
    }
    if remote {
        s.path = None;
        s.file_name = std::path::Path::new(path).file_stem().map(|name| name.to_string_lossy().to_string());
    } else {
        s.path = Some(path.into());
        // A Markdown file's own text, for the view to show and Save to write back as it is.
        if super::md_source::is_markdown_file(std::path::Path::new(path)) {
            s.md_file = markdown_file_text(path, v);
        }
    }
    // Like Word, a document opened with a password is saved with it again.
    if encrypted {
        s.password = password.map(crate::io::Password::new);
    }
    s.disk_stamp = disk_stamp;
    let substituted = unmatched_fonts(&s.doc);
    if !substituted.is_empty() {
        s.push_ui_request(json!({"fontsSubstituted": substituted, "with": "Sarabun"}));
    }
    // A damaged file opened with parts left out: Word's Show Repairs says what.
    if !s.doc.repairs.is_empty() {
        s.push_ui_request(json!({"open": "showRepairs"}));
    }
    Ok(json!({
        "path": path,
        "paragraphs": s.doc.paragraph_count(),
        "words": s.word_count(),
        "encrypted": encrypted,
        "substitutedFonts": substituted,
        "repairs": s.doc.repairs.len(),
        "alreadyOpen": false,
        "id": id,
    }))
}

/// A Markdown file's own text as `file.open` finds it: the bytes the caller hands over (base64 in
/// `data`), else the file at `path`. `FileText::from_bytes` keeps it only when it can be written
/// back as it is.
pub(crate) fn markdown_file_text(path: &str, v: &Value) -> super::md_source::FileText {
    if let Some(data) = p::str(v, "data") {
        return super::insert::base64_decode(data).map(|bytes| super::md_source::FileText::from_bytes(&bytes)).unwrap_or_default();
    }
    crate::io::read_file_capped(path, super::md_source::MAX_SOURCE_BYTES as u64, "Markdown file")
        .map(|bytes| super::md_source::FileText::from_bytes(&bytes))
        .unwrap_or_else(|_| {
            // No path and no error text: a file name can say whose document it is.
            log::warn!("file.open: cannot read the head of the Markdown file");
            Default::default()
        })
}

/// The Letter Wizard's fields by parameter name.
const LETTER_FIELDS: [&str; 16] = [
    "senderName",
    "returnAddress",
    "date",
    "mailingInstructions",
    "recipientName",
    "recipientAddress",
    "attention",
    "subject",
    "salutation",
    "body",
    "closing",
    "senderJobTitle",
    "senderCompany",
    "senderInitials",
    "enclosures",
    "cc",
];
/// Longest letter field, in characters (the body may be longer).
const MAX_LETTER_FIELD: usize = 2_000;
const MAX_LETTER_BODY: usize = 100_000;

/// Letter Wizard: a new letter from the fields given (as File › New › Letter does from the
/// template), beside the open documents.
fn letter_wizard(s: &mut Session, v: &Value) -> CmdResult {
    let mut got = std::collections::HashMap::new();
    for k in LETTER_FIELDS {
        match v.get(k) {
            None | Some(Value::Null) => {}
            Some(Value::String(t)) => {
                let max = if k == "body" { MAX_LETTER_BODY } else { MAX_LETTER_FIELD };
                if t.chars().count() > max {
                    return Err(CmdError::Params(format!("`{k}` is at most {max} characters")));
                }
                // Control characters other than line breaks have no place in a letter.
                let clean: String = t.replace("\r\n", "\n").chars().filter(|c| *c == '\n' || !c.is_control()).collect();
                got.insert(k, clean);
            }
            Some(_) => return Err(CmdError::Params(format!("`{k}` must be text"))),
        }
    }
    if got.is_empty() {
        s.push_ui_request(json!({"open": "letterWizard"}));
        return Ok(json!({"opened": true}));
    }
    let mut take = |k: &str| got.remove(k).unwrap_or_default();
    let f = crate::sample::LetterFields {
        sender_name: take("senderName"),
        return_address: take("returnAddress"),
        date: take("date"),
        mailing_instructions: take("mailingInstructions"),
        recipient_name: take("recipientName"),
        recipient_address: take("recipientAddress"),
        attention: take("attention"),
        subject: take("subject"),
        salutation: take("salutation"),
        body: take("body"),
        closing: take("closing"),
        sender_title: take("senderJobTitle"),
        sender_company: take("senderCompany"),
        initials: take("senderInitials"),
        enclosures: take("enclosures"),
        cc: take("cc"),
    };
    let mut doc = crate::sample::letter_from(&f);
    if let Some(lang) = &s.editing_lang {
        std::sync::Arc::make_mut(&mut doc.styles).default_chr.lang = Some(lang.clone());
    }
    add_new(s, doc, v)?;
    let mut r = sel_result(s)?;
    if let Some(o) = r.as_object_mut() {
        o.insert("opened".into(), json!(false));
    }
    Ok(r)
}

/// Show Repairs: what reading the document repaired or left out.
fn show_repairs(s: &mut Session, _: &Value) -> CmdResult {
    Ok(json!({"repairs": s.doc.repairs}))
}

/// Fonts Doc4Me has no metrics for that a document may use; when one isn't installed the bundled
/// Sarabun draws it at its own size, so lines and pages can break differently, and the user is
/// told when the document opens. Compared without spaces or case.
const UNMATCHED_FONTS: &[&str] = &["thsarabunit๙", "thsarabunit9"];

/// The [`UNMATCHED_FONTS`] the document uses (in its styles or its text) that aren't installed,
/// each once, spelled as the document first spells it.
pub fn unmatched_fonts(doc: &Document) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut note = |name: &Option<String>| {
        let Some(name) = name.as_deref() else { return };
        let key: String = name.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect();
        if UNMATCHED_FONTS.contains(&key.as_str())
            && !found.iter().any(|f| f.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).eq(key.chars()))
            && doc4me_fonts::word::resolve(name, false, false).substituted
        {
            found.push(name.trim().to_string());
        }
    };
    let mut chr = |c: &doc4me_doc::props::CharProps| {
        note(&c.font);
        note(&c.font_cs);
        note(&c.font_ea);
    };
    chr(&doc.styles.default_chr);
    for st in &doc.styles.styles {
        chr(&st.chr);
    }
    let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|id| StoryRef::Part(*id)));
    for story in stories {
        for path in doc.para_paths(story) {
            if let Some(para) = doc.para(story, &path) {
                for run in &para.runs {
                    chr(&run.props);
                }
            }
        }
    }
    found
}

/// Normalized document font identifier (case and spaces aside).
fn font_key(n: &str) -> String {
    n.chars().filter(|c| !c.is_whitespace()).flat_map(char::to_lowercase).collect()
}

fn note_document_font(found: &mut Vec<String>, name: Option<&str>) {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty() && !n.starts_with('+')) else { return };
    let key = font_key(name);
    if !found.iter().any(|f| font_key(f) == key) {
        found.push(name.to_string());
    }
}

fn graphic_fonts(graphic: &doc4me_doc::graphic::Graphic, found: &mut Vec<String>) {
    for item in &graphic.items {
        if let doc4me_doc::graphic::GraphicItem::Text { font, .. } = item {
            note_document_font(found, font.as_deref());
        }
    }
}

fn math_fonts(nodes: &[doc4me_doc::math::MNode], found: &mut Vec<String>) {
    use doc4me_doc::math::MNode as N;
    for node in nodes {
        match node {
            N::Run(run) => {
                note_document_font(found, run.font.as_deref());
            }
            N::Frac { num, den, .. } => {
                math_fonts(num, found);
                math_fonts(den, found);
            }
            N::Script { base, sub, sup, .. } => {
                math_fonts(base, found);
                math_fonts(sub, found);
                math_fonts(sup, found);
            }
            N::Rad { deg, e, .. } => {
                math_fonts(deg, found);
                math_fonts(e, found);
            }
            N::Nary { sub, sup, e, .. } => {
                math_fonts(sub, found);
                math_fonts(sup, found);
                math_fonts(e, found);
            }
            N::Delim { elems, .. } => {
                for elem in elems {
                    math_fonts(elem, found);
                }
            }
            N::Func { name, e } => {
                math_fonts(name, found);
                math_fonts(e, found);
            }
            N::Lim { e, lim, .. } => {
                math_fonts(e, found);
                math_fonts(lim, found);
            }
            N::Acc { e, .. } | N::Bar { e, .. } | N::BorderBox { e, .. } | N::Boxed { e } | N::GroupChr { e, .. } | N::Phant { e, .. } => {
                math_fonts(e, found)
            }
            N::EqArr { rows } => {
                for row in rows {
                    math_fonts(row, found);
                }
            }
            N::Matrix { rows, .. } => {
                for row in rows {
                    for cell in row {
                        math_fonts(cell, found);
                    }
                }
            }
        }
    }
}

fn object_fonts(object: &doc4me_doc::InlineObject, found: &mut Vec<String>) {
    match object {
        doc4me_doc::InlineObject::Graphic { graphic, .. } => graphic_fonts(graphic, found),
        doc4me_doc::InlineObject::Equation { math, .. } => math_fonts(&math.nodes, found),
        doc4me_doc::InlineObject::Group { children, .. } => {
            for child in children {
                object_fonts(&child.obj, found);
            }
        }
        _ => {}
    }
}

/// Every font name used by the theme, styles, text runs, graphic labels and math runs in all
/// stories, including paragraph marks: the first spelling of each (case and spaces aside).
fn document_fonts(doc: &Document) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    note_document_font(&mut found, Some(&doc.settings.major_font));
    note_document_font(&mut found, Some(&doc.settings.minor_font));
    let chr = |c: &doc4me_doc::props::CharProps, found: &mut Vec<String>| {
        for f in [&c.font, &c.font_cs, &c.font_ea] {
            note_document_font(found, f.as_deref());
        }
    };
    chr(&doc.styles.default_chr, &mut found);
    for st in &doc.styles.styles {
        chr(&st.chr, &mut found);
    }
    let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|id| StoryRef::Part(*id)));
    for story in stories {
        for path in doc.para_paths(story) {
            if let Some(para) = doc.para(story, &path) {
                chr(&para.mark, &mut found);
                for run in &para.runs {
                    chr(&run.props, &mut found);
                }
                for object in &para.objects {
                    object_fonts(object, &mut found);
                }
            }
        }
    }
    found
}

fn fix_font(name: &mut Option<String>, swap: &[(String, String)], converted: &mut usize) {
    if let Some(sub) = name.as_deref().and_then(|x| swap.iter().find(|(k, _)| *k == font_key(x))).map(|(_, sub)| sub.clone()) {
        *name = Some(sub);
        *converted += 1;
    }
}

fn fix_char_props(c: &mut doc4me_doc::props::CharProps, fix: &mut dyn FnMut(&mut Option<String>, &mut usize), converted: &mut usize) {
    fix(&mut c.font, converted);
    fix(&mut c.font_cs, converted);
    fix(&mut c.font_ea, converted);
}

fn convert_math_fonts(nodes: &mut [doc4me_doc::math::MNode], fix: &mut dyn FnMut(&mut Option<String>, &mut usize), converted: &mut usize) {
    use doc4me_doc::math::MNode as N;
    for node in nodes {
        match node {
            N::Run(run) => fix(&mut run.font, converted),
            N::Frac { num, den, .. } => {
                convert_math_fonts(num, fix, converted);
                convert_math_fonts(den, fix, converted);
            }
            N::Script { base, sub, sup, .. } => {
                convert_math_fonts(base, fix, converted);
                convert_math_fonts(sub, fix, converted);
                convert_math_fonts(sup, fix, converted);
            }
            N::Rad { deg, e, .. } => {
                convert_math_fonts(deg, fix, converted);
                convert_math_fonts(e, fix, converted);
            }
            N::Nary { sub, sup, e, .. } => {
                convert_math_fonts(sub, fix, converted);
                convert_math_fonts(sup, fix, converted);
                convert_math_fonts(e, fix, converted);
            }
            N::Delim { elems, .. } => {
                for elem in elems {
                    convert_math_fonts(elem, fix, converted);
                }
            }
            N::Func { name, e } => {
                convert_math_fonts(name, fix, converted);
                convert_math_fonts(e, fix, converted);
            }
            N::Lim { e, lim, .. } => {
                convert_math_fonts(e, fix, converted);
                convert_math_fonts(lim, fix, converted);
            }
            N::Acc { e, .. } | N::Bar { e, .. } | N::BorderBox { e, .. } | N::Boxed { e } | N::GroupChr { e, .. } | N::Phant { e, .. } => {
                convert_math_fonts(e, fix, converted)
            }
            N::EqArr { rows } => {
                for row in rows {
                    convert_math_fonts(row, fix, converted);
                }
            }
            N::Matrix { rows, .. } => {
                for row in rows {
                    for cell in row {
                        convert_math_fonts(cell, fix, converted);
                    }
                }
            }
        }
    }
}

fn convert_object_fonts(object: &mut doc4me_doc::InlineObject, fix: &mut dyn FnMut(&mut Option<String>, &mut usize), converted: &mut usize) {
    match object {
        doc4me_doc::InlineObject::Graphic { .. } => {
            // Chart/SmartArt package markup is preserved opaquely and the DOCX writer doesn't
            // serialize edits to GraphicItem text. Keep these fonts visible as unresolved rather
            // than claiming a permanent conversion that saving would discard.
        }
        doc4me_doc::InlineObject::Equation { math, .. } => {
            let before = *converted;
            convert_math_fonts(&mut math.nodes, fix, converted);
            if *converted != before {
                // Other equation edits invalidate retained OMML for the same reason: the writer
                // must serialize the edited model instead of copying stale source XML.
                math.omml.clear();
            }
        }
        doc4me_doc::InlineObject::Group { children, .. } => {
            for child in children {
                convert_object_fonts(&mut child.obj, fix, converted);
            }
        }
        _ => {}
    }
}

fn font_substitution_rows(doc: &Document) -> Vec<(String, String)> {
    document_fonts(doc)
        .into_iter()
        .filter_map(|font| {
            let fallback = doc4me_fonts::word::substitute_for(&font)?;
            let key = font.trim().to_lowercase();
            let substitute = doc
                .font_aliases
                .get(&key)
                .filter(|alias| !alias.alternate.trim().is_empty())
                .map(|alias| doc4me_fonts::word::substitute_for(&alias.alternate).unwrap_or_else(|| alias.alternate.clone()))
                .unwrap_or(fallback);
            Some((font, substitute))
        })
        .collect()
}

/// `file.fontSubstitution`.
fn font_substitution(s: &mut Session, v: &Value) -> CmdResult {
    let fonts = font_substitution_rows(&s.doc);
    let wanted: Vec<String> = v.get("convert").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(font_key).collect();
    let swap: Vec<(String, String)> =
        fonts.iter().filter(|(f, _)| wanted.contains(&font_key(f))).map(|(f, sub)| (font_key(f), sub.clone())).collect();
    let mut converted = 0;
    if !swap.is_empty() {
        let mut fix = |name: &mut Option<String>, n: &mut usize| fix_font(name, &swap, n);
        for f in [&mut s.doc.settings.major_font, &mut s.doc.settings.minor_font] {
            let mut o = Some(f.clone());
            fix(&mut o, &mut converted);
            *f = o.unwrap_or_default();
        }
        fix_char_props(&mut std::sync::Arc::make_mut(&mut s.doc.styles).default_chr, &mut fix, &mut converted);
        for st in &mut std::sync::Arc::make_mut(&mut s.doc.styles).styles {
            fix_char_props(&mut st.chr, &mut fix, &mut converted);
        }
        let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|id| StoryRef::Part(*id))).collect();
        for story in stories {
            for path in s.doc.para_paths(story) {
                let para = s.doc.para_mut(story, &path)?;
                fix_char_props(&mut para.mark, &mut fix, &mut converted);
                for run in &mut para.runs {
                    fix_char_props(&mut run.props, &mut fix, &mut converted);
                }
                for object in &mut para.objects {
                    convert_object_fonts(object, &mut fix, &mut converted);
                }
                para.touch();
            }
        }
        s.relayout();
    }
    let left: Vec<Value> = font_substitution_rows(&s.doc).into_iter().map(|(f, sub)| json!({"font": f, "substitute": sub})).collect();
    Ok(json!({"fonts": left, "converted": converted}))
}

/// A save (not a copy) to the file `name` while the document has a password: only the formats
/// [`crate::io::can_encrypt`] names keep it, so any other is refused, writing nothing.
pub fn check_keeps_password(s: &Session, name: &str) -> Result<(), String> {
    if s.password.is_none() || crate::io::can_encrypt(name) {
        return Ok(());
    }
    let ext = std::path::Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    Err(format!(".{ext} files can't keep the document's password: remove it first (Encrypt with Password), or write a copy (\"copy\": true)"))
}

/// File › Info › Protect Document › Encrypt with Password: the password Word documents are saved
/// with from now on, or none.
fn encrypt(s: &mut Session, v: &Value) -> CmdResult {
    let password = match v.get("password") {
        Some(Value::Null) => None,
        Some(Value::String(pw)) if pw.is_empty() => None,
        Some(Value::String(pw)) => {
            doc4me_docx::check_password(pw).map_err(|e| CmdError::Params(e.to_string()))?;
            Some(crate::io::Password::new(pw))
        }
        _ => return Err(CmdError::Params("`password` must be a string, or null to remove the password".into())),
    };
    if password != s.password {
        if password.is_some() {
            s.clear_recovery_before_password()?;
        }
        s.password = password;
        s.dirty = true;
    }
    Ok(json!({"encrypted": s.password.is_some()}))
}

/// `file.close`: close the window, saving first with `save`.
fn close(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "save") == Some(true) && s.dirty {
        if s.path.is_none() {
            return Err(CmdError::Failed("the document has no file yet: save it with a `path` first".into()));
        }
        save(s, &json!({}))?;
        if s.dirty {
            return Err(CmdError::Failed("this format doesn't keep the whole document: save it as a document first, or pass \"force\": true".into()));
        }
    }
    s.push_ui_request(json!({"close": true}));
    sel_result(s)
}

/// `file.closeDocument`: close an open document here, without asking (the app asks first when the
/// user closes the one it shows).
fn close_document(s: &mut Session, v: &Value) -> CmdResult {
    let id = match v.get("id").filter(|x| !x.is_null()) {
        None => s.document_id(),
        Some(x) => x.as_u64().ok_or_else(|| CmdError::Params("`id` must be an open document's id".into()))?,
    };
    if s.document_dirty(id) && p::bool(v, "force") != Some(true) {
        return Err(CmdError::Failed("the document has unsaved changes: save it first, or pass \"force\": true to discard them".into()));
    }
    s.close_document(id)?;
    Ok(json!({"closed": id, "active": s.document_id(), "documents": super::view::documents(s)}))
}

/// Formats that keep the document, so a save in one makes that file the document's own.
const DOCUMENT_EXTS: [&str; 10] = ["docx", "docm", "dotx", "dotm", "odt", "ott", "fodt", "rtf", "json", "xml"];
/// `format` of a save to .xml: Word 2003 XML Document.
pub const FORMAT_WORD_2003: &str = "wordml2003";
/// `format` of a save to .xml: Word XML Document (Flat OPC).
pub const FORMAT_FLAT_OPC: &str = "flatopc";

fn save(s: &mut Session, v: &Value) -> CmdResult {
    // A copy is written and nothing else: the document keeps its own file, unsaved changes and
    // save stamps. It never opens the Save As picker, whose answer would adopt the file.
    let as_copy = p::bool(v, "copy") == Some(true);
    if as_copy && p::str(v, "path").is_none() {
        return Err(CmdError::Params("`copy` needs a `path`: the copy has to go somewhere".into()));
    }
    let new_password = v.get("password").filter(|pw| !pw.is_null());
    if as_copy && new_password.is_some() {
        return Err(CmdError::Params("`password` changes the document's own saves, so it can't come with `copy` (use file.encrypt)".into()));
    }
    let path = match p::str(v, "path").map(std::path::PathBuf::from).or_else(|| s.path.clone()) {
        Some(p) => p,
        None => {
            s.push_ui_request(json!({"open": "saveAs"}));
            return Ok(json!({"saved": false}));
        }
    };
    // Never over the file of another open document, whose own next save would undo this one.
    if s.path.as_deref() != Some(path.as_path()) && s.find_open(&path).is_some_and(|id| id != s.document_id()) {
        return Err(CmdError::Failed(format!("{} is open: close that document first, or save under another name", path.display())));
    }
    let ext = crate::io::ext_of(&path.to_string_lossy());
    let mut opts = export_options(s, v);
    match v.get("format").filter(|f| !f.is_null()) {
        // Saving over a Word 2003 XML file (one opened as such, say) keeps its format.
        None => opts.word2003 = ext == "xml" && crate::io::is_word_2003_file(&path),
        Some(f) if ext == "xml" && f.as_str() == Some(FORMAT_WORD_2003) => opts.word2003 = true,
        Some(f) if ext == "xml" && f.as_str() == Some(FORMAT_FLAT_OPC) => {}
        Some(_) => {
            return Err(CmdError::Params(format!("`format` is \"{FORMAT_WORD_2003}\" or \"{FORMAT_FLAT_OPC}\", and only for an .xml file")));
        }
    }
    if p::bool(v, "strict") == Some(true) {
        let page = match ext.as_str() {
            "pdf" => None,
            "png" => Some(0),
            _ => return Err(CmdError::Params("`strict` applies to a .pdf or .png output only".into())),
        };
        require_strict(s, opts.clone(), page)?;
    }
    // AutoSave never writes over the document's own file once another program changed it. Checked
    // here so a changed file costs no serializing, and again just before the bytes replace it.
    let radio_warning = radio_export_warning(&s.doc, &path.to_string_lossy(), v).map_err(CmdError::Params)?;
    if radio_warning.is_some() && (p::bool(v, "ifUnchanged") == Some(true) || s.path.as_deref().is_some_and(|open| same_file(open, &path))) {
        return Err(CmdError::Params("Export the radio choices to a separate file.".into()));
    }
    let conditional = p::bool(v, "ifUnchanged") == Some(true) && s.path.as_deref() == Some(path.as_path());
    let unchanged = if conditional { s.disk_stamp } else { None };
    if conditional && (unchanged.is_none() || crate::io::file_stamp(&path) != unchanged) {
        return Err(CmdError::Failed(crate::io::changed_on_disk(&path)));
    }
    if let Some(pw) = new_password {
        let Some(pw) = pw.as_str().filter(|pw| !pw.is_empty()) else {
            return Err(CmdError::Params("`password` must be a non-empty string (file.encrypt removes a password)".into()));
        };
        if !crate::io::can_encrypt(&path.to_string_lossy()) {
            return Err(CmdError::Params(
                "only Word documents (.docx, .docm, .dotx, .dotm) and OpenDocument text (.odt, .ott) can be saved with a password".into(),
            ));
        }
        doc4me_docx::check_password(pw).map_err(|e| CmdError::Params(e.to_string()))?;
    }
    // A save in a format that doesn't keep everything (plain text, a page image) is a copy, except
    // over the document's own file: a note.txt opened and saved is saved. A Markdown file saved as
    // another one loses nothing its own save wouldn't: it moves there.
    let own_file = s.path.as_deref() == Some(path.as_path());
    let markdown = super::md_source::is_markdown_file;
    let saves_document = own_file || DOCUMENT_EXTS.contains(&ext.as_str()) || (markdown(&path) && s.path.as_deref().is_some_and(markdown));
    // No save but a copy puts the document on disk without its password.
    if !as_copy {
        check_keeps_password(s, &path.to_string_lossy()).map_err(CmdError::Params)?;
    }
    if let Some(pw) = new_password.and_then(Value::as_str) {
        s.clear_recovery_before_password()?;
        s.password = Some(crate::io::Password::new(pw));
    }
    // Undone if the write fails, or for a copy: the stamps belong to a save that happened.
    let before =
        (s.doc.settings.zoom, s.doc.core.last_modified_by.clone(), s.doc.core.created.clone(), s.doc.core.modified.clone(), s.doc.core.revision);
    s.stamp_save();
    let password = s.password.as_ref().map(crate::io::Password::as_str);
    let encrypted = password.is_some() && crate::io::can_encrypt(&path.to_string_lossy());
    // A Markdown file's own text goes back as it is while it still says what the document holds;
    // once it doesn't (an edit in the formatted view), the document is written out again.
    let exact = super::md_source::text_to_save(s, &path, opts.markup);
    let rewritten = exact.is_none() && !s.md_file.is_empty() && markdown(&path);
    let written = match &exact {
        Some(text) => crate::io::write_unchanged(&path, text.as_bytes(), unchanged),
        None => crate::io::save_path_unchanged(&path, &s.doc_to_save(), password, &opts, unchanged),
    };
    if written.is_err() || as_copy || !saves_document {
        (s.doc.settings.zoom, s.doc.core.last_modified_by, s.doc.core.created, s.doc.core.modified, s.doc.core.revision) = before;
    }
    let stamp = written.map_err(CmdError::Failed)?;
    if let Some(report) = crate::embed_fonts::take_report() {
        s.status = report;
    }
    let mut result = json!({"saved": true, "path": path.to_string_lossy(), "encrypted": encrypted});
    if let Some(warning) = radio_warning {
        result["warning"] = json!(warning);
    }
    if ext == "pdf" && p::bool(v, "metricFontNotices") == Some(true) {
        result["metricFontNotices"] = json!(font_substitution_rows(&s.doc));
    }
    if as_copy {
        if own_file {
            s.disk_stamp = stamp;
        }
        result["copy"] = json!(true);
    } else if saves_document {
        // What the file holds now.
        s.md_file = super::md_source::FileText::saved(exact.filter(|_| markdown(&path)));
        s.path = Some(path);
        s.disk_stamp = stamp;
        s.dirty = false;
    }
    if !as_copy {
        result["rewritten"] = json!(rewritten);
    }
    Ok(result)
}

fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b || a.canonicalize().is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// Radio groups have no form in Word or RTF files: saving a document that has them as one is
/// refused, before anything changes. A separate Word copy may hold them as locked labels once
/// that is asked for; the warning to show is returned.
pub fn radio_export_warning(doc: &doc4me_doc::Document, name: &str, params: &Value) -> Result<Option<&'static str>, String> {
    let ext = crate::io::ext_of(name);
    let word_package = crate::io::is_word_package(&ext);
    if !(word_package || matches!(ext.as_str(), "xml" | "rtf")) || !doc.has_radio_controls() {
        return Ok(None);
    }
    if word_package && p::bool(params, "copy") == Some(true) && p::bool(params, "flattenRadioControls") == Some(true) {
        return Ok(Some("Radio choices in the Word copy are locked labels. Save as ODT to keep editable groups."));
    }
    let what = if ext == "rtf" { "RTF files" } else { "Word files" };
    Err(format!(
        "{what} cannot keep editable radio groups. Save as ODT, or use File › Export to make a .docx copy with locked radio choices (automation: set `copy` and `flattenRadioControls`)."
    ))
}

fn save_as(s: &mut Session, v: &Value) -> CmdResult {
    if p::str(v, "path").is_none() {
        s.push_ui_request(json!({"open": "saveAs"}));
        return Ok(json!({"saved": false}));
    }
    save(s, v)
}

/// How a copy is written: Print Markup from the command's `markup`, else the File › Print
/// setting (`file.printMarkup`); comments as Track Changes Options show them.
pub fn export_options(s: &Session, v: &Value) -> crate::io::ExportOptions {
    let markup = p::bool(v, "markup").unwrap_or(s.prefs.print_markup);
    crate::io::ExportOptions {
        markup,
        comments: markup && s.prefs.markup.comments,
        word2003: false,
        flatten_radio_controls: p::bool(v, "flattenRadioControls") == Some(true),
        revisions: s.prefs.markup.clone(),
        numeral: s.resolved_numeral(),
        file_names: s.layout_names(),
    }
}

fn strict_report(s: &mut Session, v: &Value) -> CmdResult {
    let page = p::u64(v, "page").map(p::page_index);
    Ok(export_diagnostics(s, export_options(s, v), page)?.1)
}

fn require_strict(s: &Session, options: crate::io::ExportOptions, page: Option<usize>) -> Result<(), CmdError> {
    let (passed, report) = export_diagnostics(s, options, page)?;
    if passed { Ok(()) } else { Err(CmdError::Failed(format!("strict export: {}", crate::strict::lines_from_json(&report).join("; ")))) }
}

fn export_diagnostics(s: &Session, options: crate::io::ExportOptions, page: Option<usize>) -> Result<(bool, Value), CmdError> {
    use doc4me_layout::display::{DisplayOptions, Draw, page_display};
    use std::collections::BTreeMap;
    let pdf = page.is_none();
    let (output, pdf_layout);
    let raster_layout;
    let shown = s.output_doc();
    let (doc, layout) = if pdf {
        let opts = doc4me_pdf::PdfOptions {
            include_markup: options.markup,
            comments: options.comments,
            revisions: options.revisions.clone(),
            numeral: options.numeral,
            file_names: options.file_names.clone(),
            ..Default::default()
        };
        (output, pdf_layout) = doc4me_pdf::prepare_export(&shown, &opts);
        (&output, &pdf_layout)
    } else {
        raster_layout = s.export_layout_of(&shown, options.markup);
        (&*shown, raster_layout.as_ref())
    };
    let pages = match page {
        Some(n) => std::slice::from_ref(layout.pages.get(n).ok_or_else(|| CmdError::Params(format!("no page {}", n.saturating_add(1))))?),
        None => layout.pages.as_slice(),
    };
    let display =
        DisplayOptions { markup: page.is_some() || options.markup, dim_header: false, revisions: options.revisions.clone(), ..Default::default() };
    let mut glyphs = BTreeMap::<char, u64>::new();
    let mut pictures = BTreeMap::<String, Option<&str>>::new();
    // The characters each metafile picture's text lacks, found once a picture.
    let mut drawings = std::collections::HashMap::<String, BTreeMap<char, u64>>::new();
    let missing = |id: u32| id == 0 || (pdf && id > u32::from(u16::MAX));
    let mut unidentified = 0u64;
    for page in pages {
        // Letters with text effects are drawn from their outlines, their glyphs left invisible
        // beside them: those count too (a missing glyph has no outline to draw).
        let with_art = |draws: Vec<Draw>| {
            let art = draws.iter().any(|d| matches!(d, Draw::Art { .. }));
            draws.into_iter().map(move |d| (d, art))
        };
        let mut pending: Vec<(Draw, bool)> = with_art(page_display(doc, page, &display)).collect();
        while let Some((draw, art)) = pending.pop() {
            match draw {
                Draw::Figure { draws, .. } => pending.extend(with_art(draws)),
                Draw::Glyphs { glyphs: drawn, text, ranges, alpha, .. } if alpha > 0.0 || art => {
                    for (i, _) in drawn.iter().enumerate().filter(|(_, (id, _, _))| missing(*id)) {
                        if let Some(chars) = ranges.get(i).and_then(|range| text.get(range.clone())).filter(|text| !text.is_empty()) {
                            for ch in chars.chars() {
                                *glyphs.entry(ch).or_default() += 1;
                            }
                        } else {
                            unidentified += 1;
                        }
                    }
                }
                Draw::Clip { items, .. } | Draw::Turned { items, .. } | Draw::Rotated { items, .. } => pending.extend(with_art(items)),
                Draw::Image { media, .. } => {
                    let lacks = drawings
                        .entry(media.clone())
                        .or_insert_with(|| doc.media.get(&media).map(|b| doc4me_layout::metafile_missing_chars(b, missing)).unwrap_or_default());
                    for (ch, n) in lacks.iter() {
                        let count = glyphs.entry(*ch).or_default();
                        *count = count.saturating_add(*n);
                    }
                    pictures.entry(media.clone()).or_insert_with(|| {
                        if pdf {
                            doc4me_pdf::picture_omission(doc, &media)
                        } else if !doc.media.contains_key(&media) {
                            Some("missing")
                        } else {
                            (!doc4me_render::can_render_picture(doc, &media)).then_some("undecodable")
                        }
                    });
                }
                _ => {}
            }
        }
    }
    // The watermark is drawn under the pages' own items.
    if !pages.is_empty()
        && let Some(wm) = doc.settings.watermark.as_ref().filter(|wm| wm.picture.is_none() && !wm.text.trim().is_empty())
    {
        let text: String = wm.text.chars().take(200).collect();
        let face = doc4me_fonts::word::resolve_for_text(&wm.font, &text).face;
        for g in doc4me_fonts::shape(&face, &text, &[], |c| c).iter().filter(|g| g.gid == 0) {
            if let Some(ch) = text.get(g.cluster..).and_then(|t| t.chars().next()) {
                *glyphs.entry(ch).or_default() += 1;
            }
        }
    }
    // So is the page's own picture. (The page image draws a raster one only.)
    let background = doc.settings.page_picture.as_ref().filter(|_| !pages.is_empty()).and_then(|pic| {
        let reason = if pdf {
            doc4me_pdf::picture_omission(doc, &pic.media)
        } else if !doc.media.contains_key(&pic.media) {
            Some("missing")
        } else {
            (!doc4me_render::can_render_background(doc, &pic.media)).then_some("undecodable")
        };
        reason.map(|reason| json!({"part": pic.media, "source_part": "background", "reason": reason}))
    });
    let imported = doc.missing_pictures.as_slice();
    let missing_pictures = pictures.iter().filter_map(|(key, reason)| reason.map(|reason| (key, reason))).collect::<Vec<_>>();
    let import_count = doc.missing_pictures_total.max(imported.len());
    let picture_count = import_count.saturating_add(missing_pictures.len()).saturating_add(usize::from(background.is_some()));
    let pictures_truncated = doc.missing_pictures_truncated || picture_count > 256;
    let passed = glyphs.is_empty() && picture_count == 0 && !pictures_truncated && unidentified == 0;
    let cap = 256;
    Ok((
        passed,
        json!({
            "schema": 1,
            "strict": if passed { "passed" } else { "failed" },
            "missing_glyphs": glyphs.iter().take(cap).map(|(ch, count)| json!({"cp": format!("U+{:04X}", *ch as u32), "count": count})).collect::<Vec<_>>(),
            "missing_pictures": imported.iter().map(|picture| json!(picture))
                .chain(missing_pictures.iter().map(|(key, reason)| json!({"part": format!("word/media/{key}"), "source_part": picture_story(doc, key), "reason": reason})))
                .chain(background).take(cap).collect::<Vec<_>>(),
            "total_missing_glyphs": glyphs.len(),
            "total_missing_pictures": picture_count,
            "unidentified_glyphs": unidentified,
            "glyphs_truncated": glyphs.len() > cap,
            "pictures_truncated": pictures_truncated,
            "truncated": glyphs.len() > cap || pictures_truncated
        }),
    ))
}

/// The kind of story the picture `media` is first found in, for a strict report.
fn picture_story(doc: &Document, media: &str) -> &'static str {
    use doc4me_doc::{InlineObject, PartKind};
    fn shows(o: &InlineObject, media: &str, depth: usize) -> bool {
        match o {
            InlineObject::Image { media: m, .. } => m == media,
            InlineObject::Group { children, .. } if depth < 32 => children.iter().any(|c| shows(&c.obj, media, depth.saturating_add(1))),
            _ => false,
        }
    }
    let within = |blocks: &[std::sync::Arc<doc4me_doc::Block>]| {
        let mut found = false;
        for b in blocks {
            doc4me_doc::edit::each_para(b, 0, &mut |p| found |= p.objects.iter().any(|o| shows(o, media, 0)));
        }
        found
    };
    if within(&doc.body) {
        return "document";
    }
    match doc.parts.values().find(|p| within(&p.blocks)).map(|p| p.kind) {
        Some(PartKind::Header) => "header",
        Some(PartKind::Footer) => "footer",
        Some(PartKind::Footnote) => "footnotes",
        Some(PartKind::Endnote) => "endnotes",
        Some(PartKind::Comment) => "comments",
        Some(PartKind::TextBox) => "text box",
        _ => "",
    }
}

fn export_png(s: &mut Session, v: &Value) -> CmdResult {
    // Only `.png` paths, so automation can't replace other files with page images
    // (WordCraft #3696).
    if !p::req_str(v, "path")?.to_ascii_lowercase().ends_with(".png") {
        return Err(CmdError::Params("path must end in .png".into()));
    }
    export_page(s, v, None)
}

fn export_jpeg(s: &mut Session, v: &Value) -> CmdResult {
    let quality = p::u64(v, "quality").unwrap_or(u64::from(crate::io_ext::JPEG_QUALITY)).clamp(1, 100) as u8;
    export_page(s, v, Some(quality))
}

/// Whether a page-image export of page `page` (from 1) has a page to draw: a caller that writes
/// several files checks this before the first.
pub fn has_page_to_export(s: &mut Session, page: u64) -> bool {
    let markup = export_options(s, &json!({})).markup;
    let doc = s.output_doc();
    s.export_layout_of(&doc, markup).pages.get(crate::p::page_index(page)).is_some()
}

/// Write one page as a picture: PNG, or JPEG at quality `jpeg` (on white, since JPEG has no
/// transparency).
fn export_page(s: &mut Session, v: &Value, jpeg: Option<u8>) -> CmdResult {
    let path = p::req_str(v, "path")?;
    let lower = path.to_ascii_lowercase();
    let path = if jpeg.is_some() && !lower.ends_with(".jpg") && !lower.ends_with(".jpeg") { format!("{path}.jpg") } else { path.to_string() };
    let page = crate::p::page_index(p::u64(v, "page").unwrap_or(1));
    let scale = p::f32(v, "scale").unwrap_or(2.0).clamp(0.1, 8.0);
    let options = export_options(s, v);
    if p::bool(v, "strict") == Some(true) {
        require_strict(s, options.clone(), Some(page))?;
    }
    let doc = s.output_doc();
    let l = s.export_layout_of(&doc, options.markup);
    let pg = l.pages.get(page).ok_or_else(|| CmdError::Params(format!("no page {}", page + 1)))?;
    let img = doc4me_render::render_page(&doc, pg, scale, &crate::io_ext::page_image_options(&options));
    let (bytes, format) = match jpeg {
        Some(q) => (img.to_jpeg(q), "JPEG"),
        None => (img.to_png(), "PNG"),
    };
    if bytes.is_empty() {
        return Err(CmdError::Failed(format!("{path}: the page image ({}×{} px) couldn't be encoded as {format}", img.width, img.height)));
    }
    crate::io::write_file(&path, &bytes).map_err(CmdError::Failed)?;
    Ok(json!({"path": path, "width": img.width, "height": img.height, "bytes": bytes.len()}))
}

fn properties(s: &mut Session, v: &Value) -> CmdResult {
    let c = &mut s.doc.core;
    let set = |dst: &mut String, k: &str| {
        if let Some(x) = p::str(v, k) {
            // A copied manual line break is `\n` (#3383).
            *dst = p::line_feeds(x);
        }
    };
    set(&mut c.title, "title");
    set(&mut c.subject, "subject");
    set(&mut c.creator, "author");
    set(&mut c.keywords, "keywords");
    set(&mut c.description, "comments");
    set(&mut c.category, "category");
    if let Some(custom) = v.get("custom") {
        let Some(m) = custom.as_object() else {
            return Err(CmdError::Params("`custom` must be an object of name → string or null".into()));
        };
        // Removals first: a case-only rename sends the old spelling as null and the new one with
        // its value, and names match case-insensitively.
        for (name, _) in m.iter().filter(|(_, val)| val.is_null()) {
            s.doc.remove_custom_prop(name);
        }
        for (name, val) in m.iter().filter(|(_, val)| !val.is_null()) {
            if name.trim().is_empty() || name.chars().count() > MAX_CUSTOM_NAME {
                return Err(CmdError::Params(format!("custom property names are 1–{MAX_CUSTOM_NAME} characters")));
            }
            let bad =
                || CmdError::Params(format!("custom property `{name}` must be text (≤ {MAX_CUSTOM_VALUE} bytes), a linked text value, or null"));
            let (value, target) = match val {
                Value::String(x) => (x.as_str(), None),
                Value::Object(o) if o.keys().all(|k| k == "value" || k == "linkTarget") => {
                    let value = o.get("value").and_then(Value::as_str).ok_or_else(bad)?;
                    let target = match o.get("linkTarget") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(t)) if t.len() <= MAX_CUSTOM_VALUE => Some(t.clone()).filter(|t| !t.is_empty()),
                        Some(_) => return Err(bad()),
                    };
                    (value, Some(target))
                }
                _ => return Err(bad()),
            };
            let value = p::line_feeds(value);
            let value = value.as_str();
            if value.len() > MAX_CUSTOM_VALUE {
                return Err(bad());
            }
            s.doc.set_custom_prop(name, value);
            if let Some(target) = target
                && let Some(prop) = s.doc.custom_props.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name))
            {
                prop.link_target = target;
            }
        }
    }
    let mut out = serde_json::to_value(&s.doc.core).unwrap_or(Value::Null);
    if let Some(o) = out.as_object_mut() {
        o.insert("custom".into(), serde_json::to_value(&s.doc.custom_props).unwrap_or(Value::Null));
    }
    Ok(out)
}

/// Longest custom property name (Word's limit).
pub const MAX_CUSTOM_NAME: usize = 255;
/// Largest custom property value we accept from a command.
pub const MAX_CUSTOM_VALUE: usize = 1024 * 1024;

fn info(s: &mut Session, _: &Value) -> CmdResult {
    let l = s.layout();
    Ok(json!({
        "path": s.path.as_ref().map(|p| p.to_string_lossy().to_string()),
        "dirty": s.dirty,
        "pages": l.pages.len(),
        "words": s.word_count(),
        "paragraphs": s.doc.paragraph_count(),
        "properties": s.doc.core,
        "trackChanges": s.doc.settings.track_changes,
        "comments": s.doc.comments.len(),
        "sections": s.doc.sections().len(),
        "encrypted": s.password.is_some(),
        "layoutMs": l.ms,
    }))
}

/// Deepest nested tables, and most fields, `document.inspect` lists for one story.
const MAX_STORY_DEPTH: usize = 16;
const MAX_STORY_FIELDS: usize = 1000;

/// The fields of a story's paragraphs, tables included: the code, the result stored with it, and
/// whether the page shows a value of its own. A header or footer's text carries the
/// stored result of a page field (`1` for a PAGE, the page count when it was inserted for a
/// NUMPAGES); each page shows its own, as the layout draws it. A STYLEREF counts too: the layout
/// looks its text up from the page it lands on. False when a limit cut the list short.
fn story_fields(blocks: &doc4me_doc::Blocks, depth: usize, out: &mut Vec<Value>) -> bool {
    if depth > MAX_STORY_DEPTH {
        return false;
    }
    for b in blocks {
        match &**b {
            Block::Para(p) => {
                for o in &p.objects {
                    if let doc4me_doc::para::InlineObject::Field { instr, result, .. } = o {
                        if out.len() >= MAX_STORY_FIELDS {
                            return false;
                        }
                        out.push(field_json(instr, result));
                    }
                }
            }
            Block::Table(t) => {
                for cell in t.rows.iter().flat_map(|r| &r.cells) {
                    if !story_fields(&cell.blocks, depth + 1, out) {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// The range fields of `story` (a `FieldStart` … `FieldEnd` pair: what the DOCX reader makes of a
/// field whose result has tracked changes of its own or spans paragraphs, and of every TOC),
/// listed as [`story_fields`] lists inline ones, after them; the result is the text between the
/// markers as it is, at most [`MAX_RANGE_RESULT`] characters of it (`resultTruncated` when it is
/// cut: a bibliography or a long TOC). False when a limit cut the list short.
fn range_fields(doc: &Document, story: StoryRef, out: &mut Vec<Value>) -> bool {
    for r in doc.field_ranges(story) {
        if out.len() >= MAX_STORY_FIELDS {
            return false;
        }
        let from = doc4me_doc::Pos { off: r.start.off.saturating_add(doc4me_doc::para::OBJ.len_utf8()), ..r.start.clone() };
        let text = doc.copy_range(&from, &r.end).plain_text();
        let mut chars = text.chars().filter(|c| *c != doc4me_doc::para::OBJ);
        let result: String = chars.by_ref().take(MAX_RANGE_RESULT).collect();
        let mut field = field_json(&r.instr, &result);
        if chars.next().is_some() {
            field["resultTruncated"] = json!(true);
        }
        out.push(field);
    }
    true
}

/// Longest result `document.inspect` gives a range field, in characters.
const MAX_RANGE_RESULT: usize = 2000;

/// A field as `document.inspect` lists it: its code, its stored result, and whether each page
/// shows a value of its own.
fn field_json(instr: &str, result: &str) -> Value {
    let name = doc4me_layout::fields::field_name(instr);
    let per_page = matches!(name.as_str(), "PAGE" | "NUMPAGES" | "SECTIONPAGES" | "SECTION" | "PAGEREF" | "STYLEREF");
    json!({"code": instr.trim(), "result": result, "perPage": per_page})
}

/// Add the effective language over nonempty stored text ranges, including unformatted runs.
fn inspect_languages(doc: &doc4me_doc::Document, p: &doc4me_doc::Paragraph, block: &mut Value) {
    let mut ranges = p.run_ranges().filter(|(range, _)| !range.is_empty());
    let languages: Vec<_> = ranges
        .by_ref()
        .take(50)
        .filter_map(|(range, props)| {
            let lang = doc.styles.resolve_char(p.props.style.as_deref(), props).lang?;
            Some(json!({"start": range.start, "end": range.end, "lang": lang}))
        })
        .collect();
    if !languages.is_empty() {
        block["languageRuns"] = Value::Array(languages);
    }
    if ranges.next().is_some() {
        block["languageRunsTruncated"] = json!(true);
    }
}

/// Structure for agents: blocks with text and formatting summary, selection, stats.
fn inspect(s: &mut Session, v: &Value) -> CmdResult {
    let with_text = p::bool(v, "text").unwrap_or(true);
    let mut blocks = Vec::new();
    for (i, b) in s.doc.body.iter().enumerate().take(2000) {
        match &**b {
            Block::Para(p) => {
                let style = p.props.style.clone().unwrap_or_else(|| "Normal".into());
                let mut o = json!({"index": i, "type": "paragraph", "style": style, "len": p.len()});
                if with_text {
                    o["text"] = json!(p.plain_text());
                }
                if let Some(n) = p.props.numbering.filter(|n| n.num != 0) {
                    o["list"] = json!({"num": n.num, "level": n.level});
                }
                if !p.props.is_empty() {
                    o["props"] = serde_json::to_value(&p.props).unwrap_or(Value::Null);
                }
                let runs: Vec<Value> = p
                    .run_ranges()
                    .filter(|(_, c)| !c.is_empty())
                    .map(|(r, c)| json!({"start": r.start, "end": r.end, "props": c}))
                    .take(50)
                    .collect();
                if !runs.is_empty() {
                    o["runs"] = json!(runs);
                }
                if !p.objects.is_empty() {
                    // Each with where it is: positions count an object as one placeholder character,
                    // while `text` has the text it shows instead (a field's result) or nothing, so
                    // without these nothing says where in the paragraph a piece of `text` is.
                    // `off` is its position; `textAt` and `textLen` are the place and length of what
                    // it shows in `text`. All in UTF-8 bytes, as positions are.
                    let placeholder = doc4me_doc::para::OBJ.len_utf8();
                    let mut shown_before = 0;
                    let objects: Vec<Value> = p
                        .objects_with_offsets()
                        .enumerate()
                        .map(|(k, (off, ob))| {
                            let shown = ob.plain_text().len();
                            let mut j = serde_json::to_value(ob).unwrap_or(Value::Null);
                            if let Some(m) = j.as_object_mut() {
                                m.insert("off".into(), json!(off));
                                m.insert("textAt".into(), json!(off - k * placeholder + shown_before));
                                m.insert("textLen".into(), json!(shown));
                            }
                            shown_before += shown;
                            j
                        })
                        .collect();
                    o["objects"] = json!(objects);
                }
                if p.section.is_some() {
                    o["sectionBreak"] = json!(true);
                }
                inspect_languages(&s.doc, p, &mut o);
                blocks.push(o);
            }
            Block::Table(t) => {
                let cells: Vec<Vec<String>> = t
                    .rows
                    .iter()
                    .map(|r| {
                        r.cells
                            .iter()
                            .map(|c| c.blocks.iter().filter_map(|b| b.as_para().map(|p| p.plain_text())).collect::<Vec<_>>().join("\n"))
                            .collect()
                    })
                    .collect();
                blocks.push(json!({"index": i, "type": "table", "rows": t.rows.len(), "cols": t.cols(), "style": t.props.style, "cells": cells}));
            }
        }
    }
    let l = s.layout();
    let parts: Vec<Value> = s
        .doc
        .parts
        .iter()
        .map(|(id, p)| {
            let mut o = json!({"id": id, "kind": p.kind, "text": s.doc.plain_text(StoryRef::Part(*id))});
            let mut fields = Vec::new();
            let complete = story_fields(&p.blocks, 0, &mut fields) && range_fields(&s.doc, StoryRef::Part(*id), &mut fields);
            if !fields.is_empty() {
                o["fields"] = json!(fields);
            }
            if !complete {
                o["fieldsTruncated"] = json!(true);
            }
            o
        })
        .collect();
    Ok(json!({
        "blocks": blocks,
        "parts": parts,
        "selection": {"anchor": pos_json(&s.sel.anchor), "focus": pos_json(&s.sel.focus), "text": s.selected_text()},
        "pages": l.pages.len(),
        "words": s.word_count(),
        "sections": s.doc.sections().iter().map(|(end, sp)| json!({"endBlock": end, "props": sp})).collect::<Vec<_>>(),
        "comments": s.doc.comments.len(),
        "trackChanges": s.doc.settings.track_changes,
        "defaultLanguage": super::default_lang(s),
        "properties": s.doc.core,
        "canUndo": s.can_undo(),
        "canRedo": s.can_redo(),
    }))
}

fn paragraph(s: &mut Session, v: &Value) -> CmdResult {
    let path: Vec<u32> = serde_json::from_value(v.get("path").cloned().unwrap_or(json!([0]))).map_err(|e| CmdError::Params(e.to_string()))?;
    let story = super::story_param(s, v);
    let p = s.doc.para(story, &doc4me_doc::Path(path)).ok_or_else(|| CmdError::Params("no paragraph there".into()))?;
    let resolved = s.doc.styles.resolve_para(&p.props);
    let mut result = json!({"paragraph": p, "resolved": resolved});
    let spans: Vec<Value> = p
        .run_ranges()
        .filter(|(range, props)| !range.is_empty() && (props.ins.is_some() || props.del.is_some()))
        .map(|(range, props)| {
            let mut span = json!({"start": range.start, "end": range.end});
            if let Some(id) = props.ins {
                span["ins"] = json!(id);
            }
            if let Some(id) = props.del {
                span["del"] = json!(id);
            }
            span
        })
        .collect();
    if !spans.is_empty() {
        result["revisionSpans"] = json!(spans);
    }
    Ok(result)
}

fn layout_summary(s: &mut Session, _: &Value) -> CmdResult {
    let l = s.layout();
    let pages: Vec<Value> = l
        .pages
        .iter()
        .map(|p| {
            let lines: usize = p.items.iter().map(|it| if let doc4me_layout::Placed::Lines { l0, l1, .. } = it { l1 - l0 } else { 0 }).sum();
            json!({"number": p.number, "w": p.w, "h": p.h, "section": p.section, "lines": lines, "firstBlock": p.first_block, "header": p.header_story, "footer": p.footer_story})
        })
        .collect();
    let caret = l.caret_on(&s.sel.focus, s.page_hint).map(|c| json!({"page": c.page, "x": c.x, "y": c.top, "h": c.height}));
    Ok(json!({"pages": pages, "caret": caret, "ms": l.ms}))
}

#[cfg(test)]
mod font_substitution_tests {
    use super::font_substitution;
    use crate::Session;
    use doc4me_doc::graphic::{Graphic, GraphicItem, TextAlign};
    use doc4me_doc::math::{MNode, MRun, Math};
    use doc4me_doc::para::{Float, InlineObject};
    use doc4me_doc::{Document, Pos, StoryRef};
    use serde_json::json;
    use std::sync::Arc;

    #[test]
    fn font_substitution_lists_and_converts_graphic_and_equation_fonts() {
        let graphic_font = "Doc4Me Missing Graphic Font 76AF";
        let equation_font = "Doc4Me Missing Equation Font C351";
        let mut session = Session::new(Document::from_text("Graphic\nEquation"));
        for name in [graphic_font, equation_font] {
            session
                .doc
                .font_aliases
                .insert(name.to_lowercase(), doc4me_doc::FontAlias { font: name.into(), alternate: "Source Sans 3".into(), mac_charset: false });
        }
        let graphic = InlineObject::Graphic {
            w: 80.0,
            h: 32.0,
            alt: String::new(),
            float: Float::default(),
            graphic: Arc::new(Graphic {
                items: vec![GraphicItem::Text {
                    rect: [0.0, 0.0, 80.0, 32.0],
                    text: "Graphic label".into(),
                    size: 12.0,
                    color: Default::default(),
                    bold: false,
                    align: TextAlign::Left,
                    font: Some(graphic_font.into()),
                    angle: 0.0,
                }],
                ..Default::default()
            }),
        };
        let equation = InlineObject::Equation {
            linear: "Equation label".into(),
            display: false,
            math: Math {
                nodes: vec![MNode::Run(MRun { text: "Equation label".into(), nor: true, font: Some(equation_font.into()), ..Default::default() })],
                omml: "<m:oMath><m:r><m:t>Equation label</m:t></m:r></m:oMath>".into(),
                ..Default::default()
            },
        };
        session.doc.insert_object(&Pos::body(0, 0), graphic, &Default::default()).unwrap();
        session.doc.insert_object(&Pos::body(1, 0), equation, &Default::default()).unwrap();

        let listed = font_substitution(&mut session, &json!({})).unwrap();
        let fonts = listed["fonts"].as_array().unwrap();
        assert!(fonts.iter().any(|row| row["font"] == graphic_font), "{fonts:?}");
        assert!(fonts.iter().any(|row| row["font"] == equation_font), "{fonts:?}");

        let converted = font_substitution(&mut session, &json!({"convert": [graphic_font, equation_font]})).unwrap();
        assert_eq!(converted["converted"], 1, "equation font converts; opaque graphic markup remains unconverted");
        let remaining = converted["fonts"].as_array().unwrap();
        assert!(remaining.iter().any(|row| row["font"] == graphic_font), "{remaining:?}");
        assert!(!remaining.iter().any(|row| row["font"] == equation_font), "{remaining:?}");

        let graphic_para = session.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        let InlineObject::Graphic { graphic, .. } = &graphic_para.objects[0] else { panic!("graphic is retained") };
        let GraphicItem::Text { font, .. } = &graphic.items[0] else { panic!("graphic text is retained") };
        assert_eq!(font.as_deref(), Some(graphic_font), "the command must not claim an unsaved graphic conversion");
        let equation_para = session.doc.para(StoryRef::Body, &doc4me_doc::Path::top(1)).unwrap();
        let InlineObject::Equation { math, .. } = &equation_para.objects[0] else { panic!("equation is retained") };
        let MNode::Run(run) = &math.nodes[0] else { panic!("equation run is retained") };
        assert_eq!(run.font.as_deref(), Some("Source Sans 3"));
        assert!(math.omml.is_empty(), "the stale source OMML must be invalidated after conversion");
        let reopened = doc4me_docx::read(&doc4me_docx::write(&session.doc).unwrap()).unwrap();
        let equation_para = reopened.para(StoryRef::Body, &doc4me_doc::Path::top(1)).unwrap();
        let InlineObject::Equation { math, .. } = &equation_para.objects[0] else { panic!("saved equation is retained") };
        let MNode::Run(run) = &math.nodes[0] else { panic!("saved equation run is retained") };
        assert_eq!(run.font.as_deref(), Some("Source Sans 3"), "the converted font survives DOCX round-trip");
    }
    #[test]
    fn pdf_strict_report_uses_the_pdf_image_decoder_without_editing_the_document() {
        use doc4me_doc::para::InlineObject;
        let mut doc = Document::new();
        let at = doc.start_of(StoryRef::Body);
        let media = doc.add_media(b"corrupt PNG".to_vec(), "png");
        let image = InlineObject::Image {
            media: media.clone(),
            w: 36.0,
            h: 36.0,
            alt: String::new(),
            float: Default::default(),
            crop: [0.0; 4],
            ole: None,
            video: None,
        };
        doc.insert_object(&at, image, &Default::default()).unwrap();
        let svg = doc.add_media(br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"/>"#.to_vec(), "svg");
        doc.insert_object(
            &at,
            InlineObject::Image {
                media: svg.clone(),
                w: 36.0,
                h: 36.0,
                alt: String::new(),
                float: Default::default(),
                crop: [0.0; 4],
                ole: None,
                video: None,
            },
            &Default::default(),
        )
        .unwrap();
        let mut session = Session::new(doc.clone());
        let report = session.run("file.strictReport", &json!({"markup": false})).unwrap();
        assert_eq!(report["strict"], "failed");
        assert_eq!(report["missing_pictures"][0], json!({"part": format!("word/media/{media}"), "source_part": "document", "reason": "undecodable"}));
        assert_eq!(
            report["missing_pictures"][1],
            json!({"part": format!("word/media/{svg}"), "source_part": "document", "reason": "unsupported_format"})
        );
        assert_eq!(session.doc, doc);
        assert!(!session.dirty);
    }

    #[test]
    fn pdf_strict_report_includes_a_picture_that_docx_import_could_not_load() {
        use doc4me_doc::para::InlineObject;
        use std::io::{Cursor, Read, Write};
        let mut doc = Document::new();
        let at = doc.start_of(StoryRef::Body);
        for n in (0u32..300).rev().chain([299]) {
            let media = doc.add_media(n.to_le_bytes().to_vec(), "png");
            doc.insert_object(
                &at,
                InlineObject::Image {
                    media,
                    w: 36.0,
                    h: 36.0,
                    alt: String::new(),
                    float: Default::default(),
                    crop: [0.0; 4],
                    ole: None,
                    video: None,
                },
                &Default::default(),
            )
            .unwrap();
        }
        let saved = doc4me_docx::write(&doc).unwrap();
        let mut original = zip::ZipArchive::new(Cursor::new(saved)).unwrap();
        let mut damaged = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let mut omitted_paths = std::collections::HashSet::new();
        for index in 0..original.len() {
            let mut part = original.by_index(index).unwrap();
            let name = part.name().unwrap().into_owned();
            if name.starts_with("word/media/") {
                omitted_paths.insert(name);
                continue;
            }
            let mut data = Vec::new();
            part.read_to_end(&mut data).unwrap();
            damaged.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            damaged.write_all(&data).unwrap();
        }
        assert_eq!(omitted_paths.len(), 300);
        let doc = doc4me_docx::read(&damaged.finish().unwrap().into_inner()).unwrap();
        assert!(doc.media.is_empty());
        let mut session = Session::new(doc);
        let report = session.run("file.strictReport", &json!({})).unwrap();
        assert_eq!(report["strict"], "failed");
        let samples = report["missing_pictures"].as_array().unwrap();
        assert_eq!(samples.len(), 256);
        assert_eq!(report["total_missing_pictures"], 300);
        assert_eq!(report["pictures_truncated"], true);
        assert_eq!(report["glyphs_truncated"], false);
        assert!(samples.iter().all(|p| p["source_part"] == "word/document.xml"
            && p["reason"] == "missing_part"
            && omitted_paths.contains(p["part"].as_str().unwrap())));
        assert!(!session.dirty);
    }
}
