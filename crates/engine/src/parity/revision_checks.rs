//! Track Changes and the stored revision ranges exposed to commands.
//! #1329: table deletion, Change Case and field unlink respect locked content controls and
//! Reject All restores what they changed.

use doc4me_doc::Pos;
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, v: Value) -> Value {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"))
}

/// #10893: resolving a break only resolves that mark. The following mark still has its own author,
/// current formatting and previous formatting, including when both marks carried a change.
#[test]
fn joined_mark_keeps_its_pending_formatting_through_docx() {
    use doc4me_doc::props::PropChange;
    use doc4me_doc::{CharProps, Document, Paragraph, RevisionKind, para_block};

    for (kind, command) in [(RevisionKind::Insert, "review.reject"), (RevisionKind::Delete, "review.accept")] {
        for both in [false, true] {
            let mut s = Session::new(Document::new());
            let mut first = Paragraph::with_text("abc", CharProps::default());
            let id = crate::cmd::new_revision(&mut s, kind);
            if kind == RevisionKind::Insert {
                first.mark.ins = Some(id);
            } else {
                first.mark.del = Some(id);
            }
            if both {
                first.mark.bold = Some(true);
                first.mark.fmt_change = PropChange::boxed(crate::cmd::new_revision(&mut s, RevisionKind::Format), CharProps::default());
            }
            let mut following = Paragraph::with_text(if both { "xyz" } else { "" }, CharProps::default());
            s.author = "Reviewer B".into();
            let change = crate::cmd::new_revision(&mut s, RevisionKind::Format);
            following.mark.italic = Some(true);
            following.mark.fmt_change = PropChange::boxed(change, CharProps { italic: Some(false), ..Default::default() });
            s.doc.body = vec![para_block(first), para_block(following)];
            run(&mut s, "select.range", json!({"anchor":{"block":0,"off":3}, "focus":{"block":1,"off":0}}));
            run(&mut s, command, json!({}));

            let check = |doc: &Document| {
                assert_eq!(doc.body.len(), 1);
                let p = doc.para_at(&Pos::body(0, 0)).unwrap();
                assert_eq!(p.text, if both { "abcxyz" } else { "abc" });
                assert!(p.mark.ins.is_none() && p.mark.del.is_none());
                assert_eq!(p.mark.italic, Some(true));
                assert_ne!(p.mark.bold, Some(true));
                let ch = p.mark.fmt_change.as_ref().unwrap();
                assert_eq!(doc.revisions[ch.rev as usize].author, "Reviewer B");
                assert_eq!(ch.old.italic, Some(false));
            };
            check(&s.doc);
            let reopened = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
            check(&reopened);
            for (resolve, italic) in [("review.rejectAll", false), ("review.acceptAll", true)] {
                let mut s = Session::new(reopened.clone());
                run(&mut s, resolve, json!({}));
                let mark = &s.doc.para_at(&Pos::body(0, 0)).unwrap().mark;
                assert_eq!(mark.italic, Some(italic));
                assert!(mark.fmt_change.is_none());
            }
        }
    }
}
