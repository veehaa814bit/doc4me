//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/tests/typing.rs`.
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
/// #11824: a new hyperlink and an equation replacing selected text both add
/// content. Rejecting that insertion must restore the original paragraph.
#[test]
fn new_links_and_equations_are_tracked_through_docx() {
    for protected in [false, true] {
        for (command, args) in
            [("insert.link", json!({"url": "https://example.org/", "text": "Source"})), ("insert.equation", json!({"linear": "x+y", "edit": false}))]
        {
            let mut s = typed("See this here.");
            let original = s.doc.plain_text(StoryRef::Body);
            if protected {
                run(&mut s, "review.restrict", json!({"mode": "trackedChanges"}));
            } else {
                run(&mut s, "review.trackChanges", json!({"value": true}));
            }
            if command == "insert.equation" {
                run(&mut s, "select.text", json!({"text": "this"}));
            }
            run(&mut s, command, args);
            let reopened = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
            for doc in [s.doc, reopened] {
                let mut review = Session::new(doc);
                let changes = review.run("review.changes", &json!({})).unwrap();
                assert!(changes.as_array().unwrap().iter().any(|c| c["kind"] == "insert"), "{command}: {changes}");
                let p = review.doc.para_at(&Pos::body(0, 0)).unwrap();
                if command == "insert.link" {
                    assert!(p.run_ranges().any(|(r, c)| &p.text[r] == "Source" && c.link.is_some() && c.ins.is_some()));
                } else {
                    assert!(p.objects.iter().any(|o| matches!(o, doc4me_doc::InlineObject::Equation { .. })));
                }
                if protected {
                    assert!(review.run("review.rejectAll", &json!({})).is_err());
                    run(&mut review, "review.restrict", json!({"stop": true}));
                }
                run(&mut review, "review.rejectAll", json!({}));
                assert_eq!(review.doc.plain_text(StoryRef::Body), original);
                assert!(review.doc.para_at(&Pos::body(0, 0)).unwrap().objects.is_empty());
                assert!(links(&review)[0].0.is_empty());
            }
        }
    }
}

#[test]
fn new_inline_content_does_not_inherit_the_previous_authors_revision() {
    let mut s = s();
    s.author = "First".into();
    run(&mut s, "review.trackChanges", json!({"value": true}));
    run(&mut s, "text.insert", json!({"text": "Draft"}));
    s.author = "Second".into();
    run(&mut s, "insert.link", json!({"url": "https://example.org/", "text": "Source"}));
    run(&mut s, "review.trackChanges", json!({"value": false}));
    run(&mut s, "insert.equation", json!({"linear": "x+y", "edit": false}));
    let changes = s.run("review.changes", &json!({})).unwrap();
    let changes = changes.as_array().unwrap();
    assert!(changes.iter().any(|c| c["text"] == "Draft" && c["author"] == "First"));
    assert!(changes.iter().any(|c| c["text"] == "Source" && c["author"] == "Second"));
    run(&mut s, "review.rejectAll", json!({}));
    let p = s.doc.para_at(&Pos::body(0, 0)).unwrap();
    assert!(matches!(p.objects.as_slice(), [doc4me_doc::InlineObject::Equation { .. }]));
    assert!(links(&s)[0].0.is_empty());
}

/// Linked text in each body paragraph, and whether its paragraph mark carries a link.
fn links(s: &Session) -> Vec<(String, bool)> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .map(|p| {
            let linked = p.run_ranges().filter(|(_, c)| c.link.is_some()).filter_map(|(r, _)| p.text.get(r)).collect();
            (linked, p.mark.link.is_some())
        })
        .collect()
}

/// Create a session and enter its fixture through the actual typing commands.
fn typed(keys: &str) -> Session {
    let mut s = s();
    typ(&mut s, keys);
    s
}

/// Type like a person: `\n` is Enter, `\t` is Tab, `\u{8}` is Backspace, everything else one
/// character at a time.
fn typ(s: &mut Session, keys: &str) {
    for c in keys.chars() {
        match c {
            '\n' => run(s, "text.newParagraph", json!({})),
            '\t' => run(s, "text.tab", json!({})),
            '\u{8}' => run(s, "text.backspace", json!({})),
            c => run(s, "text.insert", json!({"text": c.to_string()})),
        };
    }
}
