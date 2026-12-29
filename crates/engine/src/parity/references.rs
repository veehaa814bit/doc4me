#[cfg(any())]
use super::properties::{new_property_value, text_result};
use super::*;

fn fields(s: &Session) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
            if let InlineObject::Field { instr, result, .. } = o {
                out.push((instr.clone(), result.clone()));
            }
        }
    }
    out
}

fn story_fields(s: &Session, story: StoryRef) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for path in s.doc.para_paths(story) {
        for o in &s.doc.para(story, &path).unwrap().objects {
            if let InlineObject::Field { instr, result, .. } = o {
                out.push((instr.clone(), result.clone()));
            }
        }
    }
    out
}

#[test]
fn update_fields_filename() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.path = Some(std::path::PathBuf::from("/docs/my_thesis.docx"));
    s.run("insert.field", &serde_json::json!({"instr": "FILENAME"})).unwrap();
    let fields = story_fields(&s, StoryRef::Body);
    assert_eq!(fields[0], ("FILENAME".into(), "my_thesis.docx".into()));

    s.run("insert.field", &serde_json::json!({"instr": r"FILENAME \p"})).unwrap();
    let fields = story_fields(&s, StoryRef::Body);
    assert_eq!(fields[1], (r"FILENAME \p".into(), "/docs/my_thesis.docx".into()));
}

#[test]
fn update_fields_filename_titled_unsaved() {
    let mut doc = doc4me_doc::Document::new();
    doc.core.title = "Important Document".into();
    let mut s = Session::new(doc);
    s.run("insert.field", &serde_json::json!({"instr": "FILENAME"})).unwrap();
    let fields = story_fields(&s, StoryRef::Body);
    assert_eq!(fields[0], ("FILENAME".into(), "Document1".into()));

    let l = s.layout();
    let text: String = l.pages[0]
        .items
        .iter()
        .filter_map(|it| {
            if let doc4me_layout::Placed::Lines { para, .. } = it { Some(para.shown.iter().map(|x| x.1.clone()).collect::<String>()) } else { None }
        })
        .collect();
    assert!(text.contains("Document1"), "live layout renders Document1: {text}");
    assert!(!text.contains("Important Document"), "live layout must not render title: {text}");

    s.run("references.updateFields", &serde_json::json!({})).unwrap();
    let fields_after = story_fields(&s, StoryRef::Body);
    assert_eq!(fields_after[0], ("FILENAME".into(), "Document1".into()));
}

/// A creation date that can't be read leaves the field's result as it was; a document that has
/// never been saved is created now (saving stamps that time as its creation date).
#[test]
fn createdate_without_a_readable_creation_date() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.doc.core.created = "sometime in May".into();
    s.run("insert.field", &json!({"instr": r#"CREATEDATE \@ "yyyy-MM""#, "result": "2019-05"})).unwrap();
    assert_eq!(fields(&s)[0].1, "2019-05");
    // A file opened without a creation date keeps the result too.
    s.doc.core.created.clear();
    s.path = Some(std::env::temp_dir().join("opened.docx"));
    s.run("references.updateFields", &json!({})).unwrap();
    assert_eq!(fields(&s)[0].1, "2019-05");
    s.path = None;
    s.run("references.updateFields", &json!({})).unwrap();
    assert_eq!(fields(&s)[0].1, crate::cmd::insert::format_date("yyyy-MM"));
}

/// Inserting CREATEDATE into an opened file that has no creation date (plain text, Markdown, or a
/// DOCX without `dcterms:created`) shows today's date rather than an empty result, while an
/// existing field with a cached result keeps it.
#[test]
fn createdate_inserted_into_opened_file_without_creation_date() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Notes"));
    s.path = Some(std::env::temp_dir().join("notes.txt"));
    s.doc.core.created.clear();
    s.run("insert.field", &json!({"instr": r#"CREATEDATE \@ "yyyy-MM""#, "result": "2019-05"})).unwrap();
    s.run("insert.field", &json!({"instr": r#"CREATEDATE \@ "yyyy-MM""#})).unwrap();
    let expected = crate::cmd::insert::format_date("yyyy-MM");
    let results: Vec<String> = fields(&s).into_iter().map(|f| f.1).collect();
    assert_eq!(results, ["2019-05".to_string(), expected.clone()]);
    // An unreadable creation date behaves the same way: cached results stay, empty ones fill in.
    s.doc.core.created = "sometime in May".into();
    s.run("insert.field", &json!({"instr": r#"CREATEDATE \@ "yyyy-MM""#})).unwrap();
    let results: Vec<String> = fields(&s).into_iter().map(|f| f.1).collect();
    assert_eq!(results, ["2019-05".to_string(), expected.clone(), expected]);
}

/// #1230: a selected picture or shape in a table cell gets its caption in the cell, under
/// (or over) the paragraph that holds it, not after the whole table; the number counts on.
#[test]
fn caption_for_an_object_in_a_cell_stays_in_the_cell() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    let (at, _) = crate::cmd::objects::selected(&s).expect("the shape is selected");
    let (table, r, c) = at.path.cell().expect("the shape is in a cell");
    s.run("references.caption", &json!({"label": "Figure", "text": "Kiln"})).unwrap();
    let cell = |s: &Session| s.doc.table(StoryRef::Body, &table).unwrap().rows[r].cells[c].blocks.clone();
    let texts: Vec<String> = cell(&s).iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert_eq!(texts[1], "Figure 1: Kiln", "the caption is under the shape, in the cell");
    assert_eq!(s.doc.body.iter().filter(|b| b.as_para().is_some_and(|p| p.props.style.as_deref() == Some("Caption"))).count(), 0);
    // Above: over the shape's paragraph, and it is Figure 1 (the one below becomes 2).
    let end = Pos { off: at.off + doc4me_doc::para::OBJ.len_utf8(), ..at.clone() };
    s.sel = Selection { anchor: at.clone(), focus: end };
    assert!(crate::cmd::objects::object_selection(&s).is_some());
    s.run("references.caption", &json!({"label": "Figure", "text": "Lid", "position": "above"})).unwrap();
    let texts: Vec<String> = cell(&s).iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect();
    assert_eq!(texts.len(), 3, "{texts:?}");
    assert_eq!((texts[0].as_str(), texts[2].as_str()), ("Figure 1: Lid", "Figure 2: Kiln"));
    // A picture outside a table: the caption goes right after its paragraph.
    let mut s = Session::new(doc4me_doc::Document::from_text("Before\nAfter"));
    s.run("select.text", &json!({"text": "Before"})).unwrap();
    s.run("caret.end", &json!({})).unwrap();
    s.run("insert.shape", &json!({"kind": "ellipse", "width": 60, "height": 40})).unwrap();
    s.run("references.caption", &json!({})).unwrap();
    let texts: Vec<String> = s.doc.body.iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect();
    assert_eq!(texts.get(1).map(String::as_str), Some("Figure 1"), "{texts:?}");
}

/// A TOC inserted before a heading leaves the caret at the heading's first character, past the
/// `_Toc` bookmark its entry links to: Delete then deletes that character, and the entry still
/// finds its heading (Delete at offset zero took the bookmark).
#[test]
fn the_caret_after_a_toc_sits_past_the_headings_bookmark() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Kilns\nBody text."));
    s.run("para.style", &json!({"style": "Heading 1"})).unwrap();
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(0), off: 0 });
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    let heading = s.doc.para_at(&s.sel.focus).cloned().unwrap();
    assert_eq!(heading.plain_text(), "Kilns");
    let marks = |p: &Paragraph| p.objects.iter().filter(|o| matches!(o, InlineObject::BookmarkStart { .. })).count();
    assert_eq!(marks(&heading), 1, "the heading has its bookmark");
    s.run("text.delete", &json!({})).unwrap();
    let heading = s.doc.para_at(&s.sel.focus).cloned().unwrap();
    assert_eq!(heading.plain_text(), "ilns", "Delete took the first character");
    assert_eq!(marks(&heading), 1, "the bookmark stays");
}

/// Inserting a table of contents (Word itself warns when there's no heading yet, but still
/// creates an empty one) must leave the caret in a fresh paragraph just after it, like Word
/// does — not inside the table's own title, where typing the rest of the document (and later
/// updating the table) would splice stray text into unrelated paragraphs and blank the title.
#[test]
fn a_toc_inserted_before_any_headings_exist_leaves_the_caret_after_it() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    assert_eq!(s.sel.focus.path, Path::top(1), "the caret must land right after the table, not inside it");
    s.run("text.insert", &json!({"text": "\r"})).unwrap();
    s.run("para.style", &json!({"style": "Heading 1"})).unwrap();
    s.run("text.insert", &json!({"text": "Kilns\r"})).unwrap();
    s.run("para.style", &json!({"style": "Normal"})).unwrap();
    s.run("text.insert", &json!({"text": "Body text."})).unwrap();
    s.run("references.updateToc", &json!({})).unwrap();
    assert_eq!(
        s.doc.plain_text(StoryRef::Body).matches("Contents").count(),
        1,
        "the title stays where it was, it doesn't vanish and reappear elsewhere"
    );
    assert!(s.doc.plain_text(StoryRef::Body).contains("Body text."), "typed body content survives untouched");
    let heading = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.props.style.as_deref() == Some("Heading1"));
    assert_eq!(heading.map(|p| p.plain_text()), Some("Kilns".to_string()));
}

/// A settings-based replacement of a table whose last entry is directly followed by a table
/// (nothing paragraph-shaped in between) must still land the caret in a real paragraph: the
/// block "after" the table isn't always a paragraph just because it exists.
#[test]
fn a_toc_replaced_right_before_a_table_still_lands_the_caret_in_a_paragraph() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 1})).unwrap();
    let (_, end) = toc_range(&s).unwrap();
    while s.doc.body.get(end + 1).is_some_and(|b| b.as_para().is_some_and(|p| p.is_empty())) {
        s.doc.remove_block(StoryRef::Body, &Path::top(end + 1)).unwrap();
    }
    assert!(matches!(&*s.doc.body[end + 1], Block::Table(_)), "test setup: a table must directly follow the table's entries");
    // Replacing the table's settings must still land the caret in a fresh paragraph right
    // after the table, not snap back into the table's own entries (a bogus position pointing
    // at the table gets silently corrected by `clamp_selection` to the nearest *preceding*
    // paragraph, so a weaker "is this some paragraph" check wouldn't catch the regression).
    s.run("references.toc", &json!({"levels": 3})).unwrap();
    let (_, new_end) = toc_range(&s).unwrap();
    assert_eq!(s.sel.focus.path, Path::top(new_end + 1), "the caret must land right after the table, not snap back into the table");
    assert!(matches!(&*s.doc.body[new_end + 1], Block::Para(_)));
}

/// #8301: a TOC whose next block is another generated list's title/field paragraph must put a
/// fresh paragraph between them, not put the caret at the start of that list's title.
#[test]
fn a_toc_before_another_generated_list_leaves_the_caret_in_a_fresh_paragraph() {
    for (command, params) in [
        ("references.bibliography", json!({})),
        ("references.index", json!({})),
        ("references.tableOfAuthorities", json!({})),
        ("references.tableOfFigures", json!({})),
    ] {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run(command, &params).unwrap_or_else(|e| panic!("{command}: {e:?}"));
        // Put the TOC at the very start of the list's title paragraph.
        s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(0), off: 0 });
        s.run("references.toc", &json!({"levels": 2})).unwrap();

        let (_, end) = toc_range(&s).unwrap();
        let after = s.doc.body.get(end + 1).and_then(|b| b.as_para()).expect("a fresh paragraph right after the TOC");
        assert!(after.is_empty(), "{command}: the caret's paragraph is fresh, got {:?}", after.plain_text());
        assert_eq!(s.sel.focus.path, Path::top(end + 1), "{command}: the caret is after the TOC, not in the list title");

        let title = s.doc.body.get(end + 2).and_then(|b| b.as_para()).expect("the generated list's title paragraph");
        let before = title.plain_text();
        s.run("text.insert", &json!({"text": "Intro"})).unwrap();
        let after = s.doc.body.get(end + 1).and_then(|b| b.as_para()).expect("the fresh paragraph");
        assert_eq!(after.plain_text(), "Intro", "{command}: the typed text is in the fresh paragraph");
        let title = s.doc.body.get(end + 2).and_then(|b| b.as_para()).unwrap();
        assert_eq!(title.plain_text(), before, "{command}: typing after the TOC does not enter the list's title");

        // Two undos: the typed text, then the whole TOC command (table + inserted paragraph).
        s.run("edit.undo", &json!({})).unwrap();
        s.run("edit.undo", &json!({})).unwrap();
        assert!(toc_range(&s).is_none(), "{command}: one undo removes the table and the paragraph it added");
    }
}

/// Inserting a table of contents in the middle of a document places the caret in the paragraph
/// right after the table and leaves the text above and below it unchanged.
#[test]
fn a_toc_inserted_in_the_middle_of_a_document_leaves_the_caret_after_it() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nAfter TOC\nChapter One\nBody below."));
    s.run("select.text", &json!({"text": "Chapter One"})).unwrap();
    s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
    s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(1), off: 0 });
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    let (start, end) = toc_range(&s).unwrap();
    assert_eq!(start, 1, "the TOC must immediately follow Intro without an extra blank paragraph");
    assert_eq!(s.doc.body[0].as_para().map(|p| p.plain_text()).as_deref(), Some("Intro"));
    assert_eq!(
        s.sel.focus,
        Pos { story: StoryRef::Body, path: Path::top(end + 1), off: 0 },
        "the caret must land in the paragraph right after the TOC"
    );
    let below: Vec<String> = s.doc.body[end + 1..].iter().filter_map(|b| b.as_para()).map(|p| p.plain_text()).collect();
    assert_eq!(below, ["After TOC", "Chapter One", "Body below."]);
}

/// One undo removes both the table of contents and the empty paragraph `caret_after_toc` adds
/// when the table ends the document or comes right before a table, leaving no stray blank
/// paragraph behind.
#[test]
fn undoing_a_toc_removes_both_the_table_and_the_added_paragraph() {
    let toc_instr = |s: &Session, i: usize| {
        s.doc.body[i].as_para().and_then(|p| {
            p.objects.iter().find_map(|o| match o {
                InlineObject::Field { instr, .. } => Some(instr.clone()),
                _ => None,
            })
        })
    };

    // Fresh insert on an empty document undoes in one step.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    assert!(toc_range(&s).is_some());
    assert_eq!(s.undo_depth(), 1);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.undo_depth(), 0);
    assert!(toc_range(&s).is_none());
    assert_eq!(s.doc.body.len(), 1);
    assert_eq!(s.doc.plain_text(StoryRef::Body), "");

    // Table ending the document: `caret_after_toc` appends an empty paragraph, and one undo
    // removes both the replaced table and that added paragraph.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    let (start, end) = toc_range(&s).unwrap();
    while s.doc.body.len() > end + 1 {
        s.doc.remove_block(StoryRef::Body, &Path::top(end + 1)).unwrap();
    }
    let before_blocks = s.doc.body.len();
    let depth = s.undo_depth();
    s.run("references.toc", &json!({"levels": 3})).unwrap();
    let (_, new_end) = toc_range(&s).unwrap();
    assert!(s.doc.body.get(new_end + 1).is_some_and(|b| b.as_para().is_some_and(|p| p.is_empty())));
    assert_eq!(s.doc.body.len(), before_blocks + 1);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.undo_depth(), depth);
    assert_eq!(s.doc.body.len(), before_blocks, "undo must remove the added trailing paragraph");
    assert_eq!(toc_range(&s), Some((start, end)));
    assert!(toc_instr(&s, start).as_deref().is_some_and(|i| i.contains(r#"\o "1-2""#)));

    // Table right before another table: `caret_after_toc` inserts an empty paragraph before the
    // table, and one undo removes both the replaced TOC and that added paragraph.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("references.toc", &json!({"levels": 2})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 1})).unwrap();
    let (start, end) = toc_range(&s).unwrap();
    while s.doc.body.get(end + 1).is_some_and(|b| b.as_para().is_some_and(|p| p.is_empty())) {
        s.doc.remove_block(StoryRef::Body, &Path::top(end + 1)).unwrap();
    }
    assert!(matches!(&*s.doc.body[end + 1], Block::Table(_)));
    let before_blocks = s.doc.body.len();
    let depth = s.undo_depth();
    s.run("references.toc", &json!({"levels": 3})).unwrap();
    let (_, new_end) = toc_range(&s).unwrap();
    assert!(s.doc.body.get(new_end + 1).is_some_and(|b| b.as_para().is_some_and(|p| p.is_empty())));
    assert_eq!(s.doc.body.len(), before_blocks + 1);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(s.undo_depth(), depth);
    assert_eq!(s.doc.body.len(), before_blocks, "undo must remove the added paragraph before the table");
    assert_eq!(toc_range(&s), Some((start, end)));
    assert!(matches!(&*s.doc.body[end + 1], Block::Table(_)));
    assert!(toc_instr(&s, start).as_deref().is_some_and(|i| i.contains(r#"\o "1-2""#)));
}

#[test]
fn full_context_ref_keeps_an_ancestor_when_the_label_contains_literal_percent_zero() {
    use doc4me_doc::numbering::Level;
    use doc4me_doc::props::NumRef;
    use doc4me_doc::{Document, ListKind};
    use std::sync::Arc;

    for (template, own, full) in [("%0-%2.", "%0-1", "1%0-1"), ("%1-%2.", "1-1", "1-1"), ("(%2).", "(1)", "1(1)")] {
        let mut doc = Document::from_text("Parent\nTarget\nRefs ");
        let numbering = Arc::make_mut(&mut doc.numbering);
        let num = numbering.add_list(ListKind::Numbered);
        numbering.nums[0].level_overrides = vec![(1, Level { text: template.into(), ..Default::default() })];
        for level in 0..=1u8 {
            doc.para_mut(StoryRef::Body, &Path::top(usize::from(level))).unwrap().props.numbering = Some(NumRef { num, level });
        }

        let mut s = Session::new(doc);
        s.run("select.text", &json!({"text": "Target"})).unwrap();
        s.run("insert.bookmark", &json!({"name": "Mark"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        for instr in [r"REF Mark \n", r"REF Mark \w"] {
            s.run("insert.field", &json!({"instr": instr})).unwrap();
            s.run("text.insert", &json!({"text": " "})).unwrap();
        }
        let refs = stale_last_paragraph(&mut s, "stale");
        update_fields(&mut s).unwrap();
        assert_eq!(results_in(&s.doc, &refs), [own, full], "{template}");
    }
}

/// The results of the fields in the paragraph at `path` of `d`.
fn results_in(d: &doc4me_doc::Document, path: &doc4me_doc::Path) -> Vec<String> {
    d.para(StoryRef::Body, path)
        .unwrap()
        .objects
        .iter()
        .filter_map(|o| match o {
            InlineObject::Field { result, .. } => Some(result.clone()),
            _ => None,
        })
        .collect()
}

/// Set every field result in the last body paragraph of `s` to `stale`; that paragraph's path.
fn stale_last_paragraph(s: &mut Session, stale: &str) -> doc4me_doc::Path {
    let last = s.doc.para_paths(StoryRef::Body).pop().unwrap();
    let para = s.doc.para_mut(StoryRef::Body, &last).unwrap();
    for o in &mut para.objects {
        if let InlineObject::Field { result, .. } = o {
            *result = stale.into();
        }
    }
    para.touch();
    last
}

/// #9927: a file from elsewhere may not define the contents and caption styles. The commands that
/// put paragraphs in them bring them in, so no paragraph names a style the document lacks.
#[test]
fn a_contents_table_and_a_caption_bring_the_styles_they_use() {
    let mut doc = doc4me_doc::Document::new();
    let gone: Vec<String> =
        doc.styles.styles.iter().map(|st| st.id.clone()).filter(|id| id.starts_with("TOC") || id == "Caption" || id == "Heading1").collect();
    for id in &gone {
        std::sync::Arc::make_mut(&mut doc.styles).remove(id);
    }
    let mut s = Session::new(doc);
    for (text, style) in [("One", "Heading 2"), ("Two", "Heading 3"), ("Body", "Normal")] {
        s.run("text.insert", &json!({"text": text})).unwrap();
        s.run("para.style", &json!({"style": style})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
    }
    s.run("references.caption", &json!({"label": "Table", "text": "A caption"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("references.toc", &json!({})).unwrap();
    let used: std::collections::BTreeSet<String> =
        s.doc.para_paths(StoryRef::Body).iter().filter_map(|p| s.doc.para(StoryRef::Body, p)?.props.style.clone()).collect();
    for id in ["TOCHeading", "TOC2", "TOC3", "Caption"] {
        assert!(used.contains(id), "{id} is used: {used:?}");
    }
    let undefined: Vec<&String> = used.iter().filter(|id| s.doc.styles.get(id).is_none()).collect();
    assert!(undefined.is_empty(), "styles used without a definition: {undefined:?}");
    // The contents heading's style is based on Heading 1, which comes with it; a level with no
    // entry stays out.
    assert!(s.doc.styles.get("Heading1").is_some());
    assert!(s.doc.styles.get("TOC1").is_none() && s.doc.styles.get("TOC4").is_none());
    let indent = |id: &str| s.doc.styles.get(id).and_then(|st| st.para.indent_left).unwrap_or(0.0);
    assert!(indent("TOC3") > indent("TOC2"), "a deeper level is indented further");
}

/// Updating a field clears the mark another program left on its stale result.
#[test]
fn updating_a_field_clears_its_stale_mark() {
    use doc4me_doc::para::InlineObject;
    let mut s = Session::new(doc4me_doc::Document::from_text("One two"));
    s.run("insert.field", &json!({"instr": "NUMWORDS"})).unwrap();
    let path = doc4me_doc::Path::top(0);
    for o in &mut s.doc.para_mut(StoryRef::Body, &path).unwrap().objects {
        if let InlineObject::Field { dirty, .. } = o {
            *dirty = true;
        }
    }
    let marked =
        |s: &Session| s.doc.para(StoryRef::Body, &path).unwrap().objects.iter().any(|o| matches!(o, InlineObject::Field { dirty: true, .. }));
    assert!(marked(&s));
    s.run("references.updateFields", &json!({})).unwrap();
    assert!(!marked(&s));
}

/// A FILENAME field without a result (written so by another program) shows the document's own
/// name, on screen and in a PDF, and the new one once the document is saved under another.
#[test]
fn a_filename_field_without_a_result_shows_the_documents_name() {
    use doc4me_doc::{InlineObject, Path, StoryRef};
    let mut s = Session::new(doc4me_doc::Document::from_text(""));
    let field =
        |instr: &str| InlineObject::Field { instr: instr.into(), result: String::new(), locked: false, dirty: false, code: false, form: None };
    let p = s.doc.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.insert_object(0, field("FILENAME"), &Default::default()).unwrap();
    let text = |s: &mut Session| {
        let l = s.layout();
        let line = l.pages[0].items.iter().find_map(|i| match i {
            doc4me_layout::Placed::Lines { para, .. } => Some(para.lines[0].xs.last().copied().unwrap_or(0.0) - para.lines[0].xs[0]),
            _ => None,
        });
        line.unwrap()
    };
    let unsaved = text(&mut s);
    s.path = Some("/docs/a_rather_long_name_for_a_thesis.docx".into());
    let saved = text(&mut s);
    assert!(saved > unsaved * 2.0, "the longer name shows without an edit: {unsaved}, {saved}");
    let options = crate::cmd::file::export_options(&s, &serde_json::json!({}));
    assert_eq!(
        options.file_names.as_ref().map(|n| (&*n.0, &*n.1)),
        Some(("a_rather_long_name_for_a_thesis.docx", "/docs/a_rather_long_name_for_a_thesis.docx"))
    );
}
