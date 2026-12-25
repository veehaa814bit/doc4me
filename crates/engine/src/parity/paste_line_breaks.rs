//! #6193: lines copied from a page whose style sheet keeps line feeds (`white-space: pre-wrap`)
//! stay separate lines. Firefox copies the HTML without that style; the payloads here have the
//! shape it writes.

use doc4me_doc::{Document, StoryRef};
use serde_json::json;

use crate::Session;

/// The text of a new document after `command` pasted `html` and the plain text of the same copy.
fn pasted(command: &str, text: &str, html: &str) -> String {
    let mut s = Session::new(Document::new());
    let mut params = json!({"text": text, "html": html, "privateClipboard": false});
    if command == "edit.pasteSpecial" {
        params["as"] = json!("html");
    }
    s.run(command, &params).unwrap();
    s.doc.plain_text(StoryRef::Body)
}

#[test]
fn every_html_paste_keeps_the_line_breaks_the_plain_text_has() {
    let text = "A long title\nover two & more\n\nlines";
    let html = "<p class=\"t\">A <b>long</b> title\n<i>over two</i> &amp; more\n\nlines</p>";
    for command in ["edit.paste", "edit.pasteMerge", "edit.pasteNestedTable", "edit.pasteSpecial"] {
        assert_eq!(pasted(command, text, html), text, "{command}");
    }
}

#[test]
fn line_feeds_of_the_page_source_stay_spaces_beside_kept_ones() {
    let text = "wrapped in source\n\nkept\nline";
    let html = "<p>wrapped\n  in source</p>\n<p class=\"t\">kept\nline</p>";
    assert_eq!(pasted("edit.paste", text, html), "wrapped in source\nkept\nline");
}

#[test]
fn words_that_come_twice_are_matched_in_their_own_place() {
    // The second one has the line break, after a paragraph or a `<pre>` with the same words.
    let html = "<p>same words</p><p class=\"t\">same\nwords</p>";
    assert_eq!(pasted("edit.paste", "same words\n\nsame\nwords", html), "same words\nsame\nwords");
    let html = "<pre>same words</pre><p class=\"t\">same\nwords</p>";
    assert_eq!(pasted("edit.paste", "same words\n\nsame\nwords", html), "same words\nsame\nwords");
    // Only the `<pre>` has it: the line feed after it wraps the page's source.
    let html = "<pre>same\nwords</pre><p>same\nwords</p>";
    let got = pasted("edit.paste", "same\nwords\n\nsame words", html);
    assert!(got.ends_with("\nsame words"), "{got:?}");
}

#[test]
fn plain_text_with_crlf_keeps_its_line_breaks() {
    let text = "wrapped in source\r\n\r\nkept\r\nline";
    let html = "<p>wrapped\nin source</p><p class=\"t\">kept\nline</p>";
    assert_eq!(pasted("edit.paste", text, html), "wrapped in source\nkept\nline");
}

#[test]
fn extra_line_feeds_in_the_source_do_not_become_blank_lines() {
    let html = "<a class=\"b\">Title one</a>\n\n\n  <a class=\"b\">Title two</a>";
    assert_eq!(pasted("edit.paste", "Title one\nTitle two", html), "Title one\nTitle two");
}

#[test]
fn crlf_in_the_html_is_one_break() {
    let styled = "<p style=\"white-space:pre-wrap\">kept\r\nline</p>";
    assert_eq!(pasted("edit.paste", "kept\r\nline", styled), "kept\nline");
    let plain = "<p class=\"t\">kept\r\nline</p>";
    assert_eq!(pasted("edit.paste", "kept\r\nline", plain), "kept\nline");
}

// Lines that are inline elements a style sheet made blocks. Firefox copies the elements without the
// style sheet, so the HTML has them side by side; the plain text has a line break between them.
// The payloads are what Firefox 162 wrote (headless, `display: block` from a class or an inline style).

#[test]
fn block_elements_with_no_space_between_them_are_lines() {
    let cases = [
        // `<a>` then `<em>`, class
        ("<a class=\"b\" href=\"https://example.com/x\">Title one</a><em class=\"b\">Title two</em>", "Title one\nTitle two"),
        // `<b>`, inline style
        ("<b style=\"display: block;\">Title one</b><b style=\"display: block;\">Title two</b>", "Title one\nTitle two"),
        // Inline tags inside the lines
        ("<em class=\"b\">Title <b>one</b></em><em class=\"b\"><b>Ti</b>tle two</em>", "Title one\nTitle two"),
        ("<a class=\"b\" href=\"https://e.com/\">Ti<b>tle</b> one</a><a class=\"b\" href=\"https://e.com/\">Title two</a>", "Title one\nTitle two"),
        // A tag in the middle of the second line's word
        ("<em class=\"b\">Title one</em><em class=\"b\"><b>Title</b><i>two</i></em>", "Title one\nTitletwo"),
    ];
    for (html, text) in cases {
        for command in ["edit.paste", "edit.pasteMerge", "edit.pasteNestedTable", "edit.pasteSpecial"] {
            assert_eq!(pasted(command, text, html), text, "{command}: {html}");
        }
    }
}

#[test]
fn block_elements_with_only_spaces_between_them_are_lines() {
    let html = "<em class=\"b\">Title one</em> <em class=\"b\">Title two</em>";
    assert_eq!(pasted("edit.paste", "Title one\nTitle two", html), "Title one\nTitle two");
}

#[test]
fn block_elements_with_source_line_feeds_between_them_are_lines() {
    // Firefox's payloads: the line feeds and indentation of the page's source stay in the HTML.
    let html = "<em class=\"b\">Title one</em>\n  <em class=\"b\">Title two</em>\n  <em class=\"b\">Title three</em>";
    assert_eq!(pasted("edit.paste", "Title one\nTitle two\nTitle three", html), "Title one\nTitle two\nTitle three");
    let html = "<i style=\"display: block;\">Title one</i>\n  <i style=\"display: block;\">Title two</i>";
    assert_eq!(pasted("edit.paste", "Title one\nTitle two", html), "Title one\nTitle two");
}

#[test]
fn a_break_between_elements_leaves_no_space_at_the_edge_of_a_line() {
    // Spaces beside the tags go with the break; one inside an element stays, as in the page's source.
    for html in ["foo <a class=\"b\">bar</a>", "<em class=\"b\">foo</em> <em class=\"b\">bar</em>"] {
        assert_eq!(pasted("edit.paste", "foo\nbar", html), "foo\nbar", "{html}");
    }
}
