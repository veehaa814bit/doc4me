//! Restrict Editing (Review › Protect, #412): editing restrictions (read only, comments, tracked
//! changes, filling in forms), formatting limited to a selection of styles, exceptions — ranges
//! everyone may still edit (`w:permStart w:edGrp="everyone"`) — and an optional password that
//! guards Stop Protection (ECMA-376 §17.15.1.29; the hash is in `doc4me_docx`).
//!
//! Enforcement lives in [`crate::Session::run`]: [`check_before`] refuses commands the
//! restrictions forbid outright, and while exceptions exist [`outside_unchanged`] checks after the
//! command that nothing outside them changed (the command is rolled back otherwise).
//!
//! Filling in forms: only the form's fields change — legacy form fields' values (through
//! `developer.formFieldValue`) and the content of content controls that can be edited (typing,
//! deleting, pasting, ticking, choosing) — and the sections left unprotected (Select sections…,
//! `review.protectSections`), which edit as usual; everything else stays as it is.

use doc4me_doc::para::{InlineObject, OBJ};
use std::collections::HashSet;

use doc4me_doc::props::{CellProps, CharProps, RowProps, TableProps};
use doc4me_doc::{Block, Blocks, ContentControl, ControlKind, Document, Path, PermRange, Pos, StoryRef};
use serde_json::{Value, json};

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// The editing restrictions `w:edit` names.
const MODES: [&str; 5] = ["none", "readOnly", "comments", "trackedChanges", "forms"];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("review.restrict", "Restrict Editing", "Review › Protect", restrict).params(
            r#"{"mode"?: "none|readOnly|comments|trackedChanges|forms" (start enforcing; "none" only while the document is not protected), "formatting"?: bool (limit formatting to unlocked styles), "lockedStyles"?: [style id or name] (the styles that can't be applied; every other style is unlocked), "password"?: string (set when enforcing; required to stop a password-protected document), "stop"?: bool, "exception"?: "add" (the selection stays editable for everyone) | "remove" (exceptions touching the selection) | "removeAll"} → state"#,
        ),
        CommandSpec::new("review.protectSections", "Section Protection", "Review › Protect", protect_sections).params(
            r#"{"protected"?: [bool] (one per section, in order: protected when the document is protected for filling in forms)} → {"sections": [bool]}"#,
        ),
    ]
}

/// Which body sections stay protected for filling in forms; with `protected`, sets them first
/// (not while protection is on).
fn protect_sections(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(list) = v.get("protected") {
        let Some(list) = list.as_array().filter(|l| l.iter().all(Value::is_boolean)) else {
            return Err(CmdError::Params("`protected` is a list of true/false, one per section".into()));
        };
        if enforced(&s.doc) {
            return Err(CmdError::Disabled("stop protection before changing which sections are protected".into()));
        }
        let ends: Vec<usize> = s.doc.sections().iter().map(|(end, _)| *end).collect();
        if list.len() != ends.len() {
            return Err(CmdError::Params(format!("the document has {} sections", ends.len())));
        }
        for (end, on) in ends.into_iter().zip(list) {
            let section = s.doc.section_mut(end);
            let protected = on.as_bool().unwrap_or(true);
            section.form_unprotected = !protected;
            section.form_prot = Some(protected);
        }
    }
    Ok(json!({"sections": s.doc.sections().iter().map(|(_, sp)| !sp.form_unprotected).collect::<Vec<_>>()}))
}

/// Body blocks in sections left unprotected for filling in forms (empty unless some are).
fn unprotected_blocks(doc: &Document) -> Vec<bool> {
    let secs = doc.sections();
    if !secs.iter().any(|(_, sp)| sp.form_unprotected) {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(doc.body.len());
    let mut i = 0;
    for b in 0..doc.body.len() {
        while secs.get(i).is_some_and(|(end, _)| b > *end) {
            i += 1;
        }
        out.push(secs.get(i).is_some_and(|(_, sp)| sp.form_unprotected));
    }
    out
}

/// Is all of the selection in body sections left unprotected for filling in forms?
fn in_unprotected_section(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    let open = unprotected_blocks(&s.doc);
    [a, b].iter().all(|p| p.story == StoryRef::Body && p.path.0.first().is_some_and(|i| open.get(*i as usize) == Some(&true)))
}

/// Whether the selection is inside a content control the form lets people fill in: the innermost
/// control at each end decides, so a locked one inside another stays as it is.
fn in_fillable_control(s: &Session) -> bool {
    let (a, b) = s.sel.ordered();
    [a, b].iter().all(|p| s.doc.control_at(p).is_some_and(|r| r.control.lock.can_edit()))
}

/// The protection state, as `review.restrict` returns it and the Restrict Editing pane shows it.
pub fn state(s: &Session) -> Value {
    let st = &s.doc.settings;
    let regions: Vec<Value> =
        s.doc.perm_ranges().iter().filter(|r| editable_by(r, &s.author)).map(|r| json!({"start": r.start, "end": r.end})).collect();
    json!({
        "protection": st.protection,
        "formatting": st.protect_formatting,
        "password": !st.protect_hash.is_empty(),
        "lockedStyles": s.doc.styles.styles.iter().filter(|x| x.locked).map(|x| x.id.clone()).collect::<Vec<_>>(),
        "exceptions": regions.len(),
        "regions": regions,
        "formFields": s.doc.fillable_controls(),
    })
}

/// Is the document's editing or formatting restricted?
pub fn enforced(doc: &Document) -> bool {
    doc.settings.protection.is_some()
}

/// Compare cannot resolve revisions in an original whose change tracking is locked.
pub(super) fn check_compare_original(doc: &Document) -> Result<(), CmdError> {
    if doc.settings.protection.as_deref() == Some("trackedChanges") {
        return Err(CmdError::Disabled("review.compare: document protection is in effect for the original document".into()));
    }
    Ok(())
}

/// May `author` edit inside the range?
fn editable_by(r: &PermRange, author: &str) -> bool {
    r.everyone() || (!r.editor.is_empty() && r.editor.eq_ignore_ascii_case(author.trim()))
}

fn restrict(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(e) = p::str(v, "exception") {
        if enforced(&s.doc) {
            return Err(CmdError::Disabled("stop protection before changing the exceptions".into()));
        }
        match e {
            "add" => add_exception(s)?,
            "remove" => remove_exceptions(s, false)?,
            "removeAll" => remove_exceptions(s, true)?,
            _ => return Err(CmdError::Params("`exception` is \"add\", \"remove\" or \"removeAll\"".into())),
        }
        return Ok(state(s));
    }
    if let Some(list) = v.get("lockedStyles") {
        let Some(list) = list.as_array() else { return Err(CmdError::Params("`lockedStyles` is a list of style ids or names".into())) };
        if enforced(&s.doc) {
            return Err(CmdError::Disabled("stop protection before changing the formatting restrictions".into()));
        }
        let names: Vec<&str> = list.iter().filter_map(Value::as_str).take(10_000).collect();
        for st in &mut std::sync::Arc::make_mut(&mut s.doc.styles).styles {
            st.locked = names.iter().any(|n| *n == st.id || n.eq_ignore_ascii_case(&st.name));
        }
    }
    let mode = p::str(v, "mode");
    if let Some(m) = mode
        && !MODES.contains(&m)
    {
        return Err(CmdError::Params(format!("unknown `mode` \"{m}\": none, readOnly, comments, trackedChanges or forms")));
    }
    let formatting = p::bool(v, "formatting");
    let explicit_stop = p::bool(v, "stop") == Some(true);
    // On a protected document only `{"stop": true}` lifts the protection: a command that merely
    // names a mode can't strip it (Word asks for Stop Protection first).
    if mode == Some("none") && formatting != Some(true) && !explicit_stop && enforced(&s.doc) {
        return Err(CmdError::Disabled("the document is protected: stop protection first (\"stop\": true)".into()));
    }
    let stop = explicit_stop || (mode == Some("none") && formatting != Some(true));
    if stop {
        return stop_protection(s, p::str(v, "password").unwrap_or(""));
    }
    if mode.is_none() && formatting.is_none() {
        // Only the locked styles changed (or nothing): report the state.
        return Ok(state(s));
    }
    if !s.doc.settings.protect_hash.is_empty() {
        return Err(CmdError::Disabled("the document is protected with a password: stop protection first".into()));
    }
    // Formatting restrictions alone don't limit the editing, so protection can be added to them.
    if s.doc.settings.protection.as_deref().is_some_and(|m| m != "none") {
        return Err(CmdError::Disabled("the document is protected: stop protection first".into()));
    }
    let formatting = formatting.unwrap_or(false);
    let mode = mode.unwrap_or("none");
    if mode == "none" && !formatting {
        return stop_protection(s, "");
    }
    let hash = match p::str(v, "password").filter(|p| !p.is_empty()) {
        Some(pw) => doc4me_docx::protection_hash(pw, doc4me_docx::DEFAULT_SPIN_COUNT).map_err(|e| CmdError::Params(e.to_string()))?,
        None => Vec::new(),
    };
    let st = &mut s.doc.settings;
    st.protection = Some(mode.to_string());
    st.protect_formatting = formatting;
    st.protect_hash = hash;
    if mode == "trackedChanges" {
        st.track_changes = true;
    }
    Ok(state(s))
}

/// The error Stop Protection reports when the document's password hash uses an algorithm or form
/// Doc4Me can't check; the protection stays on.
pub const UNSUPPORTED_PASSWORD: &str = "This password type isn't supported";

/// Stop Protection: with the document's password when it has one. The password is checked like
/// Word checks it — the current hash form and the legacy one (ECMA-376 Part 4 §14.8.1); a hash
/// Doc4Me can't check refuses ([`UNSUPPORTED_PASSWORD`]) rather than unlocking.
fn stop_protection(s: &mut Session, password: &str) -> CmdResult {
    if enforced(&s.doc) {
        use doc4me_docx::PasswordCheck;
        match doc4me_docx::check_protection_password(&s.doc.settings.protect_hash, password) {
            PasswordCheck::NoPassword | PasswordCheck::Correct => {}
            PasswordCheck::Incorrect if password.is_empty() => {
                return Err(CmdError::Params("type the document's password to stop protection".into()));
            }
            PasswordCheck::Incorrect => return Err(CmdError::Params("the password is incorrect".into())),
            PasswordCheck::Unsupported => return Err(CmdError::Disabled(UNSUPPORTED_PASSWORD.into())),
        }
    }
    let st = &mut s.doc.settings;
    st.protection = None;
    st.protect_formatting = false;
    st.protect_hash.clear();
    Ok(state(s))
}

/// Make the selection an exception everyone may edit.
fn add_exception(s: &mut Session) -> Result<(), CmdError> {
    let (a, b) = s.sel.ordered();
    if a == b || a.story != b.story {
        return Err(CmdError::Params("select the text that stays editable".into()));
    }
    let id = doc4me_doc::free_id(s.doc.perm_ranges().iter().map(|r| r.id), 0);
    let props = CharProps::default();
    // The end first: inserting it can't move the start.
    s.doc.insert_object(&b, InlineObject::PermEnd { id }, &props)?;
    let after_start = s.doc.insert_object(&a, InlineObject::PermStart { id, group: "everyone".into(), editor: String::new() }, &props)?;
    let mut end = b.clone();
    if end.path == a.path && end.story == a.story {
        end.off += OBJ.len_utf8();
    }
    s.sel = crate::Selection { anchor: after_start, focus: end };
    Ok(())
}

/// Remove the exceptions that touch the selection (or all of them).
fn remove_exceptions(s: &mut Session, all: bool) -> Result<(), CmdError> {
    let (a, b) = s.sel.ordered();
    let ids: Vec<u32> =
        s.doc.perm_ranges().iter().filter(|r| all || (r.start.story == a.story && r.start <= b && a <= r.end)).map(|r| r.id).collect();
    if ids.is_empty() {
        return Ok(());
    }
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else { continue };
            let marks: Vec<usize> = p
                .object_offsets()
                .into_iter()
                .filter(
                    |off| matches!(p.object_at(*off), Some(InlineObject::PermStart { id, .. } | InlineObject::PermEnd { id }) if ids.contains(id)),
                )
                .collect();
            if marks.is_empty() {
                continue;
            }
            let para = s.doc.para_mut(story, &path)?;
            for off in marks.into_iter().rev() {
                para.delete(off, off + OBJ.len_utf8())?;
            }
        }
    }
    s.clamp_selection();
    Ok(())
}

/// Commands always allowed in a protected document: protection itself, undo, and the file
/// commands that don't change the open document. A `file.*` command that does change it is
/// checked like any other, so the protection holds for it too: the privacy options and the
/// properties are document settings, and the inspector removes content.
fn always_allowed(id: &str, params: &Value) -> bool {
    if id == "review.restrict" || id == "edit.undo" || id == "edit.redo" {
        return true;
    }
    if !id.starts_with("file.") {
        return false;
    }
    match id {
        "file.privacyOptions" => false,
        // Without anything to set it only reads them.
        "file.properties" => params.as_object().is_none_or(|o| o.is_empty()),
        // The inspector reads the document; its removals change it.
        "file.inspect" => params.get("remove").and_then(Value::as_array).is_none_or(|a| a.is_empty()),
        _ => true,
    }
}

/// Refuse what the protection has to stop first, for commands that don't edit through
/// [`check_before`]: the user name (it says who may edit a named exception and who revisions
/// belong to) and restoring a version (it replaces the protected content, protection included).
pub(crate) fn check_not_enforced(s: &Session, what: &str) -> Result<(), CmdError> {
    if enforced(&s.doc) {
        return Err(CmdError::Disabled(format!("stop protection before {what}")));
    }
    Ok(())
}

/// Why protection refuses command `id` whatever its parameters and the selection, so the ribbon
/// greys it out: with no exception the author may edit (`exceptions`, asked only when it matters),
/// a document that is read only or open to comments only takes no other edits at all.
pub(crate) fn greyed_out(s: &Session, id: &str, exceptions: impl FnOnce() -> bool) -> Option<&'static str> {
    let mode = s.doc.settings.protection.as_deref()?;
    if always_allowed(id, &Value::Null) {
        return None;
    }
    match mode {
        "readOnly" => (!exceptions()).then_some("the document is protected (read only)"),
        "comments" if !is_comment(id) => (!exceptions()).then_some("only comments are allowed in this document"),
        "trackedChanges" if settles_changes(id) => Some("changes to this document are tracked"),
        "forms" if !fills_form(id) && !edits_text(id) => Some("only the form's fields can be filled in"),
        _ => None,
    }
}

/// Whether the current author may edit any exception of the protected document.
pub(crate) fn has_exceptions(s: &Session) -> bool {
    s.doc.perm_ranges().iter().any(|r| editable_by(r, &s.author))
}

fn is_comment(id: &str) -> bool {
    id.starts_with("review.") && (id.contains("Comment") || id == "review.reply")
}

/// What filling in a form does; checked afterwards to have changed only the fields.
fn fills_form(id: &str) -> bool {
    matches!(
        id,
        "developer.formFieldValue"
            | "developer.toggleCheckBox"
            | "developer.chooseItem"
            | "developer.setDate"
            | "text.insert"
            | "text.backspace"
            | "text.delete"
            | "text.deleteWordBack"
            | "text.deleteWord"
            | "text.newParagraph"
            | "text.lineBreak"
            | "text.tab"
            | "text.backTab"
            | "edit.cut"
            | "edit.paste"
            | "edit.pasteText"
    )
}

/// Edits of the text, which a form takes inside its fields and unprotected sections.
fn edits_text(id: &str) -> bool {
    ["text.", "edit.", "format.", "para.", "insert.", "table.", "list.", "picture."].iter().any(|p| id.starts_with(p))
}

fn settles_changes(id: &str) -> bool {
    matches!(
        id,
        "review.accept"
            | "review.reject"
            | "review.acceptAndNext"
            | "review.rejectAndNext"
            | "review.acceptAll"
            | "review.rejectAll"
            | "review.trackChanges"
    )
}

/// What a protected document lets command `id` do before it runs: `Err` refuses it; `Ok(true)`
/// lets it run as long as it only changes the exceptions (checked afterwards with
/// [`outside_unchanged`]).
pub(crate) fn check_before(s: &Session, id: &str, params: &Value) -> Result<bool, CmdError> {
    // Refuse before Session::run forces tracking on. An explicit original is checked after load.
    if id == "review.compare" && p::str(params, "original").is_none() {
        check_compare_original(&s.doc)?;
    }
    let Some(mode) = s.doc.settings.protection.as_deref() else { return Ok(false) };
    if always_allowed(id, params) {
        return Ok(false);
    }
    // Document-wide state that isn't tracked: under tracked changes it would change the document
    // with no revision to show for it, and under the other modes the document may not change.
    let why = match id {
        "file.properties" => Some("changing the document's properties"),
        "file.privacyOptions" => Some("changing the privacy options"),
        "file.inspect" => Some("removing content with the inspector"),
        // A control's lock says what filling in the form may change.
        "developer.properties" if params.get("lockEdit").is_some() || params.get("lockDelete").is_some() => {
            Some("changing a content control's locks")
        }
        _ => None,
    };
    if let Some(why) = why {
        return Err(CmdError::Disabled(format!("{id}: stop protection before {why}")));
    }
    // A document whose changes stay tracked: nobody settles them, or stops the tracking.
    if mode == "trackedChanges" && settles_changes(id) {
        return Err(CmdError::Disabled(format!("{id}: changes to this document are tracked")));
    }
    if s.doc.settings.protect_formatting {
        check_formatting(s, id, params)?;
    }
    let comment_ok = is_comment(id);
    let exceptions = || has_exceptions(s);
    match mode {
        "readOnly" if exceptions() => Ok(true),
        "forms" if fills_form(id) => Ok(true),
        // An unprotected section, and the inside of a field to fill in, edit as usual (checked
        // afterwards to have changed only there).
        "forms" if edits_text(id) && (in_unprotected_section(s) || in_fillable_control(s)) => Ok(true),
        "forms" => Err(CmdError::Disabled(format!("{id}: only the form's fields can be filled in"))),
        "readOnly" => Err(CmdError::Disabled(format!("{id}: the document is protected (read only)"))),
        "comments" if comment_ok => Ok(false),
        "comments" if exceptions() => Ok(true),
        "comments" => Err(CmdError::Disabled(format!("{id}: only comments are allowed in this document"))),
        _ => Ok(false),
    }
}

/// Formatting limited to a selection of styles: no direct formatting, and no locked style.
fn check_formatting(s: &Session, id: &str, params: &Value) -> Result<(), CmdError> {
    let style = match id {
        "para.style" | "format.charStyle" | "table.style" => p::str(params, "style"),
        "para.normal" => Some("Normal"),
        "para.heading1" => Some("Heading1"),
        "para.heading2" => Some("Heading2"),
        "para.heading3" => Some("Heading3"),
        _ => None,
    };
    if let Some(name) = style {
        let locked = s.doc.styles.styles.iter().any(|st| st.locked && (st.id == name || st.name.eq_ignore_ascii_case(name)));
        return if locked { Err(CmdError::Disabled(format!("{id}: the style \"{name}\" is locked in this document"))) } else { Ok(()) };
    }
    let direct = (id.starts_with("format.")
        && !matches!(id, "format.changeCase" | "format.thaiDigits" | "format.arabicDigits" | "format.state" | "format.fontDialog"))
        || (id.starts_with("para.") && !matches!(id, "para.sort" | "para.dialog"))
        || id.starts_with("styles.create")
        || id.starts_with("styles.modify")
        || id.starts_with("styles.update")
        || id.starts_with("styles.delete")
        // Direct formatting outside the prefixes: Paste Formatting, and table and cell formatting.
        || matches!(
            id,
            "edit.pasteFormat"
                | "layout.fitOnePage"
                | "table.shading"
                | "table.borders"
                | "table.borderPainter"
                | "table.paintBorder"
                | "table.cellAlign"
                | "table.cellMargins"
                | "table.textDirection"
                | "table.properties"
                | "table.rowHeight"
                | "table.newStyle"
                | "table.modifyStyle"
                | "table.deleteStyle"
                | "tools.updateStyles"
                // Copies style definitions in from another file, locked flags included.
                | "styles.copyFrom"
        )
        // Attach Template updates the styles from it when asked.
        || (id == "tools.attachTemplate" && p::bool(params, "update") == Some(true));
    if direct {
        return Err(CmdError::Disabled(format!("{id}: formatting is limited to the document's styles")));
    }
    Ok(())
}

/// Did a command leave everything outside the editable regions as it was? Compares the text, run
/// formatting and paragraph formatting outside them in every story, the formatting of every table,
/// row and cell holding any of it, and what reaches the whole document: page setup, the defaults
/// and the existing styles (applying a style may add one), the settings and the metadata.
pub(crate) fn outside_unchanged(before: &Document, after: &Document, author: &str) -> bool {
    let (b, a) = (&before.styles, &after.styles);
    before.last_section == after.last_section
        && sections(before) == sections(after)
        && b.default_chr == a.default_chr
        && b.default_para == a.default_para
        && b.styles.iter().all(|st| a.get(&st.id) == Some(st))
        && before.settings == after.settings
        && before.core == after.core
        && before.custom_props == after.custom_props
        // Something new may be added inside an editable region (a list, a citation).
        && before.comments.iter().all(|(id, c)| after.comments.get(id).is_some_and(|x| x.resolved == c.resolved))
        && before.numbering.abstracts.iter().all(|x| after.numbering.abstracts.contains(x))
        && before.numbering.nums.iter().all(|x| after.numbering.nums.contains(x))
        && before.sources.iter().all(|x| after.sources.contains(x))
        && outside(before, author) == outside(after, author)
}

/// The section properties paragraphs end, in order (not of sections open for editing).
fn sections(doc: &Document) -> Vec<&doc4me_doc::SectionProps> {
    let open = open_sections(doc);
    (0..doc.body.len()).filter(|i| open.get(*i) != Some(&true)).filter_map(|i| doc.body.get(i)?.as_para()?.section.as_deref()).collect()
}

/// Body blocks of the sections left unprotected while the document is protected for filling in forms.
fn open_sections(doc: &Document) -> Vec<bool> {
    if doc.settings.protection.as_deref() == Some("forms") { unprotected_blocks(doc) } else { Vec::new() }
}

/// One piece of protected content: text with its formatting, or a paragraph mark's formatting.
#[derive(PartialEq)]
enum Piece {
    Text(String, CharProps),
    Object(Option<InlineObject>),
    /// A marker of a content control that stays in the form (filling in forms): the fields
    /// themselves are protected content, only their interiors are open. The start marker says
    /// which field it is ([`field`]).
    Field(Option<Box<ContentControl>>),
    /// A form's field, whose value may change when the form is filled in: what it is, not what
    /// it holds.
    FormField(String),
    Mark(Box<doc4me_doc::ParaProps>, CharProps),
    /// Tables nested deeper than the paragraph walk reaches, compared as a whole.
    Deep(Blocks),
    Table(Box<TableProps>, Vec<f32>),
    Row(Box<RowProps>),
    Cell(Box<CellProps>),
}

/// A field of a form without what filling it in changes: a ticked box, a chosen item or date, and
/// whether its placeholder still shows.
fn field(control: &ContentControl) -> ContentControl {
    let mut field = control.clone();
    field.showing_placeholder = false;
    match &mut field.kind {
        ControlKind::CheckBox { checked, .. } => *checked = false,
        ControlKind::ComboBox { last_value, .. } | ControlKind::DropDown { last_value, .. } => last_value.clear(),
        ControlKind::Date { full_date, .. } => full_date.clear(),
        _ => {}
    }
    field
}

/// Everything outside the editable ranges, in order.
fn outside(doc: &Document, author: &str) -> Vec<Piece> {
    let editable: Vec<u32> = doc.perm_ranges().iter().filter(|r| editable_by(r, author)).map(|r| r.id).collect();
    let forms = doc.settings.protection.as_deref() == Some("forms");
    let open_blocks = open_sections(doc);
    let mut out = Vec::new();
    let stories = std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|k| StoryRef::Part(*k)));
    for story in stories {
        let mut open: Vec<u32> = Vec::new();
        // The content controls the walk is inside (forms), innermost last, and whether each may be
        // filled in: the innermost decides.
        let mut controls: Vec<bool> = Vec::new();
        let inside = |open: &[u32], controls: &[bool]| controls.last().copied().unwrap_or(!open.is_empty());
        // Only markers that pair open and close one: after a stray start the text stays protected.
        let paired: HashSet<(Path, usize)> = if forms {
            doc.control_ranges(story).into_iter().flat_map(|r| [(r.start.path, r.start.off), (r.end.path, r.end.off)]).collect()
        } else {
            HashSet::new()
        };
        // The paragraphs with protected content, and every table, row and cell above them.
        let mut protected: HashSet<Vec<u32>> = HashSet::new();
        let mut holding: HashSet<Vec<u32>> = HashSet::new();
        for path in doc.para_paths(story) {
            // A section left unprotected for filling in forms may change throughout.
            if story == StoryRef::Body && path.0.first().is_some_and(|i| open_blocks.get(*i as usize) == Some(&true)) {
                holding.extend((1..path.0.len()).filter_map(|n| path.0.get(..n)).map(<[u32]>::to_vec));
                continue;
            }
            let Some(p) = doc.para(story, &path) else { continue };
            let pieces = out.len();
            let mut k = 0;
            for (r, props) in p.run_ranges() {
                let Some(text) = p.text.get(r.clone()) else { continue };
                let mut piece = String::new();
                for (i, c) in text.char_indices() {
                    if c == OBJ {
                        let obj = p.objects.get(k);
                        k += 1;
                        let pairs = || paired.contains(&(path.clone(), r.start + i));
                        match obj {
                            Some(InlineObject::PermStart { id, .. }) if editable.contains(id) => {
                                flush(&mut out, &mut piece, props, inside(&open, &controls));
                                open.push(*id);
                                continue;
                            }
                            Some(InlineObject::PermEnd { id }) if editable.contains(id) => {
                                flush(&mut out, &mut piece, props, inside(&open, &controls));
                                if let Some(j) = open.iter().rposition(|x| x == id) {
                                    open.remove(j);
                                }
                                continue;
                            }
                            Some(InlineObject::ControlStart { control }) if forms && pairs() => {
                                flush(&mut out, &mut piece, props, inside(&open, &controls));
                                if !inside(&open, &controls) {
                                    out.push(Piece::Field(Some(Box::new(field(control)))));
                                }
                                controls.push(control.lock.can_edit());
                                continue;
                            }
                            Some(InlineObject::ControlEnd) if forms && !controls.is_empty() && pairs() => {
                                flush(&mut out, &mut piece, props, inside(&open, &controls));
                                controls.pop();
                                if !inside(&open, &controls) {
                                    out.push(Piece::Field(None));
                                }
                                continue;
                            }
                            Some(InlineObject::Field { instr, form: Some(f), .. }) if forms => {
                                flush(&mut out, &mut piece, props, inside(&open, &controls));
                                if !inside(&open, &controls) {
                                    out.push(Piece::FormField(format!("{instr} {:?} {}", f.name, f.kind_name())));
                                }
                                continue;
                            }
                            _ => {}
                        }
                        if !inside(&open, &controls) {
                            flush(&mut out, &mut piece, props, inside(&open, &controls));
                            out.push(Piece::Object(obj.cloned()));
                        }
                        continue;
                    }
                    if !inside(&open, &controls) {
                        piece.push(c);
                    }
                }
                flush(&mut out, &mut piece, props, inside(&open, &controls));
            }
            if !inside(&open, &controls) {
                out.push(Piece::Mark(Box::new(p.props.clone()), p.mark.clone()));
            }
            let ancestors = (1..path.0.len()).filter_map(|n| path.0.get(..n));
            if out.len() > pieces {
                protected.extend(ancestors.clone().map(<[u32]>::to_vec));
            }
            holding.extend(ancestors.map(<[u32]>::to_vec));
        }
        if let Some(blocks) = doc.story(story) {
            structure(blocks, &mut Vec::new(), &protected, &holding, &mut out, 0);
        }
    }
    out
}

/// The formatting of every table, row and cell in `blocks` that holds protected content (or no
/// paragraph at all): an exception covering only some of it can't reformat the rest.
fn structure(blocks: &Blocks, prefix: &mut Vec<u32>, protected: &HashSet<Vec<u32>>, holding: &HashSet<Vec<u32>>, out: &mut Vec<Piece>, depth: usize) {
    // `Document::para_paths` stops at the same depth; deeper nesting can't hold an editable
    // exception, so any change below it counts as a change to protected content.
    if depth > 16 {
        if !blocks.is_empty() {
            out.push(Piece::Deep(blocks.clone()));
        }
        return;
    }
    let guarded = |at: &Vec<u32>| protected.contains(at) || !holding.contains(at);
    for (i, b) in blocks.iter().enumerate() {
        let Block::Table(t) = &**b else { continue };
        prefix.push(u32::try_from(i).unwrap_or(u32::MAX));
        if guarded(prefix) {
            out.push(Piece::Table(Box::new(t.props.clone()), t.grid.clone()));
        }
        for (r, row) in t.rows.iter().enumerate() {
            prefix.push(u32::try_from(r).unwrap_or(u32::MAX));
            if guarded(prefix) {
                out.push(Piece::Row(Box::new(row.props.clone())));
            }
            for (c, cell) in row.cells.iter().enumerate() {
                prefix.push(u32::try_from(c).unwrap_or(u32::MAX));
                if guarded(prefix) {
                    out.push(Piece::Cell(Box::new(cell.props.clone())));
                }
                structure(&cell.blocks, prefix, protected, holding, out, depth + 1);
                prefix.pop();
            }
            prefix.pop();
        }
        prefix.pop();
    }
}

fn flush(out: &mut Vec<Piece>, piece: &mut String, props: &CharProps, inside: bool) {
    if !piece.is_empty() && !inside {
        out.push(Piece::Text(std::mem::take(piece), props.clone()));
    }
    piece.clear();
}

/// Did undo or redo take protection away (it may only be lifted with Stop Protection)?
pub(crate) fn protection_lifted(before: &Document, after: &Document) -> bool {
    let (b, a) = (&before.settings, &after.settings);
    b.protection.is_some() && (a.protection != b.protection || a.protect_formatting != b.protect_formatting || a.protect_hash != b.protect_hash)
}

/// Where typing at the caret `p` goes in a document that is read only or open to comments only: a
/// caret right before the start of an exception this author may edit goes inside it, and one right
/// after its end goes back inside it. The markers take no room, so the start of a line that an
/// exception starts, and the end of a line that one ends, are those carets.
pub(crate) fn typing_pos(s: &Session, p: &Pos) -> Pos {
    if !matches!(s.doc.settings.protection.as_deref(), Some("readOnly" | "comments")) {
        return p.clone();
    }
    let Some(para) = s.doc.para_at(p) else { return p.clone() };
    if para.objects.is_empty() {
        return p.clone();
    }
    let Some(before) = para.text.get(..p.off) else { return p.clone() };
    let Some(after) = para.text.get(p.off..) else { return p.clone() };
    if !before.ends_with(OBJ) && !after.starts_with(OBJ) {
        return p.clone();
    }
    let editable: HashSet<u32> = s.doc.perm_ranges().iter().filter(|r| editable_by(r, &s.author)).map(|r| r.id).collect();
    // Count the preceding objects once. Each adjacent marker can then use the matching
    // object directly, forwards for starts and backwards for ends, even with short storage.
    let index = before.chars().filter(|c| *c == OBJ).count();
    let w = OBJ.len_utf8();
    let mut off = p.off;
    for (ch, object) in after.chars().zip(para.objects.iter().skip(index)) {
        if ch != OBJ || !matches!(object, InlineObject::PermStart { id, .. } if editable.contains(id)) {
            break;
        }
        off += w;
    }
    if off > p.off {
        return Pos { off, ..p.clone() };
    }
    if let Some(objects) = para.objects.get(..index) {
        for (ch, object) in before.chars().rev().zip(objects.iter().rev()) {
            if ch != OBJ || !matches!(object, InlineObject::PermEnd { id } if editable.contains(id)) {
                break;
            }
            off -= w;
        }
    }
    Pos { off, ..p.clone() }
}

/// The ranges, in any story, that a document protected as read only, comments only or forms lets
/// this author edit; `None` when the protection doesn't limit where edits may land. A command that
/// searches the whole document keeps only its matches inside them.
pub(crate) fn editable_ranges(s: &Session) -> Option<Vec<(Pos, Pos)>> {
    let mode = s.doc.settings.protection.as_deref()?;
    if matches!(mode, "readOnly" | "comments") {
        return Some(s.doc.perm_ranges().into_iter().filter(|r| editable_by(r, &s.author)).map(|r| (r.start, r.end)).collect());
    }
    if mode != "forms" {
        return None;
    }
    let stories = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k)));
    let mut out: Vec<(Pos, Pos)> =
        stories.flat_map(|story| s.doc.control_ranges(story)).filter(|r| r.control.lock.can_edit()).map(|r| (r.content_start(), r.end)).collect();
    // Sections left unprotected edit as usual.
    let open = unprotected_blocks(&s.doc);
    for path in s.doc.para_paths(StoryRef::Body) {
        if path.0.first().is_some_and(|i| open.get(*i as usize) == Some(&true)) {
            let len = s.doc.para(StoryRef::Body, &path).map_or(0, doc4me_doc::Paragraph::len);
            out.push((Pos { story: StoryRef::Body, path: path.clone(), off: 0 }, Pos { story: StoryRef::Body, path, off: len }));
        }
    }
    out.sort();
    Some(out)
}

/// The first position in an editable range after `from` (wrapping round), for Find Next Region
/// I Can Edit; with it, the range's end.
pub fn next_region(s: &Session, from: &Pos) -> Option<(Pos, Pos)> {
    if let Some(ranges) = editable_ranges(s).filter(|_| s.doc.settings.protection.as_deref() == Some("forms")) {
        return ranges.iter().find(|r| r.0 > *from).or_else(|| ranges.first()).cloned();
    }
    let ranges: Vec<PermRange> = s.doc.perm_ranges().into_iter().filter(|r| editable_by(r, &s.author)).collect();
    let next = ranges.iter().find(|r| r.start > *from).or_else(|| ranges.first())?;
    Some((next.start.clone(), next.end.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Selection;

    fn select(s: &mut Session, text: &str) {
        s.run("select.text", &json!({"text": text})).unwrap();
    }

    /// WordCraft #1327 follow-up: the document's properties and the inspector's removals are
    /// refused in every protection mode, and still work without protection.
    #[test]
    fn protected_documents_refuse_property_changes_and_inspector_removals() {
        for mode in ["readOnly", "forms", "comments", "trackedChanges"] {
            for (id, params) in [("file.properties", json!({"title": "New title"})), ("file.inspect", json!({"remove": ["comments"]}))] {
                let mut s = Session::new(Document::from_text("Some text."));
                s.run("review.newComment", &json!({"text": "note"})).unwrap();
                s.run("review.restrict", &json!({"mode": mode})).unwrap();
                let before = s.doc.clone();
                assert!(s.run(id, &params).is_err(), "{mode} {id}: a protected document took the change");
                assert_eq!(s.doc, before, "{mode} {id}");
            }
            // Reading still works.
            let mut s = Session::new(Document::from_text("Some text."));
            s.run("review.restrict", &json!({"mode": mode})).unwrap();
            assert!(s.run("file.properties", &json!({})).is_ok(), "{mode}");
            assert!(s.run("file.inspect", &json!({})).is_ok(), "{mode}");
        }
        let mut s = Session::new(Document::from_text("Some text."));
        s.run("review.newComment", &json!({"text": "note"})).unwrap();
        s.run("file.inspect", &json!({"remove": ["comments"]})).unwrap();
        assert!(s.doc.comments.is_empty());
    }

    /// WordCraft #3692: with formatting limited to the document's styles, Copy Styles (which
    /// replaces style definitions, locked flags included) is refused like Modify Style.
    #[test]
    fn formatting_restriction_refuses_copy_styles() {
        let mut s = Session::new(Document::from_text("Body"));
        let data = crate::cmd::insert::base64_encode(&doc4me_docx::write(&Document::from_text("Template")).unwrap());
        s.doc.settings.protection = Some("none".into());
        s.doc.settings.protect_formatting = true;
        let before = s.doc.clone();
        let e = s.run("styles.copyFrom", &json!({"path": "Report.dotx", "styles": ["Heading 1"], "data": data})).unwrap_err().to_string();
        assert!(e.contains("formatting is limited"), "{e}");
        assert_eq!(s.doc, before);
    }

    #[test]
    fn read_only_with_an_exception_allows_edits_only_inside_it() {
        let mut s = Session::new(Document::from_text("Locked intro.\nFill in here.\nLocked end."));
        select(&mut s, "Fill in here.");
        s.run("review.restrict", &json!({"exception": "add"})).unwrap();
        s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
        // Inside the exception: typing works.
        select(&mut s, "here");
        s.run("text.insert", &json!({"text": "there"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).contains("Fill in there."));
        // Outside it: refused, and the document is as it was.
        let before = s.doc.plain_text(StoryRef::Body);
        select(&mut s, "intro");
        assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
        assert!(s.run("format.bold", &json!({})).is_err());
        // Backspace at the start of the exception would delete outside it.
        let start = s.doc.perm_ranges()[0].start.clone();
        s.sel = Selection::caret(start);
        assert!(s.run("text.backspace", &json!({})).is_err());
        assert_eq!(s.doc.plain_text(StoryRef::Body), before);
        // Undo can't lift the protection.
        for _ in 0..5 {
            let _ = s.run("edit.undo", &json!({}));
        }
        assert_eq!(s.doc.settings.protection.as_deref(), Some("readOnly"));
    }

    #[test]
    fn password_guards_stop_protection_and_survives_docx() {
        let mut s = Session::new(Document::from_text("Secret plan.\nEditable part."));
        select(&mut s, "Editable part.");
        s.run("review.restrict", &json!({"exception": "add"})).unwrap();
        s.run("review.restrict", &json!({"mode": "readOnly", "password": "pw1", "formatting": true, "lockedStyles": ["Heading1"]})).unwrap();
        let bytes = crate::io::save_bytes("x.docx", &s.doc).unwrap();
        let doc = crate::io::open_bytes("x.docx", &bytes).unwrap();
        let st = &doc.settings;
        assert_eq!(st.protection.as_deref(), Some("readOnly"));
        assert!(st.protect_formatting);
        assert!(st.protect_hash.iter().any(|(k, v)| k == "w:algorithmName" && v == "SHA-512"));
        assert!(doc.styles.get("Heading1").is_some_and(|x| x.locked));
        let r = doc.perm_ranges();
        assert_eq!(r.len(), 1);
        assert!(r[0].everyone());
        let mut t = Session::new(doc);
        assert!(t.run("review.restrict", &json!({"stop": true, "password": "wrong"})).is_err());
        assert!(t.run("review.restrict", &json!({"mode": "none"})).is_err());
        assert!(t.run("para.heading1", &json!({})).is_err(), "locked style");
        t.run("review.restrict", &json!({"stop": true, "password": "pw1"})).unwrap();
        assert!(t.doc.settings.protection.is_none());
        // The password isn't kept for Repeat or macros.
        assert!(t.last_command.as_ref().is_none_or(|(_, p)| p.get("password").is_none()));
    }

    /// A Word file with the legacy hash (`w:cryptAlgorithmSid`): a wrong password is rejected, the
    /// right one unlocks; a hash Doc4Me can't check never unlocks.
    #[test]
    fn legacy_password_is_verified_and_unknown_forms_refused() {
        let protected = |sid: &str| {
            let mut doc = Document::from_text("Locked.");
            doc.settings.protection = Some("readOnly".into());
            doc.settings.protect_hash = [
                ("w:cryptProviderType", "rsaFull"),
                ("w:cryptAlgorithmClass", "hash"),
                ("w:cryptAlgorithmType", "typeAny"),
                ("w:cryptAlgorithmSid", sid),
                ("w:cryptSpinCount", "100000"),
                // SHA-1 of salt 00…0F + Word's legacy key for "Example" (ECMA-376 Part 4 §14.8.1).
                ("w:hash", "pEWelKoH6SVpvMmyPAJ8bHA/g/s="),
                ("w:salt", "AAECAwQFBgcICQoLDA0ODw=="),
            ]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
            Session::new(doc)
        };
        let mut s = protected("4");
        assert!(s.run("review.restrict", &json!({"stop": true, "password": "wrong"})).is_err());
        assert!(s.run("review.restrict", &json!({"stop": true, "password": ""})).is_err());
        assert!(super::enforced(&s.doc));
        s.run("review.restrict", &json!({"stop": true, "password": "Example"})).unwrap();
        assert!(!super::enforced(&s.doc));
        // MD2 isn't supported: refused whatever the password.
        let mut s = protected("1");
        let e = s.run("review.restrict", &json!({"stop": true, "password": "anything"})).unwrap_err();
        assert!(e.to_string().contains(super::UNSUPPORTED_PASSWORD));
        assert!(super::enforced(&s.doc));
    }

    /// A password guards the protection whatever its mode: a formatting-only protection with a
    /// password can't have that password replaced (and then removed) without knowing it.
    #[test]
    fn a_password_guards_the_formatting_only_protection_too() {
        let mut s = Session::new(Document::from_text("Some text."));
        s.run("review.restrict", &json!({"mode": "none", "formatting": true, "password": "pw"})).unwrap();
        assert_eq!(s.doc.settings.protection.as_deref(), Some("none"));
        let hash = s.doc.settings.protect_hash.clone();
        assert!(!hash.is_empty(), "the password is set");
        // Replacing the protection would replace the password with one of the caller's choosing.
        assert!(s.run("review.restrict", &json!({"mode": "readOnly", "password": "other"})).is_err());
        assert_eq!(s.doc.settings.protect_hash, hash, "the password was replaced");
        assert_eq!(s.doc.settings.protection.as_deref(), Some("none"), "the protection was replaced");
        // And stopping it needs the password.
        assert!(s.run("review.restrict", &json!({"stop": true})).is_err());
        assert!(s.run("review.restrict", &json!({"stop": true, "password": "wrong"})).is_err());
        assert_eq!(s.doc.settings.protection.as_deref(), Some("none"), "the protection was stopped");
        s.run("review.restrict", &json!({"stop": true, "password": "pw"})).unwrap();
        assert!(s.doc.settings.protection.is_none());
    }
}

#[cfg(test)]
#[path = "../parity/protect.rs"]
mod parity;
