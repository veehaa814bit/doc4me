//! Radio groups of OpenDocument forms: choosing, copying, saving as ODT and as a Word copy.

use serde_json::json;

use doc4me_doc::{Pos, StoryRef};

use crate::tests::{scratch_dir, tiny_png};
use crate::{Selection, Session};

fn run(s: &mut Session, id: &str, v: serde_json::Value) -> serde_json::Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

fn select(s: &mut Session, a: (usize, usize), b: (usize, usize)) {
    s.sel = Selection { anchor: Pos::body(a.0, a.1), focus: Pos::body(b.0, b.1) };
}

/// Another document in the same window: the clipboard and building blocks stay.
fn open_next(s: &mut Session, doc: doc4me_doc::Document) {
    s.set_document(doc);
}

/// An OpenDocument text with two forms that use the same radio group name beside a check box.
fn odt_radio_fixture() -> Vec<u8> {
    odt_radio_fixture_with_prefix("")
}

fn odt_radio_fixture_with_prefix(prefix: &str) -> Vec<u8> {
    let (mut forms, mut anchors) = (String::new(), String::new());
    for (form, choices) in [("A", [("North", true, false), ("South", false, true)]), ("B", [("East", true, true), ("West", false, false)])] {
        forms.push_str(&format!(r#"<form:form form:name="{form}">"#));
        for (label, default, current) in choices {
            let label = format!("{prefix}{label}");
            forms.push_str(&format!(
                r#"<form:radio form:id="{label}" form:name="Direction" form:label="{label}" form:selected="{default}" form:current-selected="{current}"/>"#
            ));
            anchors.push_str(&format!(r#"<text:p><draw:control text:anchor-type="as-char" draw:control="{label}"/></text:p>"#));
        }
        if form == "A" {
            forms.push_str(r#"<form:checkbox form:id="ordinary" form:name="ordinary" form:label="Ordinary" form:current-state="checked"/>"#);
            anchors.push_str(r#"<text:p><draw:control text:anchor-type="as-char" draw:control="ordinary"/></text:p>"#);
        }
        forms.push_str("</form:form>");
    }
    let flat = format!(
        r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0"
            xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:form="urn:oasis:names:tc:opendocument:xmlns:form:1.0"
            xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0"
            office:mimetype="application/vnd.oasis.opendocument.text" office:version="1.3"><office:body><office:text><office:forms>{forms}</office:forms>{anchors}</office:text></office:body></office:document>"#,
    );
    flat.into_bytes()
}

#[test]
fn odt_radio_choices_keep_current_default_and_form_scope_through_edits_and_reopen() {
    fn check(doc: &doc4me_doc::Document, north: bool) {
        use doc4me_doc::ControlKind;

        let ranges = doc.control_ranges(StoryRef::Body);
        let by_name = |name| ranges.iter().find(|r| r.control.title == name).unwrap();
        let group_a = by_name("North").control.radio_state().unwrap().form;
        let group_b = by_name("East").control.radio_state().unwrap().form;
        assert_ne!(group_a, group_b);
        for (label, form, default, current) in
            [("North", group_a, true, north), ("South", group_a, false, !north), ("East", group_b, true, true), ("West", group_b, false, false)]
        {
            let range = by_name(label);
            let radio = range.control.radio_state().unwrap();
            assert_eq!((radio.form, radio.group.as_str(), radio.default_selected), (form, "Direction", default));
            assert!(matches!(range.control.kind, ControlKind::CheckBox { checked, .. } if checked == current));
            assert_eq!(doc.control_text(range), if current { "◉" } else { "○" });
        }
        assert!(by_name("Ordinary").control.radio_state().is_none());
        assert!(matches!(by_name("Ordinary").control.kind, ControlKind::CheckBox { checked: true, .. }));
    }

    let original = crate::io::open_bytes("directions.fodt", &odt_radio_fixture()).unwrap();
    let saved = crate::io::save_bytes("directions.odt", &original).unwrap();
    let mut s = Session::new(crate::io::open_bytes("directions.odt", &saved).unwrap());
    check(&s.doc, false);
    let select = |session: &mut Session, label: &str| {
        let p = session.doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.title == label).unwrap().content_start();
        run(session, "developer.toggleCheckBox", json!({"at": p}));
    };
    select(&mut s, "North");
    check(&s.doc, true);
    run(&mut s, "edit.undo", json!({}));
    check(&s.doc, false);
    run(&mut s, "edit.redo", json!({}));
    check(&s.doc, true);
    select(&mut s, "North");
    check(&s.doc, true);

    run(&mut s, "developer.properties", json!({"control": "North", "lockEdit": true}));
    let locked = s.doc.clone();
    assert!(s.run("developer.toggleCheckBox", &json!({"control": "South"})).is_err());
    assert_eq!(s.doc, locked, "an already selected locked peer vetoes the whole group edit");
    run(&mut s, "developer.properties", json!({"control": "North", "lockEdit": false}));
    select(&mut s, "South");
    check(&s.doc, false);

    let edited = crate::io::save_bytes("directions.odt", &s.doc).unwrap();
    check(&crate::io::open_bytes("directions.odt", &edited).unwrap(), false);
}

fn clipboard_radio(doc: &doc4me_doc::Document, label: &str) -> (u32, bool, bool) {
    let range = doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.title == label).unwrap();
    let radio = range.control.radio_state().unwrap();
    assert_eq!(radio.group, "Direction");
    let checked = matches!(range.control.kind, doc4me_doc::ControlKind::CheckBox { checked: true, .. });
    (radio.form, radio.default_selected, checked)
}

#[test]
fn pasting_radios_keeps_copied_forms_separate_from_destination_forms() {
    let open = |prefix| crate::io::open_bytes("directions.fodt", &odt_radio_fixture_with_prefix(prefix)).unwrap();
    for (command, args) in [
        ("edit.paste", json!({})),
        ("edit.pasteMerge", json!({})),
        ("edit.pasteNestedTable", json!({})),
        ("edit.pasteSpecial", json!({"as": "formatted"})),
        ("edit.pasteClipboardItem", json!({"index": 1})),
    ] {
        let mut s = Session::new(open("Copied"));
        run(&mut s, "select.all", json!({}));
        run(&mut s, "edit.copy", json!({}));
        open_next(&mut s, open(""));
        if command == "edit.pasteClipboardItem" {
            // A newer copy from the destination must not replace the history item's origin.
            let end = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().len();
            select(&mut s, (0, 0), (0, end));
            run(&mut s, "edit.copy", json!({}));
        }
        run(&mut s, "caret.docEnd", json!({}));
        let original = s.doc.clone();
        run(&mut s, command, args);

        let ordinary: Vec<_> = s.doc.control_ranges(StoryRef::Body).into_iter().filter(|r| r.control.title == "Ordinary").collect();
        assert_eq!(ordinary.len(), 2, "{command}");
        assert!(
            ordinary
                .iter()
                .all(|r| r.control.radio_state().is_none() && matches!(r.control.kind, doc4me_doc::ControlKind::CheckBox { checked: true, .. })),
            "{command}"
        );

        let south = clipboard_radio(&s.doc, "South");
        let east = clipboard_radio(&s.doc, "East");
        let north = clipboard_radio(&s.doc, "CopiedNorth");
        let west = clipboard_radio(&s.doc, "CopiedWest");
        assert_eq!((north.1, north.2, west.1, west.2), (true, false, false, false), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "CopiedSouth"), (north.0, false, true), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "CopiedEast"), (west.0, true, true), "{command}");
        let forms = std::collections::BTreeSet::from([south.0, east.0, north.0, west.0]);
        assert_eq!(forms.len(), 4, "{command}");

        let at = s.doc.control_ranges(StoryRef::Body).into_iter().find(|r| r.control.title == "CopiedNorth").unwrap().content_start();
        let pasted = s.doc.clone();
        run(&mut s, "developer.toggleCheckBox", json!({"at": at}));
        assert!(!clipboard_radio(&s.doc, "CopiedSouth").2, "{command}");
        assert_eq!(clipboard_radio(&s.doc, "South"), south, "{command}");
        assert_eq!(clipboard_radio(&s.doc, "East"), east, "{command}");
        assert!(clipboard_radio(&s.doc, "CopiedEast").2, "{command}");

        let saved = crate::io::save_bytes("directions.odt", &s.doc).unwrap();
        let reopened = crate::io::open_bytes("directions.odt", &saved).unwrap();
        let north = clipboard_radio(&reopened, "CopiedNorth");
        assert_eq!((north.1, north.2), (true, true), "{command}");
        assert_eq!(clipboard_radio(&reopened, "CopiedSouth"), (north.0, false, false), "{command}");
        let dest_south = clipboard_radio(&reopened, "South");
        assert_ne!(dest_south.0, north.0, "{command}");
        assert!(dest_south.2, "{command}");
        assert!(clipboard_radio(&reopened, "CopiedEast").2, "{command}");

        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, pasted, "{command}");
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, original, "{command}");
    }
}

#[test]
fn paste_all_gives_each_copied_radio_form_its_own_destination_identity() {
    let open = |prefix| crate::io::open_bytes("directions.fodt", &odt_radio_fixture_with_prefix(prefix)).unwrap();
    let mut s = Session::new(open("First"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    open_next(&mut s, open("Second"));
    run(&mut s, "select.all", json!({}));
    run(&mut s, "edit.copy", json!({}));
    open_next(&mut s, open(""));
    run(&mut s, "caret.docEnd", json!({}));
    let original = s.doc.clone();
    run(&mut s, "edit.pasteAllClipboard", json!({}));
    let forms = ["", "First", "Second"].map(|prefix| {
        let north = clipboard_radio(&s.doc, &format!("{prefix}North"));
        let south = clipboard_radio(&s.doc, &format!("{prefix}South"));
        assert_eq!(north.0, south.0);
        north.0
    });
    assert_eq!(std::collections::BTreeSet::from(forms).len(), 3);
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(s.doc, original);
}

#[test]
fn session_building_block_radios_keep_local_groups_and_separate_foreign_groups() {
    let open = |prefix| crate::io::open_bytes("directions.fodt", &odt_radio_fixture_with_prefix(prefix)).unwrap();
    for command in ["insert.quickParts", "insert.autoText"] {
        let mut s = Session::new(open("First"));
        let original = s.doc.clone();
        let local_north = clipboard_radio(&s.doc, "FirstNorth").0;
        let local_east = clipboard_radio(&s.doc, "FirstEast").0;
        run(&mut s, "select.all", json!({}));
        run(&mut s, command, json!({"save": "Directions"}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, command, json!({"insert": "Directions"}));
        let ranges = s.doc.control_ranges(StoryRef::Body);
        for (title, form) in [("FirstNorth", local_north), ("FirstSouth", local_north), ("FirstEast", local_east), ("FirstWest", local_east)] {
            let copied: Vec<_> = ranges.iter().filter(|r| r.control.title == title).collect();
            assert_eq!(copied.len(), 2, "{command}");
            assert!(copied.iter().all(|r| r.control.radio_state().unwrap().form == form), "{command}");
        }
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, original, "{command}");

        open_next(&mut s, open(""));
        let destination = s.doc.clone();
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, command, json!({"insert": "Directions"}));
        let south = clipboard_radio(&s.doc, "South");
        let east = clipboard_radio(&s.doc, "East");
        let foreign_north = clipboard_radio(&s.doc, "FirstNorth").0;
        let foreign_east = clipboard_radio(&s.doc, "FirstEast").0;
        let forms = std::collections::BTreeSet::from([south.0, east.0, foreign_north, foreign_east]);
        assert_eq!(forms.len(), 4, "{command}");
        assert_eq!(clipboard_radio(&s.doc, "FirstSouth"), (foreign_north, false, true), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "FirstWest"), (foreign_east, false, false), "{command}");
        run(&mut s, "developer.toggleCheckBox", json!({"control": "FirstWest"}));
        assert_eq!(clipboard_radio(&s.doc, "FirstWest"), (foreign_east, false, true), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "FirstEast"), (foreign_east, true, false), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "East"), east, "{command}");
        assert_eq!(clipboard_radio(&s.doc, "South"), south, "{command}");
        run(&mut s, "edit.undo", json!({}));
        run(&mut s, "edit.undo", json!({}));
        assert_eq!(s.doc, destination, "{command}");
        assert!(s.building_blocks.contains_key("Directions"), "{command}");
    }
}

#[test]
fn text_from_file_keeps_inserted_radio_forms_separate_from_destination_forms() {
    let dir = std::env::temp_dir().join(format!("doc4me-text-from-file-radios-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("other.fodt");
    std::fs::write(&path, odt_radio_fixture_with_prefix("Other")).unwrap();
    let mut s = Session::new(crate::io::open_bytes("directions.fodt", &odt_radio_fixture_with_prefix("")).unwrap());
    let south = clipboard_radio(&s.doc, "South");
    let east = clipboard_radio(&s.doc, "East");
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.textFromFile", json!({"path": path.to_string_lossy()}));
    let _ = std::fs::remove_dir_all(&dir);

    let inserted = [clipboard_radio(&s.doc, "OtherNorth").0, clipboard_radio(&s.doc, "OtherEast").0];
    assert_eq!(clipboard_radio(&s.doc, "OtherSouth").0, inserted[0], "a group stays one group");
    let forms = std::collections::BTreeSet::from([south.0, east.0, inserted[0], inserted[1]]);
    assert_eq!(forms.len(), 4, "each inserted form gets an identity of its own");

    run(&mut s, "developer.toggleCheckBox", json!({"control": "OtherNorth"}));
    assert!(clipboard_radio(&s.doc, "OtherNorth").2);
    assert!(!clipboard_radio(&s.doc, "OtherSouth").2);
    assert_eq!(clipboard_radio(&s.doc, "South"), south, "the destination's choice is untouched");
    assert_eq!(clipboard_radio(&s.doc, "East"), east);

    let reopened = crate::io::open_bytes("directions.odt", &crate::io::save_bytes("directions.odt", &s.doc).unwrap()).unwrap();
    assert!(clipboard_radio(&reopened, "South").2, "the groups stay apart in the saved file");
    assert!(clipboard_radio(&reopened, "OtherNorth").2);
    assert_ne!(clipboard_radio(&reopened, "South").0, clipboard_radio(&reopened, "OtherNorth").0);
}

#[test]
fn copying_or_moving_a_radio_within_its_document_preserves_its_form() {
    for (command, count) in [("edit.copy", 2), ("edit.cut", 1)] {
        let mut s = Session::new(crate::io::open_bytes("directions.fodt", &odt_radio_fixture()).unwrap());
        let form = clipboard_radio(&s.doc, "North").0;
        let end = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().len();
        select(&mut s, (0, 0), (0, end));
        run(&mut s, command, json!({}));
        run(&mut s, "caret.docEnd", json!({}));
        run(&mut s, "edit.paste", json!({}));
        let choices = s.doc.control_ranges(StoryRef::Body);
        let north: Vec<_> = choices.iter().filter(|r| r.control.title == "North").collect();
        assert_eq!(north.len(), count, "{command}");
        assert!(north.iter().all(|r| r.control.radio_state().unwrap().form == form), "{command}");
        assert_eq!(clipboard_radio(&s.doc, "South"), (form, false, true), "{command}");
    }
}

/// RTF has no radio groups, and a save to it adopts the RTF file as the document's own:
/// refused, nothing written, the document still unsaved and still the ODT's. A file named only
/// `.rtf` or `.xml` is written in that format, so it is refused too.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn rtf_save_of_radio_groups_is_refused_and_keeps_the_odt() {
    let dir = scratch_dir("radio-rtf");
    let source = dir.join("directions.fodt");
    std::fs::write(&source, odt_radio_fixture()).unwrap();
    let mut s = Session::new(crate::io::open_path(&source).unwrap());
    s.path = Some(source.clone());
    s.dirty = true;
    for name in ["directions.rtf", ".rtf", ".xml"] {
        let out = dir.join(name);
        for (command, args) in [("file.saveAs", json!({"path": out})), ("file.save", json!({"path": out, "copy": true}))] {
            let refused = s.run(command, &args).map_or_else(|e| e.to_string(), |r| format!("not refused: {r}"));
            assert!(refused.contains("radio groups"), "{command} {name}: {refused}");
            assert!(!out.exists(), "{command} {name}");
            assert_eq!(s.path.as_ref(), Some(&source));
            assert!(s.dirty);
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn mhtml_pictures_with_case_distinct_paths_survive_docx_conversion() {
    use doc4me_doc::InlineObject;
    // Original synthetic archive. Compare the bytes reached from each paragraph after reopening,
    // since keeping both media parts alone would miss two references to the same picture.
    let red = tiny_png();
    let blue = {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(3, 2, image::Rgba([0, 0, 255, 255])))
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    };
    let part = |name: &str, png: &[u8]| {
        let data = doc4me_formats::model::base64_encode(png);
        format!(
            "--B\r\nContent-Type: image/png\r\nContent-Location: https://example.invalid/reports/{name}\r\n\
                 Content-Transfer-Encoding: base64\r\n\r\n{data}\r\n"
        )
    };
    let upper = part("Item.png", &red);
    let lower = part("item.png", &blue);
    for (first, second) in [(&upper, &lower), (&lower, &upper)] {
        for prefix in ["", "https://example.invalid/reports/"] {
            let archive = format!(
                "MIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=B\r\n\r\n\
                 --B\r\nContent-Type: text/html\r\nContent-Location: https://example.invalid/reports/index.html\r\n\r\n\
                 <p><img src=\"{prefix}Item.png\"></p><p><img src=\"{prefix}item.png\"></p>\r\n{first}{second}--B--\r\n"
            );
            let chunk = docx_with_chunk(r#"<w:altChunk r:id="rIdC"/>"#, "mht", "message/rfc822", archive.as_bytes());
            for (name, bytes) in [("report.mht", archive.as_bytes()), ("chunk.docx", chunk.as_slice())] {
                let doc = crate::io::open_bytes(name, bytes).unwrap();
                let saved = crate::io::save_bytes("converted.docx", &doc).unwrap();
                let reopened = crate::io::open_bytes("converted.docx", &saved).unwrap();
                let pictures: Vec<_> = reopened
                    .para_paths(StoryRef::Body)
                    .iter()
                    .filter_map(|path| reopened.para(StoryRef::Body, path))
                    .map(|para| {
                        para.objects
                            .iter()
                            .filter_map(|object| match object {
                                InlineObject::Image { media, .. } => Some(reopened.media[media].as_slice()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                    })
                    .collect();
                assert_eq!(pictures, [vec![red.as_slice()], vec![blue.as_slice()]], "{name}, prefix {prefix:?}");
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn docx_radio_export_refuses_before_writing_and_warns_only_on_flattened_copy() {
    use doc4me_doc::ControlKind;

    let dir = scratch_dir("radio-export");
    let source = dir.join("directions.fodt");
    let output = dir.join("directions.docx");
    let input = odt_radio_fixture();
    std::fs::write(&source, &input).unwrap();
    let mut s = Session::new(crate::io::open_path(&source).unwrap());
    s.path = Some(source.clone());
    s.dirty = true;
    let before = s.doc.clone();

    for args in [
        json!({"path": output, "password": "a save password"}),
        json!({"path": output, "copy": true}),
        json!({"path": output, "flattenRadioControls": true}),
    ] {
        assert!(s.run("file.save", &args).unwrap_err().to_string().contains("radio groups"));
        assert!(!output.exists());
        assert!(s.password.is_none(), "a refusal changes no password");
        assert_eq!(s.doc, before);
        assert!(s.dirty);
    }

    let result = run(&mut s, "file.saveAs", json!({"path": output, "copy": true, "flattenRadioControls": true}));
    assert!(result["warning"].as_str().unwrap().contains("locked labels"));
    assert_eq!(s.path.as_ref(), Some(&source));
    assert_eq!(s.doc, before);
    assert!(s.dirty);
    assert_eq!(std::fs::read(&source).unwrap(), input);
    let reopened = crate::io::open_path(&output).unwrap();
    for range in reopened.control_ranges(StoryRef::Body) {
        if range.control.title == "Ordinary" {
            assert!(matches!(range.control.kind, ControlKind::CheckBox { checked: true, .. }));
            assert!(range.control.lock.can_edit());
        } else {
            assert!(matches!(range.control.kind, ControlKind::RichText));
            assert!(!range.control.lock.can_edit());
            let label = format!(" {}", range.control.title);
            let text = reopened.para_at(&range.start).unwrap().text.clone();
            assert_eq!(text.matches(&label).count(), 1, "the label shows once: {text}");
        }
    }
    let controls = reopened.control_ranges(StoryRef::Body);
    assert_eq!(controls.len(), 5);
    assert_eq!(controls.iter().filter(|r| !r.control.lock.can_edit()).count(), 4);

    let odt_copy = dir.join("copy.odt");
    let result = run(&mut s, "file.saveAs", json!({"path": odt_copy, "copy": true}));
    assert!(result.get("warning").is_none());
    assert!(crate::io::open_path(&odt_copy).unwrap().has_radio_controls());
    let checkbox_only = dir.join("checkbox.docx");
    let mut check = Session::new(doc4me_doc::Document::new());
    run(&mut check, "developer.checkBox", json!({}));
    let result = run(&mut check, "file.save", json!({"path": checkbox_only}));
    assert!(result.get("warning").is_none());
    assert!(checkbox_only.is_file());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Labels show beside their choices and go back into the controls, once each.
#[test]
fn radio_labels_show_beside_the_choices_and_save_back_into_them() {
    let doc = crate::io::open_bytes("directions.fodt", &odt_radio_fixture()).unwrap();
    let shown = doc.plain_text(StoryRef::Body);
    assert_eq!(shown.lines().take(3).collect::<Vec<_>>(), ["\u{25CB} North", "\u{25C9} South", "\u{2612} Ordinary"]);
    let flat = String::from_utf8(crate::io::save_bytes("directions.fodt", &doc).unwrap()).unwrap();
    assert_eq!(flat.matches("form:label=\"North\"").count(), 1, "{flat}");
    assert!(!flat.contains("> North<"), "the label is not body text too: {flat}");
    let again = crate::io::open_bytes("directions.fodt", flat.as_bytes()).unwrap();
    assert_eq!(again.plain_text(StoryRef::Body), shown);
    // Text typed after the label keeps both in the body.
    let mut s = Session::new(again);
    let end = s.doc.para(StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap().len();
    select(&mut s, (0, end), (0, end));
    run(&mut s, "text.insert", json!({"text": " Pole"}));
    let kept = crate::io::open_bytes("d.odt", &crate::io::save_bytes("d.odt", &s.doc).unwrap()).unwrap();
    assert_eq!(kept.plain_text(StoryRef::Body).lines().next(), Some("\u{25CB} North Pole"));
    let north = clipboard_radio(&kept, "North");
    assert_eq!((north.1, north.2), (true, false));
    assert_eq!(clipboard_radio(&kept, "South"), (north.0, false, true));
    // Unlocked and untitled, neither comes back from the file's own markup.
    let mut doc = kept.clone();
    let at = doc.control_ranges(StoryRef::Body).remove(0).start;
    let control = doc.control_mut(&at).unwrap();
    control.title.clear();
    control.lock = Default::default();
    let saved = String::from_utf8(crate::io::save_bytes("d.fodt", &doc).unwrap()).unwrap();
    let radio = saved.split("<form:radio").nth(1).unwrap().split('>').next().unwrap();
    assert!(!radio.contains("North") && !radio.contains("disabled=\"true\""), "{radio}");
}

/// Recovery files and the clipboard use the Word format: the groups survive there, with no loss.
#[test]
fn the_word_format_itself_carries_the_groups_for_recovery() {
    let doc = crate::io::open_bytes("directions.fodt", &odt_radio_fixture()).unwrap();
    let bytes = crate::io::save_bytes("recovery.docx", &doc).unwrap();
    let back = crate::io::open_bytes("recovery.docx", &bytes).unwrap();
    for label in ["North", "South", "East", "West"] {
        assert_eq!(clipboard_radio(&back, label), clipboard_radio(&doc, label));
    }
    let twice = crate::io::save_bytes("recovery.docx", &back).unwrap();
    assert!(crate::io::open_bytes("recovery.docx", &twice).unwrap().has_radio_controls());
}

/// Forms from a hostile file: junk names, a control used twice, unknown ids, deep forms.
#[test]
fn hostile_forms_open_without_harm() {
    let deep = "<form:form>".repeat(5000);
    for forms in [
        deep.as_str(),
        r#"<form:radio/><form:radio form:id="a"/><form:checkbox form:id="a" form:label="&#0;&#x1;"/></form:form></form:form>"#,
        r#"<form:form><form:radio form:id="a" form:current-selected="perhaps" form:label="\u{FFFC}x"/>"#,
    ] {
        let flat = format!(
            r#"<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:form="urn:oasis:names:tc:opendocument:xmlns:form:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" office:mimetype="application/vnd.oasis.opendocument.text"><office:body><office:text><office:forms>{forms}</office:forms><text:p><draw:control draw:control="a"/><draw:control draw:control="a"/><draw:control draw:control="b"/><draw:control/></text:p></office:text></office:body></office:document>"#
        );
        let Ok(doc) = crate::io::open_bytes("x.fodt", flat.as_bytes()) else { continue };
        let _ = crate::io::save_bytes("x.odt", &doc).unwrap();
        let _ = crate::io::save_bytes("x.docx", &doc).unwrap();
        let mut s = Session::new(doc);
        let _ = s.run("developer.toggleCheckBox", &json!({}));
        let _ = s.layout();
    }
}

/// A pasted form takes no number still held by an undo step or by what was cut here.
#[test]
fn a_foreign_form_leaves_the_numbers_of_cut_local_forms_free() {
    let mut foreign = Session::new(crate::io::open_bytes("d.fodt", &odt_radio_fixture_with_prefix("Foreign")).unwrap());
    run(&mut foreign, "select.all", json!({}));
    run(&mut foreign, "edit.copy", json!({}));
    let mut copied = foreign.clipboard.clone().unwrap();
    copied.radio_source = Some(u64::MAX);

    let mut s = Session::new(crate::io::open_bytes("d.fodt", &odt_radio_fixture()).unwrap());
    let local = clipboard_radio(&s.doc, "East").0;
    let end = s.doc.end_of(StoryRef::Body);
    run(&mut s, "select.range", json!({"anchor": Pos::body(3, 0), "focus": end}));
    run(&mut s, "edit.cut", json!({}));
    s.reset_history();
    s.building_blocks.insert("Foreign".into(), copied);
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.quickParts", json!({"insert": "Foreign"}));
    assert_ne!(clipboard_radio(&s.doc, "ForeignNorth").0, local);
    assert_ne!(clipboard_radio(&s.doc, "ForeignEast").0, local);
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "edit.paste", json!({}));
    assert_eq!(clipboard_radio(&s.doc, "East"), (local, true, true));
    run(&mut s, "developer.toggleCheckBox", json!({"control": "ForeignWest"}));
    assert!(clipboard_radio(&s.doc, "East").2, "the local group is its own");
}

/// A Word package whose body holds `body` and, as `rIdC`, the chunk part `word/afchunk.{ext}`.
#[cfg(not(target_arch = "wasm32"))]
fn docx_with_chunk(body: &str, ext: &str, content_type: &str, chunk: &[u8]) -> Vec<u8> {
    let files: [(String, Vec<u8>); 4] = [
        (
            "[Content_Types].xml".into(),
            format!(r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="{ext}" ContentType="{content_type}"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#).into_bytes(),
        ),
        ("_rels/.rels".into(), br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_vec()),
        (
            "word/_rels/document.xml.rels".into(),
            format!(r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdC" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/aFChunk" Target="afchunk.{ext}"/></Relationships>"#).into_bytes(),
        ),
        (
            "word/document.xml".into(),
            format!(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:body>{body}</w:body></w:document>"#).into_bytes(),
        ),
    ];
    let mut zw = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in files.iter().map(|(n, b)| (n.as_str(), b.as_slice())).chain([(format!("word/afchunk.{ext}").as_str(), chunk)]) {
        zw.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zw, bytes).unwrap();
    }
    zw.finish().unwrap().into_inner()
}
