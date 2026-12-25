//! Generated lists and page cross-references write a page as its footer shows it: in the number
//! format of the page's section (`w:pgNumType w:fmt`), as Word does. The front matter is
//! numbered i, ii; the body restarts at 1.

use doc4me_doc::StoryRef;
use doc4me_doc::para::InlineObject;
use serde_json::{Value, json};

use crate::Session;

fn run(s: &mut Session, id: &str, v: Value) {
    s.run(id, &v).unwrap_or_else(|e| panic!("{id}: {e}"));
}

fn styled(s: &Session, prefix: &str) -> Vec<String> {
    s.doc
        .body
        .iter()
        .filter_map(|b| b.as_para())
        .filter(|p| p.props.style.as_deref().is_some_and(|st| st.starts_with(prefix) && st != "TOCHeading"))
        .map(|p| p.plain_text())
        .collect()
}

fn field_results(s: &Session, name: &str) -> Vec<String> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
            if let InlineObject::Field { instr, result, .. } = o
                && instr.trim_start().starts_with(name)
            {
                out.push(result.clone());
            }
        }
    }
    out
}

// PR #5971 review: a decimal-only guard, `1, 1` across two sections, index page ranges and
// `_Ref` bookmark reuse.

/// "Front" / page break / "Preface" (Heading 1) / page break / "Chapter one" (Heading 1), one
/// decimal section: pages 1, 2, 3.
fn decimal_only() -> Session {
    let mut s = Session::new(doc4me_doc::Document::from_text("Front\nPreface\nChapter one"));
    for h in ["Preface", "Chapter one"] {
        run(&mut s, "select.text", json!({"text": h}));
        run(&mut s, "styles.apply", json!({"style": "Heading 1"}));
        run(&mut s, "caret.home", json!({}));
        run(&mut s, "layout.break", json!({"kind": "page"}));
    }
    s
}

/// The last line of the body's text that starts with `name` (the index is at the end).
fn index_line(s: &Session, name: &str) -> String {
    let text = s.doc.plain_text(StoryRef::Body);
    text.lines().rfind(|l| l.starts_with(name)).unwrap_or_default().to_string()
}

/// What each generated list and page field stores for [`decimal_only`], with `view` (a view
/// command) run first: contents entries, their `PAGEREF` results, a page cross-reference and
/// an index line, both again after Update Field, and a table of figures line.
fn stored_pages(view: &str) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut s = decimal_only();
    run(&mut s, view, json!({}));
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "references.toc", json!({"levels": 1, "hyperlinks": false, "rightAlign": false}));
    out.push(styled(&s, "TOC1"));

    let mut s = decimal_only();
    run(&mut s, view, json!({}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.crossReference", json!({"to": "heading", "target": "Chapter one", "show": "page"}));
    out.push(field_results(&s, "PAGEREF"));

    let mut s = decimal_only();
    run(&mut s, view, json!({}));
    run(&mut s, "select.text", json!({"text": "Chapter one"}));
    run(&mut s, "references.markEntry", json!({"entry": "Chapter"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "references.index", json!({"columns": 1, "rightAlign": false}));
    out.push(vec![index_line(&s, "Chapter")]);

    // Built in Print Layout, updated in `view`.
    let mut s = decimal_only();
    run(&mut s, "caret.docStart", json!({}));
    run(&mut s, "references.toc", json!({"levels": 1, "hyperlinks": true, "rightAlign": false}));
    run(&mut s, view, json!({}));
    run(&mut s, "references.updateFields", json!({"all": true}));
    out.push(field_results(&s, "PAGEREF"));

    let mut s = decimal_only();
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "insert.crossReference", json!({"to": "heading", "target": "Chapter one", "show": "page"}));
    run(&mut s, view, json!({}));
    run(&mut s, "references.updateFields", json!({"all": true}));
    out.push(field_results(&s, "PAGEREF"));

    let mut s = decimal_only();
    run(&mut s, view, json!({}));
    run(&mut s, "select.text", json!({"text": "Chapter one"}));
    run(&mut s, "references.caption", json!({"label": "Figure", "text": "The kiln"}));
    run(&mut s, "caret.docEnd", json!({}));
    run(&mut s, "references.tableOfFigures", json!({}));
    out.push(vec![index_line(&s, "Figure 1")]);
    out
}

/// Web Layout, Draft and Outline lay the document out as one continuous page; the page numbers
/// stored in the document are still those of the printed pages.
#[test]
fn stored_page_numbers_are_the_printed_pages_in_every_view() {
    let printed = stored_pages("view.printLayout");
    for view in ["view.webLayout", "view.draft", "view.outline", "view.readMode"] {
        assert_eq!(stored_pages(view), printed, "{view}");
    }
}
