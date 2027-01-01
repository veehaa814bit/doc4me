//! Working with fields like Word's field keys: show codes instead of results (Alt+F9, Shift+F9),
//! edit a field's code, unlink a field to plain text (Ctrl+Shift+F9), lock and unlock it against
//! updates (Ctrl+F11, Ctrl+Shift+F11) and move from field to field (Alt+F1, Shift+F11).
//!
//! Two kinds of field are handled: a simple field ([`InlineObject::Field`], one object whose result
//! is cached text) and a range field ([`InlineObject::FieldStart`] … [`InlineObject::FieldEnd`],
//! whose result is the ordinary content between the markers, e.g. a Zotero citation). Showing the
//! code instead of the result applies to simple fields; range fields keep showing their result.

use doc4me_doc::para::{InlineObject, OBJ};
#[cfg(not(target_arch = "wasm32"))]
use doc4me_doc::props::CharProps;
use doc4me_doc::{Pos, StoryRef};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Longest field code accepted.
const MAX_CODE: usize = 4096;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("view.fieldCodes", "Field Codes", "View › Show", |s, v| {
            s.view.field_codes = p::bool(v, "value").unwrap_or(!s.view.field_codes);
            s.relayout();
            Ok(json!({"value": s.view.field_codes}))
        })
        .key("Alt+F9")
        .params(r#"{"value"?: bool}"#)
        .pure(),
        CommandSpec::new("fields.toggleCode", "Toggle Field Codes", "Insert › Text › Quick Parts", toggle_code).key("Shift+F9"),
        CommandSpec::new("fields.setCode", "Edit Field Code", "Insert › Text › Quick Parts", set_code).params(r#"{"code": string}"#),
        CommandSpec::new("fields.unlink", "Unlink Fields", "Insert › Text › Quick Parts", unlink).key("Mod+Shift+F9"),
        CommandSpec::new("fields.lock", "Lock Fields", "Insert › Text › Quick Parts", |s, _| set_locked(s, true)).key("Mod+F11"),
        CommandSpec::new("fields.unlock", "Unlock Fields", "Insert › Text › Quick Parts", |s, _| set_locked(s, false)).key("Mod+Shift+F11"),
        CommandSpec::new("fields.next", "Next Field", "Insert › Text › Quick Parts", |s, _| go(s, true)).key("Alt+F1").pure(),
        CommandSpec::new("fields.previous", "Previous Field", "Insert › Text › Quick Parts", |s, _| go(s, false))
            .key("Shift+F11 / Alt+Shift+F1")
            .pure(),
        CommandSpec::new("fields.click", "Field Click", "Insert › Text › Quick Parts", click).key("Alt+Shift+F9"),
        CommandSpec::new("file.editLinks", "Edit Links to Files", "File › Info", edit_links).params(
            r#"{"link"?: n (from 0, as listed), "action"?: "lock|unlock|changeSource|refresh|breakLink", "source"?: path (changeSource)} → {"links": [{"kind", "source", "locked", "pos"}]}: the document's fields that take content from other files (INCLUDETEXT, INCLUDEPICTURE, INCLUDE, LINK, IMPORT)"#,
        ),
        CommandSpec::new("fields.updateLinked", "Update Field", "File › Info", update_linked)
            .key("Mod+Shift+F7")
            .params(r#"{}: update the selected linked field, or every unlocked linked field when the selection has none"#),
        CommandSpec::new("fields.selected", "Selected Fields", "Insert › Text › Quick Parts", |s, _| {
            Ok(Value::Array(selected(s).iter().map(|f| f.json()).collect()))
        })
        .pure(),
    ]
}

/// A field in the document: where its object (or start marker) is, and for a range field where
/// its end marker is.
#[derive(Clone, Debug, PartialEq)]
pub struct FieldAt {
    pub at: Pos,
    /// The `FieldEnd` of a range field; `None` for a simple field.
    pub end: Option<Pos>,
    pub instr: String,
    pub locked: bool,
    /// Simple fields: shows its code instead of its result (relative to View › Field Codes).
    pub code: bool,
}

impl FieldAt {
    fn json(&self) -> Value {
        json!({
            "pos": super::pos_json(&self.at),
            "instr": self.instr,
            "locked": self.locked,
            "range": self.end.is_some(),
            "code": self.code,
        })
    }
}

/// Every field of a story in document order: simple fields and range fields (by their start).
pub fn story_fields(s: &Session, story: StoryRef) -> Vec<FieldAt> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(story) {
        let Some(para) = s.doc.para(story, &path) else { continue };
        for off in para.object_offsets() {
            if let Some(InlineObject::Field { instr, locked, code, .. }) = para.object_at(off) {
                out.push(FieldAt { at: Pos::new(story, path.clone(), off), end: None, instr: instr.clone(), locked: *locked, code: *code });
            }
        }
    }
    for r in s.doc.field_ranges(story) {
        out.push(FieldAt { at: r.start, end: Some(r.end), instr: r.instr, locked: r.locked, code: false });
    }
    out.sort_by(|a, b| a.at.cmp(&b.at));
    out
}

/// The fields the selection holds: every field starting inside it; with a caret (or a selection
/// holding none), the simple field right after or right before the caret, else the innermost
/// range field around it.
pub fn selected(s: &Session) -> Vec<FieldAt> {
    let (a, b) = s.sel.ordered();
    let all = story_fields(s, a.story);
    if a != b {
        let pieces = s.selected_pieces();
        let inside: Vec<FieldAt> = all.iter().filter(|f| pieces.iter().any(|(a, b)| f.at >= *a && f.at < *b)).cloned().collect();
        if !inside.is_empty() {
            return inside;
        }
    }
    let width = OBJ.len_utf8();
    let simple = |off: usize| all.iter().find(|f| f.end.is_none() && f.at.path == a.path && f.at.off == off).cloned();
    if let Some(f) = simple(a.off).or_else(|| a.off.checked_sub(width).and_then(simple)) {
        return vec![f];
    }
    // The innermost range field around the caret: the last-starting one that contains it.
    all.into_iter().rfind(|f| f.end.as_ref().is_some_and(|e| f.at < a && a <= *e)).into_iter().collect()
}

/// A field code's words, with quoted words kept whole (quotes removed).
fn instr_words(instr: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = instr.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        let mut w = String::new();
        if c == '"' {
            for d in chars.by_ref() {
                if d == '"' {
                    break;
                }
                w.push(d);
            }
        } else {
            w.push(c);
            while let Some(d) = chars.next_if(|d| !d.is_whitespace()) {
                w.push(d);
            }
        }
        out.push(w);
    }
    out
}

/// The field kinds that take their content from another file, as Edit Links to Files lists them.
const LINK_KINDS: [&str; 5] = ["INCLUDETEXT", "INCLUDEPICTURE", "INCLUDE", "LINK", "IMPORT"];
/// Longest source path Change Source writes, in characters.
const MAX_SOURCE: usize = 1024;

/// A field that takes content from a file: the field, its kind, its source path (as the code
/// spells it, `\\` read as `\`) and the word index of the path in the code.
struct FileLink {
    field: FieldAt,
    kind: String,
    source: String,
}

/// The body's fields that take content from other files, in document order.
fn file_links(s: &Session) -> Vec<FileLink> {
    story_fields(s, StoryRef::Body)
        .into_iter()
        .filter_map(|f| {
            let words = instr_words(&f.instr);
            let kind = words.first()?.to_ascii_uppercase();
            if !LINK_KINDS.contains(&kind.as_str()) {
                return None;
            }
            // LINK names the program's class first, then the file.
            let args: Vec<&String> = words.iter().skip(1).filter(|w| !w.starts_with('\\')).collect();
            let source = if kind == "LINK" { args.get(1) } else { args.first() }.map(|w| w.replace("\\\\", "\\")).unwrap_or_default();
            Some(FileLink { field: f, kind, source })
        })
        .collect()
}

/// `instr` with its file path (the `n`th argument, switches not counted) replaced by `path`,
/// quoted, with backslashes doubled as Word writes them in field codes.
fn with_source(instr: &str, kind: &str, path: &str) -> String {
    let quoted = format!("\"{}\"", path.replace('\\', "\\\\"));
    let target_arg = if kind == "LINK" { 1 } else { 0 };
    // Walk the code's words keeping their spans, so the rest of the code stays as written.
    let mut out = String::with_capacity(instr.len() + path.len());
    let (mut arg, mut i, mut done) = (0usize, 0usize, false);
    let b = instr.as_bytes();
    let mut first = true;
    while i < b.len() {
        if b[i].is_ascii_whitespace() {
            out.push(b[i] as char);
            i += 1;
            continue;
        }
        let start = i;
        if b[i] == b'"' {
            i += 1;
            while i < b.len() && b[i] != b'"' {
                i += 1;
            }
            i = (i + 1).min(b.len());
        } else {
            while i < b.len() && !b[i].is_ascii_whitespace() {
                i += 1;
            }
        }
        let word = &instr[start..i];
        let is_arg = !first && !word.starts_with('\\');
        if is_arg && !done && arg == target_arg {
            out.push_str(&quoted);
            done = true;
        } else {
            out.push_str(word);
        }
        if is_arg {
            arg += 1;
        }
        first = false;
    }
    if !done {
        out.push(' ');
        out.push_str(&quoted);
    }
    out
}

/// File › Info › Edit Links to Files: list the fields that take content from other files, and
/// lock, unlock, re-point or break one.
fn edit_links(s: &mut Session, v: &Value) -> CmdResult {
    let links = file_links(s);
    let list = |links: &[FileLink]| -> Value {
        json!({"links": links.iter().map(|l| json!({
            "kind": l.kind,
            "source": l.source,
            "locked": l.field.locked,
            "pos": super::pos_json(&l.field.at),
        })).collect::<Vec<_>>()})
    };
    let Some(action) = p::str(v, "action") else {
        s.only_read();
        return Ok(list(&links));
    };
    let n = p::u64(v, "link").ok_or_else(|| CmdError::Params("`link` (its number in the list, from 0) is required".into()))? as usize;
    let Some(link) = links.get(n) else {
        return Err(CmdError::Params(format!("there are {} links; no link {n}", links.len())));
    };
    let at = link.field.at.clone();
    match action {
        "lock" | "unlock" => {
            let value = action == "lock";
            with_field(s, &at, |o| match o {
                InlineObject::Field { locked, .. } | InlineObject::FieldStart { locked, .. } => *locked = value,
                _ => {}
            })?;
        }
        "changeSource" => {
            let path = p::req_str(v, "source")?.trim();
            if path.is_empty() || path.chars().count() > MAX_SOURCE || path.contains('"') || path.chars().any(char::is_control) {
                return Err(CmdError::Params(format!("`source` is a file path of 1 to {MAX_SOURCE} characters, without quotes")));
            }
            let code = with_source(&link.field.instr, &link.kind, path);
            if code.len() > MAX_CODE {
                return Err(CmdError::Params("the field code would be too long".into()));
            }
            with_field(s, &at, |o| match o {
                InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => *instr = code.clone(),
                _ => {}
            })?;
        }
        "breakLink" => {
            // As Unlink Fields does for this field: it becomes what it shows.
            let width = OBJ.len_utf8();
            let end = link.field.end.clone().map_or_else(|| Pos { off: at.off + width, ..at.clone() }, |e| Pos { off: e.off + width, ..e });
            s.sel = Selection { anchor: at, focus: end };
            unlink(s, &json!({}))?;
        }
        "refresh" => {
            let changed = refresh_link(s, link)?;
            return Ok(json!({"updated": changed, "links": file_links(s).iter().map(|l| json!({
                "kind": l.kind,
                "source": l.source,
                "locked": l.field.locked,
                "pos": super::pos_json(&l.field.at),
            })).collect::<Vec<_>>()}));
        }
        other => return Err(CmdError::Params(format!("unknown action `{other}`: lock, unlock, changeSource, refresh or breakLink"))),
    }
    Ok(list(&file_links(s)))
}

/// Ctrl+Shift+F7: update a linked field at the caret/selection, or all links when none is
/// selected. Later fields are handled first so earlier insertions cannot invalidate their paths.
fn update_linked(s: &mut Session, _: &Value) -> CmdResult {
    let mut links = file_links(s);
    if links.is_empty() {
        return Err(CmdError::Failed("the document has no links to files".into()));
    }
    let selected_fields = selected(s);
    let selected_links: Vec<Pos> = links.iter().filter(|l| selected_fields.iter().any(|f| f.at == l.field.at)).map(|l| l.field.at.clone()).collect();
    if !selected_links.is_empty() {
        links.retain(|l| selected_links.contains(&l.field.at));
    }
    links.sort_by(|a, b| b.field.at.cmp(&a.field.at));

    let mut updated = 0usize;
    let mut skipped = Vec::new();
    for link in &links {
        match refresh_link(s, link) {
            Ok(true) => updated += 1,
            Ok(false) => skipped.push(json!({"source": link.source, "reason": "locked"})),
            Err(e) => skipped.push(json!({"source": link.source, "reason": e.to_string()})),
        }
    }
    if updated == 0 {
        let reason = skipped.first().and_then(|v| v["reason"].as_str()).unwrap_or("all links are locked");
        return Err(CmdError::Failed(format!("no linked information was updated: {reason}")));
    }
    Ok(json!({"updated": updated, "skipped": skipped}))
}

/// Read a linked source through the same access policy as other application file commands.
/// Relative paths in a saved document resolve beside that document.
#[cfg(not(target_arch = "wasm32"))]
fn linked_path(s: &Session, source: &str) -> std::path::PathBuf {
    let path = std::path::PathBuf::from(source);
    if path.is_absolute() {
        path
    } else if let Some(parent) = s.path.as_deref().and_then(std::path::Path::parent) {
        parent.join(path)
    } else {
        path
    }
}

/// Resolve the linked source and replace the field result. Text links accept supported document
/// formats; INCLUDEPICTURE/IMPORT accept supported raster image formats. Word's OLE spreadsheet
/// links and metafile importers have no equivalent data model here and are reported as skipped.
#[cfg(target_arch = "wasm32")]
fn refresh_link(_: &mut Session, _: &FileLink) -> Result<bool, CmdError> {
    Err(CmdError::Failed("linked files are refreshed through the browser on the web".into()))
}

#[cfg(not(target_arch = "wasm32"))]
fn refresh_link(s: &mut Session, link: &FileLink) -> Result<bool, CmdError> {
    if link.field.locked {
        return Ok(false);
    }
    let code = super::references::FieldCode::parse(&link.field.instr);
    let path = linked_path(s, &link.source);
    let path_text = path.to_string_lossy().into_owned();
    match link.kind.as_str() {
        "INCLUDETEXT" | "INCLUDE" | "LINK" => {
            // LINK's application-specific payload is only understood when it names a document
            // format Doc4Me can open; spreadsheet/automation OLE links remain untouched.
            let bytes = crate::io::read_file_capped(&path_text, 200 << 20, "linked source").map_err(CmdError::Failed)?;
            let source = crate::io::open_bytes(&path_text, &bytes).map_err(CmdError::Failed)?;
            let mut fragment =
                if let Some(bookmark) = linked_bookmark(&link.kind, &code) { bookmark_fragment(&source, bookmark)? } else { source.body_fragment() };
            s.doc.adopt_revisions(&mut fragment);
            replace_link_result(s, link, &fragment)
        }
        "INCLUDEPICTURE" | "IMPORT" => {
            if link.field.end.is_none() {
                return Err(CmdError::Failed("this picture link has no editable result range".into()));
            }
            let bytes = crate::io::read_file_capped(&path_text, 200 << 20, "linked picture").map_err(CmdError::Failed)?;
            let (pw, ph) =
                doc4me_render::image_size(&bytes).ok_or_else(|| CmdError::Failed("the linked source is not a supported raster image".into()))?;
            let ext = image_extension(&bytes).ok_or_else(|| CmdError::Failed("the linked source is not a supported raster image".into()))?;
            let media = s.doc.add_media(bytes, ext);
            let max_w = s.doc.sections().iter().map(|(_, p)| p.text_width()).fold(f32::INFINITY, f32::min).clamp(36.0, 4000.0);
            let mut w = pw as f32 * 0.75;
            let mut h = ph as f32 * 0.75;
            if w > max_w {
                h *= max_w / w;
                w = max_w;
            }
            let image = InlineObject::Image { media, w, h, alt: String::new(), float: Default::default(), crop: [0.0; 4], ole: None, video: None };
            replace_link_image(s, link, image)
        }
        _ => Err(CmdError::Failed(format!("{} links are not supported", link.kind))),
    }
}

/// A second INCLUDETEXT argument, or the third LINK argument, names a bookmark in the source.
#[cfg(not(target_arch = "wasm32"))]
fn linked_bookmark<'a>(kind: &str, code: &'a super::references::FieldCode) -> Option<&'a str> {
    let index = if kind == "LINK" { 2 } else { 1 };
    code.args.get(index).map(String::as_str).filter(|s| !s.is_empty())
}

#[cfg(not(target_arch = "wasm32"))]
fn bookmark_fragment(source: &doc4me_doc::Document, name: &str) -> Result<doc4me_doc::edit::Fragment, CmdError> {
    let (_, start) =
        source.bookmarks().into_iter().find(|(n, _)| n == name).ok_or_else(|| CmdError::Failed(format!("source bookmark `{name}` was not found")))?;
    let para = source.para_at(&start).ok_or_else(|| CmdError::Failed(format!("source bookmark `{name}` is invalid")))?;
    let end = para
        .object_offsets()
        .into_iter()
        .find(|off| *off > start.off && matches!(para.object_at(*off), Some(InlineObject::BookmarkEnd { name: n }) if n == name))
        .ok_or_else(|| CmdError::Failed(format!("source bookmark `{name}` spans paragraphs, which this link cannot refresh")))?;
    let from = Pos { off: start.off + OBJ.len_utf8(), ..start.clone() };
    let mut f = source.copy_range(&from, &Pos { off: end, ..start });
    // The included text comes without the source's comments, however often it is refreshed.
    f.comments.clear();
    Ok(f)
}

#[cfg(not(target_arch = "wasm32"))]
fn replace_link_result(s: &mut Session, link: &FileLink, fragment: &doc4me_doc::edit::Fragment) -> Result<bool, CmdError> {
    if let Some(end) = &link.field.end {
        let from = Pos { off: link.field.at.off + OBJ.len_utf8(), ..link.field.at.clone() };
        let at = s.doc.delete_range(&from, end)?;
        s.doc.insert_fragment(&at, fragment)?;
    } else {
        let result = fragment.plain_text();
        with_field(s, &link.field.at, |o| {
            if let InlineObject::Field { result: current, .. } = o {
                *current = result.clone();
            }
        })?;
    }
    Ok(true)
}

#[cfg(not(target_arch = "wasm32"))]
fn replace_link_image(s: &mut Session, link: &FileLink, image: InlineObject) -> Result<bool, CmdError> {
    let end = link.field.end.as_ref().ok_or_else(|| CmdError::Failed("this picture link has no editable result range".into()))?;
    let from = Pos { off: link.field.at.off + OBJ.len_utf8(), ..link.field.at.clone() };
    let at = s.doc.delete_range(&from, end)?;
    let props: CharProps = s.doc.para_at(&at).map(|p| p.props_of_char(at.off).clone()).unwrap_or_default();
    s.doc.insert_object(&at, image, &props)?;
    Ok(true)
}

#[cfg(not(target_arch = "wasm32"))]
fn image_extension(bytes: &[u8]) -> Option<&'static str> {
    match bytes.get(..4) {
        Some([0x89, b'P', b'N', b'G']) => Some("png"),
        Some([0xFF, 0xD8, ..]) => Some("jpeg"),
        Some([b'G', b'I', b'F', _]) => Some("gif"),
        Some([b'R', b'I', b'F', b'F']) => Some("webp"),
        Some([b'B', b'M', ..]) => Some("bmp"),
        _ => None,
    }
}

/// Alt+Shift+F9 (Word's Do Field Click) on the field at the caret: GOTOBUTTON goes to its
/// bookmark; MACROBUTTON runs its macro, or, when there is no such macro (Word's `NoMacro`
/// placeholder text), selects the field so typing replaces it; HYPERLINK follows its link.
fn click(s: &mut Session, _: &Value) -> CmdResult {
    let f = selected(s).into_iter().next().ok_or_else(none_selected)?;
    let words = instr_words(&f.instr);
    let arg = |i: usize| words.get(i).filter(|w| !w.starts_with('\\')).cloned();
    match words.first().map(|w| w.to_ascii_uppercase()).as_deref() {
        Some("GOTOBUTTON") => {
            let name = arg(1).ok_or_else(|| CmdError::Failed("GOTOBUTTON names no bookmark".into()))?;
            s.run("web.follow", &json!({"link": format!("#{name}")}))
        }
        Some("MACROBUTTON") => {
            let name = arg(1).unwrap_or_default();
            if s.macros.contains_key(&name) {
                return s.run("tools.macros", &json!({"run": name}));
            }
            let end =
                f.end.clone().map_or_else(|| Pos { off: f.at.off + OBJ.len_utf8(), ..f.at.clone() }, |e| Pos { off: e.off + OBJ.len_utf8(), ..e });
            s.sel = Selection { anchor: f.at, focus: end };
            sel_result(s)
        }
        Some("HYPERLINK") => {
            // `\l name`: a place in this document (with or without an address before it).
            let place = words.iter().position(|w| w == "\\l").and_then(|i| words.get(i + 1)).cloned();
            let link = match (place, arg(1)) {
                (Some(p), _) => format!("#{p}"),
                (None, Some(url)) => url,
                (None, None) => return Err(CmdError::Failed("HYPERLINK has no address".into())),
            };
            s.run("web.follow", &json!({"link": link}))
        }
        _ => Err(CmdError::Failed("Field Click works on GOTOBUTTON, MACROBUTTON and HYPERLINK fields".into())),
    }
}

fn none_selected() -> CmdError {
    CmdError::Failed("there is no field in the selection".into())
}

/// Change the object a field's position names (the simple field or the range field's start).
fn with_field(s: &mut Session, at: &Pos, f: impl FnOnce(&mut InlineObject)) -> Result<(), CmdError> {
    let para = s.doc.para_mut(at.story, &at.path)?;
    if let Some(o) = para.object_at_mut(at.off) {
        f(o);
    }
    para.touch();
    Ok(())
}

/// Shift+F9: the selected simple fields switch between showing their code and their result.
fn toggle_code(s: &mut Session, _: &Value) -> CmdResult {
    let fields: Vec<FieldAt> = selected(s).into_iter().filter(|f| f.end.is_none()).collect();
    if fields.is_empty() {
        return Err(none_selected());
    }
    for f in &fields {
        with_field(s, &f.at, |o| {
            if let InlineObject::Field { code, .. } = o {
                *code = !*code;
            }
        })?;
    }
    Ok(json!({"fields": fields.len()}))
}

/// Selected simple fields show their results again (after F9).
pub fn show_results(s: &mut Session) -> Result<(), CmdError> {
    for f in selected(s).into_iter().filter(|f| f.code) {
        with_field(s, &f.at, |o| {
            if let InlineObject::Field { code, .. } = o {
                *code = false;
            }
        })?;
    }
    Ok(())
}

/// Set the selected field's code (the first one, when several are selected), then update fields
/// so its result follows.
fn set_code(s: &mut Session, v: &Value) -> CmdResult {
    let code = p::req_str(v, "code")?.trim().to_string();
    if code.is_empty() || code.len() > MAX_CODE || code.contains(OBJ) {
        return Err(CmdError::Params("`code` must be non-empty, at most 4096 UTF-8 bytes, and contain no U+FFFC object markers".into()));
    }
    let Some(f) = selected(s).into_iter().next() else { return Err(none_selected()) };
    with_field(s, &f.at, |o| match o {
        InlineObject::Field { instr, .. } | InlineObject::FieldStart { instr, .. } => *instr = code.clone(),
        _ => {}
    })?;
    super::references::update_fields(s)?;
    Ok(json!({"instr": code}))
}

/// Ctrl+F11 / Ctrl+Shift+F11: lock or unlock the selected fields (a locked field keeps its result
/// when fields update).
fn set_locked(s: &mut Session, value: bool) -> CmdResult {
    let fields = selected(s);
    if fields.is_empty() {
        return Err(none_selected());
    }
    for f in &fields {
        with_field(s, &f.at, |o| match o {
            InlineObject::Field { locked, .. } | InlineObject::FieldStart { locked, .. } => *locked = value,
            _ => {}
        })?;
    }
    Ok(json!({"fields": fields.len(), "locked": value}))
}

/// The text a simple field shows now (page numbers from the current layout).
fn shown_text(s: &mut Session, f: &FieldAt) -> String {
    let Some(InlineObject::Field { instr, result, .. }) = s.doc.para_at(&f.at).and_then(|p| p.object_at(f.at.off)).cloned() else {
        return String::new();
    };
    let l = s.layout();
    let page = l.caret(&f.at).and_then(|c| l.pages.get(c.page));
    let section = page.map(|p| (p.section + 1) as u32).unwrap_or(1);
    let section_pages = page
        .map(|p| l.pages.iter().filter(|pg| pg.section == p.section).count() as u32)
        .unwrap_or_else(|| u32::try_from(l.pages.len()).unwrap_or(u32::MAX));
    let page_format = page.and_then(|p| s.doc.sections().get(p.section).map(|(_, sec)| sec.page_num_format)).unwrap_or_default();
    let ctx = doc4me_layout::fields::FieldCtx {
        page: page.map(|p| p.number).unwrap_or(1),
        page_format,
        pages: u32::try_from(l.pages.len()).unwrap_or(u32::MAX),
        section_pages,
        section,
        title: s.doc.core.title.as_str().into(),
        author: s.doc.core.creator.as_str().into(),
        filename: s.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default().into(),
        ..Default::default()
    };
    doc4me_layout::fields::field_text(&instr, &result, &ctx).0
}

/// Ctrl+Shift+F9: replace the selected fields with what they show (a simple field becomes its
/// result text; a range field loses its markers and keeps its content).
fn unlink(s: &mut Session, _: &Value) -> CmdResult {
    let fields = selected(s);
    if fields.is_empty() {
        return Err(none_selected());
    }
    // Unlinking rewrites the field into text: refused in content locked against editing. Not
    // tracked; the result stays as ordinary text.
    let width = OBJ.len_utf8();
    for f in &fields {
        let end = f.end.as_ref().unwrap_or(&f.at);
        let end = Pos { off: end.off.saturating_add(width), ..end.clone() };
        super::controls::check_edit(s, &f.at, &end)?;
    }
    let texts: Vec<String> = fields.iter().map(|f| if f.end.is_none() { shown_text(s, f) } else { String::new() }).collect();
    // Markers to remove and text to put in their place, last first so earlier positions hold.
    let mut edits: Vec<(Pos, String)> = Vec::new();
    for (f, t) in fields.iter().zip(texts) {
        if let Some(end) = &f.end {
            edits.push((end.clone(), String::new()));
        }
        edits.push((f.at.clone(), t));
    }
    edits.sort_by(|a, b| b.0.cmp(&a.0));
    edits.dedup_by(|a, b| a.0 == b.0);
    for (at, text) in &edits {
        let para = s.doc.para_mut(at.story, &at.path)?;
        if para.object_at(at.off).is_none() {
            continue;
        }
        let props = para.props_of_char(at.off).clone();
        para.delete(at.off, at.off + width)?;
        para.insert_text(at.off, text, &props)?;
    }
    s.clamp_selection();
    Ok(json!({"fields": fields.len()}))
}

/// F11 / Shift+F11: select the next or previous field in the story (wrapping around).
fn go(s: &mut Session, forward: bool) -> CmdResult {
    let (a, _) = s.sel.ordered();
    let all = story_fields(s, a.story);
    let target = if forward {
        let after = |f: &&FieldAt| if s.sel.is_collapsed() { f.at >= a } else { f.at > a };
        all.iter().find(after).or(all.first())
    } else {
        all.iter().rev().find(|f| f.at < a).or(all.last())
    };
    let Some(f) = target else { return Err(CmdError::Failed("the document has no fields".into())) };
    let width = OBJ.len_utf8();
    let end = match &f.end {
        Some(e) => Pos { off: e.off + width, ..e.clone() },
        None => Pos { off: f.at.off + width, ..f.at.clone() },
    };
    s.sel = Selection { anchor: f.at.clone(), focus: end };
    sel_result(s)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use doc4me_doc::para::{InlineObject, OBJ};
    use doc4me_doc::props::CharProps;
    use doc4me_doc::{Pos, StoryRef};
    use serde_json::json;

    use crate::Session;

    fn temp_folder(label: &str) -> PathBuf {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("doc4me-{label}-{}-{stamp}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn insert_range_field(s: &mut Session, instr: &str, result: &str) {
        let props = CharProps::default();
        s.doc.insert_object(&Pos::body(0, 0), InlineObject::FieldStart { instr: instr.into(), locked: false, dirty: false }, &props).unwrap();
        let content = OBJ.len_utf8();
        s.doc.insert_text(&Pos::body(0, content), result, &props).unwrap();
        s.doc.insert_object(&Pos::body(0, content + result.len()), InlineObject::FieldEnd, &props).unwrap();
    }

    fn linked_result(s: &Session) -> String {
        let range = s.doc.field_ranges(StoryRef::Body).into_iter().next().unwrap();
        let from = Pos { off: range.start.off + OBJ.len_utf8(), ..range.start };
        s.doc.copy_range(&from, &range.end).plain_text()
    }

    #[test]
    fn update_linked_refreshes_a_relative_include_text_and_undoes() {
        let dir = temp_folder("linked-text");
        std::fs::write(dir.join("source.txt"), "Fresh source text").unwrap();
        let mut s = Session::new(doc4me_doc::Document::new());
        s.path = Some(dir.join("main.docx"));
        insert_range_field(&mut s, r#"INCLUDETEXT "source.txt""#, "Stale text");

        let result = s.run("fields.updateLinked", &json!({})).unwrap();
        assert_eq!(result["updated"], 1);
        assert_eq!(result["skipped"].as_array().unwrap().len(), 0);
        assert_eq!(linked_result(&s), "Fresh source text");

        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(linked_result(&s), "Stale text", "the refresh is one undo step");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn update_linked_skips_locked_sources_without_reading_them() {
        let mut s = Session::new(doc4me_doc::Document::new());
        insert_range_field(&mut s, r#"INCLUDETEXT "missing.txt""#, "Keep me");
        s.run("file.editLinks", &json!({"link": 0, "action": "lock"})).unwrap();

        let error = s.run("fields.updateLinked", &json!({})).unwrap_err();
        assert!(error.to_string().contains("locked"));
        assert_eq!(linked_result(&s), "Keep me");
    }

    #[test]
    fn edit_links_lists_locks_repoints_and_breaks_file_links() {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "A "})).unwrap();
        s.run("insert.field", &json!({"instr": r#"INCLUDETEXT "C:\\Docs\\part.docx" Intro \* MERGEFORMAT"#, "result": "Included"})).unwrap();
        s.run("text.insert", &json!({"text": " B "})).unwrap();
        s.run("insert.field", &json!({"instr": "AUTHOR", "result": "Me"})).unwrap();
        s.run("insert.field", &json!({"instr": r#"LINK Excel.Sheet.12 "book.xlsx" "Sheet1!R1C1" \a"#, "result": "42"})).unwrap();
        let r = s.run("file.editLinks", &json!({})).unwrap();
        let links = r["links"].as_array().unwrap();
        assert_eq!(links.len(), 2, "AUTHOR takes nothing from a file: {r}");
        assert_eq!((links[0]["kind"].as_str(), links[0]["source"].as_str()), (Some("INCLUDETEXT"), Some(r"C:\Docs\part.docx")));
        assert_eq!((links[1]["kind"].as_str(), links[1]["source"].as_str()), (Some("LINK"), Some("book.xlsx")));
        // Lock, then point the first at another file: the rest of its code stays.
        let r = s.run("file.editLinks", &json!({"link": 0, "action": "lock"})).unwrap();
        assert_eq!(r["links"][0]["locked"], json!(true));
        let r = s.run("file.editLinks", &json!({"link": 0, "action": "changeSource", "source": r"D:\New\other.docx"})).unwrap();
        assert_eq!(r["links"][0]["source"], json!(r"D:\New\other.docx"));
        let instr = super::story_fields(&s, doc4me_doc::StoryRef::Body)[0].instr.clone();
        assert_eq!(instr, r#"INCLUDETEXT "D:\\New\\other.docx" Intro \* MERGEFORMAT"#);
        s.run("file.editLinks", &json!({"link": 1, "action": "changeSource", "source": "new.xlsx"})).unwrap();
        assert_eq!(super::story_fields(&s, doc4me_doc::StoryRef::Body)[2].instr, r#"LINK Excel.Sheet.12 "new.xlsx" "Sheet1!R1C1" \a"#);
        assert!(s.run("file.editLinks", &json!({"link": 0, "action": "changeSource", "source": "a\"b"})).is_err());
        assert!(s.run("file.editLinks", &json!({"link": 5, "action": "lock"})).is_err());
        assert!(s.run("file.editLinks", &json!({"link": 0, "action": "explode"})).is_err());
        // Break Link: the field becomes the text it shows, and the list shrinks.
        let r = s.run("file.editLinks", &json!({"link": 0, "action": "breakLink"})).unwrap();
        assert_eq!(r["links"].as_array().unwrap().len(), 1);
        let text = s.doc.plain_text(doc4me_doc::StoryRef::Body);
        assert!(text.starts_with("A Included B "), "{text:?}");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.run("file.editLinks", &json!({})).unwrap()["links"].as_array().unwrap().len(), 2, "one undo step");
    }

    fn session_with_fields() -> Session {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "Made by "})).unwrap();
        s.run("insert.field", &json!({"instr": "AUTHOR", "result": "Old"})).unwrap();
        s.run("text.insert", &json!({"text": " on "})).unwrap();
        s.run("insert.field", &json!({"instr": "TITLE", "result": "T"})).unwrap();
        s.doc.core.creator = "Ada".into();
        s
    }

    fn page_text(s: &mut Session) -> String {
        let l = s.layout();
        let mut out = String::new();
        for page in &l.pages {
            for it in &page.items {
                if let doc4me_layout::Placed::Lines { para, .. } = it {
                    for (_, shown, _) in &para.shown {
                        out.push_str(shown);
                        out.push('|');
                    }
                }
            }
        }
        out
    }

    /// Alt+F9 shows every field's code in braces; Shift+F9 flips just the selected one; F9 shows
    /// its result again.
    #[test]
    fn field_codes_show_in_place_of_results() {
        let mut s = session_with_fields();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("fields.next", &json!({})).unwrap();
        assert!(!page_text(&mut s).contains("{ AUTHOR }"));
        s.run("view.fieldCodes", &json!({})).unwrap();
        let shown = page_text(&mut s);
        assert!(shown.contains("{ AUTHOR }") && shown.contains("{ TITLE }"), "{shown}");
        s.run("view.fieldCodes", &json!({"value": false})).unwrap();
        // Shift+F9 on the selected (first) field only.
        s.run("fields.toggleCode", &json!({})).unwrap();
        let shown = page_text(&mut s);
        assert!(shown.contains("{ AUTHOR }") && !shown.contains("{ TITLE }"), "{shown}");
        // F9 updates and shows the result again.
        s.run("references.updateFields", &json!({})).unwrap();
        let shown = page_text(&mut s);
        assert!(!shown.contains("{ AUTHOR }") && shown.contains("Ada"), "{shown}");
        // The toggle is undoable and never saved to files.
        s.run("fields.toggleCode", &json!({})).unwrap();
        assert!(serde_json::to_string(&s.doc).unwrap().contains("\"code\":true"));
        assert!(s.undo());
        assert!(!page_text(&mut s).contains("{ AUTHOR }"));
    }

    /// Editing a code changes the instruction and the result; lock keeps a result through updates;
    /// unlink turns the field into its text in one undo step; F11/Shift+F11 walk the fields.
    #[test]
    fn edit_lock_unlink_and_walk_fields() {
        let mut s = session_with_fields();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("fields.next", &json!({})).unwrap();
        assert_eq!(s.run("fields.selected", &json!({})).unwrap()[0]["instr"], "AUTHOR");
        s.run("fields.next", &json!({})).unwrap();
        assert_eq!(s.run("fields.selected", &json!({})).unwrap()[0]["instr"], "TITLE");
        s.run("fields.next", &json!({})).unwrap();
        assert_eq!(s.run("fields.selected", &json!({})).unwrap()[0]["instr"], "AUTHOR", "wraps around");
        s.run("fields.previous", &json!({})).unwrap();
        assert_eq!(s.run("fields.selected", &json!({})).unwrap()[0]["instr"], "TITLE");
        s.run("fields.previous", &json!({})).unwrap();

        // Edit the code: the result follows.
        s.doc.core.title = "Report".into();
        s.run("fields.setCode", &json!({"code": "TITLE"})).unwrap();
        let objs = |s: &Session| s.doc.body.first().and_then(|b| b.as_para()).map(|p| p.objects.clone()).unwrap_or_default();
        assert!(matches!(objs(&s).first(), Some(InlineObject::Field { instr, result, .. }) if instr == "TITLE" && result == "Report"));
        assert!(s.run("fields.setCode", &json!({"code": ""})).is_err());

        // A locked field keeps its result.
        s.run("fields.lock", &json!({})).unwrap();
        s.doc.core.title = "Changed".into();
        s.run("references.updateFields", &json!({})).unwrap();
        assert!(matches!(objs(&s).first(), Some(InlineObject::Field { result, locked: true, .. }) if result == "Report"));
        s.run("fields.unlock", &json!({})).unwrap();
        s.run("references.updateFields", &json!({})).unwrap();
        assert!(matches!(objs(&s).first(), Some(InlineObject::Field { result, locked: false, .. }) if result == "Changed"));

        // Unlink: the field becomes its text; Undo brings it back.
        s.run("fields.unlink", &json!({})).unwrap();
        assert_eq!(objs(&s).len(), 1);
        assert!(s.doc.plain_text(doc4me_doc::StoryRef::Body).starts_with("Made by Changed on "));
        assert!(s.undo());
        assert_eq!(objs(&s).len(), 2);
        // Nothing selected: an error, not a no-op undo step.
        s.run("caret.docStart", &json!({})).unwrap();
        assert!(s.run("fields.lock", &json!({})).is_err());
    }

    #[test]
    fn unlink_uses_section_context() {
        let mut s = Session::new(doc4me_doc::Document::new());
        // Insert section break so there are 2 sections
        s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
        // In section 2: insert SECTION and SECTIONPAGES fields
        s.run("insert.field", &json!({"instr": "SECTION"})).unwrap();
        s.run("text.insert", &json!({"text": " of "})).unwrap();
        s.run("insert.field", &json!({"instr": "SECTIONPAGES"})).unwrap();
        // Select both and unlink
        s.run("select.all", &json!({})).unwrap();
        s.run("fields.unlink", &json!({})).unwrap();
        let text = s.doc.plain_text(doc4me_doc::StoryRef::Body);
        assert!(text.contains("2 of 1"), "unlinked text should reflect section 2: {text}");
    }
}
