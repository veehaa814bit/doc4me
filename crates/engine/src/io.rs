//! File format dispatch by extension. Format crates plug in here.

pub mod proof_packs;

use doc4me_doc::Document;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod safe_save;

/// Formats Doc4Me opens.
pub const OPEN_EXTS: &[&str] = &[
    "docx",
    "docm",
    "dotx",
    "dotm",
    "doc",
    "dot",
    "txt",
    "md",
    "markdown",
    "html",
    "htm",
    "mht",
    "mhtml",
    "rtf",
    "odt",
    "ott",
    "fodt",
    "tex",
    "latex",
    "ltx",
    "xml",
    "wcraft.json",
    "json",
];
/// Formats Doc4Me saves (Save As).
pub const SAVE_EXTS: &[&str] =
    &["docx", "docm", "dotx", "dotm", "pdf", "txt", "md", "html", "rtf", "odt", "ott", "fodt", "tex", "png", "jpg", "jpeg", "json", "xml"];

/// The extension of a file name or path, lower-case; empty when the file name has none (a dot
/// in a folder name doesn't count).
pub(crate) fn ext_of(name: &str) -> String {
    let file = name.rsplit(['/', '\\']).next().unwrap_or(name);
    file.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default()
}

/// Is `ext` one of Word's package formats (.docx/.docm/.dotx/.dotm), which save without loss?
pub fn is_word_package(ext: &str) -> bool {
    doc4me_docx::Flavor::from_ext(ext).is_some()
}

/// How a copy in another format is written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExportOptions {
    /// Print Markup: PDFs show tracked changes marked up and, with `comments`, each page scaled
    /// down beside a markup area with the comments in balloons (page images get the area too);
    /// HTML, Markdown and text copies end with the comments.
    pub markup: bool,
    /// With `markup`, show the comments (Track Changes Options › Comments).
    pub comments: bool,
    /// An .xml file is written as a Word 2003 XML Document rather than a Word XML Document
    /// (Flat OPC).
    pub word2003: bool,
    /// Radio groups become locked text (for a Word copy the user agreed to).
    pub flatten_radio_controls: bool,
    /// How tracked changes are marked and coloured in a PDF or page image (Track Changes Options).
    pub revisions: doc4me_layout::display::MarkupOptions,
    /// How digits are drawn in a PDF or page image, resolved for this computer.
    pub numeral: doc4me_layout::NumeralMode,
    /// The document's file name and full path, for FILENAME fields without a result in a PDF or
    /// page image.
    pub file_names: Option<(std::sync::Arc<str>, std::sync::Arc<str>)>,
}

/// A document password: wiped from memory when dropped, never printed (`Debug` shows `***`).
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Password(zeroize::Zeroizing<String>);

impl Password {
    pub fn new(s: &str) -> Password {
        Password(zeroize::Zeroizing::new(s.to_string()))
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    /// The text, for a password box to edit in place.
    pub fn as_mut_string(&mut self) -> &mut String {
        &mut self.0
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Password {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Password(***)")
    }
}

/// Does this open error mean the file is password-protected and no password was given?
pub fn needs_password(err: &str) -> bool {
    err.contains(doc4me_docx::PASSWORD_REQUIRED)
}

/// Does this open error mean the password given was wrong?
pub fn wrong_password(err: &str) -> bool {
    err.contains(doc4me_docx::WRONG_PASSWORD)
}

/// Can files with this extension be saved with a password (Word's and OpenDocument's packages)?
pub fn can_encrypt(name: &str) -> bool {
    let ext = ext_of(name);
    is_word_package(&ext) || is_odf_package(&ext)
}

fn is_odf_package(ext: &str) -> bool {
    matches!(ext, "odt" | "ott")
}

/// Open a password-protected OpenDocument package. The errors for a missing or wrong password
/// are the `.docx` reader's, so [`needs_password`] and [`wrong_password`] recognise them.
fn open_encrypted_odt(bytes: &[u8], password: Option<&str>, page: &doc4me_doc::section::SectionProps) -> Result<Document, String> {
    let password = password.ok_or(doc4me_docx::PASSWORD_REQUIRED)?;
    let plain = doc4me_formats::odt::decrypt(bytes, password).map_err(|e| match e {
        doc4me_formats::odt::CryptError::WrongPassword => doc4me_docx::WRONG_PASSWORD.to_string(),
        other => other.to_string(),
    })?;
    crate::io_ext::open("odt", &plain, page).unwrap_or_else(|| Err("no reader for OpenDocument text".into()))
}

/// Open a Word 97-2003 file, with its password when it has one.
fn open_binary_doc(bytes: &[u8], password: Option<&str>) -> Result<(Document, bool), String> {
    use doc4me_docbin::DocbinError;
    match doc4me_docbin::read_with_password(bytes, password) {
        Ok(doc) => Ok((doc, doc4me_docbin::is_encrypted(bytes))),
        Err(DocbinError::PasswordRequired) => Err(doc4me_docx::PASSWORD_REQUIRED.to_string()),
        Err(DocbinError::WrongPassword) => Err(doc4me_docx::WRONG_PASSWORD.to_string()),
        Err(e) => Err(e.to_string()),
    }
}

/// Parse a document from bytes; `name` gives the format by extension.
pub fn open_bytes(name: &str, bytes: &[u8]) -> Result<Document, String> {
    open_bytes_with(name, bytes, None).map(|(doc, _)| doc)
}

/// [`open_bytes`] for a file that may be password-protected: a Word document encrypted with a
/// password ([MS-OFFCRYPTO] agile encryption) is decrypted with `password` first. Also says
/// whether the file was encrypted. Without the password needed the error satisfies
/// [`needs_password`]; with a wrong one, [`wrong_password`].
pub fn open_bytes_with(name: &str, bytes: &[u8], password: Option<&str>) -> Result<(Document, bool), String> {
    open_bytes_in(name, bytes, password, &doc4me_geom::Region::default())
}

/// The page used when opening a format without page-size metadata (plain text, Markdown, HTML).
pub fn region_page(region: &doc4me_geom::Region) -> doc4me_doc::section::SectionProps {
    let (_, page_w, page_h) = region.paper();
    doc4me_doc::section::SectionProps { page_w, page_h, ..Default::default() }
}

/// [`open_bytes_with`] using the region's paper for formats without page-size metadata.
pub fn open_bytes_in(name: &str, bytes: &[u8], password: Option<&str>, region: &doc4me_geom::Region) -> Result<(Document, bool), String> {
    let page = region_page(region);
    let (mut doc, encrypted) = open_bytes_read(name, bytes, password, &page)?;
    crate::cmd::references::refresh_date_fields(&mut doc);
    register_embedded_fonts(&doc);
    Ok((doc, encrypted))
}

/// Make the fonts a document embeds available to the layout, as Word sets its text in them
/// (zenodo-129 embeds Open Sans, otherwise drawn with Carlito).
pub fn register_embedded_fonts(doc: &Document) {
    if doc.embedded_fonts.is_empty() {
        return;
    }
    let files = doc
        .embedded_fonts
        .iter()
        .map(|f| doc4me_fonts::DocumentFont { family: f.family.clone(), bold: f.bold, italic: f.italic, data: f.data.to_vec() })
        .collect();
    let added = doc4me_fonts::FontDb::global().add_document_fonts(files, !doc.embedded_fonts_subset);
    log::info!("{added} embedded font faces added");
}

fn open_bytes_read(name: &str, bytes: &[u8], password: Option<&str>, page: &doc4me_doc::section::SectionProps) -> Result<(Document, bool), String> {
    let ext = ext_of(name);
    if matches!(ext.as_str(), "docx" | "docm" | "dotx" | "dotm" | "doc" | "dot") && doc4me_docx::is_encrypted(bytes) {
        let mut doc = read_docx(bytes, password).map_err(|e| e.to_string())?;
        doc.ensure_nonempty();
        return Ok((doc, true));
    }
    if is_odf_package(&ext) && doc4me_formats::odt::is_encrypted(bytes) {
        let mut doc = open_encrypted_odt(bytes, password, page)?;
        doc.ensure_nonempty();
        return Ok((doc, true));
    }
    if matches!(ext.as_str(), "doc" | "dot") && doc4me_docbin::is_encrypted(bytes) {
        let (mut doc, _) = open_binary_doc(bytes, password)?;
        doc.ensure_nonempty();
        return Ok((doc, true));
    }
    if ext.is_empty() || signature_contradicts(&ext, bytes) {
        return open_by_content(name, &ext, bytes, password, page);
    }
    let mut doc = match ext.as_str() {
        // Plain text goes through the formats importer: BOMs, unmarked UTF-16, Windows-1252.
        "txt" | "text" | "" => doc4me_formats::txt::import_on(bytes, page),
        "json" => {
            // Run lengths from a file may overflow, fall short or split a character (WordCraft #1337).
            let mut d = read_native(bytes).map_err(|e| format!("{name}: {e}"))?;
            d.normalize_runs();
            d
        }
        other => match crate::io_ext::open(other, bytes, page) {
            Some(r) => r?,
            None => return open_by_content(name, other, bytes, password, page),
        },
    };
    doc.ensure_nonempty();
    Ok((doc, false))
}

/// Nested JSON containers a native `.json` file may hold. serde_json's own limit (128) is below
/// what a save can write: Word files open with tables 24 deep (six containers each) and
/// equations 64 deep, so a save of one went past it and could not be reopened. Reading
/// recurses once per level, and files open on the UI thread, whose stack is 1 MB on Windows and
/// in the web build. The test build overflowed 1 MB at about 260 levels of nested tables, so the
/// bound sits below that: above the roughly 150 levels of 24 nested tables, and short of what
/// the smallest stack holds, so a deeper file is an error and not a crash.
const NATIVE_MAX_DEPTH: usize = 192;

#[derive(Default)]
struct JsonDepth {
    depth: usize,
    deepest: usize,
    in_str: bool,
    escaped: bool,
}

impl JsonDepth {
    fn feed(&mut self, bytes: &[u8]) {
        for &b in bytes {
            if self.in_str {
                match b {
                    _ if self.escaped => self.escaped = false,
                    b'\\' => self.escaped = true,
                    b'"' => self.in_str = false,
                    _ => {}
                }
                continue;
            }
            match b {
                b'"' => self.in_str = true,
                b'[' | b'{' => {
                    self.depth += 1;
                    self.deepest = self.deepest.max(self.depth);
                }
                b']' | b'}' => self.depth = self.depth.saturating_sub(1),
                _ => {}
            }
        }
    }
}

/// The deepest nesting of arrays and objects in `bytes`, read without recursion; strings skipped.
fn json_depth(bytes: &[u8]) -> usize {
    let mut scan = JsonDepth::default();
    scan.feed(bytes);
    scan.deepest
}

/// A native `.json` document, nested at most [`NATIVE_MAX_DEPTH`] deep.
fn read_native(bytes: &[u8]) -> Result<Document, String> {
    use serde::Deserialize;
    if json_depth(bytes) > NATIVE_MAX_DEPTH {
        return Err(format!("nested more than {NATIVE_MAX_DEPTH} levels deep"));
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    // The scan above bounds the depth serde_json would otherwise cap at 128.
    de.disable_recursion_limit();
    let doc = Document::deserialize(&mut de).map_err(|e| e.to_string())?;
    de.end().map_err(|e| e.to_string())?;
    Ok(doc)
}

/// The narrowest text width of the document's sections, points: what a picture must fit.
pub(crate) fn text_width(doc: &Document) -> f32 {
    doc.sections().iter().map(|(_, sp)| sp.text_width()).fold(f32::INFINITY, f32::min).clamp(36.0, 4000.0)
}

/// Shrink inline pictures wider than `max_w` to it, keeping their proportions. Layout keeps a
/// picture's size (as Word does), so formats whose pictures come at their pixel size (HTML,
/// Markdown, ODT, RTF) are fitted when they are read, as Insert › Pictures does.
pub(crate) fn fit_block_pictures(b: &mut doc4me_doc::Block, max_w: f32) {
    fit_pictures_if(b, max_w, &|_, _| true);
}

/// [`fit_block_pictures`] for the pictures `which` picks by their media and width.
fn fit_pictures_if(b: &mut doc4me_doc::Block, max_w: f32, which: &dyn Fn(&str, f32) -> bool) {
    crate::cmd::paste::each_para(b, 0, &mut |p| {
        let mut changed = false;
        for o in &mut p.objects {
            if let doc4me_doc::InlineObject::Image { media, w, h, float, .. } = o
                && float.wrap == doc4me_doc::para::Wrap::Inline
                && w.is_finite()
                && *w > max_w
                && which(media, *w)
            {
                let k = max_w / *w;
                *w = max_w;
                *h = (*h * k).max(1.0);
                changed = true;
            }
        }
        if changed {
            p.touch();
        }
    });
}

/// Read a Word package (decrypted with `password` if it is encrypted), bringing in its
/// alternative format chunks (`w:altChunk`) as Word does when it opens one: see [`import_chunk`].
pub(crate) fn read_docx(bytes: &[u8], password: Option<&str>) -> Result<Document, doc4me_docx::DocxError> {
    doc4me_docx::read_with(bytes, &doc4me_docx::ReadOptions { password, chunks: Some(&import_chunk) })
}

/// [`read_docx`] for a Word XML Document (Flat OPC) or Word 2003 XML.
pub(crate) fn read_docx_xml(bytes: &[u8]) -> Result<Document, doc4me_docx::DocxError> {
    doc4me_docx::read_xml_with(bytes, Some(&import_chunk))
}

/// An alternative format chunk in a format the docx reader leaves to the format importers, as a
/// document: an MHT web archive, HTML, RTF or plain text, told by its content type, its part's
/// extension or what it holds. Its pictures fit the text width, as when the file is opened.
fn import_chunk(c: &doc4me_docx::AltChunk) -> Option<Document> {
    use doc4me_formats::{html, mht, rtf, txt};
    let full = c.content_type.to_ascii_lowercase();
    let ct = full.split(';').next().unwrap_or("").trim();
    let charset = full.split(';').skip(1).find_map(|p| p.trim().strip_prefix("charset=")).map(|v| v.trim_matches('"'));
    let ext = ext_of(c.part);
    let b = c.bytes;
    let mut doc = if matches!(ct, "message/rfc822" | "application/x-mimearchive")
        || ct.starts_with("multipart/")
        || matches!(ext.as_str(), "mht" | "mhtml")
        || mht::is_mht(b)
    {
        mht::import_on(b, &Default::default())
    } else if ct.contains("rtf") || ext == "rtf" || b.starts_with(b"{\\rtf") {
        rtf::import(b).map_err(|e| log::warn!("altChunk {}: the RTF cannot be read: {e}", c.part)).ok()?
    } else if ct.contains("html") || matches!(ext.as_str(), "html" | "htm" | "xhtml") {
        // Nothing is loaded from the disk or the network: the page's own data only.
        html::import_on(&charset.and_then(|label| txt::decode_as(b, label)).unwrap_or_else(|| html::decode(b)), &|_| None, &Default::default())
    } else if ct == "text/plain" || ext == "txt" {
        txt::import(b)
    } else {
        log::warn!("altChunk {}: its type ({ct}) is not one Doc4Me reads", c.part);
        return None;
    };
    fit_pictures(&mut doc);
    Some(doc)
}

/// [`fit_block_pictures`] for a whole document read from a file, against its own text width.
pub(crate) fn fit_pictures(doc: &mut Document) {
    let max_w = text_width(doc);
    for b in &mut doc.body {
        fit_block_pictures(std::sync::Arc::make_mut(b), max_w);
    }
}

/// [`fit_pictures`] for an OpenDocument file, which says how big its pictures are: only one at the
/// size its pixels give it (the file stated none) is fitted. One wider than the text by its own
/// size is meant to be.
pub(crate) fn fit_unsized_pictures(doc: &mut Document) {
    let max_w = text_width(doc);
    let media = doc.media.clone();
    // Its size at 96 ppi or a metafile's own, or the 6.5 inches the reader cuts wider ones to.
    let natural = |key: &str, w: f32| {
        let own = media.get(key).and_then(|b| {
            let px = doc4me_render::image_size(b).map(|(pw, _)| pw as f32 * 0.75);
            px.or_else(|| doc4me_render::metafile_size(b).map(|(w, ..)| w))
        });
        own.is_some_and(|own| (w - own.min(468.0)).abs() < 0.5)
    };
    for b in &mut doc.body {
        fit_pictures_if(std::sync::Arc::make_mut(b), max_w, &natural);
    }
}

/// The first bytes of a ZIP package and of a compound file.
const ZIP_SIG: &[u8] = b"PK\x03\x04";
const OLE_SIG: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Does the file hold a different document format than its Word or RTF extension says? An RTF
/// file saved as `.doc` (as accounting systems and report generators often save their
/// documents), a `.docx` package renamed `.doc`, a Word 97-2003 file renamed `.docx`, a Word XML
/// Document (2003 or Flat OPC) or a web page (HTML or MHT) saved as `.doc`: Word opens
/// each by what it holds, so they go through [`open_by_content`] instead of failing.
fn signature_contradicts(ext: &str, bytes: &[u8]) -> bool {
    let expected = match ext {
        "docx" | "docm" | "dotx" | "dotm" => "zip",
        "doc" | "dot" => "ole",
        "rtf" => "rtf",
        _ => return false,
    };
    let held = if bytes.starts_with(ZIP_SIG) {
        "zip"
    } else if bytes.starts_with(OLE_SIG) {
        "ole"
    } else if bytes.starts_with(b"{\\rtf") {
        "rtf"
    } else if is_word_xml(bytes) {
        "xml"
    } else if looks_like_web_page(bytes) {
        "html"
    } else if doc4me_formats::mht::is_mht(bytes) {
        "mht"
    } else {
        return false;
    };
    held != expected
}

/// The bytes after a UTF-8 byte-order mark and leading white space.
fn after_bom(bytes: &[u8]) -> &[u8] {
    let b = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(bytes);
    let start = b.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len());
    b.get(start..).unwrap_or_default()
}

/// Is this a Word XML Document: Word 2003 XML (`w:wordDocument`) or Flat OPC (`pkg:package`)?
/// Only text that starts with markup is parsed (UTF-16 has its byte-order mark).
fn is_word_xml(bytes: &[u8]) -> bool {
    let utf16 = bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]);
    (utf16 || after_bom(bytes).starts_with(b"<")) && !matches!(doc4me_docx::sniff_xml(bytes), doc4me_docx::XmlKind::Other)
}

/// Does the file start like a web page (`<!DOCTYPE html …>` or `<html …>`, after an XML
/// declaration and comments)? Word's Save as Web Page and many report generators write HTML
/// under a `.doc` name, and Word opens it as a web page.
fn looks_like_web_page(bytes: &[u8]) -> bool {
    let head = doc4me_formats::txt::decode(bytes.get(..bytes.len().min(4096)).unwrap_or(bytes)).to_ascii_lowercase();
    let mut t = head.trim_start_matches(['\u{FEFF}', ' ', '\t', '\r', '\n']);
    for _ in 0..64 {
        let skip = if t.starts_with("<!--") {
            t.find("-->").map(|i| i + 3)
        } else if t.starts_with("<?") {
            t.find("?>").map(|i| i + 2)
        } else {
            break;
        };
        let Some(rest) = skip.and_then(|i| t.get(i..)) else { return false };
        t = rest.trim_start();
    }
    // The tag name ends there: `<htmlish>` is some other XML, not a web page.
    let tag = |name: &str| {
        t.strip_prefix(name).is_some_and(|rest| rest.is_empty() || rest.starts_with(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/'))
    };
    tag("<!doctype html") || tag("<html")
}

/// A file whose extension names no format Doc4Me knows (`.m3u`, `.log`, `.ini`, none…),
/// opened by what it holds, as Word does: a Word document or RTF file by its signature, a Word
/// XML Document by its root element, a web page under a Word or RTF name as one
///, any other text through the plain-text import with encoding detection.
/// Anything else is refused with a clear error rather than shown as garbage.
fn open_by_content(
    name: &str,
    ext: &str,
    bytes: &[u8],
    password: Option<&str>,
    page: &doc4me_doc::section::SectionProps,
) -> Result<(Document, bool), String> {
    let (mut doc, encrypted) = if bytes.starts_with(OLE_SIG) && doc4me_docx::is_encrypted(bytes) {
        (read_docx(bytes, password).map_err(|e| e.to_string())?, true)
    } else if bytes.starts_with(ZIP_SIG) {
        (read_docx(bytes, None).map_err(|e| format!("{name}: not a document Doc4Me can open ({e})"))?, false)
    } else if bytes.starts_with(OLE_SIG) {
        open_binary_doc(bytes, password)
            .map_err(|e| if needs_password(&e) || wrong_password(&e) { e } else { format!("{name}: not a document Doc4Me can open ({e})") })?
    } else if bytes.starts_with(b"{\\rtf") {
        (doc4me_formats::rtf::import(bytes)?, false)
    } else if is_word_xml(bytes) {
        (read_docx_xml(bytes).map_err(|e| format!("{name}: {e}"))?, false)
    } else if matches!(ext, "doc" | "dot" | "docx" | "docm" | "dotx" | "dotm" | "rtf") && looks_like_web_page(bytes) {
        let opened = crate::io_ext::open("html", bytes, page).unwrap_or_else(|| Err(format!("{name}: can't open web pages")));
        (opened?, false)
    } else if matches!(ext, "doc" | "dot" | "docx" | "docm" | "dotx" | "dotm" | "rtf") && doc4me_formats::mht::is_mht(bytes) {
        let opened = crate::io_ext::open("mht", bytes, page).unwrap_or_else(|| Err(format!("{name}: can't open web archives")));
        (opened?, false)
    } else if doc4me_formats::txt::is_text(bytes) {
        (doc4me_formats::txt::import_on(bytes, page), false)
    } else if ext.is_empty() {
        return Err(format!("{name}: not a document or text file Doc4Me can open"));
    } else {
        return Err(format!("{name}: unsupported format `.{ext}` (not a document or text file)"));
    };
    doc.ensure_nonempty();
    Ok((doc, encrypted))
}

/// Serialise a document; `name` gives the format by extension.
pub fn save_bytes(name: &str, doc: &Document) -> Result<Vec<u8>, String> {
    save_bytes_opts(name, doc, &ExportOptions::default())
}

/// [`save_bytes`] with export options (Print Markup).
pub fn save_bytes_opts(name: &str, doc: &Document, opts: &ExportOptions) -> Result<Vec<u8>, String> {
    let ext = ext_of(name);
    if opts.flatten_radio_controls && is_word_package(&ext) && doc.has_radio_controls() {
        let mut flat = doc.clone();
        flat.flatten_radio_controls();
        return save_bytes_opts(name, &flat, &ExportOptions { flatten_radio_controls: false, ..opts.clone() });
    }
    match ext.as_str() {
        // List paragraphs get their label and a tab, as in Word's plain-text save.
        "txt" | "text" => {
            let bytes = doc4me_formats::txt::export(doc);
            Ok(if opts.markup && opts.comments { doc4me_formats::comments::append("txt", doc, bytes) } else { bytes })
        }
        "json" => serde_json::to_vec_pretty(doc).map_err(|e| e.to_string()),
        other => match crate::io_ext::save(other, doc, opts) {
            Some(r) => r,
            None => Err(format!("{name}: can't save as `.{other}`")),
        },
    }
}

/// [`save_bytes`], encrypted with `password` when there is one and the format is a Word or
/// OpenDocument package (other formats are copies and are written as they are).
pub fn save_bytes_with(name: &str, doc: &Document, password: Option<&str>, opts: &ExportOptions) -> Result<Vec<u8>, String> {
    let bytes = save_bytes_opts(name, doc, opts)?;
    match password {
        Some(pw) if is_odf_package(&ext_of(name)) => doc4me_formats::odt::encrypt(&bytes, pw).map_err(|e| e.to_string()),
        Some(pw) if can_encrypt(name) => doc4me_docx::encrypt(&bytes, pw).map_err(|e| e.to_string()),
        _ => Ok(bytes),
    }
}

/// Whether the file at `path` is there, may be read and has no bytes: what File Explorer's New
/// menu makes. It opens as a blank document.
#[cfg(not(target_arch = "wasm32"))]
pub fn is_empty_file(path: &std::path::Path) -> bool {
    crate::file_access::check_read(&path.to_string_lossy()).is_ok() && std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == 0)
}

/// [`is_empty_file`]: on the web files come through the browser, never by path.
#[cfg(target_arch = "wasm32")]
pub fn is_empty_file(_path: &std::path::Path) -> bool {
    false
}

pub fn open_path(path: &std::path::Path) -> Result<Document, String> {
    open_path_with(path, None).map(|(doc, _)| doc)
}

/// [`open_path`] for a file that may be password-protected (see [`open_bytes_with`]).
#[cfg(not(target_arch = "wasm32"))]
pub fn open_path_with(path: &std::path::Path, password: Option<&str>) -> Result<(Document, bool), String> {
    open_path_in(path, password, &doc4me_geom::Region::default())
}

/// [`open_path_with`] using the region's paper for formats without page-size metadata.
#[cfg(not(target_arch = "wasm32"))]
pub fn open_path_in(path: &std::path::Path, password: Option<&str>, region: &doc4me_geom::Region) -> Result<(Document, bool), String> {
    crate::file_access::check_read(&path.to_string_lossy())?;
    // Only a regular file, read at most 2 GB + 1 byte: a named pipe would block and a device such
    // as `/dev/zero` never ends (WordCraft #3666).
    let (file, meta) = open_regular_file(path)?;
    if meta.len() > MAX_READ_FILE {
        return Err(format!("{}: file is larger than 2 GB", path.display()));
    }
    let bytes = read_bounded(file, &meta, MAX_READ_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.len() as u64 > MAX_READ_FILE {
        return Err(format!("{}: file is larger than 2 GB", path.display()));
    }
    let name = path.to_string_lossy();
    if matches!(ext_of(&name).as_str(), "html" | "htm" | "xhtml") {
        // Pictures referenced by a relative path load from beside the HTML file.
        let images = LocalImages::new(path.parent().unwrap_or(std::path::Path::new("")));
        let mut doc = doc4me_formats::html::import_on(&doc4me_formats::html::decode(&bytes), &|src| images.load(src), &region_page(region));
        fit_pictures(&mut doc);
        doc.ensure_nonempty();
        crate::cmd::references::refresh_date_fields(&mut doc);
        return Ok((doc, false));
    }
    open_bytes_in(&name, &bytes, password, region)
}

/// The pictures an HTML file names by a path relative to its folder.
///
/// Only regular files inside the folder (after resolving `..` and symlinks) are read. The folder is
/// the HTML file's own, which `open_path_with` has already checked against the automation read root. URLs
/// (`http:`, `file:`…) and absolute paths are not followed. Each file is read at most once and
/// at most `max_file` bytes of it; every reference, cached or not, counts against a budget for
/// the whole document, so one large picture can't be multiplied by referencing it many times.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct LocalImages {
    /// The folder, canonical; `None` when it can't be resolved (nothing loads then).
    dir: Option<std::path::PathBuf>,
    max_file: u64,
    /// Bytes the document may still load.
    left: std::cell::Cell<u64>,
    cache: std::cell::RefCell<Vec<(std::path::PathBuf, std::sync::Arc<Vec<u8>>)>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl LocalImages {
    /// Largest picture file read.
    const MAX_FILE: u64 = 256 << 20;
    /// Picture bytes one document may load, counting every reference.
    const BUDGET: u64 = 1 << 30;
    /// Files whose bytes are kept for further references.
    const CACHE: usize = 64;

    pub(crate) fn new(dir: &std::path::Path) -> LocalImages {
        LocalImages::with_limits(dir, LocalImages::MAX_FILE, LocalImages::BUDGET)
    }

    pub(crate) fn with_limits(dir: &std::path::Path, max_file: u64, budget: u64) -> LocalImages {
        let dir = if dir.as_os_str().is_empty() { std::path::Path::new(".") } else { dir };
        LocalImages { dir: std::fs::canonicalize(dir).ok(), max_file, left: std::cell::Cell::new(budget), cache: Default::default() }
    }

    /// Bytes of the file `src` names, or `None` when it isn't a regular file inside the folder,
    /// is too large, or the budget is spent.
    pub(crate) fn load(&self, src: &str) -> Option<std::sync::Arc<Vec<u8>>> {
        let path = self.resolve(src)?;
        let cached = self.cache.borrow().iter().find(|(p, _)| *p == path).map(|(_, d)| d.clone());
        if let Some(data) = cached {
            self.charge(data.len())?;
            return Some(data);
        }
        let limit = self.max_file.min(self.left.get());
        let bytes = read_regular_file(&path, limit)?;
        // What was read is spent even when it's over the limit.
        self.charge(bytes.len())?;
        if bytes.len() as u64 > limit {
            return None;
        }
        let data = std::sync::Arc::new(bytes);
        let mut cache = self.cache.borrow_mut();
        if cache.len() < LocalImages::CACHE {
            cache.push((path, data.clone()));
        }
        Some(data)
    }

    /// Take `n` bytes from the budget; `None` (and the budget emptied) when there aren't enough.
    fn charge(&self, n: usize) -> Option<()> {
        let left = self.left.get().checked_sub(n as u64);
        self.left.set(left.unwrap_or(0));
        left.map(|_| ())
    }

    /// The canonical path `src` names, if it's inside the folder and may be read.
    fn resolve(&self, src: &str) -> Option<std::path::PathBuf> {
        let src = src.split(['#', '?']).next().unwrap_or("");
        if src.is_empty() || src.starts_with("//") || src.split_once(':').is_some_and(|(scheme, _)| !scheme.contains('/')) {
            return None;
        }
        let rel = String::from_utf8(doc4me_formats::model::percent_decode(src)).ok()?;
        let rel = std::path::Path::new(&rel);
        if rel.components().any(|c| matches!(c, std::path::Component::Prefix(_) | std::path::Component::RootDir)) {
            return None;
        }
        let dir = self.dir.as_ref()?;
        // Canonical paths have `..` and symlinks resolved, so this keeps both inside the folder.
        let path = std::fs::canonicalize(dir.join(rel)).ok()?;
        // The folder is the one the HTML path names, which may be a link from outside the
        // automation read root; the picture itself must be inside it (WordCraft #3736).
        crate::file_access::check_read(&path.to_string_lossy()).ok()?;
        path.starts_with(dir).then_some(path)
    }
}

/// Up to `limit + 1` bytes of the regular file at `path` (more than `limit` means too large), or
/// `None` for anything else. A named pipe blocks when opened and a device reports a length of 0
/// and may never end, so the path is checked before opening, the opened handle is checked again,
/// and the read is bounded whatever length the file reports.
#[cfg(not(target_arch = "wasm32"))]
fn read_regular_file(path: &std::path::Path, limit: u64) -> Option<Vec<u8>> {
    let (file, meta) = open_regular_file(path).ok()?;
    read_bounded(file, &meta, limit).ok()
}

/// The regular file at `path`, opened once, with the opened handle's metadata. The path is
/// checked before opening (a named pipe blocks in `open` until a writer appears) and the handle
/// after (the path may have been swapped in between); anything but a regular file is "not a
/// file" (WordCraft #3666).
#[cfg(not(target_arch = "wasm32"))]
fn open_regular_file(path: &std::path::Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a file", path.display()));
    }
    let mut open = std::fs::OpenOptions::new();
    open.read(true);
    // A path swapped for a named pipe since the check above would block `open`; non-blocking
    // opens it at once (no effect on a regular file) and the handle check below refuses it.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut open, libc::O_NONBLOCK);
    let file = open.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = file.metadata().map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a file", path.display()));
    }
    Ok((file, meta))
}

/// Up to `limit + 1` bytes of `file` (more than `limit` means too large), however long it says
/// it is.
#[cfg(not(target_arch = "wasm32"))]
fn read_bounded(file: std::fs::File, meta: &std::fs::Metadata, limit: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut out = Vec::with_capacity(usize::try_from(meta.len().min(limit)).unwrap_or(0));
    file.take(limit.saturating_add(1)).read_to_end(&mut out)?;
    Ok(out)
}

/// Largest file [`read_file`] reads whole — the same 2 GB ceiling [`open_path_with`] gives a
/// document.
pub const MAX_READ_FILE: u64 = 2 << 30;

/// The bytes of the file at `path`, for commands that take a path (pictures, mail-merge data).
/// Every such read goes through here so the automation read root applies ([`crate::file_access`]).
/// Only a regular file is read, and at most [`MAX_READ_FILE`] bytes of it: a named pipe blocks
/// when opened and a device like `/dev/zero` never reaches end of file.
#[cfg(not(target_arch = "wasm32"))]
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    read_file_capped(path, MAX_READ_FILE, "file")
}

#[cfg(target_arch = "wasm32")]
pub fn read_file(path: &str) -> Result<Vec<u8>, String> {
    Err(format!("{path}: files are opened through the browser on the web"))
}

#[cfg(target_arch = "wasm32")]
pub fn read_file_capped(path: &str, _max: u64, _what: &str) -> Result<Vec<u8>, String> {
    read_file(path)
}

/// [`read_file`] for a file that must be a regular file of at most `max` bytes, checked before
/// anything is read (a font named by the user, which could be any size).
#[cfg(not(target_arch = "wasm32"))]
pub fn read_file_capped(path: &str, max: u64, what: &str) -> Result<Vec<u8>, String> {
    crate::file_access::check_read(path)?;
    // Opened once and read at most `max + 1` bytes, so a file swapped or grown after the check is
    // refused too (WordCraft #3666).
    let too_large = || format!("{path}: the {what} is larger than {} MB", max >> 20);
    let (file, meta) = open_regular_file(std::path::Path::new(path))?;
    if meta.len() > max {
        return Err(too_large());
    }
    let bytes = read_bounded(file, &meta, max).map_err(|e| format!("{path}: {e}"))?;
    if bytes.len() as u64 > max {
        return Err(too_large());
    }
    Ok(bytes)
}

/// The app's own file at `path` (the Normal template): `Ok(None)` when there is none, an error
/// for anything but a regular file of at most `limit` bytes. Not for paths a command was given:
/// those go through [`read_file`] and the automation read root.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_app_file(path: &std::path::Path, limit: u64) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("{}: {e}", path.display())),
        Ok(_) => {}
    }
    read_regular_file(path, limit).map(Some).ok_or_else(|| format!("{}: not a readable file of at most {limit} bytes", path.display()))
}

/// Replace the app's own file at `path` with `bytes`, making its folder first; the old file is
/// replaced only once the new bytes are fully written.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_app_file(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    safe_save::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))
}

/// Delete the app's own file at `path`; a missing one is not an error.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn remove_app_file(path: &std::path::Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("{}: {e}", path.display())),
        _ => Ok(()),
    }
}

/// Write `bytes` to the file at `path`, inside the automation write root when there is one.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_file(path: &str, bytes: &[u8]) -> Result<(), String> {
    crate::file_access::check_write(path)?;
    // Like a document save: the old file is replaced only once the new bytes are fully written.
    safe_save::write(std::path::Path::new(path), bytes).map_err(|e| format!("{path}: {e}"))
}

#[cfg(target_arch = "wasm32")]
pub fn write_file(path: &str, _bytes: &[u8]) -> Result<(), String> {
    Err(format!("{path}: files are saved through the browser on the web"))
}

/// Whether saving can replace the file at `path` with new bytes: an ordinary file that isn't
/// read-only, or none yet. Asked inside the automation read root when there is one.
pub(crate) fn replaceable_file(path: &str) -> Result<(), String> {
    crate::file_access::check_read(path)?;
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Ok(()) };
    let why = if meta.file_type().is_symlink() {
        "is a symbolic link: choose the file itself"
    } else if !meta.is_file() {
        "is not a file"
    } else if meta.permissions().readonly() {
        "is read-only"
    } else {
        return Ok(());
    };
    Err(format!("{path} {why}"))
}

/// Copy the file at `from` to `to` (File › Open › Copy File), reading inside the automation read
/// root and writing inside the write root when there are any.
#[cfg(not(target_arch = "wasm32"))]
pub fn copy_file(from: &str, to: &str) -> Result<u64, String> {
    crate::file_access::check_read(from)?;
    crate::file_access::check_write(to)?;
    std::fs::copy(from, to).map_err(|e| format!("{to}: {e}"))
}

/// Rename without replacing another file, respecting both automation access roots.
#[cfg(not(target_arch = "wasm32"))]
pub fn rename_file(source: &std::path::Path, destination: &std::path::Path) -> Result<(), String> {
    crate::file_access::check_read(&source.to_string_lossy())?;
    crate::file_access::check_write(&source.to_string_lossy())?;
    crate::file_access::check_write(&destination.to_string_lossy())?;
    // Creating a sibling hard link refuses collisions atomically and keeps the original bytes.
    if let Err(e) = std::fs::hard_link(source, destination) {
        if e.kind() == std::io::ErrorKind::AlreadyExists && only_case_differs(source, destination) {
            return std::fs::rename(source, destination).map_err(|e| format!("Could not rename document: {e}"));
        }
        return Err(format!("Could not rename document: {e}"));
    }
    if let Err(e) = std::fs::remove_file(source) {
        let _ = std::fs::remove_file(destination);
        return Err(format!("Could not rename document: {e}"));
    }
    Ok(())
}

/// Whether `destination` names `source` in the same directory spelled with different case, and
/// the directory holds no entry spelled exactly as `destination`.
#[cfg(not(target_arch = "wasm32"))]
fn only_case_differs(source: &std::path::Path, destination: &std::path::Path) -> bool {
    let (Some(dir), Some(from), Some(to)) = (source.parent(), source.file_name(), destination.file_name()) else { return false };
    if destination.parent() != Some(dir) || from == to || from.to_string_lossy().to_lowercase() != to.to_string_lossy().to_lowercase() {
        return false;
    }
    let dir = if dir.as_os_str().is_empty() { std::path::Path::new(".") } else { dir };
    std::fs::read_dir(dir).is_ok_and(|entries| entries.filter_map(Result::ok).all(|entry| entry.file_name() != to))
}

#[cfg(target_arch = "wasm32")]
pub fn copy_file(from: &str, _to: &str) -> Result<u64, String> {
    Err(format!("{from}: there are no folders to copy files between on the web"))
}

/// One entry of a folder, as [`list_dir`] reads it. Links are reported as neither file nor
/// folder, so a search never follows them out of the folder it was given.
#[derive(Clone, Debug)]
pub struct DirEntry {
    pub path: std::path::PathBuf,
    pub name: String,
    pub is_dir: bool,
    pub is_file: bool,
    pub len: u64,
    /// Seconds since 1970.
    pub modified: Option<u64>,
}

/// The entries of the folder at `path`, in name order (inside the automation read root when
/// there is one). Entries that can't be read are left out.
#[cfg(not(target_arch = "wasm32"))]
pub fn list_dir(path: &str) -> Result<Vec<DirEntry>, String> {
    list_dir_capped(path, usize::MAX).map(|(entries, _)| entries)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn list_dir_capped(path: &str, cap: usize) -> Result<(Vec<DirEntry>, bool), String> {
    crate::file_access::check_read(path)?;
    let mut dir = std::fs::read_dir(path).map_err(|e| format!("{path}: {e}"))?;
    let mut out: Vec<DirEntry> = dir
        .by_ref()
        .take(cap)
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            let meta = e.metadata().ok();
            Some(DirEntry {
                path: e.path(),
                name: e.file_name().to_string_lossy().into_owned(),
                is_dir: ft.is_dir(),
                is_file: ft.is_file(),
                len: meta.as_ref().map_or(0, |m| m.len()),
                modified: meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs()),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok((out, dir.next().is_some()))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn read_package_part(path: &std::path::Path, max_file: u64, part: &str, max_part: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    crate::file_access::check_read(&path.to_string_lossy()).ok()?;
    let (file, meta) = open_regular_file(path).ok()?;
    if meta.len() > max_file {
        return None;
    }
    let mut package = zip::ZipArchive::new(file).ok()?;
    let entry = package.by_name(part).ok()?;
    if entry.size() > max_part {
        return None;
    }
    let mut bytes = Vec::new();
    entry.take(max_part.saturating_add(1)).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max_part).then_some(bytes)
}

#[cfg(target_arch = "wasm32")]
pub fn list_dir(path: &str) -> Result<Vec<DirEntry>, String> {
    Err(format!("{path}: there are no folders to list on the web"))
}

#[cfg(target_arch = "wasm32")]
pub fn open_path_with(path: &std::path::Path, _password: Option<&str>) -> Result<(Document, bool), String> {
    Err(format!("{}: files are opened through the browser on the web", path.display()))
}

#[cfg(target_arch = "wasm32")]
pub fn open_path_in(path: &std::path::Path, _password: Option<&str>, _region: &doc4me_geom::Region) -> Result<(Document, bool), String> {
    Err(format!("{}: files are opened through the browser on the web", path.display()))
}

/// A file's length and modified time: enough to see that another program wrote it since. A
/// writer that keeps both goes unseen (no content is read, so AutoSave stays cheap).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

/// The [`FileStamp`] of the file at `path`; `None` when there is none or it can't be looked at.
#[cfg(not(target_arch = "wasm32"))]
pub fn file_stamp(path: &std::path::Path) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    Some(FileStamp { len: meta.len(), modified: meta.modified().ok() })
}

#[cfg(target_arch = "wasm32")]
pub fn file_stamp(_path: &std::path::Path) -> Option<FileStamp> {
    None
}

/// Does `path` hold a Word 2003 XML Document already (so a plain save keeps that format)?
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn is_word_2003_file(path: &std::path::Path) -> bool {
    use std::io::Read;
    if crate::file_access::check_read(&path.to_string_lossy()).is_err() {
        return false;
    }
    // The root element and its namespaces come first.
    let Ok((file, _)) = open_regular_file(path) else { return false };
    let mut head = Vec::new();
    file.take(64 * 1024).read_to_end(&mut head).is_ok() && doc4me_docx::sniff_xml(&head) == doc4me_docx::XmlKind::WordMl2003
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn is_word_2003_file(_path: &std::path::Path) -> bool {
    false
}

pub fn save_path(path: &std::path::Path, doc: &Document) -> Result<(), String> {
    save_path_with(path, doc, None, &ExportOptions::default())
}

/// [`save_path`], encrypted with `password` as [`save_bytes_with`] does.
#[cfg(not(target_arch = "wasm32"))]
pub fn save_path_with(path: &std::path::Path, doc: &Document, password: Option<&str>, opts: &ExportOptions) -> Result<(), String> {
    save_path_unchanged(path, doc, password, opts, None).map(|_| ())
}

/// [`save_path_with`], returning the written file's stamp. With `unchanged` the file at `path`
/// must still have that stamp once the new bytes are ready, just before they replace it;
/// otherwise nothing is written.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn save_path_unchanged(
    path: &std::path::Path,
    doc: &Document,
    password: Option<&str>,
    opts: &ExportOptions,
    unchanged: Option<FileStamp>,
) -> Result<Option<FileStamp>, String> {
    crate::file_access::check_write(&path.to_string_lossy())?;
    write_unchanged(path, &save_bytes_with(&path.to_string_lossy(), doc, password, opts)?, unchanged)
}

/// Write `bytes` to `path` the way every save does, only over an unchanged file when `unchanged`
/// is given (see [`save_path_unchanged`]).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn write_unchanged(path: &std::path::Path, bytes: &[u8], unchanged: Option<FileStamp>) -> Result<Option<FileStamp>, String> {
    crate::file_access::check_write(&path.to_string_lossy())?;
    if unchanged.is_some() && file_stamp(path) != unchanged {
        return Err(changed_on_disk(path));
    }
    safe_save::write(path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(file_stamp(path))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn write_unchanged(path: &std::path::Path, _bytes: &[u8], _unchanged: Option<FileStamp>) -> Result<Option<FileStamp>, String> {
    Err(format!("{}: files are saved through the browser on the web", path.display()))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn save_path_unchanged(
    path: &std::path::Path,
    doc: &Document,
    password: Option<&str>,
    opts: &ExportOptions,
    _unchanged: Option<FileStamp>,
) -> Result<Option<FileStamp>, String> {
    save_path_with(path, doc, password, opts).map(|()| None)
}

/// Why a save that may write only over an unchanged file wrote nothing.
pub(crate) fn changed_on_disk(path: &std::path::Path) -> String {
    let name = path.file_name().map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy());
    format!("{name} was changed or removed by another program after it was opened or saved here")
}

#[cfg(target_arch = "wasm32")]
pub fn save_path_with(path: &std::path::Path, _doc: &Document, _password: Option<&str>, _opts: &ExportOptions) -> Result<(), String> {
    Err(format!("{}: files are saved through the browser on the web", path.display()))
}

/// Decode text bytes: UTF-8 (with or without BOM), UTF-16 LE/BE (BOM or sniffed), else the
/// legacy encoding they look like (see [`doc4me_formats::txt::decode`]).
pub fn decode_text(b: &[u8]) -> String {
    doc4me_formats::txt::decode(b)
}
