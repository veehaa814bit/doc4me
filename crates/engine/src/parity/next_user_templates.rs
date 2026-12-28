//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/user_templates.rs`.
#[allow(unused_imports)] // PRE
use super::*;
#[allow(unused_imports)]
use crate::{CmdError, Selection};
#[allow(unused_imports)]
use doc4me_doc::para::InlineObject;
#[allow(unused_imports)]
use doc4me_doc::props::Align;
#[allow(unused_imports)]
use doc4me_doc::{Block, CharProps, Document, Paragraph, Path, para_block};
#[test]
fn new_from_template_refreshes_creation_and_summary_fields_in_every_story() {
    use doc4me_doc::{Block, CharProps, Document, InlineObject, Paragraph, PartKind, StoryRef};

    let d = scratch("cached-fields");
    let path = d.join("Report.dotx");
    let mut doc = Document::new();
    doc.core.created = "2019-05-05T12:00:00Z".into();
    doc.core.creator = "Ada".into();
    doc.core.subject = "Lab report".into();
    let add = |p: &mut Paragraph, instr: &str, result: &str, locked: bool| {
        let field = InlineObject::Field { instr: instr.into(), result: result.into(), locked, dirty: true, code: false, form: None };
        p.insert_object(p.len(), field, &CharProps::default()).unwrap();
    };
    let body = doc.para_paths(StoryRef::Body).remove(0);
    let p = doc.para_mut(StoryRef::Body, &body).unwrap();
    add(p, r#"CREATEDATE \@ "yyyy""#, "2019", false);
    add(p, "AUTHOR", "", false);
    add(p, r"DOCPROPERTY Author \* Upper", "Stale", false);
    add(p, r#"SUBJECT "Draft""#, "Kept", false);
    let mut header = Paragraph::new();
    add(&mut header, r"SUBJECT \* Upper", "", false);
    add(&mut header, "AUTHOR", "Signed", true);
    add(&mut header, "SAVEDATE", "Last save", false);
    add(&mut header, "TITLE", "Untitled", false);
    let id = doc.add_part(PartKind::Header, vec![std::sync::Arc::new(Block::Para(header))]);
    doc.last_section.headers.default = Some(id);
    crate::io::save_path(&path, &doc).unwrap();

    let mut s = Session::new(Document::new());
    let params = json!({"path": path.to_string_lossy()});
    s.run("file.newFromTemplate", &params).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), format!("{}AdaADAKept", crate::cmd::insert::format_date("yyyy")));
    let paragraph = s.doc.para(StoryRef::Body, &body).unwrap();
    assert!(paragraph.objects.iter().take(3).all(|o| matches!(o, InlineObject::Field { dirty: false, .. })));
    assert_eq!(s.doc.core.subject, doc.core.subject);
    assert_eq!(s.doc.plain_text(StoryRef::Part(s.doc.last_section.headers.default.unwrap())), "LAB REPORTSignedLast saveUntitled");

    s.run("file.open", &params).unwrap();
    assert_eq!(s.doc.plain_text(StoryRef::Body), "2019StaleKept");
    let _ = std::fs::remove_dir_all(&d);
}

fn scratch(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("wc-personal-templates-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
