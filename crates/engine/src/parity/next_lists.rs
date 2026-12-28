//! Tests that came with WordCraft 9c2d5b45, from `crates/engine/src/cmd/lists.rs`.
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
#[allow(unused_imports)]
use doc4me_layout::Placed;
/// #7015: the library's examples are live counters, including when a parent changes
/// and after saving the heading links and level formats in a DOCX.
#[test]
fn padded_and_statute_headings_renumber_and_survive_docx() {
    let show = |preset: &str, levels: &[u8]| {
        let mut s = Session::new(Document::new());
        for (i, level) in levels.iter().enumerate() {
            if i > 0 {
                s.run("text.newParagraph", &json!({})).unwrap();
            }
            s.run("text.insert", &json!({"text": "Clause"})).unwrap();
            s.run("para.style", &json!({"style": format!("Heading{level}")})).unwrap();
        }
        s.run("list.multilevelPreset", &json!({"preset": preset})).unwrap();
        let before = labels(&mut s);
        let doc = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
        assert_eq!(labels(&mut Session::new(doc)), before, "{preset}");
        before
    };
    let padded = show("paddedHeadings", &[1, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 2, 3]);
    assert!(padded.ends_with(&["1.04.09".into(), "1.04.10".into(), "1.05".into(), "1.05.01".into()]));
    let statute = show("statute", &[1, 2, 3, 4, 5, 5, 5, 5, 3, 4, 5]);
    assert!(statute.ends_with(&["1(a)(1)A(iv)".into(), "1(a)(2)".into(), "1(a)(2)A".into(), "1(a)(2)A(i)".into()]));
}

fn labels(s: &mut Session) -> Vec<String> {
    let l = s.layout();
    l.pages
        .iter()
        .flat_map(|p| &p.items)
        .filter_map(|i| if let Placed::Lines { para, l0: 0, .. } = i { para.label.as_ref().map(|lb| lb.text.clone()) } else { None })
        .collect()
}
