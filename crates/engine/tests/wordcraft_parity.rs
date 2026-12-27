//! Command parameters ported from WordCraft (`Doc4Me-WordCraft-parity-audit.md`).

use doc4me_doc::{Block, Document, InlineObject, StoryRef};
use doc4me_engine::Session;
use serde_json::{Value, json};
use std::sync::Arc;

fn text(s: &Session) -> String {
    s.doc.plain_text(StoryRef::Body)
}

fn session(t: &str) -> Session {
    Session::new(Document::from_text(t))
}

struct Dir(std::path::PathBuf);
impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("doc4me-parity-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
    fn at(&self, n: &str) -> String {
        self.0.join(n).to_string_lossy().into_owned()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn save_copy_leaves_the_document_alone() {
    let d = Dir::new("copy");
    let mut s = session("one");
    s.run("file.save", &json!({"path": d.at("a.docx")})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    let revision = s.doc.core.revision;
    let r = s.run("file.save", &json!({"path": d.at("b.docx"), "copy": true})).unwrap();
    assert_eq!(r["copy"], json!(true));
    assert!(s.dirty, "still unsaved");
    assert_eq!(s.doc.core.revision, revision, "no save stamp");
    assert!(s.path.as_ref().unwrap().ends_with("a.docx"));
    assert!(std::path::Path::new(&d.at("b.docx")).is_file());
    assert!(s.run("file.save", &json!({"copy": true})).is_err(), "a copy needs a path");
    assert!(s.run("file.save", &json!({"path": d.at("c.docx"), "copy": true, "password": "x"})).is_err());
}

#[test]
fn a_failed_save_takes_its_stamp_back() {
    let d = Dir::new("stamp");
    let mut s = session("one");
    let before = s.doc.core.clone();
    assert!(s.run("file.save", &json!({"path": d.at("missing/dir/a.docx")})).is_err());
    assert_eq!(s.doc.core, before);
}

#[test]
fn if_unchanged_never_overwrites_another_programs_file() {
    let d = Dir::new("unchanged");
    let path = d.at("a.docx");
    let mut s = session("one");
    s.run("file.save", &json!({"path": path})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    s.run("file.save", &json!({"ifUnchanged": true})).unwrap();
    std::fs::write(&path, b"another program's bytes").unwrap();
    s.run("text.insert", &json!({"text": "y"})).unwrap();
    let e = s.run("file.save", &json!({"ifUnchanged": true})).unwrap_err().to_string();
    assert!(e.contains("another program"), "{e}");
    assert_eq!(std::fs::read(&path).unwrap(), b"another program's bytes");
    assert!(s.dirty);
    // A save the user asks for still writes.
    s.run("file.save", &json!({})).unwrap();
    assert!(!s.dirty);
}

#[test]
fn xml_keeps_or_takes_the_word_2003_format() {
    let d = Dir::new("xml");
    let path = d.at("a.xml");
    let mut s = session("สวัสดี");
    s.run("file.save", &json!({"path": path, "format": "wordml2003"})).unwrap();
    let old = std::fs::read_to_string(&path).unwrap();
    assert!(old.contains("schemas.microsoft.com/office/word/2003/wordml"), "{}", &old[..old.len().min(400)]);
    // Opened and saved again it stays Word 2003 XML.
    let mut t = session("");
    t.run("file.open", &json!({"path": path})).unwrap();
    assert!(text(&t).contains("สวัสดี"));
    t.run("file.save", &json!({})).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("2003/wordml"));
    t.run("file.save", &json!({"path": path, "format": "flatopc"})).unwrap();
    assert!(std::fs::read_to_string(&path).unwrap().contains("schemas.microsoft.com/office/2006/xmlPackage"));
    assert!(t.run("file.save", &json!({"path": d.at("b.docx"), "format": "wordml2003"})).is_err());
}

#[test]
fn a_password_is_never_dropped_by_changing_format() {
    let d = Dir::new("password");
    let mut s = session("secret");
    s.run("file.save", &json!({"path": d.at("a.docx"), "password": "sesame"})).unwrap();
    let rtf = d.at("a.rtf");
    assert!(s.run("file.save", &json!({"path": rtf})).is_err());
    assert!(!std::path::Path::new(&rtf).exists(), "nothing in the clear");
    s.run("file.save", &json!({"path": rtf, "copy": true})).unwrap();
}

#[test]
fn close_saves_or_forces() {
    let d = Dir::new("close");
    let mut s = session("one");
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert!(s.run("file.close", &json!({"save": true})).is_err(), "no file yet");
    assert!(s.run("file.closeDocument", &json!({"force": false})).is_err(), "unsaved changes");
    assert!(s.run("file.closeDocument", &json!({"id": s.document_id() + 5, "force": true})).is_err());
    s.run("file.save", &json!({"path": d.at("a.docx")})).unwrap();
    s.run("text.insert", &json!({"text": "more"})).unwrap();
    s.run("file.close", &json!({"save": true})).unwrap();
    assert!(!s.dirty);
    s.run("text.insert", &json!({"text": "z"})).unwrap();
    let id = s.document_id();
    let r = s.run("file.closeDocument", &json!({"force": true})).unwrap();
    assert_eq!(r["closed"], json!(id));
    assert_eq!(r["documents"][0]["id"], r["active"]);
    assert_eq!((text(&s).trim(), s.path.is_none(), s.dirty), ("", true, false));
}

#[test]
fn a_new_document_is_attached_to_its_template() {
    let d = Dir::new("template");
    let path = d.at("t.dotx");
    let mut s = session("template text");
    s.run("file.save", &json!({"path": path, "password": "pw"})).unwrap();
    let mut n = session("");
    assert!(n.run("file.newFromTemplate", &json!({"path": path})).is_err(), "needs the password");
    n.run("file.newFromTemplate", &json!({"path": path, "password": "pw"})).unwrap();
    assert!(text(&n).contains("template text"));
    assert_eq!(n.doc.settings.attached_template.as_deref(), Some(path.as_str()));
    assert!(n.path.is_none() && n.password.is_none() && n.dirty);
}

#[test]
fn custom_properties_link_to_bookmarks_and_round_trip() {
    let mut s = session("x");
    s.run("file.properties", &json!({"custom": {"Client": {"value": "Acme", "linkTarget": "Spot"}}})).unwrap();
    let bytes = doc4me_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    let back = doc4me_engine::io::open_bytes("a.docx", &bytes).unwrap();
    assert_eq!(back.custom_props[0].link_target.as_deref(), Some("Spot"));
    // Text keeps the link; an object without a target takes it off.
    s.run("file.properties", &json!({"custom": {"Client": "Beta"}})).unwrap();
    assert_eq!(s.doc.custom_props[0].link_target.as_deref(), Some("Spot"));
    s.run("file.properties", &json!({"custom": {"Client": {"value": "Beta"}}})).unwrap();
    assert_eq!(s.doc.custom_props[0].link_target, None);
    for bad in
        [json!({"value": 7}), json!({"linkTarget": "x"}), json!({"value": "x", "linkTarget": 7}), json!({"value": "x", "kind": "raw"}), json!(7)]
    {
        assert!(s.run("file.properties", &json!({"custom": {"Client": bad}})).is_err());
    }
    // A case-only rename keeps the new spelling.
    s.run("file.properties", &json!({"custom": {"Client": null, "client": "Beta"}})).unwrap();
    assert_eq!(s.doc.custom_props[0].name, "client");
}

#[test]
fn rename_takes_a_name_with_or_without_its_extension() {
    let d = Dir::new("rename");
    let mut s = session("x");
    s.run("file.save", &json!({"path": d.at("a.docx")})).unwrap();
    s.run("file.rename", &json!({"name": "รายงาน.docx"})).unwrap();
    assert!(s.path.as_ref().unwrap().ends_with("รายงาน.docx"));
    s.run("file.rename", &json!({"name": "b"})).unwrap();
    assert!(s.path.as_ref().unwrap().ends_with("b.docx"));
}

#[test]
fn strict_and_font_notices_on_save() {
    let d = Dir::new("strict");
    let mut s = session("plain");
    s.run("file.save", &json!({"path": d.at("a.pdf"), "strict": true, "metricFontNotices": true})).unwrap();
    assert!(s.run("file.save", &json!({"path": d.at("a.txt"), "strict": true})).is_err());
}

#[test]
fn drop_caps_take_position_distance_and_font() {
    let mut s = session("Kilns are hot and the studio is busy all day long.");
    s.run("insert.dropCap", &json!({"position": "margin", "lines": 2, "distance": 6, "font": "Sarabun"})).unwrap();
    let check = |doc: &Document| {
        let Block::Para(p) = &*doc.body[0] else { panic!() };
        assert_eq!((p.props.drop_cap, p.props.drop_cap_margin, p.props.drop_cap_distance), (Some(2), Some(true), Some(6.0)));
        assert_eq!(p.props_of_char(0).font.as_deref(), Some("Sarabun"));
        assert_ne!(p.props_of_char(1).font.as_deref(), Some("Sarabun"));
        assert!(p.text.starts_with("Kilns"));
    };
    check(&s.doc);
    let bytes = doc4me_engine::io::save_bytes("a.docx", &s.doc).unwrap();
    check(&doc4me_engine::io::open_bytes("a.docx", &bytes).unwrap());
    // In the margin the lines beside the letter start where the others do.
    let lines = |s: &mut Session| {
        let l = s.layout();
        l.pages[0]
            .items
            .iter()
            .find_map(|it| match it {
                doc4me_layout::Placed::Lines { para, .. } => Some(para.lines.iter().map(|l| l.left).collect::<Vec<_>>()),
                _ => None,
            })
            .unwrap()
    };
    assert_eq!(lines(&mut s)[0], 0.0);
    s.run("insert.dropCap", &json!({"keep": true})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!((p.props.drop_cap, p.props.drop_cap_margin, p.props.drop_cap_distance), (Some(2), None, Some(6.0)));
    assert!(lines(&mut s)[0] > 6.0);
    s.run("insert.dropCap", &json!({"position": "none"})).unwrap();
    assert_eq!(lines(&mut s)[0], 0.0);
    assert!(s.run("insert.dropCap", &json!({"position": "sideways"})).is_err());
}

#[test]
fn dates_are_written_in_their_language() {
    use doc4me_engine::cmd::insert::{format_date_in, format_date_parts_in};
    // 1 January 1970 was a Thursday.
    assert_eq!(format_date_parts_in("dddd d MMMM yyyy", Some("th-TH"), 1970, 1, 1, (0, 0, 0), 0), "พฤหัสบดี 1 มกราคม 1970");
    assert_eq!(format_date_parts_in("ddd d MMM", Some("pt-BR"), 1970, 1, 1, (0, 0, 0), 0), "qui 1 jan");
    assert_eq!(
        format_date_parts_in("ddd d MMM", None, 1970, 1, 1, (0, 0, 0), i64::MAX),
        format_date_parts_in("ddd d MMM", Some("en"), 1970, 1, 1, (0, 0, 0), i64::MAX)
    );
    let mut s = session("");
    s.run("insert.dateTime", &json!({"format": "MMMM", "language": "th-TH", "update": true})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    let InlineObject::Field { result, .. } = &p.objects[0] else { panic!() };
    assert_eq!(*result, format_date_in("MMMM", Some("th")));
    // Updating keeps the language.
    let before = result.clone();
    s.run("references.updateFields", &json!({})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    let InlineObject::Field { result, .. } = &p.objects[0] else { panic!() };
    assert_eq!(*result, before);
    assert!(s.run("insert.dateTime", &json!({"language": "\"><x"})).is_err());
}

#[test]
fn spreadsheet_takes_values_header_and_style() {
    let mut s = session("");
    s.run(
        "insert.spreadsheet",
        &json!({"values": [["Month", "Cases"], ["Jan", 12], ["Feb", null], ["Mar", true]], "header": true, "style": "TableGrid"}),
    )
    .unwrap();
    let t = s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t) } else { None }).unwrap();
    assert_eq!((t.rows.len(), t.rows[0].cells.len()), (4, 2));
    assert!(t.rows[0].props.header && !t.rows[1].props.header);
    assert_eq!(t.rows[1].cells[1].blocks[0].as_para().unwrap().text, "12");
    assert_eq!(t.props.style.as_deref(), Some("TableGrid"));
    let wide: Vec<Value> = (0..64).map(|i| json!(i)).collect();
    let many: Vec<Value> = (0..1001).map(|_| json!(["x"])).collect();
    for bad in
        [json!(null), json!("x"), json!([]), json!(["a"]), json!([["a", "b"], ["c"]]), json!([wide]), json!(many), json!([[]]), json!([[{"a": 1}]])]
    {
        let mut s = session("keep");
        assert!(s.run("insert.spreadsheet", &json!({"values": bad})).is_err());
        assert_eq!(text(&s), "keep");
    }
}

#[test]
fn shading_goes_to_text_cells_or_paragraphs() {
    let mut s = session("red clay pot");
    s.run("select.text", &json!({"text": "clay"})).unwrap();
    s.run("para.shading", &json!({"color": "FFEE00"})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert!(p.props.shading.is_none() && p.props_of_char(4).shading.is_some() && p.props_of_char(0).shading.is_none());
    s.run("para.shading", &json!({"color": "FFEE00", "paragraph": true})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert!(p.props.shading.is_some());
}

#[test]
fn paragraph_settings_seen_on_the_page() {
    let mut s = session("مرحبا");
    s.run("para.set", &json!({"props": {"bidi": true}, "onPage": {"align": "right", "right": 36, "left": 12}})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!((p.props.align, p.props.indent_left, p.props.indent_right), (Some(doc4me_doc::Align::Left), Some(36.0), Some(12.0)));
    s.run("para.spacing", &json!({"beforeAuto": true})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!(p.props.space_before_auto, Some(true));
    s.run("para.spacing", &json!({"before": 3})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!((p.props.space_before_auto, p.props.space_before), (Some(false), Some(3.0)));
}

fn with_picture(t: &str) -> Session {
    let mut s = session(t);
    let mut png = Vec::new();
    image::DynamicImage::new_rgba8(40, 20).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let data = doc4me_engine::cmd::insert::base64_encode(&png);
    s.run("insert.picture", &json!({"data": data})).unwrap();
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    let off = p.object_offsets()[0];
    s.run("select.range", &json!({"anchor": {"block": 0, "off": off}, "focus": {"block": 0, "off": off + '\u{fffc}'.len_utf8()}})).unwrap();
    s
}

fn picture(s: &Session) -> (f32, f32, [f32; 4], String) {
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    p.objects
        .iter()
        .find_map(|o| if let InlineObject::Image { w, h, crop, media, .. } = o { Some((*w, *h, *crop, media.clone())) } else { None })
        .unwrap()
}

#[test]
fn pictures_size_from_the_original_crop_and_lose_effects() {
    let mut s = with_picture("");
    s.run("picture.size", &json!({"width": 300})).unwrap();
    s.run("picture.size", &json!({"original": true})).unwrap();
    assert_eq!((picture(&s).0, picture(&s).1), (30.0, 15.0));
    s.run("picture.size", &json!({"original": true, "scale": 200})).unwrap();
    assert_eq!((picture(&s).0, picture(&s).1), (60.0, 30.0));
    s.run("picture.crop", &json!({"left": 0.9})).unwrap();
    assert!((picture(&s).2[0] - 0.9).abs() < 1e-6);
    s.run("picture.crop", &json!({"left": 0.9, "right": 0.9})).unwrap();
    let c = picture(&s).2;
    assert!((c[0] + c[2] - 0.95).abs() < 1e-5, "{c:?}");
    let before = picture(&s).3;
    s.run("picture.effects", &json!({"effect": "invert"})).unwrap();
    assert_ne!(picture(&s).3, before);
    s.run("picture.effects", &json!({"effect": "none"})).unwrap();
    assert_eq!(picture(&s).3, before);
    assert!(s.run("picture.effects", &json!({"effect": "sparkle"})).is_err());
}

#[test]
fn inline_pictures_move_and_copy_within_the_text() {
    let mut s = with_picture("");
    s.run("select.collapse", &json!({"end": true})).ok();
    let mut s = {
        s.run("caret.documentEnd", &json!({})).ok();
        s.run("text.insert", &json!({"text": "abcdef"})).unwrap();
        s
    };
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    let (off, len) = (p.object_offsets()[0], '\u{fffc}'.len_utf8());
    let select = |s: &mut Session, off: usize| {
        s.run("select.range", &json!({"anchor": {"block": 0, "off": off}, "focus": {"block": 0, "off": off + len}})).unwrap();
    };
    select(&mut s, off);
    let end = p_len(&s);
    s.run("arrange.bounds", &json!({"to": {"block": 0, "off": end}})).unwrap();
    assert!(text_of(&s).ends_with('\u{fffc}'));
    let at = p_len(&s) - len;
    select(&mut s, at);
    s.run("arrange.copyTo", &json!({"to": {"block": 0, "off": 0}})).unwrap();
    assert!(text_of(&s).starts_with('\u{fffc}') && text_of(&s).ends_with('\u{fffc}'));
    assert!(s.run("arrange.bounds", &json!({"to": {"path": [99], "off": 0}})).is_err());
}

fn text_of(s: &Session) -> String {
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    p.text.clone()
}
fn p_len(s: &Session) -> usize {
    text_of(s).len()
}

#[test]
fn link_text_replaces_the_selection_or_warns() {
    // Within a line, a different Text to display retypes the selection, as in Word.
    let mut s = session("read this now");
    s.run("select.text", &json!({"text": "this"})).unwrap();
    let r = s.run("insert.link", &json!({"url": "https://example.com", "text": "other"})).unwrap();
    assert!(r.get("warning").is_none());
    assert_eq!(text_of(&s), "read other now");
    // Over several paragraphs it can't: they keep their text, are linked, and the caller is told.
    let mut s = session("one\ntwo");
    s.run("select.all", &json!({})).unwrap();
    let r = s.run("insert.link", &json!({"url": "https://example.com", "text": "other"})).unwrap();
    assert!(r["warning"].is_string());
    assert_eq!(s.doc.plain_text(StoryRef::Body), "one\ntwo");
}

#[test]
fn replace_reports_and_curls_quotes() {
    let mut s = session("cat cat cat");
    let r = s.run("edit.replace", &json!({"text": "cat", "with": "dog"})).unwrap();
    assert!(r.get("remaining").is_some(), "{r}");
    s.run("edit.replaceAll", &json!({"text": "cat", "with": "dog"})).unwrap();
    assert_eq!(text(&s), "dog dog dog");
    s.run("edit.replaceAll", &json!({"text": "(?<a>d)(og)", "with": "${a}-$2", "regex": true})).unwrap();
    assert_eq!(text(&s), "d-og d-og d-og");
}

#[test]
fn text_insert_splits_paragraphs() {
    let mut s = session("");
    s.run("text.insert", &json!({"text": "a\nb\nc", "paragraphs": true})).unwrap();
    assert_eq!(s.doc.paragraph_count(), 3);
}

#[test]
fn a_refused_command_is_not_repeated() {
    let mut s = session("x");
    s.run("text.insert", &json!({"text": "ab"})).unwrap();
    let _ = s.run("table.shading", &json!({"color": "FF0000"}));
    s.run("edit.repeat", &json!({})).unwrap();
    assert!(text(&s).contains("abab"), "{}", text(&s));
}

fn type_keys(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        match c {
            '\n' => s.run("text.newParagraph", &json!({})).unwrap(),
            '\t' => s.run("text.tab", &json!({})).unwrap(),
            '\u{8}' => s.run("text.backspace", &json!({})).unwrap(),
            c => s.run("text.insert", &json!({"text": c.to_string()})).unwrap(),
        };
    }
}

fn options(on: Value) -> Session {
    let mut s = session("");
    s.run("tools.autocorrect", &on).unwrap();
    s
}

#[test]
fn two_initial_capitals_and_caps_lock_are_corrected() {
    let mut s = options(json!({}));
    type_keys(&mut s, "TWo hELLO CDs iOS iPhone NATO ภาษาไทย x ");
    assert_eq!(text(&s), "Two Hello CDs iOS iPhone NATO ภาษาไทย x ");
    let mut s = options(json!({"twoInitialCaps": false, "capsLock": false}));
    type_keys(&mut s, "TWo hELLO ");
    assert_eq!(text(&s), "TWo hELLO ");
    let mut s = options(json!({"addInitialCapsException": "TWo"}));
    type_keys(&mut s, "TWo ");
    assert_eq!(text(&s), "TWo ");
    s.run("tools.autocorrect", &json!({"deleteInitialCapsException": "TWo"})).unwrap();
    assert!(s.run("tools.autocorrect", &json!({"deleteInitialCapsException": "TWo"})).is_err());
    assert!(s.run("tools.autocorrect", &json!({"addInitialCapsException": "two words"})).is_err());
}

#[test]
fn undoing_an_automatic_capital_adds_an_exception() {
    let mut s = options(json!({}));
    type_keys(&mut s, "TWo ");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), "TWo ");
    assert_eq!(s.prefs.autocorrect.initial_caps_exceptions, ["TWo"]);
    type_keys(&mut s, "TWo ");
    assert_eq!(text(&s), "TWo TWo ");
    let mut s = options(json!({}));
    type_keys(&mut s, "Go tel. now ");
    assert!(text(&s).ends_with("Now "));
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.prefs.autocorrect.exceptions.contains(&"tel.".to_string()));
    let mut s = options(json!({"autoAddInitialCaps": false}));
    type_keys(&mut s, "TWo ");
    s.run("edit.undo", &json!({})).unwrap();
    assert!(s.prefs.autocorrect.initial_caps_exceptions.is_empty());
}

#[test]
fn retyping_a_word_after_backspacing_its_capital_adds_an_exception() {
    let mut s = options(json!({}));
    type_keys(&mut s, "Go tel. now ");
    type_keys(&mut s, "\u{8}\u{8}\u{8}\u{8}now ");
    assert!(text(&s).ends_with("tel. now "), "{}", text(&s));
    assert!(s.prefs.autocorrect.exceptions.contains(&"tel.".to_string()));
}

#[test]
fn emphasis_marks_become_formatting() {
    let mut s = options(json!({"boldItalic": true}));
    type_keys(&mut s, "a *teh* _ภาษา ไทย_ 2*3* ");
    assert_eq!(text(&s), "A the ภาษา ไทย 2*3* ");
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!((p.props_of_char(2).bold, p.props_of_char(6).italic, p.props_of_char(6).italic_cs), (Some(true), Some(true), Some(true)));
    assert_eq!(p.props_of_char(1).bold, None);
    let mut s = options(json!({}));
    type_keys(&mut s, "a *b* ");
    assert!(text(&s).contains("*b*"), "off by default");
}

#[test]
fn double_space_tab_indents_and_heading_lines() {
    let mut s = options(json!({"doubleSpacePeriod": true}));
    type_keys(&mut s, "Word  next.  ภาษา  ");
    assert_eq!(text(&s), "Word. Next.  ภาษา. ");
    let mut s = session("some text");
    s.run("tools.autocorrect", &json!({"tabIndent": true})).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 0}})).unwrap();
    type_keys(&mut s, "\t");
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert_eq!((p.text.as_str(), p.props.indent_first), ("some text", Some(36.0)));
    type_keys(&mut s, "\t");
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert!(p.props.indent_left.is_some_and(|x| x > 0.0));
    type_keys(&mut s, "\u{8}\u{8}");
    let Block::Para(p) = &*s.doc.body[0] else { panic!() };
    assert!(p.props.indent_left.is_none_or(|x| x == 0.0) && p.props.indent_first == Some(0.0));
    for track in [false, true] {
        let mut s = options(json!({"headingStyles": true}));
        if track {
            s.run("review.trackChanges", &json!({"value": true})).unwrap();
        }
        type_keys(&mut s, "Kiln Notes\n\nBody text ends.\n\n");
        let styles: Vec<_> = s.doc.body.iter().filter_map(|b| b.as_para().and_then(|p| p.props.style.clone())).collect();
        assert_eq!(styles, ["Heading1"], "track {track}");
    }
}

#[test]
fn moved_text_and_comment_display_options() {
    let mut s = session("one two three four five six");
    let r = s.run("review.trackingOptions", &json!({"moveFromMark": "bold", "moveToMark": "none", "moveFromColor": "FF0000", "moveToColor": "byAuthor", "commentDisplay": "selected", "deleteMark": "doubleUnderline"})).unwrap();
    assert_eq!((r["moveFromMark"].as_str(), r["moveToMark"].as_str(), r["moveFromColor"].as_str()), (Some("bold"), Some("none"), Some("FF0000")));
    assert_eq!(
        (r["moveToColor"].as_str(), r["commentDisplay"].as_str(), r["trackMoves"].as_bool()),
        (Some("byAuthor"), Some("selected"), Some(true))
    );
    assert!(s.run("review.trackingOptions", &json!({"moveToMark": "sparkle"})).is_err());
    // Track moves belongs to the document: off, a cut and paste is a deletion and an insertion.
    let moved = |track_moves: bool| {
        let mut s = session("One two three. Four five six. Seven eight.");
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("review.trackingOptions", &json!({"trackMoves": track_moves})).unwrap();
        s.run("select.text", &json!({"text": "Four five six. "})).unwrap();
        s.run("edit.cut", &json!({})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("edit.paste", &json!({})).unwrap();
        let doc = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(doc.settings.track_moves, track_moves, "saved with the document");
        s.doc.revisions.iter().any(|r| r.move_name.is_some())
    };
    assert!(moved(true));
    assert!(!moved(false));
}

#[test]
fn hidden_moved_from_text_leaves_plain_deletions_shown() {
    use doc4me_layout::HideDeleted;
    let mut s = session("x");
    s.run("review.trackingOptions", &json!({"moveFromMark": "hidden"})).unwrap();
    assert_eq!(s.prefs.markup.hidden_deletions(), HideDeleted { plain: false, moved_from: true });
}

#[test]
fn shape_gradients_dashes_and_caps_survive_docx() {
    use doc4me_doc::InlineObject;
    use doc4me_doc::fill::GradientKind;
    let mut s = session("");
    s.run("insert.shape", &json!({"kind": "rectangle"})).unwrap();
    let g = json!({"gradient": {"stops": [{"pos": 0, "color": "FF0000"}, {"pos": 100, "color": "0000FF", "transparency": 50}], "angle": 45}});
    s.run("shape.fill", &g).unwrap();
    s.run("shape.outline", &json!({"dash": "lgDashDot", "cap": "rnd"})).unwrap();
    assert!(s.run("shape.outline", &json!({"dash": "wiggly"})).is_err());
    assert!(s.run("shape.outline", &json!({"cap": "pointy"})).is_err());
    assert!(s.run("shape.fill", &json!({"gradient": {"stops": [{"pos": 0, "color": "FF0000"}]}})).is_err(), "one stop is no gradient");
    let extra = |doc: &Document| {
        doc.para_paths(StoryRef::Body)
            .iter()
            .filter_map(|p| doc.para(StoryRef::Body, p))
            .flat_map(|p| p.objects.iter())
            .find_map(|o| if let InlineObject::Shape { extra, .. } = o { Some(extra.clone()) } else { None })
            .unwrap()
    };
    let doc = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    let e = extra(&doc);
    assert_eq!(e, extra(&s.doc));
    let grad = e.gradient.unwrap();
    assert_eq!(grad.kind, GradientKind::Linear { angle: 45.0, scaled: false });
    assert_eq!(grad.stops[1].transparency, 50.0);
    // A plain colour replaces the gradient.
    s.run("shape.fill", &json!({"color": "00FF00"})).unwrap();
    assert!(extra(&s.doc).gradient.is_none());
    // It draws and prints.
    s.run("shape.fill", &g).unwrap();
    assert!(!s.layout().pages.is_empty());
}

const SOURCES: &str = r#"<?xml version="1.0"?><b:Sources xmlns:b="http://schemas.openxmlformats.org/officeDocument/2006/bibliography" StyleName="APA">
<b:Source><b:Tag>Riv21</b:Tag><b:SourceType>Book</b:SourceType><b:Author><b:Author><b:NameList><b:Person><b:Last>Rivera</b:Last><b:First>Alex</b:First></b:Person></b:NameList></b:Author></b:Author><b:Title>Shared Spaces</b:Title><b:Year>2021</b:Year></b:Source>
<b:Source><b:SourceType>Book</b:SourceType></b:Source>
<b:Source><b:SourceType>Book</b:SourceType><b:Author><b:Author><b:NameList><b:Person><b:Last>Okafor</b:Last></b:Person></b:NameList></b:Author></b:Author><b:Title>Kilns</b:Title><b:Year>2019</b:Year></b:Source></b:Sources>"#;

#[test]
fn sources_are_imported_from_a_word_bibliography_file() {
    let dir = Dir::new("sources");
    let path = dir.0.join("Sources.xml");
    std::fs::write(&path, SOURCES).unwrap();
    let mut s = session("");
    let import = json!({"import": path.to_string_lossy()});
    s.run("references.sources", &import).unwrap();
    assert_eq!(
        s.doc.sources.iter().map(|x| x.tag.as_str()).collect::<Vec<_>>(),
        ["Riv21", "Oka19"],
        "an empty source is dropped, an untagged one tagged"
    );
    s.doc.sources[0].title = "Revised".into();
    s.run("references.sources", &import).unwrap();
    assert_eq!((s.doc.sources.len(), s.doc.sources[0].title.as_str()), (2, "Revised"), "an import never overwrites a source");
    let bad = dir.0.join("bad.xml");
    std::fs::write(&bad, "<html/>").unwrap();
    assert!(s.run("references.sources", &json!({"import": bad.to_string_lossy()})).is_err());
    // Editing a source that isn't the last one cites that one.
    let r = s.run("references.citation", &json!({"source": {"tag": "Riv21", "author": "Rivera, Alex", "title": "Again", "year": "2022"}})).unwrap();
    assert_eq!(r["tag"], "Riv21");
}

#[test]
fn the_inspector_finds_hidden_text_everywhere() {
    let mut s = session("shown secret\nnext");
    s.run("select.text", &json!({"text": "secret"})).unwrap();
    s.run("format.hidden", &json!({})).unwrap();
    s.run("insert.header", &json!({"text": "head covert"})).ok();
    let r = s.run("file.inspect", &json!({})).unwrap();
    assert_eq!(r["found"]["hiddenText"], true);
    assert_eq!(r["found"]["hidden"][0]["text"], "secret");
    // Hidden by its style, not directly.
    let mut styled = session("quiet\nloud");
    if let Some(st) = std::sync::Arc::make_mut(&mut styled.doc.styles).get_mut("Heading1") {
        st.chr.hidden = Some(true);
    }
    let paths = styled.doc.para_paths(StoryRef::Body);
    styled.doc.para_mut(StoryRef::Body, &paths[0]).unwrap().props.style = Some("Heading1".into());
    let r = styled.run("file.inspect", &json!({"remove": ["hidden"]})).unwrap();
    assert_eq!(r["residual"], json!([]));
    assert_eq!(text(&styled), "loud");
    // With changes tracked it would leave no trace.
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    assert!(s.run("file.inspect", &json!({"remove": ["hidden"]})).is_err());
    assert!(text(&s).contains("secret"));
}

#[test]
fn page_setup_is_checked() {
    let mut s = session("x");
    let section = s.run("layout.pageSetup", &json!({})).unwrap();
    let with = |k: &str, v: Value| {
        let mut x = section.clone();
        x[k] = v;
        json!({"section": x})
    };
    let sect = |s: &Session| s.doc.last_section.clone();
    assert!(s.run("layout.pageSetup", &with("marginLeft", json!(5000.0))).is_err(), "no room for text");
    s.run("layout.pageSetup", &with("pageW", json!(1e9))).unwrap();
    assert_eq!(sect(&s).page_w, 1584.0);
    s.run("layout.pageSetup", &with("marginTop", json!(-72.0))).unwrap();
    assert_eq!(sect(&s).margin_top, -72.0, "an exact margin stays");
    // A page the margins leave no room on is refused, and nothing changes.
    let before = sect(&s);
    assert!(s.run("layout.size", &json!({"width": 1.0, "height": 9000.0})).is_err());
    assert_eq!(sect(&s), before);
    s.run("layout.size", &json!({"width": 400.0, "height": 9000.0})).unwrap();
    assert_eq!((sect(&s).page_w, sect(&s).page_h), (400.0, 1584.0));
    assert!(s.run("layout.size", &json!({"width": -4.0, "height": 90.0})).is_err());
}

#[test]
fn list_ids_and_revision_spans_are_exact() {
    let mut s = session("one two");
    assert!(s.run("list.get", &json!({"num": -1})).is_err());
    assert!(s.run("list.get", &json!({"num": 4294967296u64})).is_err());
    s.run("para.numbering", &json!({"kind": "lowerLetterDot"})).unwrap();
    assert_eq!(s.run("list.get", &json!({})).unwrap()["levels"][0]["text"], "%1.");
    assert!(s.run("document.paragraph", &json!({"path": [0]})).unwrap().get("revisionSpans").is_none());
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("select.text", &json!({"text": "one"})).unwrap();
    s.run("text.delete", &json!({})).unwrap();
    let r = s.run("document.paragraph", &json!({"path": [0]})).unwrap();
    assert_eq!((r["revisionSpans"][0]["start"].as_u64(), r["revisionSpans"][0]["end"].as_u64()), (Some(0), Some(3)));
    assert!(r["revisionSpans"][0]["del"].is_u64());
}

#[test]
fn design_set_as_default_scopes() {
    let mut s = session("x");
    s.run("design.theme", &json!({"name": "Ocean"})).ok();
    s.doc.settings.major_font = "Sarabun".into();
    s.run("design.setDefault", &json!({"scope": "document"})).unwrap();
    assert!(s.prefs.default_theme.is_none());
    s.run("design.setDefault", &json!({"scope": "new"})).unwrap();
    assert_eq!(s.prefs.default_theme.as_ref().unwrap().major_font, "Sarabun");
    assert!(s.prefs.default_styles.is_some());
    s.run("defaults.reset", &json!({})).unwrap();
    assert!(s.prefs.default_theme.is_none());
    assert!(s.run("design.setDefault", &json!({"scope": "galaxy"})).is_err());
}

#[test]
fn fields_outside_the_body_update_on_request() {
    let mut s = session("body");
    s.run("references.footnote", &json!({"text": "note"})).unwrap();
    let part = *s.doc.parts.keys().next().unwrap();
    let paths = s.doc.para_paths(StoryRef::Part(part));
    let at = doc4me_doc::Pos { story: StoryRef::Part(part), path: paths[0].clone(), off: 0 };
    s.doc.core.title = "The Title".into();
    let field = doc4me_doc::InlineObject::Field { instr: "TITLE".into(), result: "old".into(), locked: false, dirty: false, code: false, form: None };
    s.doc.insert_object(&at, field, &Default::default()).unwrap();
    s.run("select.range", &json!({"anchor": {"block": 0, "off": 0}, "focus": {"block": 0, "off": 4}})).unwrap();
    let shown = |s: &Session| {
        let p = s.doc.para(StoryRef::Part(part), &paths[0]).unwrap();
        p.objects.iter().find_map(|o| if let doc4me_doc::InlineObject::Field { result, .. } = o { Some(result.clone()) } else { None }).unwrap()
    };
    s.run("references.updateFields", &json!({})).unwrap();
    assert_eq!(shown(&s), "old");
    s.run("references.updateFields", &json!({"all": true})).unwrap();
    assert_eq!(shown(&s), "The Title");
}

/// A 3×3 table in a document of its own, and its left, top, right and first row's bottom on the page.
fn table_session(rtl: bool) -> (Session, [f32; 4]) {
    let mut s = session("");
    s.run("insert.table", &json!({"rows": 3, "cols": 3})).unwrap();
    if rtl {
        s.run("table.properties", &json!({"rtl": true})).unwrap();
    }
    let l = s.layout();
    let page = &l.pages[0];
    let (mid, y) = (page.w / 2.0, s.doc.last_section.margin_top + 4.0);
    let g = doc4me_engine::cmd::table_resize::table_under(&l, &s.doc, 0, mid, y, 3.0).expect("the table is on the page");
    let edges = [g.left(), g.top(), g.right(), g.top() + 10.0];
    (s, edges)
}

#[test]
fn table_handles_follow_the_reading_direction() {
    for rtl in [false, true] {
        let (mut s, [left, top, right, bottom]) = table_session(rtl);
        let mid = (top + bottom) / 2.0;
        // The leading margin is the row area: left of a left-to-right table, right of the other.
        let x = if rtl { right + 20.0 } else { left - 20.0 };
        s.run("table.selectAt", &json!({"page": 0, "x": x, "y": mid})).unwrap();
        assert!(s.selected_table_cells().is_some(), "a row is selected (rtl {rtl})");
    }
}

#[test]
fn table_properties_reach_every_selected_row_and_wrap() {
    let (mut s, _) = table_session(false);
    s.run("table.selectTable", &json!({})).unwrap();
    s.run("table.properties", &json!({"rowHeight": 40})).unwrap();
    let table = |s: &Session| s.doc.body.iter().find_map(|b| if let Block::Table(t) = &**b { Some(t.clone()) } else { None }).unwrap();
    assert!(table(&s).rows.iter().all(|r| r.props.height == Some(40.0)));
    s.run("table.properties", &json!({"wrapping": "around"})).unwrap();
    assert!(table(&s).props.float.is_some());
    s.run("table.properties", &json!({"wrapping": "none"})).unwrap();
    assert!(table(&s).props.float.is_none());
    assert!(s.run("table.properties", &json!({"wrapping": "sideways"})).is_err());
}

#[test]
fn table_sort_refuses_a_column_that_is_not_a_number() {
    let (mut s, _) = table_session(false);
    assert!(s.run("table.sort", &json!({"column": "second"})).is_err());
    s.run("table.sort", &json!({"column": 0})).unwrap();
}

#[test]
fn pasting_after_a_sentence_adds_its_space() {
    let paste = |before: &str, clip: &str| {
        let mut s = session(before);
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("edit.paste", &json!({"text": clip})).unwrap();
        text(&s)
    };
    assert_eq!(paste("Done.", "Next"), "Done. Next");
    assert_eq!(paste("Done!", "Next"), "Done! Next");
    assert_eq!(paste("(Done.)", "Next"), "(Done.)Next");
    assert_eq!(paste("3.", "14"), "3.14");
    assert_eq!(paste("...", "Next"), "...Next");
    assert_eq!(paste("a,", "b"), "a,b");
    // Thai has no spaces between words, so none is made up.
    assert_eq!(paste("จบแล้ว.", "ต่อไป"), "จบแล้ว.ต่อไป");
    let mut s = session("www.example.com");
    s.run("select.text", &json!({"text": "com"})).unwrap();
    s.run("edit.pasteText", &json!({"text": "org"})).unwrap();
    assert_eq!(text(&s), "www.example.org");
    // Typing never does it, and the option turns it off. One undo takes the paste back whole.
    let mut s = session("Done.");
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "x"})).unwrap();
    assert_eq!(text(&s), "Done.x");
    s.run("edit.undo", &json!({})).unwrap();
    s.run("edit.paste", &json!({"text": "Next"})).unwrap();
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(text(&s), "Done.");
    s.run("file.options", &json!({"pasteAdjustsSpacing": false})).unwrap();
    s.run("edit.paste", &json!({"text": "Next"})).unwrap();
    assert_eq!(text(&s), "Done.Next");
}

#[test]
fn options_keep_the_dictionary_in_a_file() {
    let d = Dir::new("dict");
    let file = d.at("CUSTOM.DIC");
    std::fs::write(&file, "zqparityone\r\n").unwrap();
    let mut s = session("x");
    let r = s.run("file.options", &json!({"customDictionary": file, "defaultFileLocation": d.0.to_string_lossy()})).unwrap();
    assert!(r["dictionary"].as_array().unwrap().contains(&json!("zqparityone")));
    assert_eq!(r["defaultFileLocation"], d.0.to_string_lossy().as_ref());
    s.run("file.options", &json!({"addWords": ["zqparitytwo"]})).unwrap();
    s.run("review.addToDictionary", &json!({"word": "zqparitythree"})).unwrap();
    s.run("file.options", &json!({"removeWords": ["zqparityone"]})).unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "zqparitytwo\nzqparitythree\n");
    assert!(s.run("file.options", &json!({"customDictionary": "relative.dic"})).is_err());
    let r = s.run("file.options", &json!({"customDictionary": "auto", "defaultFileLocation": "auto"})).unwrap();
    assert!(r["customDictionary"].is_null() && r["defaultFileLocation"].is_null());
}

#[test]
fn recipients_are_read_in_their_encoding() {
    let d = Dir::new("enc");
    let file = d.at("list.csv");
    // "ชื่อ,เมือง\nสมชาย,ตาก" in TIS-620.
    let tis: Vec<u8> = "ชื่อ,เมือง\nสมชาย,ตาก\n".chars().map(|c| if c.is_ascii() { c as u8 } else { (c as u32 - 0x0E00 + 0xA0) as u8 }).collect();
    std::fs::write(&file, tis).unwrap();
    let mut s = session("x");
    for v in [json!({"path": file}), json!({"path": file, "encoding": "windows-874"})] {
        let r = s.run("mailings.recipients", &v).unwrap();
        assert_eq!(r["fields"], json!(["ชื่อ", "เมือง"]), "{r}");
    }
    assert!(s.run("mailings.recipients", &json!({"path": file, "encoding": "klingon"})).is_err());
}

#[test]
fn opendocument_files_keep_their_password() {
    use doc4me_engine::io;
    let doc = io::open_bytes("plain.txt", "Private notes. ข้อความลับ".as_bytes()).unwrap();
    let texts = |d: &doc4me_doc::Document| d.body.iter().filter_map(|b| b.as_para()).map(|p| p.text.clone()).collect::<Vec<_>>();
    for name in ["secret.odt", "letter.ott"] {
        let sealed = io::save_bytes_with(name, &doc, Some("hunter2"), &Default::default()).unwrap();
        assert!(io::can_encrypt(name) && doc4me_formats::odt::is_encrypted(&sealed));
        assert!(io::needs_password(&io::open_bytes_with(name, &sealed, None).unwrap_err()));
        assert!(io::wrong_password(&io::open_bytes_with(name, &sealed, Some("nope")).unwrap_err()));
        let (back, encrypted) = io::open_bytes_with(name, &sealed, Some("hunter2")).unwrap();
        assert!(encrypted);
        assert_eq!(texts(&back), texts(&doc));
    }
    assert!(!io::can_encrypt("x.fodt") && !io::can_encrypt("x.rtf"));
    for ext in ["ott", "fodt"] {
        assert!(io::OPEN_EXTS.contains(&ext) && io::SAVE_EXTS.contains(&ext));
        let bytes = io::save_bytes(&format!("a.{ext}"), &doc).unwrap();
        assert_eq!(texts(&io::open_bytes(&format!("a.{ext}"), &bytes).unwrap()), texts(&doc));
    }
}

#[test]
fn your_languages_say_how_each_is_proofed() {
    let mut s = session("Hello");
    s.run("select.all", &json!({})).unwrap();
    s.run("review.language", &json!({"lang": "nl-NL"})).unwrap();
    let rows = s.run("proof.packs", &json!({})).unwrap()["languages"].clone();
    let row = |tag: &str| rows.as_array().unwrap().iter().find(|r| r["tags"].as_array().unwrap().contains(&json!(tag))).cloned().unwrap();
    assert_eq!((&row("en-US")["proofing"], &row("en-US")["default"]), (&json!("built_in"), &json!(true)));
    let dutch = row("nl-NL");
    assert_eq!((&dutch["pack"], &dutch["installed"], &dutch["proofing"]), (&json!("nl"), &json!(false), &json!("install")));
    assert!(dutch["size"].as_u64().unwrap() > 0);
}

#[test]
fn document_building_blocks_are_a_word_glossary() {
    let mut s = session("ลงชื่อ ผู้จัดการ");
    s.run("select.all", &json!({})).unwrap();
    s.run("insert.quickParts", &json!({"save": "ลายเซ็น", "in": "document"})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    s.run("insert.autoText", &json!({"save": "Signature", "in": "document"})).unwrap();
    let mut t = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
    assert_eq!(t.run("insert.quickParts", &json!({})).unwrap()["document"], json!(["ลายเซ็น"]));
    assert_eq!(t.run("insert.autoText", &json!({})).unwrap()["document"], json!(["Signature"]));
    t.run("caret.docEnd", &json!({})).unwrap();
    t.run("insert.quickParts", &json!({"insert": "ลายเซ็น"})).unwrap();
    assert_eq!(text(&t).matches("ผู้จัดการ").count(), 2);
    t.run("insert.quickParts", &json!({"delete": "ลายเซ็น"})).unwrap();
    assert_eq!(t.run("insert.quickParts", &json!({})).unwrap()["document"], json!([]));
    t.run("edit.undo", &json!({})).unwrap();
    assert_eq!(t.run("insert.quickParts", &json!({})).unwrap()["document"], json!(["ลายเซ็น"]));
}

fn compared(before: &Document, after: &Document) -> Session {
    let path = std::env::temp_dir().join(format!("doc4me-compare-{}-{:?}.docx", std::process::id(), std::thread::current().id()));
    std::fs::write(&path, doc4me_docx::write(after).unwrap()).unwrap();
    let mut s = Session::new(before.clone());
    let r = s.run("review.compare", &json!({"path": path.to_string_lossy()}));
    std::fs::remove_file(&path).unwrap();
    r.unwrap();
    s
}

/// Text with a field after `before`.
fn with_field(before: &str, instr: &str, result: &str, after: &str) -> Document {
    let mut s = session(before);
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("insert.field", &json!({"instr": instr, "result": result})).unwrap();
    s.run("text.insert", &json!({"text": after})).unwrap();
    s.doc
}

/// Each field: code, result, deleted, inserted.
fn fields(s: &Session) -> Vec<(String, String, bool, bool)> {
    let mut out = Vec::new();
    for b in &s.doc.body {
        let Block::Para(p) = &**b else { continue };
        for (at, o) in p.objects_with_offsets() {
            if let doc4me_doc::InlineObject::Field { instr, result, .. } = o {
                let c = p.props_of_char(at);
                out.push((instr.trim().to_string(), result.clone(), c.del.is_some(), c.ins.is_some()));
            }
        }
    }
    out
}

#[test]
fn compare_keeps_fields_live() {
    let f = |i: &str, r: &str, d, n| (i.to_string(), r.to_string(), d, n);
    // A result that changed: the old field deleted, the new one inserted.
    let (old, new) = (with_field("See ", "REF h1", "ชื่อเดิม", " for details."), with_field("See ", "REF h1", "ชื่อใหม่", " for details."));
    let s = compared(&old, &new);
    assert_eq!(fields(&s), [f("REF h1", "ชื่อเดิม", true, false), f("REF h1", "ชื่อใหม่", false, true)]);
    for (then, left) in [("review.acceptAll", "ชื่อใหม่"), ("review.rejectAll", "ชื่อเดิม")] {
        let mut s = Session::new(doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap());
        s.run(then, &json!({})).unwrap();
        assert_eq!(fields(&s), [f("REF h1", left, false, false)]);
        assert_eq!(text(&s), format!("See {left} for details."));
    }
    // A code that changed under the same result is no revision, with or without an edit beside it.
    for after in [" today.", " tomorrow."] {
        let s = compared(&with_field("Status: ", "IF 1 = 1 a b", "Done", " today."), &with_field("Status: ", "IF 2 = 2 a b", "Done", after));
        assert_eq!(fields(&s), [f("IF 2 = 2 a b", "Done", false, false)]);
    }
    // Plain text that shows the same result keeps the field, also with letters added to it.
    for level in ["word", "character"] {
        for revised in ["See Title for me.", "See Titles for me."] {
            for (then, left) in [("review.acceptAll", revised), ("review.rejectAll", "See Title for.")] {
                let mut s = Session::new(with_field("See ", "REF h1", "Title", " for."));
                s.run("review.compare", &json!({"text": revised, "level": level})).unwrap();
                assert_eq!(fields(&s), [f("REF h1", "Title", false, false)], "{level} {revised}");
                s.run(then, &json!({})).unwrap();
                assert_eq!(text(&s), left, "{level} {then}");
            }
        }
    }
}

#[test]
fn compare_keeps_a_picture_beside_an_edit() {
    let s = with_picture("before after");
    let mut after = s.doc.clone();
    let Block::Para(p) = Arc::make_mut(&mut after.body[0]) else { panic!() };
    let end = p.len();
    p.insert_text(end, " more", &Default::default()).unwrap();
    let mut s = compared(&s.doc, &after);
    s.run("review.acceptAll", &json!({})).unwrap();
    picture(&s);
    assert!(text(&s).ends_with("more"));
}

/// Going into a header that exists changes nothing in the document, so there is nothing to save;
/// Link to Previous works on the section it is given.
#[test]
fn entering_a_header_changes_nothing_and_links_are_per_section() {
    let mut s = Session::new(Document::from_text("One"));
    s.run("insert.header", &json!({"text": "Head"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("text.insert", &json!({"text": "Two"})).unwrap();
    s.dirty = false;
    let undo = s.undo_depth();
    s.run("insert.editHeader", &json!({})).unwrap();
    assert!(!s.dirty, "entering the header left the document unsaved");
    assert_eq!(s.undo_depth(), undo);
    // The new section shows the first one's header until it is unlinked, then a copy of its own.
    let shown = |s: &mut Session| {
        let layout = s.layout();
        layout.pages.iter().map(|p| p.header_story).collect::<Vec<_>>()
    };
    let before = shown(&mut s);
    assert!(before.len() == 2 && before[0].is_some() && before[0] == before[1], "{before:?}");
    s.run("layout.linkToPrevious", &json!({"section": 1, "value": false, "footer": false})).unwrap();
    let unlinked = shown(&mut s);
    assert_eq!(unlinked[0], before[0]);
    assert!(unlinked[1].is_some() && unlinked[1] != before[0], "{unlinked:?}");
    s.run("layout.linkToPrevious", &json!({"section": 1, "value": true, "footer": false})).unwrap();
    assert_eq!(shown(&mut s), before);
}

/// Drop Cap is off where Word greys it out (an empty paragraph, one starting with a space, a table
/// cell), Enter after the letter starts a plain paragraph, and None works while there is one to
/// take away. Ported from WordCraft (MIT OR Apache-2.0).
#[test]
fn drop_caps_are_off_where_they_cant_go() {
    let mut s = session("");
    assert!(s.why_disabled("insert.dropCap").is_some(), "an empty paragraph");
    assert!(s.run("insert.dropCap", &json!({})).is_err());
    s.run("text.insert", &json!({"text": " leading space"})).unwrap();
    assert!(s.run("insert.dropCap", &json!({})).is_err(), "it starts with a space");
    let mut s = session("");
    s.run("insert.table", &json!({"rows": 1, "cols": 1})).unwrap();
    s.run("text.insert", &json!({"text": "Cell"})).unwrap();
    assert!(s.sel.focus.path.cell().is_some());
    assert!(s.run("insert.dropCap", &json!({})).is_err(), "in a table cell");

    let mut s = session("กาลครั้งหนึ่งนานมาแล้ว");
    s.run("insert.dropCap", &json!({"position": "margin", "lines": 4})).unwrap();
    let state = doc4me_engine::cmd::insert::drop_cap_state(&s);
    assert_eq!((state.position, state.lines), ("margin", 4));
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "ต่อ"})).unwrap();
    let cap = |s: &Session, i: usize| s.doc.body.get(i).and_then(|b| b.as_para()).and_then(|p| p.props.drop_cap);
    assert_eq!((cap(&s, 0), cap(&s, 1)), (Some(4), None), "Enter starts a plain paragraph");
    // An empty paragraph in the selection refuses a drop cap for all; None still takes one away.
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.newParagraph", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "จบ"})).unwrap();
    s.run("select.all", &json!({})).unwrap();
    assert!(s.run("insert.dropCap", &json!({"position": "dropped"})).is_err());
    assert_eq!(s.why_disabled("insert.dropCap"), None, "one to take away");
    s.run("insert.dropCap", &json!({"position": "none"})).unwrap();
    assert!(s.why_disabled("insert.dropCap").is_some());
}
