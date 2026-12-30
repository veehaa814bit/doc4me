use super::*;
use crate::Selection;

fn select(s: &mut Session, text: &str) {
    s.run("select.text", &json!({"text": text})).unwrap();
}

/// Replace All covers every story, but in a protected document only the editable regions change:
/// the same placeholder in a header, a footnote or the locked body text is left as it is, and
/// the replacement in the editable region still goes through.
#[test]
fn replace_all_in_a_protected_document_skips_protected_matches() {
    let mut s = Session::new(Document::from_text("Locked [NAME].\nFill [NAME] in."));
    let header = s.run("insert.header", &json!({"text": "Header [NAME]"})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("caret.docStart", &json!({})).unwrap();
    let note = s.run("references.footnote", &json!({"text": "Note [NAME]"})).unwrap()["id"].as_u64().unwrap() as u32;
    s.sel = Selection::caret(Pos::body(0, 0));
    select(&mut s, "Fill [NAME] in.");
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    let r = s.run("edit.replaceAll", &json!({"text": "[NAME]", "with": "Jane"})).unwrap();
    assert_eq!(r["replaced"], 1, "{r}");
    let body = s.doc.plain_text(StoryRef::Body).replace(OBJ, "");
    assert!(body.contains("Locked [NAME]."), "{body}");
    assert!(body.contains("Fill Jane in."), "{body}");
    for id in [header, note] {
        let first = Pos::new(StoryRef::Part(id), doc4me_doc::Path::top(0), 0);
        assert!(s.doc.para_at(&first).unwrap().text.contains("[NAME]"));
    }
}

#[test]
fn replace_all_reaches_an_editable_match_after_the_find_limit_of_protected_matches() {
    let locked = "x".repeat(100_000);
    let mut s = Session::new(Document::from_text(&format!("{locked}\nFill x in.")));
    select(&mut s, "Fill x in.");
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();

    let result = s.run("edit.replaceAll", &json!({"text": "x", "with": "Jane"})).unwrap();
    assert_eq!(result["replaced"], 1);
    let body = s.doc.plain_text(StoryRef::Body).replace(OBJ, "");
    assert_eq!(body, format!("{locked}\nFill Jane in."));
}

/// An exception that starts a line: Home, Left and Down put the caret before its start
/// marker, and Enter and typing there go inside the exception. A caret after the end marker at
/// the end of the line goes back inside it too.
#[test]
fn typing_at_the_start_or_end_of_an_exception_line_goes_inside_it() {
    let visible = |s: &Session| s.doc.plain_text(StoryRef::Body).replace(OBJ, "");
    let mut s = Session::new(Document::from_text("Title\nBody text\nEnd."));
    select(&mut s, "Body text");
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    s.run("caret.home", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(1, 0), "the caret is before the start marker");
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "New "})).unwrap();
    assert_eq!(visible(&s), "Title\n\nNew Body text\nEnd.");
    s.run("caret.end", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "!"})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    assert_eq!(visible(&s), "Title\n\nNew Body text!\n\nEnd.");
    // Outside the exception stays refused: the start of "Title" and the end of "End.".
    for at in [Pos::body(0, 0), s.doc.end_of(StoryRef::Body)] {
        s.sel = Selection::caret(at);
        assert!(s.run("text.newParagraph", &json!({})).is_err());
        assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
    }

    // An empty editable line right after a protected short line, with Built-in Heading styles
    // on: two Enters break the paragraph, and the protected line stays Normal text.
    let mut s = Session::new(Document::from_text("Title\n\nEnd."));
    s.run("tools.autocorrect", &json!({"headingStyles": true})).unwrap();
    s.sel = Selection { anchor: Pos::body(1, 0), focus: Pos::body(2, 0) };
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    s.sel = Selection::caret(Pos::body(0, 2));
    s.run("caret.down", &json!({})).unwrap();
    assert_eq!(s.sel.focus, Pos::body(1, 0), "the caret is before the start marker");
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Notes"})).unwrap();
    assert_eq!(visible(&s), "Title\n\n\nNotes\nEnd.");
    assert!(s.doc.body.iter().filter_map(|b| b.as_para()).all(|p| p.props.style.is_none()));
}

/// Table, row and cell formatting reaches protected text, so an exception inside one cell
/// doesn't let table commands run there change the table, the row or the cell.
#[test]
fn read_only_exception_in_a_cell_does_not_open_the_table() {
    let mut s = Session::new(Document::from_text("Intro."));
    s.run("insert.table", &json!({"rows": 2, "cols": 2})).unwrap();
    for (i, t) in ["Alpha", "Bravo", "Charlie", "Delta"].iter().enumerate() {
        if i > 0 {
            s.run("text.tab", &json!({})).unwrap();
        }
        s.run("text.insert", &json!({"text": t})).unwrap();
    }
    select(&mut s, "Alpha");
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    // Typing inside the exception still works.
    select(&mut s, "lph");
    s.run("text.insert", &json!({"text": "LPH"})).unwrap();
    select(&mut s, "LPH");
    let before = s.doc.clone();
    for (id, v) in [
        ("table.properties", json!({"align": "center"})),
        ("table.rowHeight", json!({"height": 40})),
        ("table.shading", json!({"color": "FF0000"})),
        ("table.cellAlign", json!({"value": "bottomRight"})),
        ("table.borders", json!({"kind": "none"})),
    ] {
        let e = s.run(id, &v).unwrap_err().to_string();
        assert!(e.contains("only the editable regions"), "{id}: {e}");
        assert_eq!(s.doc, before, "{id}");
    }
}

/// Formatting limited to styles: Paste Formatting and table formatting are direct
/// formatting, and a locked table style can't be applied.
#[test]
fn formatting_restriction_covers_paste_formatting_and_tables() {
    let mut s = Session::new(Document::from_text("Bold words.\nplain words."));
    s.run("insert.table", &json!({"rows": 1, "cols": 1})).unwrap();
    s.run("text.insert", &json!({"text": "Cell"})).unwrap();
    select(&mut s, "Bold");
    s.run("format.bold", &json!({})).unwrap();
    s.run("edit.copyFormat", &json!({})).unwrap();
    s.run("review.restrict", &json!({"formatting": true, "lockedStyles": ["TableGrid"]})).unwrap();
    s.run("review.restrict", &json!({"mode": "none", "formatting": true})).unwrap();
    assert!(s.doc.settings.protect_formatting);
    select(&mut s, "plain");
    let before = s.doc.clone();
    assert!(s.run("edit.pasteFormat", &json!({})).is_err(), "edit.pasteFormat");
    select(&mut s, "Cell");
    for (id, v) in [
        ("table.shading", json!({"color": "FF0000"})),
        ("table.borders", json!({"kind": "none"})),
        ("table.cellAlign", json!({"value": "bottomRight"})),
        ("table.properties", json!({"align": "center"})),
        ("table.rowHeight", json!({"height": 40})),
        ("table.style", json!({"style": "TableGrid"})),
    ] {
        let e = s.run(id, &v).unwrap_err().to_string();
        assert!(e.contains("formatting is limited") || e.contains("is locked"), "{id}: {e}");
    }
    assert_eq!(s.doc, before);
}

/// Page setup and style definitions reach text outside the exceptions too, so an exception
/// doesn't let them change; applying a character style inside one still works.
#[test]
fn read_only_exception_does_not_open_page_setup_or_styles() {
    let mut s = Session::new(Document::from_text("Locked intro.\nFill in here.\nLocked end."));
    select(&mut s, "Fill in here.");
    s.run("review.restrict", &json!({"exception": "add"})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    select(&mut s, "here");
    let before = s.doc.clone();
    assert!(s.run("layout.orientation", &json!({"value": "landscape"})).is_err());
    assert!(s.run("layout.margins", &json!({"preset": "narrow"})).is_err());
    assert!(s.run("styles.modify", &json!({"style": "Normal", "chr": {"bold": true}})).is_err());
    assert_eq!(s.doc, before);
    s.run("format.charStyle", &json!({"style": "Strong"})).unwrap();
}

/// Protected for tracked changes: every edit is tracked, and the changes can't be accepted,
/// rejected or untracked (Word disables them too).
#[test]
fn tracked_changes_protection_keeps_revisions() {
    let mut s = Session::new(Document::from_text("Some text."));
    s.run("review.restrict", &json!({"mode": "trackedChanges"})).unwrap();
    select(&mut s, "text");
    s.run("text.insert", &json!({"text": "words"})).unwrap();
    let before = s.doc.clone();
    for id in [
        "review.acceptAll",
        "review.rejectAll",
        "review.accept",
        "review.reject",
        "review.acceptAndNext",
        "review.rejectAndNext",
        "review.trackChanges",
    ] {
        assert!(s.run(id, &json!({})).is_err(), "{id}");
    }
    assert_eq!(s.doc, before);
}

/// A version restore replaces the whole document, including the content the protection kept
/// read-only, so it needs the protection stopped first — and the password with it.
#[test]
fn a_version_restore_needs_the_protection_stopped_first() {
    for mode in ["readOnly", "forms", "comments", "trackedChanges"] {
        let mut s = Session::new(Document::from_text("Original text."));
        s.run("file.versions", &json!({"save": "before"})).unwrap();
        s.run("review.restrict", &json!({"mode": mode, "password": "pw"})).unwrap();
        let before = s.doc.clone();
        let e = s.run("file.versions", &json!({"restore": 0})).unwrap_err().to_string();
        assert!(e.contains("stop protection"), "{mode}: {e}");
        assert_eq!(s.doc, before, "{mode}: the restore changed the document");
        assert_eq!(s.versions.len(), 1, "{mode}: the snapshot is still there");
    }
}

/// A document-wide change that isn't tracked — the properties, the privacy options — is
/// refused while the document is protected: under tracked changes it would change the
/// document with no revision to show for it, and under the other modes the document may not
/// change at all.
#[test]
fn a_document_wide_change_that_is_not_tracked_is_refused_under_protection() {
    for mode in ["readOnly", "forms", "comments", "trackedChanges"] {
        for (id, params) in [("file.properties", json!({"title": "Forged title"})), ("file.privacyOptions", json!({"removePersonalInfo": true}))] {
            let mut s = Session::new(Document::from_text("Some text."));
            s.run("review.restrict", &json!({"mode": mode})).unwrap();
            let before = s.doc.clone();
            let e = s.run(id, &params).unwrap_err().to_string();
            assert!(e.contains("stop protection"), "{mode} {id}: {e}");
            assert_eq!(s.doc, before, "{mode} {id}: the document changed");
        }
    }
    // Without protection they work.
    let mut s = Session::new(Document::from_text("Some text."));
    s.run("file.properties", &json!({"title": "A title"})).unwrap();
    assert_eq!(s.doc.core.title, "A title");
    s.run("file.privacyOptions", &json!({"removePersonalInfo": true})).unwrap();
    assert!(s.doc.settings.remove_personal_info);
}

/// A file command that changes the document is checked like any other: the privacy options,
/// the properties and the inspector's removals are refused in every mode a protected document
/// can be in (#1327 follow-up).
#[test]
fn file_commands_that_change_the_document_are_protected() {
    for mode in ["readOnly", "forms", "comments", "trackedChanges"] {
        for (id, params) in [
            ("file.privacyOptions", json!({"removePersonalInfo": true})),
            ("file.properties", json!({"title": "New title"})),
            ("file.inspect", json!({"remove": ["comments"]})),
        ] {
            let mut s = Session::new(Document::from_text("Some text."));
            s.run("review.restrict", &json!({"mode": mode})).unwrap();
            let before = s.doc.clone();
            assert!(s.run(id, &params).is_err(), "{mode} {id}: a protected document took the change");
            assert_eq!(s.doc, before, "{mode} {id}");
        }
    }
    // Without protection they work.
    let mut s = Session::new(Document::from_text("Some text."));
    s.run("file.inspect", &json!({"remove": ["comments"]})).unwrap();
}

/// The user name is the identity a named exception range is checked against, and the author
/// the new revisions and comments are recorded under: a protected document refuses to change
/// it (#1327 follow-up).
#[test]
fn the_user_name_cannot_change_under_protection() {
    let mut s = Session::new(Document::from_text("Some text."));
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    let author = s.author.clone();
    let e = s.run("file.setAuthor", &json!({"name": "Alice"})).unwrap_err().to_string();
    assert!(e.contains("stop protection"), "{e}");
    assert_eq!(s.author, author, "the user name did not change");
    // Without protection it works again.
    s.run("review.restrict", &json!({"stop": true})).unwrap();
    s.run("file.setAuthor", &json!({"name": "Alice"})).unwrap();
    assert_eq!(s.author, "Alice");
}

/// The post-check compares the document's settings and its metadata, so a command that
/// changed either is rolled back even where the command itself isn't refused — the
/// backstop behind the refusal the properties and the privacy options get.
#[test]
fn the_post_check_compares_the_settings_and_the_metadata() {
    let before = Document::from_text("Some text.");
    let mut after = before.clone();
    after.core.title = "Forged".into();
    assert!(!super::outside_unchanged(&before, &after, "someone"), "the metadata isn't compared");
    let mut after = before.clone();
    after.settings.remove_personal_info = true;
    assert!(!super::outside_unchanged(&before, &after, "someone"), "the settings aren't compared");
    assert!(super::outside_unchanged(&before, &before.clone(), "someone"), "an unchanged document isn't unchanged");
}

/// Read only, no exceptions: going to a header the document doesn't have doesn't create
/// one, and loading or filtering recipients doesn't rewrite the merge fields' shown results
/// (both used to change the document from a non-mutating command, #1327).
#[test]
fn read_only_navigation_and_recipients_leave_the_document_alone() {
    let mut s = Session::new(Document::from_text("Dear name,"));
    select(&mut s, "name");
    s.run("mailings.insertField", &json!({"field": "Name"})).unwrap();
    s.run("mailings.recipients", &json!({"rows": [{"Name": "Ada"}, {"Name": "Bob"}]})).unwrap();
    s.run("mailings.preview", &json!({"value": true})).unwrap();
    assert!(s.doc.plain_text(StoryRef::Body).contains("Ada"));
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    let (before, depth) = (s.doc.clone(), s.undo_depth());
    assert!(s.run("insert.editHeader", &json!({})).is_err());
    assert!(s.run("insert.editFooter", &json!({})).is_err());
    s.run("mailings.recipients", &json!({"rows": [{"Name": "Cyd"}]})).unwrap();
    s.run("mailings.filterRecipients", &json!({"rules": [{"field": "Name", "op": "equal", "value": "Cyd"}]})).unwrap();
    s.run("mailings.sortRecipients", &json!({"field": "Name", "descending": true})).unwrap();
    s.run("mailings.editRecipients", &json!({"rows": [{"Name": "Dee"}]})).unwrap();
    assert!(s.run("mailings.next", &json!({})).is_err());
    assert_eq!(s.doc, before);
    assert_eq!(s.undo_depth(), depth);
}

/// Discoverability in forms mode: the state counts the fillable controls (`formFields`),
/// and Find Next Region I Can Edit walks their contents in order, wrapping round. Other
/// modes keep the perm-range behaviour.
#[test]
fn form_fields_state_and_find_next_region() {
    let mut s = Session::new(Document::from_text("Alpha.\nBeta.\n"));
    select(&mut s, "Alpha.");
    s.run("developer.richText", &json!({"tag": "first"})).unwrap();
    select(&mut s, "Beta.");
    s.run("developer.richText", &json!({"tag": "second"})).unwrap();
    assert_eq!(state(&s)["formFields"], 2, "the count is reported in every mode");
    s.run("review.restrict", &json!({"mode": "forms"})).unwrap();
    assert_eq!(state(&s)["formFields"], 2);
    let ranges = s.doc.control_ranges(StoryRef::Body);
    let first = ranges.iter().find(|r| r.control.tag == "first").unwrap();
    let second = ranges.iter().find(|r| r.control.tag == "second").unwrap();
    let (start, end) = next_region(&s, &s.doc.start_of(StoryRef::Body)).unwrap();
    assert_eq!(start, first.content_start());
    assert_eq!(end, first.end);
    let (start, end) = next_region(&s, &first.end).unwrap();
    assert_eq!(start, second.content_start());
    assert_eq!(end, second.end);
    let (start, end) = next_region(&s, &second.end).unwrap();
    assert_eq!(start, first.content_start(), "wraps round to the first control");
    assert_eq!(end, first.end);
    // Without forms mode, Find Next Region is about perm ranges: none here, nothing to find.
    // (The protection is stopped first: the mode of a protected document doesn't change.)
    s.run("review.restrict", &json!({"stop": true})).unwrap();
    s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
    assert_eq!(next_region(&s, &s.doc.start_of(StoryRef::Body)), None);
}

/// Filling in a form, the text inside a field takes formatting too; the text around the fields
/// doesn't, and nor does a selection that reaches out of one.
#[test]
fn a_form_field_takes_formatting_inside_it_only() {
    let mut s = Session::new(Document::from_text("Name Ada here"));
    select(&mut s, "Ada");
    s.run("developer.richText", &json!({"tag": "name"})).unwrap();
    s.run("review.restrict", &json!({"mode": "forms"})).unwrap();
    select(&mut s, "Ada");
    assert_eq!(s.why_disabled("format.bold"), None);
    s.run("format.bold", &json!({})).unwrap();
    let bold = |s: &Session| -> String {
        let p = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
        p.run_ranges().filter(|(_, c)| c.bold == Some(true)).map(|(r, _)| p.text[r].replace(doc4me_doc::para::OBJ, "")).collect()
    };
    assert_eq!(bold(&s), "Ada");
    select(&mut s, "here");
    for id in ["developer.removeControl", "developer.properties", "developer.richText", "references.toc"] {
        assert_eq!(s.why_disabled(id), Some("only the form's fields can be filled in"), "{id}");
    }
    let before = s.doc.clone();
    assert!(s.run("format.bold", &json!({})).is_err());
    s.run("select.all", &json!({})).unwrap();
    assert!(s.run("format.bold", &json!({})).is_err());
    assert_eq!(s.doc, before);
}

/// A locked control inside one that may be filled in stays as it is; the text after it in the
/// outer control still changes.
#[test]
fn a_locked_control_inside_a_form_field_stays_locked() {
    let mut s = Session::new(Document::from_text("Outer fixed tail"));
    s.run("select.all", &json!({})).unwrap();
    s.run("developer.richText", &json!({"tag": "outer"})).unwrap();
    select(&mut s, "fixed");
    s.run("developer.plainText", &json!({"tag": "inner"})).unwrap();
    s.run("developer.properties", &json!({"control": "inner", "lockEdit": true})).unwrap();
    s.run("review.restrict", &json!({"mode": "forms"})).unwrap();
    let before = s.doc.clone();
    for (id, params) in [("format.bold", json!({})), ("text.insert", json!({"text": "x"})), ("text.delete", json!({}))] {
        select(&mut s, "fixed");
        assert!(s.run(id, &params).is_err(), "{id}");
        assert_eq!(s.doc, before, "{id}");
    }
    // Changing the whole field at once would change the locked one with it.
    let mut changed = before.clone();
    let p = changed.para_mut(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap();
    let at = p.text.find("fixed").unwrap();
    p.delete(at, at + 5).unwrap();
    assert!(!outside_unchanged(&before, &changed, "Ada"));
    select(&mut s, "tail");
    s.run("text.insert", &json!({"text": "end"})).unwrap();
    assert!(s.doc.final_text(StoryRef::Body).ends_with("end"));
}
