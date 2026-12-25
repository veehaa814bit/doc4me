//! Paste Special: paste the clipboard in a chosen format (formatted, RTF, HTML, unformatted).
//!
//! The clipboard can hold several representations of the same content. Doc4Me's own copy keeps
//! a rich fragment; the system clipboard gives text, and callers (agents, the CLI, a front end
//! with a richer clipboard) may pass `html` or `rtf` too. Text that is itself RTF or HTML source
//! can also be pasted as that format.

use std::collections::BTreeMap;
use std::sync::Arc;

use doc4me_doc::edit::Fragment;
use doc4me_doc::{Block, Document, Paragraph};
use serde_json::{Value, json};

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
    // carries them, goes first then.
    let rtf_first = rtf.is_some() && html.is_some_and(names_local_pictures);
    for use_rtf in if rtf_first { [true, false] } else { [false, true] } {
        let doc = if use_rtf { rtf.and_then(|r| doc4me_formats::rtf::import(r.as_bytes()).ok()) } else { html.map(doc4me_formats::html::import) };
        if let Some(d) = doc {
            let f = adopt(s, d);
            if has_content(&f) {
                return Some((f, Origin::Other));
            }
        }
    }
    None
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
    let frag = match fmt {
        "text" => {
            super::paste_text(s, &src.replace("\r\n", "\r").replace('\n', "\r"))?;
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
        "html" => adopt(s, doc4me_formats::html::import(&src)),
        _ => adopt(s, doc4me_formats::rtf::import(src.as_bytes()).map_err(|e| CmdError::Failed(format!("bad RTF: {e}")))?),
    };
    insert(s, frag)?;
    let mut r = sel_result(s)?;
    r["pastedAs"] = json!(fmt);
    Ok(r)
}

/// Replace the selection with `frag`, marking it as an insertion under Track Changes.
pub fn insert(s: &mut Session, frag: Fragment) -> Result<(), CmdError> {
    insert_with(s, frag, true, false)
}

/// [`insert`], for text pasted from the clipboard: words pasted right after the end of a sentence
/// get the space they are missing (see [`wants_space`]).
pub(crate) fn insert_spaced(s: &mut Session, frag: Fragment) -> Result<(), CmdError> {
    insert_with(s, frag, true, true)
}

/// The first character a fragment shows, when it starts with text.
fn first_char(frag: &Fragment) -> Option<char> {
    match frag.blocks.first()? {
        Block::Para(p) => p.text.chars().next(),
        _ => None,
    }
}

/// Smart spacing (`pasteAdjustsSpacing`): a word about to be pasted right after `.`, `!` or `?`
/// wants the space the sentence end is missing, as in Word. Not in front of a digit (`3.` + `14`),
/// a script written without spaces between words (Thai, Lao, Khmer, Myanmar, Chinese, Japanese),
/// inside a word, after punctuation that doesn't follow a word (`...`), or when the pasted text
/// replaces a word (`com` in `www.example.com`). Tracked deletions and zero-width markers are
/// read over. Call it before the selection is deleted.
pub(crate) fn wants_space(s: &Session, first: Option<char>) -> bool {
    if !s.prefs.paste_adjusts_spacing || !first.is_some_and(|c| c.is_alphabetic() && !unspaced_script(c)) {
        return false;
    }
    let (a, b) = s.sel.ordered();
    let before = shown_near(s, &a, false, 2);
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let ends_sentence = matches!(before.first(), Some('.' | '!' | '?'))
        && before.get(1).is_some_and(|c| c.is_alphanumeric() || matches!(c, ')' | ']' | '}' | '"' | '\u{201D}' | '\u{2019}'));
    ends_sentence && !(a != b && word(shown_near(s, &a, true, 1).first())) && !word(shown_near(s, &b, true, 1).first())
}

/// Is `c` from a script that doesn't put spaces between words?
fn unspaced_script(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF // Thai, Lao
        | 0x1000..=0x109F | 0x1780..=0x17FF // Myanmar, Khmer
        | 0x3040..=0x30FF | 0x31F0..=0x31FF | 0xFF66..=0xFF9D // Japanese kana
        | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF) // Han
}

/// Up to `n` characters a reader sees next to `at` in its paragraph, nearest first: after it with
/// `ahead`, else before it.
fn shown_near(s: &Session, at: &doc4me_doc::Pos, ahead: bool, n: usize) -> Vec<char> {
    let Some(p) = s.doc.para_at(at) else { return Vec::new() };
    let deleted = p.deleted_ranges();
    let mut objects = p.objects.iter();
    let mut shown: Vec<(usize, char)> = Vec::new();
    // Read a bounded stretch: a paragraph may be very long.
    for (i, c) in p.text.char_indices() {
        let marker = c == '\u{fffc}' && objects.next().is_some_and(doc4me_doc::InlineObject::is_marker);
        if marker || deleted.get(deleted.partition_point(|r| r.end <= i)).is_some_and(|r| r.start <= i) {
            continue;
        }
        if ahead && i >= at.off {
            shown.push((i, c));
            if shown.len() >= n {
                break;
            }
        } else if !ahead {
            if i >= at.off {
                break;
            }
            shown.insert(0, (i, c));
            shown.truncate(n);
        }
    }
    shown.into_iter().map(|(_, c)| c).collect()
}

/// Paste the fragment as-is, so a table pasted into a cell becomes a nested table rather than
/// replacing the destination cells with its rows.
pub(crate) fn insert_nested(s: &mut Session, frag: Fragment) -> Result<(), CmdError> {
    insert_with(s, frag, false, false)
}

fn insert_with(s: &mut Session, mut frag: Fragment, prepare_table: bool, spaced: bool) -> Result<(), CmdError> {
    super::controls::prepare_edit(s)?;
    if prepare_table && frag.blocks.len() == 1 && matches!(frag.blocks.first(), Some(Block::Table(_))) {
        super::table::prepare_replacement(s)?;
    }
    let space = spaced && wants_space(s, first_char(&frag));
    let at = delete_selection(s)?;
    let track = s.doc.settings.track_changes;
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
                    run.props.del = None;
                    run.props.fmt_change = None;
                }
                p.mark.ins = None;
                p.mark.del = None;
            });
        }
    }
    if space && let Some(Block::Para(p)) = frag.blocks.first_mut() {
        let mut props = p.props_at(0).clone();
        props.link = None;
        p.insert_text(0, " ", &props)?;
    }
    s.separate_radio_forms(&mut frag)?;
    let end = s.doc.insert_fragment(&at, &frag)?;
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

/// Merge Formatting: the pasted text takes the formatting where it lands (the paragraph's and the
/// caret's), keeping only its emphasis (bold, italic, underline, strikethrough), its links and
/// its tracked changes.
pub(crate) fn merge_formatting(s: &Session, frag: &mut Fragment) {
    let mut base = s.typing_props();
    base.ins = None;
    base.del = None;
    base.fmt_change = None;
    let para = s.doc.para_at(&s.sel.ordered().0).map(|p| p.props.clone()).unwrap_or_default();
    let styles = frag.styles.clone().unwrap_or_else(|| s.doc.styles.clone());
    for b in &mut frag.blocks {
        each_para(b, 0, &mut |p| {
            p.props = para.clone();
            for run in &mut p.runs {
                let src = std::mem::replace(&mut run.props, base.clone());
                // A character style's emphasis counts, a paragraph style's (a bold heading) doesn't.
                let mut e = doc4me_doc::props::CharProps::default();
                for st in src.style.as_deref().map(|id| styles.chain(id)).unwrap_or_default() {
                    e.overlay(&st.chr);
                }
                e.overlay(&src);
                if e.bold == Some(true) {
                    run.props.bold = Some(true);
                }
                if e.italic == Some(true) {
                    run.props.italic = Some(true);
                }
                if e.underline.is_some_and(|u| u != doc4me_doc::props::Underline::None) {
                    run.props.underline = e.underline;
                }
                if e.strike == Some(true) {
                    run.props.strike = Some(true);
                }
                run.props.link = src.link;
                run.props.ins = src.ins;
                run.props.del = src.del;
            }
            p.touch();
        });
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
    let next_abs = s.doc.numbering.abstracts.iter().map(|a| a.id.saturating_add(1)).max().unwrap_or(0);
    let mut abs_map = BTreeMap::new();
    for (i, a) in src.numbering.abstracts.iter().enumerate() {
        let id = next_abs.saturating_add(i as u32);
        abs_map.insert(a.id, id);
        let mut a = doc4me_doc::numbering::AbstractNum { id, ..a.clone() };
        thai(s, &mut a.levels);
        std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts.push(a);
    }
    let next_num = s.doc.numbering.nums.iter().map(|n| n.id.saturating_add(1)).max().unwrap_or(1).max(1);
    let mut num_map = BTreeMap::new();
    for (i, n) in src.numbering.nums.iter().enumerate() {
        let id = next_num.saturating_add(i as u32);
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
            std::sync::Arc::make_mut(&mut s.doc.styles).upsert(st.clone());
        }
    }
    let mut blocks: Vec<Block> = src.body.iter().map(|b| (**b).clone()).collect();
    // Pasted pictures fit our text width, like Insert › Pictures (layout keeps their size).
    let max_w = crate::io::text_width(&s.doc);
    for b in &mut blocks {
        crate::io::fit_block_pictures(b, max_w);
    }
    for b in &mut blocks {
        each_para(b, 0, &mut |p| {
            if let Some(n) = p.props.numbering.as_mut()
                && n.num != 0
            {
                n.num = num_map.get(&n.num).copied().unwrap_or(0);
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
    let parts = src.parts.into_iter().filter(|(_, p)| p.kind == doc4me_doc::PartKind::TextBox).collect();
    Fragment { blocks, parts, radio_source: Some(0), ..Default::default() }
}
