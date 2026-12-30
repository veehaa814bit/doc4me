//! Paste Special: paste the clipboard in a chosen format (formatted, RTF, HTML, unformatted).
//!
//! The clipboard can hold several representations of the same content. Doc4Me's own copy keeps
//! a rich fragment; the system clipboard gives text, and callers (agents, the CLI, a front end
//! with a richer clipboard) may pass `html` or `rtf` too. Text that is itself RTF or HTML source
//! can also be pasted as that format.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::sync::Arc;

use doc4me_doc::edit::Fragment;
use doc4me_doc::para::OBJ;
use doc4me_doc::resolve::ResolvedChar;
use doc4me_doc::styles::{StyleKind, StyleSheet};
use doc4me_doc::{Block, CharProps, Document, InlineObject, Paragraph, Pos};
use doc4me_layout::fields::FieldCtx;
use serde_json::{Value, json};

use super::paste_cells::CellFormatting;
use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Largest clipboard payload Paste Special accepts, in bytes.
pub const MAX_PASTE_BYTES: usize = 16 << 20;
/// Nesting depth we follow when adjusting pasted tables.
const MAX_DEPTH: usize = 64;

/// The formats, in the order the dialog lists them: (id, label).
pub const FORMATS: [(&str, &str); 5] = [
    ("formatted", "Formatted Text"),
    ("rtf", "Rich Text Format (RTF)"),
    ("html", "HTML Format"),
    ("picture", "Picture"),
    ("text", "Unformatted Text"),
];
/// Largest base64 picture Paste Special accepts, in bytes.
const MAX_PICTURE_BYTES: usize = 64 << 20;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.pasteSpecial", "Paste Special", "Home › Clipboard › Paste", paste_special)
            // Word for Mac's key; on Windows Ctrl+Alt+V pastes formatting now.
            .key(super::mac_or("Mod+Ctrl+V", ""))
            .params(r#"{"as"?: "formatted"|"rtf"|"html"|"picture"|"text", "text"?: string, "html"?: string, "rtf"?: string, "picture"?: base64, "privateClipboard"?: bool (false: another program owns the clipboard)}"#),
    ]
}

/// This session's own copy, unless the caller knows another program owns the clipboard
/// (`privateClipboard: false`).
pub(crate) fn own_copy<'a>(s: &'a Session, v: &Value) -> Option<&'a Fragment> {
    s.clipboard.as_ref().filter(|_| p::bool(v, "privateClipboard") != Some(false))
}

/// Clipboard text from the params (system clipboard), else Doc4Me's own copy.
fn clip_text(s: &Session, v: &Value) -> Option<String> {
    match p::str(v, "text") {
        Some(t) => Some(t.replace("\r\n", "\n")),
        None => own_copy(s, v).map(Fragment::plain_text),
    }
}

fn looks_like_rtf(t: &str) -> bool {
    t.trim_start().starts_with("{\\rtf")
}

fn looks_like_html(t: &str) -> bool {
    let t = t.trim_start();
    t.starts_with('<') && (t.contains("</") || t.contains("/>"))
}

/// The source for a format, if the clipboard has it.
fn source(s: &Session, v: &Value, fmt: &str) -> Option<String> {
    let non_empty = |t: String| if t.is_empty() { None } else { Some(t) };
    match fmt {
        "formatted" => {
            if marked_copy(s, v).is_some() {
                return Some(String::new());
            }
            let f = own_copy(s, v)?;
            // System clipboard text that isn't our own copy means someone else copied since.
            match p::str(v, "text") {
                Some(t) if f.plain_text() != t.replace("\r\n", "\n") => None,
                _ => Some(String::new()),
            }
        }
        "rtf" => p::str(v, "rtf").map(str::to_string).or_else(|| clip_text(s, v).filter(|t| looks_like_rtf(t))).and_then(non_empty),
        "html" => p::str(v, "html").map(str::to_string).or_else(|| clip_text(s, v).filter(|t| looks_like_html(t))).and_then(non_empty),
        "picture" => p::str(v, "picture").map(str::to_string).and_then(non_empty),
        "text" => clip_text(s, v).and_then(non_empty),
        _ => None,
    }
}

/// Formats the clipboard can be pasted as, best first.
pub fn available(s: &Session, v: &Value) -> Vec<&'static str> {
    FORMATS.iter().map(|(id, _)| *id).filter(|id| source(s, v, id).is_some()).collect()
}

fn formats_json(ids: &[&str]) -> Value {
    json!(ids.iter().map(|id| json!({"id": id, "label": FORMATS.iter().find(|(f, _)| f == id).map(|(_, l)| *l).unwrap_or(*id)})).collect::<Vec<_>>())
}

/// Refuse clipboard params too big to paste: HTML may carry a Doc4Me copy
/// ([`crate::clip_transfer::MAX_HTML_BYTES`]), text and RTF up to [`MAX_PASTE_BYTES`].
pub(crate) fn check_sizes(v: &Value, keys: &[&str]) -> Result<(), CmdError> {
    for &k in keys {
        let max = if k == "html" { crate::clip_transfer::MAX_HTML_BYTES } else { MAX_PASTE_BYTES };
        if p::str(v, k).is_some_and(|t| t.len() > max) {
            return Err(CmdError::Params(format!("`{k}` is larger than {} MB", max >> 20)));
        }
    }
    Ok(())
}

/// Where pasted system clipboard content came from (File › Options › Advanced › Cut, copy, and
/// paste has a setting for each).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// This session's own copy.
    Ours,
    /// A copy from Doc4Me in another window or process.
    Doc4Me,
    /// Another program.
    Other,
}

/// The Doc4Me copy in the system clipboard's HTML (`html` param): this session's own copy when
/// it carries our token, else the copy it carries. `None` when there is none or it can't be read.
pub(crate) fn marked_copy(s: &Session, v: &Value) -> Option<(Fragment, Origin)> {
    let html = p::str(v, "html")?;
    let payload = crate::clip_transfer::payload_from_html(html)?;
    if s.clipboard_token.as_deref() == Some(payload.token.as_str())
        && let Some(f) = &s.clipboard
    {
        return Some((f.clone(), Origin::Ours));
    }
    match crate::clip_transfer::fragment_from_payload(&payload) {
        Ok(f) => Some((f, Origin::Doc4Me)),
        Err(e) => {
            log::warn!("clipboard: the Doc4Me copy couldn't be read ({e}); pasting its HTML");
            None
        }
    }
}

/// What a plain Paste takes from the system clipboard's HTML or RTF, best first: a Doc4Me copy,
/// else (unless the clipboard's text is our own copy's) another program's HTML, else its RTF.
/// `None` leaves the paste to the text and our own copy.
pub(crate) fn from_system(s: &mut Session, v: &Value) -> Option<(Fragment, Origin)> {
    if let Some(found) = marked_copy(s, v) {
        return Some(found);
    }
    let text = p::str(v, "text").map(|t| t.replace("\r\n", "\n"));
    if let (Some(t), Some(f)) = (&text, &s.clipboard)
        && f.plain_text() == *t
    {
        return None;
    }
    let has_content = |f: &Fragment| f.blocks.iter().any(|b| !b.as_para().is_some_and(Paragraph::is_empty));
    let html = p::str(v, "html").filter(|h| !h.trim().is_empty());
    let rtf = p::str(v, "rtf").filter(|r| looks_like_rtf(r));
    // HTML naming its pictures by local file (Word's clipboard HTML) would lose them: RTF, which
    // carries them, goes first then. So does a copied picture whose HTML only has its web address.
    let only_an_address = |h: &str| !doc4me_formats::html::has_text(html_fragment(h)) && !h.contains("data:image");
    let rtf_first = rtf.is_some() && html.is_some_and(|h| names_local_pictures(h) || only_an_address(h));
    for use_rtf in if rtf_first { [true, false] } else { [false, true] } {
        let doc = if use_rtf {
            rtf.and_then(|r| doc4me_formats::rtf::import(r.as_bytes()).ok())
        } else {
            html.map(|h| import_html(h, text.as_deref().filter(|t| t.len() <= MAX_PASTE_BYTES)))
        };
        if let Some(d) = doc {
            let f = adopt(s, d);
            if has_content(&f) {
                return Some((f, Origin::Other));
            }
        }
    }
    None
}

/// Whether a copy another program put on the clipboard as a picture, with these formats beside it
/// (`text`, `html` and `rtf`), is that picture: they hold nothing else. A browser's Copy Image adds
/// HTML with the picture's address, and may add the address or the description as text. Formatted
/// text, or RTF that carries the picture with its size and cropping, is pasted instead.
pub fn picture_first(v: &Value) -> bool {
    let html = p::str(v, "html").map(html_fragment);
    let text = p::str(v, "text").unwrap_or("").trim();
    if !text.is_empty() && !html.is_some_and(|h| doc4me_formats::html::is_named_picture(h, text)) {
        return false;
    }
    if html.is_some_and(doc4me_formats::html::has_text) {
        return false;
    }
    let rtf = p::str(v, "rtf").filter(|r| looks_like_rtf(r) && r.len() <= MAX_PASTE_BYTES);
    !rtf.and_then(|r| doc4me_formats::rtf::import(r.as_bytes()).ok()).is_some_and(|d| {
        // Beside HTML that is the picture alone, the text of an RTF only stands in for it.
        !d.media.is_empty() || (html.is_none() && !d.plain_text(doc4me_doc::StoryRef::Body).trim().is_empty())
    })
}

/// Whether clipboard HTML shows pictures from local files (`file:` sources, Office's VML image
/// data), which a paste doesn't read.
fn names_local_pictures(html: &str) -> bool {
    let lower = html.get(..html.len().min(4 << 20)).unwrap_or("").to_ascii_lowercase();
    lower.contains("src=\"file:") || lower.contains("src='file:") || lower.contains("<v:imagedata")
}

fn paste_special(s: &mut Session, v: &Value) -> CmdResult {
    check_sizes(v, &["text", "html", "rtf"])?;
    if p::str(v, "picture").is_some_and(|t| t.len() > MAX_PICTURE_BYTES) {
        return Err(CmdError::Params(format!("`picture` is larger than {} MB", MAX_PICTURE_BYTES >> 20)));
    }
    let ids = available(s, v);
    let Some(fmt) = p::str(v, "as") else {
        // No format chosen: list them and ask a front end (if any) to show the dialog.
        let mut req = json!({"open": "pasteSpecial", "formats": ids});
        for k in ["text", "html", "rtf", "picture"] {
            if let Some(t) = p::str(v, k) {
                req[k] = json!(t);
            }
        }
        if let Some(own) = p::bool(v, "privateClipboard") {
            req["privateClipboard"] = json!(own);
        }
        s.push_ui_request(req);
        return Ok(json!({"formats": formats_json(&ids)}));
    };
    let fmt = match fmt.to_ascii_lowercase().as_str() {
        "formatted" | "keep" | "doc4me" => "formatted",
        "rtf" => "rtf",
        "html" => "html",
        "picture" | "png" | "image" => "picture",
        "text" | "unformatted" | "plain" => "text",
        other => return Err(CmdError::Params(format!("unknown format `{other}` (formatted, rtf, html, picture or text)"))),
    };
    let Some(src) = source(s, v, fmt) else {
        return Err(CmdError::Failed(if ids.is_empty() {
            "the clipboard is empty".into()
        } else {
            format!("the clipboard has no {fmt} content (available: {})", ids.join(", "))
        }));
    };
    // This document's own copy as HTML or RTF, which can be what a tracked cut took away.
    let own = match fmt {
        "html" | "rtf" if v.get(fmt).is_none_or(Value::is_null) => own_copy(s, v).is_some(),
        "html" => matches!(marked_copy(s, v), Some((_, Origin::Ours))),
        _ => false,
    };
    let mut frag = match fmt {
        "text" => {
            super::paste_text_spaced(s, &src.replace("\r\n", "\r").replace('\n', "\r"))?;
            let mut r = sel_result(s)?;
            r["pastedAs"] = json!(fmt);
            return Ok(r);
        }
        "picture" => {
            let mut r = super::insert::picture(s, &json!({"data": src}))?;
            r["pastedAs"] = json!(fmt);
            return Ok(r);
        }
        "formatted" => match marked_copy(s, v) {
            Some((f, _)) => f,
            None => s.clipboard.clone().ok_or_else(|| CmdError::Failed("the clipboard is empty".into()))?,
        },
        // Without an HTML flavour `src` is the text itself, which says nothing about its line feeds.
        "html" => adopt(s, import_html(&src, p::str(v, "html").and(p::str(v, "text")))),
        _ => adopt(s, doc4me_formats::rtf::import(src.as_bytes()).map_err(|e| CmdError::Failed(format!("bad RTF: {e}")))?),
    };
    // Not with text boxes: read from HTML or RTF, they have lost what their links are found by.
    if own && frag.parts.is_empty() {
        frag.radio_source = s.clipboard.as_ref().and_then(|copy| copy.radio_source);
    }
    insert_spaced(s, frag, fmt != "formatted")?;
    let mut r = sel_result(s)?;
    r["pastedAs"] = json!(fmt);
    Ok(r)
}

/// Replace the selection with `frag`, marking it as an insertion under Track Changes.
pub fn insert(s: &mut Session, frag: Fragment) -> Result<(), CmdError> {
    insert_with(s, frag, true, false, false)
}

/// [`insert`], for text pasted from the clipboard: words pasted right after the end of a sentence
/// get the space they are missing (see [`wants_space`]).
/// A copied table pasted in a table cell goes the way Word's Paste does it (rows inserted or cells
/// overwritten; see [`super::paste_cells`]). `contrast`: another program's content, whose text
/// colours are checked against where they land (see [`super::paste_contrast`]).
pub(crate) fn insert_spaced(s: &mut Session, frag: Fragment, contrast: bool) -> Result<(), CmdError> {
    if super::paste_cells::paste_cells(s, &frag, CellFormatting::Source, contrast)? {
        return Ok(());
    }
    insert_with(s, frag, true, true, contrast)
}

/// [`insert_spaced`] for Merge Formatting: cells pasted over a table keep the table's cell
/// formatting.
pub(crate) fn insert_merged(s: &mut Session, frag: Fragment) -> Result<(), CmdError> {
    if super::paste_cells::paste_cells(s, &frag, CellFormatting::Destination, false)? {
        return Ok(());
    }
    insert_with(s, frag, true, true, false)
}

/// The first character a reader sees of the text a fragment starts with: tracked deletions and
/// zero-width markers are skipped, so deleted text in front doesn't hide the first word, and a visible
/// leading space still means no space is added.
fn first_char(frag: &Fragment) -> Option<char> {
    match frag.blocks.first() {
        Some(Block::Para(p)) => shown_after(p, &p.deleted_ranges(), 0, usize::MAX, 1).first().copied(),
        _ => None,
    }
}

/// Smart spacing: words pasted right after the end of a sentence get the space the
/// full stop, `!` or `?` is missing, as Word does with its paste spacing option on (File ›
/// Options › Advanced, `pasteAdjustsSpacing`; on by default). `first` is the first character about
/// to be pasted. Call it after [`super::controls::prepare_edit`] (a placeholder about to be
/// replaced is the selection, not the text before the caret) and before the selection is deleted;
/// the paste then puts the space in front of the pasted text, in the same revision and undo step.
///
/// Nothing is added after `,` `;` `:` (the text goes on within the sentence), before a digit or
/// symbol (`3.` + `14`), before a letter of a script written without spaces between words (Han,
/// Hiragana, Katakana, Thai: `你好.` + `世界`), after punctuation that does not follow a word or a
/// closing bracket or quote (`...`), in front of a letter or digit (inside `e.g`), or when the
/// selection being replaced starts with a letter or digit (`com` in `www.example.com`; for a
/// column or cell block, see [`block_starts_with_word`]). Tracked deletions and zero-width markers
/// (fields, comments, bookmarks, permission ranges, content-control edges) are skipped: the text
/// is read as it reads with the changes accepted, and a caret just before a field's end marker is
/// read as just after it, where text goes. A tracked-deleted paragraph mark is skipped too: the
/// paragraph reads as joined to the next one in its container.
pub(crate) fn wants_space(s: &Session, first: Option<char>) -> bool {
    if !s.prefs.paste_adjusts_spacing || !first.is_some_and(|c| c.is_alphabetic() && !unspaced_script(c)) {
        return false;
    }
    let (mut a, mut b) = s.sel.ordered();
    if a == b {
        a = s.doc.past_field_ends(&a);
        b = a.clone();
    }
    if s.doc.para_at(&a).is_some() {
        // The selection is replaced: a word replaced by a word keeps what is around it.
        if a != b && read_after(&s.doc, &a, Some(&b), 1).first().is_some_and(|c| c.is_alphanumeric()) {
            return false;
        }
        let mut before = read_before(&s.doc, &a, 2).into_iter();
        if !(matches!(before.next(), Some('.' | '!' | '?'))
            && before.next().is_some_and(|c| c.is_alphanumeric() || matches!(c, ')' | ']' | '}' | '"' | '\u{201D}' | '\u{2019}')))
        {
            return false;
        }
    } else {
        return false;
    }
    let inside_word = read_after(&s.doc, &b, None, 1).first().is_some_and(|c| c.is_alphanumeric());
    !inside_word
}

/// Is `c` from a script that doesn't put spaces between words?
fn unspaced_script(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF // Thai, Lao
        | 0x1000..=0x109F | 0x1780..=0x17FF // Myanmar, Khmer
        | 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9D // Japanese kana
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF) // Han
}

/// Does the first non-empty piece of a column block start with a letter or digit? A paste that
/// replaces the block (deleting it first) then adds no space, as for an ordinary selection.
pub(super) fn block_starts_with_word(s: &Session, segs: &[(Pos, Pos)]) -> bool {
    segs.iter()
        .map(|(a, b)| (s.doc.clamp(a), s.doc.clamp(b)))
        .find(|(a, b)| a != b && a.story == b.story && a.path == b.path)
        .is_some_and(|(a, b)| read_after(&s.doc, &a, Some(&b), 1).first().is_some_and(|c| c.is_alphanumeric()))
}

/// The paragraph after the one at `at` in the same container, if there is one.
fn next_sibling(doc: &Document, at: &Pos) -> Option<Pos> {
    let path = at.path.with_last(at.path.last().saturating_add(1));
    match doc.block(at.story, &path) {
        Some(Block::Para(_)) => Some(Pos { story: at.story, path, off: 0 }),
        _ => None,
    }
}

/// Up to `n` shown characters before `at`, nearest first ([`shown_before`]), continuing at the end
/// of the previous paragraph of the container while that paragraph's mark is tracked-deleted
/// (accepted, it joins this one). A surviving mark or the container's start ends the walk.
fn read_before(doc: &Document, at: &Pos, n: usize) -> Vec<char> {
    let mut at = at.clone();
    let mut out = Vec::new();
    while let Some(p) = doc.para_at(&at) {
        out.extend(shown_before(p, &p.deleted_ranges(), at.off, n - out.len()));
        if out.len() >= n || at.path.last() == 0 {
            break;
        }
        let path = at.path.with_last(at.path.last() - 1);
        match doc.block(at.story, &path) {
            Some(Block::Para(q)) if q.mark.del.is_some() => at = Pos { story: at.story, off: q.text.len(), path },
            _ => break,
        }
    }
    out
}

/// Up to `n` shown characters from `at` on ([`shown_after`]), continuing into the next paragraph
/// of the container while the paragraph's mark is tracked-deleted. With `end` (the end of a
/// replaced selection) nothing at or past it is read.
fn read_after(doc: &Document, at: &Pos, end: Option<&Pos>, n: usize) -> Vec<char> {
    let mut at = at.clone();
    let mut out = Vec::new();
    while let Some(p) = doc.para_at(&at) {
        let limit = end.filter(|e| e.story == at.story && e.path == at.path).map_or(usize::MAX, |e| e.off);
        out.extend(shown_after(p, &p.deleted_ranges(), at.off, limit, n - out.len()));
        if out.len() >= n || limit != usize::MAX || p.mark.del.is_none() {
            break;
        }
        let Some(next) = next_sibling(doc, &at) else { break };
        at = next;
    }
    out
}

/// Is object `k` of `p` one a reader doesn't see: a zero-width marker (field, comment, bookmark,
/// permission range or content-control edge)? A control's edges count too: its placeholder is
/// replaced before the text is read, so what is left of the control is its text, and the edges
/// around it are no more visible than a field's.
fn is_hidden_marker(p: &Paragraph, k: usize) -> bool {
    p.objects.get(k).is_some_and(InlineObject::is_marker)
}

/// Up to `n` characters of `p` before byte `off`, nearest first, without tracked deletions
/// (`deleted`, in order) and zero-width markers. It stops once it has them: a long paragraph with many
/// deletions costs no more than the few characters it reads and the deletions it steps over.
fn shown_before(p: &Paragraph, deleted: &[std::ops::Range<usize>], off: usize, n: usize) -> Vec<char> {
    let mut out = Vec::with_capacity(n);
    let Some(head) = p.text.get(..off) else { return out };
    let mut j = deleted.partition_point(|r| r.start < off);
    // The index of the next object back, walked with the characters: one count, not one per marker.
    let mut k = head.chars().filter(|c| *c == OBJ).count();
    for (i, c) in head.char_indices().rev() {
        while j > 0 && deleted[j - 1].start > i {
            j -= 1;
        }
        let marker = c == OBJ && {
            k -= 1;
            is_hidden_marker(p, k)
        };
        if (j > 0 && deleted[j - 1].end > i) || marker {
            continue;
        }
        out.push(c);
        if out.len() == n {
            break;
        }
    }
    out
}

/// Up to `n` characters of `p` from byte `off` on and before byte `limit`, without tracked
/// deletions and zero-width markers; the mirror of [`shown_before`].
fn shown_after(p: &Paragraph, deleted: &[std::ops::Range<usize>], off: usize, limit: usize, n: usize) -> Vec<char> {
    let mut out = Vec::with_capacity(n);
    let Some(tail) = p.text.get(off..) else { return out };
    let mut k = deleted.partition_point(|r| r.end <= off);
    // The index of the next object, walked with the characters (see `shown_before`).
    let mut obj = p.text[..off].chars().filter(|c| *c == OBJ).count();
    for (d, c) in tail.char_indices() {
        let i = off + d;
        if i >= limit {
            break;
        }
        while k < deleted.len() && deleted[k].end <= i {
            k += 1;
        }
        let marker = c == OBJ && {
            obj += 1;
            is_hidden_marker(p, obj - 1)
        };
        if (k < deleted.len() && deleted[k].start <= i) || marker {
            continue;
        }
        out.push(c);
        if out.len() == n {
            break;
        }
    }
    out
}

/// Paste the fragment as-is, so a table pasted into a cell becomes a nested table rather than
/// replacing the destination cells with its rows. `contrast` as in [`insert_spaced`].
pub(crate) fn insert_nested(s: &mut Session, frag: Fragment, contrast: bool) -> Result<(), CmdError> {
    insert_with(s, frag, false, true, contrast)
}

fn insert_with(s: &mut Session, mut frag: Fragment, prepare_table: bool, spaced: bool, contrast: bool) -> Result<(), CmdError> {
    // The pasted text keeps its own formatting; what Backspace carried over is not for after it.
    s.forget_carried();
    super::controls::prepare_edit(s)?;
    if prepare_table && frag.blocks.len() == 1 && matches!(frag.blocks.first(), Some(Block::Table(_))) {
        super::table::prepare_replacement(s)?;
    }
    let space = spaced && wants_space(s, first_char(&frag));
    let at = delete_selection(s)?;
    // Read before the contrast check, which turns a table too deep to nest into its paragraphs: a
    // single pasted table must not count as several paragraphs below.
    let first_props = match frag.blocks.first() {
        Some(Block::Para(first)) if frag.blocks.len() > 1 => Some(first.props.clone()),
        _ => None,
    };
    if contrast {
        super::paste_contrast::normalize_fragment(&s.doc, &at, &mut frag);
    }
    let track = s.doc.settings.track_changes;
    // The copied text's own tracked changes keep their authors here.
    s.doc.adopt_revisions(&mut frag);
    let mut rid = None;
    if track {
        // What the last command cut, pasted again: the two ends of a move.
        let r = match super::moves::take_paste(s, &frag) {
            Some(r) => r,
            None => super::new_revision(s, doc4me_doc::RevisionKind::Insert),
        };
        rid = Some(r);
        for b in &mut frag.blocks {
            each_para(b, 0, &mut |p| {
                for run in &mut p.runs {
                    run.props.ins = Some(r);
                    // Text deleted in the source stays deleted: inserted, then deleted.
                    run.props.fmt_change = None;
                }
                p.mark.ins = None;
                p.mark.del = None;
            });
        }
        super::table::mark_rows_inserted(s, &mut frag.blocks, rid);
    }
    let mut at = at;
    if space {
        super::paste_text_in(s, " ", rid)?;
        at = s.sel.focus.clone();
    }
    let before_props = track.then(|| s.doc.para_at(&at).map(|p| p.props.clone())).flatten();
    s.separate_radio_forms(&mut frag)?;
    let end =
        if frag.radio_source == Some(s.document_id()) { s.doc.insert_fragment_linked(&at, &frag)? } else { s.doc.insert_fragment(&at, &frag)? };
    // The first of several pasted paragraphs brings its paragraph mark and formatting.
    if let Some(first_props) = first_props {
        let p = s.doc.para_mut(at.story, &at.path)?;
        p.props = first_props;
        if let Some(before) = &before_props {
            // Tracked: the destination's own revisions stay, and the change below records the rest.
            p.props.fmt_change = before.fmt_change.clone();
            p.props.num_change = before.num_change.clone();
        }
        p.touch();
    }
    if track && let Some(before) = before_props {
        crate::cmd::fmt_revisions::record_para_props(s, at.story, &at.path, &before)?;
    }
    // The paragraph marks the paste added are inserted too, so rejecting it joins the
    // paragraphs again. The last paragraph ends with the original mark and keeps it.
    if let Some(r) = rid
        && at.story == end.story
        && at.path.parent() == end.path.parent()
    {
        for i in at.path.last()..end.path.last() {
            if let Ok(p) = s.doc.para_mut(at.story, &at.path.with_last(i)) {
                p.mark.ins = Some(r);
                p.mark.del = None;
                p.touch();
            }
        }
    }
    s.sel = Selection::caret(end);
    Ok(())
}

/// Merge Formatting: the pasted text takes the formatting where it lands — the paragraph's
/// and the caret's — keeping only its emphasis (bold, italic, underline, strikethrough).
pub(crate) fn merge_formatting(s: &Session, frag: &mut Fragment) {
    let styles = frag.styles.clone().unwrap_or_else(|| s.doc.styles.clone());
    merge_formatting_from(s, frag, &styles);
}

fn merge_formatting_from(s: &Session, frag: &mut Fragment, source_styles: &StyleSheet) {
    let mut base = s.typing_props();
    base.ins = None;
    base.del = None;
    base.fmt_change = None;
    let (start, _) = s.sel.ordered();
    let para = s.doc.para_at(&start).map(|p| p.props.clone()).unwrap_or_default();
    let (filename, _) = s.resolved_filenames();
    let fields = FieldCtx {
        title: s.doc.core.title.as_str().into(),
        author: s.doc.core.creator.as_str().into(),
        filename: filename.into(),
        ..Default::default()
    };
    for b in &mut frag.blocks {
        each_para(b, 0, &mut |p| {
            let (_, source_para) = source_styles.para_style_props(p.props.style.as_deref().unwrap_or("Normal"));
            p.props = para.clone();
            let mut start: usize = 0;
            let mut objects = p.objects.as_slice();
            for run in &mut p.runs {
                let end = start.saturating_add(run.len);
                let text = p.text.get(start..end).unwrap_or_default();
                start = end;
                // Objects are ordered by their placeholders. Split once per run instead of
                // searching the paragraph again for each field.
                let count = if objects.is_empty() { 0 } else { text.matches(OBJ).count().min(objects.len()) };
                let (run_objects, rest) = objects.split_at(count);
                objects = rest;
                let src = std::mem::replace(&mut run.props, base.clone());
                let e = emphasis_of(source_styles, &src);
                let (bold, italic) = shown_emphasis(text, run_objects, &e, &source_para, &fields);
                // Apply visible emphasis to both scripts, as the Bold and Italic buttons do.
                if bold {
                    run.props.bold = Some(true);
                    run.props.bold_cs = Some(true);
                }
                if italic {
                    run.props.italic = Some(true);
                    run.props.italic_cs = Some(true);
                }
                if e.underline.is_some_and(|u| u != doc4me_doc::props::Underline::None) {
                    run.props.underline = e.underline;
                }
                if e.strike == Some(true) {
                    run.props.strike = Some(true);
                }
                (run.props.link, run.props.link_info) = (src.link, src.link_info);
                // Tracked changes are not formatting: text deleted in the source stays deleted.
                run.props.ins = src.ins;
                run.props.del = src.del;
            }
            p.touch();
        });
    }
}

/// Only emphasis from the run and its character style chain can become direct formatting.
fn emphasis_of(styles: &StyleSheet, src: &CharProps) -> CharProps {
    let mut e = CharProps::default();
    if let Some(id) = src.style.as_deref() {
        for st in styles.chain(id) {
            if st.kind == StyleKind::Character || st.kind == StyleKind::Paragraph {
                e.overlay(&st.chr);
            }
        }
    }
    e.overlay(&CharProps { style: None, ..src.clone() });
    e
}

/// Which of the run's own bold and italic its source text and inline objects show.
/// Paragraph properties can choose the complex-script channel or provide its own toggle,
/// which prevents borrowing Latin. `fields` gives the document's title, author and file name.
fn shown_emphasis(text: &str, objects: &[InlineObject], run: &CharProps, para: &CharProps, fields: &FieldCtx) -> (bool, bool) {
    let shown = ResolvedChar::from(&CharProps {
        cs: run.cs.or(para.cs),
        rtl: run.rtl.or(para.rtl),
        bold: run.bold,
        italic: run.italic,
        bold_cs: run.bold_cs.or(para.bold_cs.map(|_| false)),
        italic_cs: run.italic_cs.or(para.italic_cs.map(|_| false)),
        ..Default::default()
    });
    let (mut bold, mut italic) = (false, false);
    let field_text: String = objects.iter().filter_map(|o| drawn_text(o, fields)).collect();
    for ch in text.chars().chain(field_text.chars()).filter(|c| doc4me_layout::para::draws_something(*c)) {
        if shown.uses_complex(ch) {
            bold |= shown.bold_cs;
            italic |= shown.italic_cs;
        } else {
            bold |= shown.bold;
            italic |= shown.italic;
        }
        if bold && italic {
            break;
        }
    }
    (bold, italic)
}

/// The text an inline object draws in the run's font, as far as the fragment can know it: a
/// field's stored result, or one digit standing for a mark or a number that layout generates (a
/// note reference's mark, PAGE, an EQ result), which the fragment cannot reproduce but which
/// shows the run's emphasis. Other fields draw what layout shows for them with the document's
/// properties in `fields` (TITLE, AUTHOR and FILENAME with no stored result show the document's
/// title, author and file name); ASK and SET draw nothing. Fields shown as their code and legacy
/// form fields are left out: the fragment cannot reproduce how they are displayed.
fn drawn_text<'a>(object: &'a InlineObject, fields: &FieldCtx) -> Option<Cow<'a, str>> {
    match object {
        InlineObject::NoteRef { custom, .. } => Some(Cow::Borrowed(if custom.is_empty() { "1" } else { custom })),
        InlineObject::Field { instr, result, code: false, .. } => match doc4me_layout::fields::field_name(instr).as_str() {
            "STYLEREF" if !result.is_empty() => Some(Cow::Borrowed(result.as_str())),
            "PAGE" | "NUMPAGES" | "SECTION" | "SECTIONPAGES" | "PAGEREF" | "STYLEREF" | "EQ" => Some(Cow::Borrowed("1")),
            _ => Some(doc4me_layout::fields::field_text(instr, result, fields).0).filter(|t| !t.is_empty()).map(Cow::Owned),
        },
        _ => None,
    }
}

/// Every paragraph in a block, tables included (bounded depth).
pub(crate) fn each_para(b: &mut Block, depth: usize, f: &mut dyn FnMut(&mut Paragraph)) {
    if depth > MAX_DEPTH {
        return;
    }
    match b {
        Block::Para(p) => f(p),
        Block::Table(t) => {
            for row in &mut t.rows {
                for cell in &mut row.cells {
                    for cb in &mut cell.blocks {
                        each_para(Arc::make_mut(cb), depth + 1, f);
                    }
                }
            }
        }
    }
}

/// Indent each side of a pasted `<blockquote>` whose page gives it no margins, points.
const BLOCKQUOTE_INDENT: f32 = 36.0;

/// Another program's HTML clipboard payload as a document. A `<blockquote>` there is how
/// LibreOffice (and many web pages) write a paragraph indented on both sides, not a quotation: it
/// pastes as a Normal paragraph indented by the page's `blockquote` margins, else half an inch each
/// side, rather than in the Quote style. Opening an .html file keeps `<blockquote>` as Quote.
///
/// `text` is the plain text of the same copy: it tells the line breaks of the page from the line
/// feeds of its source when the HTML came without the page's `white-space`.
fn import_html(html: &str, text: Option<&str>) -> Document {
    let fragment = doc4me_formats::html::keep_text_breaks(html_fragment(html), text.unwrap_or_default());
    let mut doc = doc4me_formats::html::import(&fragment);
    let (left, right) = blockquote_margins(html);
    for b in &mut doc.body {
        each_para(std::sync::Arc::make_mut(b), 0, &mut |p| {
            if p.props.style.as_deref() == Some("Quote") {
                p.props.style = None;
                p.props.indent_left.get_or_insert(left);
                p.props.indent_right.get_or_insert(right);
                p.touch();
            }
        });
    }
    doc
}

/// The left and right margins (points) the payload's `<style>` sheets give `blockquote` — LibreOffice
/// writes `blockquote { margin-left: 1cm; margin-right: 1cm }` — else [`BLOCKQUOTE_INDENT`].
fn blockquote_margins(html: &str) -> (f32, f32) {
    let len = |v: &str| doc4me_formats::html::css_len_pt(v).map(|x| x.clamp(0.0, 1584.0));
    let (mut left, mut right) = (BLOCKQUOTE_INDENT, BLOCKQUOTE_INDENT);
    let lower = html.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(at) = rest.find("<style") {
        let tag = rest.get(at..).unwrap_or("");
        let sheet = tag.find('>').and_then(|j| tag.get(j + 1..)).unwrap_or("");
        let end = sheet.find("</style").unwrap_or(sheet.len());
        for rule in sheet.get(..end).unwrap_or("").split('}') {
            let Some((sel, decls)) = rule.split_once('{') else { continue };
            if !sel.split(',').any(|s| s.trim().trim_start_matches("<!--").trim() == "blockquote") {
                continue;
            }
            for d in decls.split(';') {
                let Some((name, v)) = d.split_once(':') else { continue };
                match name.trim() {
                    "margin-left" => left = len(v).unwrap_or(left),
                    "margin-right" => right = len(v).unwrap_or(right),
                    "margin" => {
                        let vals: Vec<&str> = v.split_whitespace().take(4).collect();
                        let (r, l) = match vals.as_slice() {
                            [a] => (*a, *a),
                            [_, h] | [_, h, _] => (*h, *h),
                            [_, r, _, l] => (*r, *l),
                            _ => continue,
                        };
                        right = len(r).unwrap_or(right);
                        left = len(l).unwrap_or(left);
                    }
                    _ => {}
                }
            }
        }
        rest = sheet.get(end..).unwrap_or("");
    }
    (left, right)
}

/// The HTML itself from a Windows "HTML Format" (CF_HTML) clipboard payload — a `Version:` header
/// giving byte offsets — or the text unchanged. Hostile offsets fall back to the text after the
/// header.
fn html_fragment(html: &str) -> &str {
    if !html.starts_with("Version:") {
        return html;
    }
    let offset = |key: &str| -> Option<usize> {
        let at = html.find(key)?.checked_add(key.len())?;
        let digits: &str = html.get(at..)?.split(['\r', '\n']).next()?;
        digits.trim().parse().ok()
    };
    if let (Some(a), Some(b)) = (offset("StartFragment:"), offset("EndFragment:"))
        && let Some(frag) = html.get(a..b)
    {
        return frag;
    }
    html.find('<').and_then(|i| html.get(i..)).unwrap_or("")
}

/// Section breaks brought in from another document keep their page, but their header and
/// footer ids are that document's: clear them (and the different first page that went with
/// them) so the sections link to the previous section's headers and footers, as in Word.
pub(super) fn unlink_sections(blocks: &mut [Block]) {
    for b in blocks {
        each_para(b, 0, &mut |p| {
            if let Some(sec) = p.section.as_deref_mut() {
                sec.headers = Default::default();
                sec.footers = Default::default();
                sec.title_page = false;
            }
        });
    }
}

/// Turn an imported document into a fragment of the session's document: bring over the media,
/// lists and styles it refers to (renumbered so they can't collide with ours).
fn adopt(s: &mut Session, src: Document) -> Fragment {
    let mut media = BTreeMap::new();
    for (key, data) in &src.media {
        let ext = key.rsplit_once('.').map(|(_, e)| e).unwrap_or("png");
        media.insert(key.clone(), s.doc.add_media(data.to_vec(), ext));
    }
    // With AutoFormat on, pasted lists number in Thai digits like the lists made here; off, they
    // keep the numbering they came with.
    let thai = |s: &Session, levels: &mut [doc4me_doc::numbering::Level]| {
        for l in levels {
            l.format = super::format::auto_num_format(s, l.format);
        }
    };
    let mut abs_map = BTreeMap::new();
    for a in &src.numbering.abstracts {
        let id = s.doc.numbering.next_abstract_id();
        abs_map.insert(a.id, id);
        let mut a = doc4me_doc::numbering::AbstractNum { id, ..a.clone() };
        thai(s, &mut a.levels);
        std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts.push(a);
    }
    let mut num_map = BTreeMap::new();
    for n in &src.numbering.nums {
        let id = s.doc.numbering.next_num_id();
        num_map.insert(n.id, id);
        let abstract_id = abs_map.get(&n.abstract_id).copied().unwrap_or(n.abstract_id);
        let mut n = doc4me_doc::numbering::Num { id, abstract_id, ..n.clone() };
        for (_, l) in &mut n.level_overrides {
            l.format = super::format::auto_num_format(s, l.format);
        }
        std::sync::Arc::make_mut(&mut s.doc.numbering).nums.push(n);
    }
    for st in &src.styles.styles {
        if s.doc.styles.get(&st.id).is_none() {
            std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st.without_changes());
        }
    }
    // Tracked changes in the source (RTF) come along, after our own.
    let mut body = src.body.clone();
    s.doc.adopt_block_revisions(&mut body, &src.revisions);
    let mut blocks: Vec<Block> = body.iter().map(|b| (**b).clone()).collect();
    // Pasted pictures fit where they go (a table cell, a column, a text box), like Insert ›
    // Pictures (layout keeps their size).
    let mut pictures = false;
    for b in &mut blocks {
        each_para(b, 0, &mut |p| pictures |= p.objects.iter().any(|o| matches!(o, doc4me_doc::InlineObject::Image { .. })));
    }
    if pictures {
        let max_w = super::insert::room_at_caret(s);
        for b in &mut blocks {
            crate::io::fit_block_pictures(b, max_w);
        }
    }
    unlink_sections(&mut blocks);
    for b in &mut blocks {
        each_para(b, 0, &mut |p| {
            if let Some(n) = p.props.numbering.as_mut()
                && n.num != 0
            {
                n.num = num_map.get(&n.num).copied().unwrap_or(0);
            }
            for run in &mut p.runs {
                bold_face_to_flag(&mut run.props);
            }
            for o in &mut p.objects {
                if let doc4me_doc::InlineObject::Image { media: key, .. } = o
                    && let Some(k) = media.get(key.as_str())
                {
                    *key = k.clone();
                }
            }
        });
    }
    // Text box stories the imported shapes show; pasting gives each a new story of its own.
    let mut parts: BTreeMap<u32, doc4me_doc::Part> = src.parts.into_iter().filter(|(_, p)| p.kind == doc4me_doc::PartKind::TextBox).collect();
    for part in parts.values_mut() {
        s.doc.adopt_block_revisions(&mut part.blocks, &src.revisions);
    }
    Fragment { blocks, parts, radio_source: Some(0), ..Default::default() }
}

/// Another program's bold or italic face named as a font ("Arial-BoldMT", "SourceSans3-BoldIt")
/// becomes the family with the bold and italic flags, so the Bold and Italic buttons turn it off.
/// Only when they can: the family has a lighter face, and its bold is drawn bold.
fn bold_face_to_flag(c: &mut CharProps) {
    let Some((family, bold, italic)) = c.font.as_deref().and_then(doc4me_fonts::word::face_name) else { return };
    if !bold && !italic {
        return;
    }
    let family = family.into_owned();
    if bold {
        let looks_bold = |r: &doc4me_fonts::word::Resolved| r.synth_bold || r.face.weight >= 600.0;
        let resolve = |bold| doc4me_fonts::word::resolve(&family, bold, italic);
        if !looks_bold(&resolve(true)) || looks_bold(&resolve(false)) {
            return;
        }
        (c.bold, c.bold_cs) = (Some(true), Some(true));
    }
    if italic {
        (c.italic, c.italic_cs) = (Some(true), Some(true));
    }
    c.font = Some(family);
}
