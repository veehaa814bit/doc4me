use super::*;

/// Closing the header or footer (Esc, the ribbon) puts the caret back where it was in the
/// body, not on page 1.
#[test]
fn close_header_returns_to_the_body_selection() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "One"})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Two words here"})).unwrap();
    s.run("select.text", &json!({"text": "words"})).unwrap();
    let before = s.sel.clone();
    // A header written to stays.
    s.run("insert.editHeader", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Head"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(s.sel, before);
    // An empty one made by a double-click on page 2 is taken away again.
    s.run("insert.editFooter", &json!({"page": 1})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(s.sel, before);
    assert_eq!(s.doc.last_section.footers, Default::default());
}

/// #960: editing the header of a page that has none creates the one that page shows (first
/// page, even page or default); typing goes into it, and closing an unwritten one takes it
/// away again so the saved file stays as it was.
#[test]
fn edit_header_on_a_page_creates_its_slot() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "One"})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Two"})).unwrap();
    assert_eq!(s.layout().pages.len(), 2);
    // Plain document: the default header, then closing it unwritten leaves no header.
    let r = s.run("insert.editHeader", &json!({"page": 1})).unwrap();
    let id = r["story"].as_u64().unwrap() as u32;
    assert_eq!(s.sel.focus.story, StoryRef::Part(id));
    assert_eq!(s.doc.last_section.headers.default, Some(id));
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(s.doc.last_section.headers, Default::default());
    assert!(!s.doc.parts.contains_key(&id));
    let back = doc4me_docx::read(&doc4me_docx::write(&s.doc).unwrap()).unwrap();
    assert!(back.parts.values().all(|p| !matches!(p.kind, PartKind::Header | PartKind::Footer)), "no empty header saved");
    // Written footer stays.
    let r = s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    let foot = r["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Foot"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(s.doc.last_section.footers.default, Some(foot));
    assert_eq!(s.layout().pages[1].footer_story, Some(foot));
    // Different first page: page 0's header is the first-page one, page 1's the default.
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    let first = s.run("insert.editHeader", &json!({"page": 0})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Cover"})).unwrap();
    assert_eq!(s.doc.last_section.headers.first, Some(first));
    assert_eq!(s.doc.last_section.headers.default, None);
    // Odd & even: page 1 (page number 2) gets the even header.
    s.run("layout.differentOddEven", &json!({"value": true})).unwrap();
    let even = s.run("insert.editHeader", &json!({"page": 1})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Even"})).unwrap();
    assert_eq!(s.doc.last_section.headers.even, Some(even));
    // A page that shows a header edits that one; a junk page is an error, not a panic.
    assert_eq!(s.run("insert.editHeader", &json!({"page": 0})).unwrap()["story"].as_u64(), Some(first as u64));
    assert!(s.run("insert.editHeader", &json!({"page": 99})).is_err());
    assert!(s.run("insert.editHeader", &json!({"page": u64::MAX})).is_err());
}

/// #2826: with Different First Page on, Insert › Header and Edit Header with the caret on
/// page 1 give page 1 its own header; page 2 keeps the default one.
#[test]
fn different_first_page_header_is_reachable_from_page_one() {
    let mut s = two_pages();
    s.run("insert.header", &json!({"text": "Head"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    let head = s.doc.last_section.headers.default.unwrap();
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    assert_eq!(s.layout().pages[0].header_story, None, "page 1 shows the empty first-page header");
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    let first = s.run("insert.header", &json!({"preset": "title"})).unwrap()["story"].as_u64().unwrap() as u32;
    assert_ne!(first, head);
    assert_eq!(s.doc.last_section.headers.first, Some(first));
    let pages = s.layout().pages.clone();
    assert_eq!((pages[0].header_story, pages[1].header_story), (Some(first), Some(head)));
    // Edit Footer from page 1 (no page given): page 1's own footer, not the default.
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    let foot = s.run("insert.editFooter", &json!({})).unwrap()["story"].as_u64().unwrap() as u32;
    assert_eq!((s.doc.last_section.footers.first, s.doc.last_section.footers.default), (Some(foot), None));
}

#[test]
fn removing_a_first_page_header_or_footer_keeps_the_default() {
    let mut s = two_pages();
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    for (cmd, page, text) in [
        ("insert.editHeader", 0, "Cover header"),
        ("insert.editHeader", 1, "Default header"),
        ("insert.editFooter", 0, "Cover footer"),
        ("insert.editFooter", 1, "Default footer"),
    ] {
        s.run(cmd, &json!({"page": page})).unwrap();
        s.run("text.insert", &json!({"text": text})).unwrap();
        s.run("insert.closeHeader", &json!({})).unwrap();
    }
    let page_stories = |s: &mut Session| {
        let pages = &s.layout().pages;
        assert_eq!(pages.len(), 2);
        [(pages[0].header_story, pages[0].footer_story), (pages[1].header_story, pages[1].footer_story)]
    };
    let [first, default] = page_stories(&mut s);
    assert!(first.0.is_some() && first.1.is_some());
    assert!(default.0.is_some() && default.1.is_some());
    assert_ne!(first, default);

    s.run("insert.editHeader", &json!({"page": 0})).unwrap();
    s.run("insert.removeHeader", &json!({})).unwrap();
    assert_eq!(page_stories(&mut s), [(None, first.1), default]);
    assert_eq!(s.sel.focus.story, StoryRef::Body);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(page_stories(&mut s), [first, default]);
    s.run("insert.closeHeader", &json!({})).unwrap();

    s.run("insert.editFooter", &json!({"page": 0})).unwrap();
    s.run("insert.removeFooter", &json!({})).unwrap();
    assert_eq!(page_stories(&mut s), [(first.0, None), default]);
    assert_eq!(s.sel.focus.story, StoryRef::Body);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(page_stories(&mut s), [first, default]);
}

#[test]
fn removing_an_inherited_first_page_header_keeps_the_previous_section() {
    let mut s = two_pages();
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    let first = s.run("insert.editHeader", &json!({"page": 0})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Cover header"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("text.insert", &json!({"text": "Section two"})).unwrap();
    s.run("layout.differentFirstPage", &json!({"value": true})).unwrap();
    // Start with a linked first-page slot in the later section.
    s.doc.last_section.headers.first = None;
    s.touch();
    let page = s.layout().pages.iter().position(|page| page.section == 1).unwrap();
    assert_eq!(s.layout().pages[page].header_story, Some(first));
    s.run("insert.editHeader", &json!({"page": page})).unwrap();
    s.run("insert.removeHeader", &json!({})).unwrap();
    let blank = s.doc.last_section.headers.first.unwrap();
    assert_ne!(blank, first);
    assert_eq!(s.layout().pages[0].header_story, Some(first));
    assert_eq!(s.layout().pages[page].header_story, Some(blank));
    assert!(s.doc.para(StoryRef::Part(blank), &Path(vec![0])).unwrap().text.is_empty());

    let saved = doc4me_docx::write(&s.doc).unwrap();
    let mut reopened = Session::new(doc4me_docx::read(&saved).unwrap());
    let reopened_layout = reopened.layout();
    let cover = reopened_layout.pages[0].header_story.unwrap();
    let blank = reopened_layout.pages.iter().find(|page| page.section == 1).unwrap().header_story.unwrap();
    assert_eq!(reopened.doc.para(StoryRef::Part(cover), &Path(vec![0])).unwrap().text.as_str(), "Cover header");
    assert!(reopened.doc.para(StoryRef::Part(blank), &Path(vec![0])).unwrap().text.is_empty());
}

fn two_pages() -> Session {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "One"})).unwrap();
    s.run("insert.pageBreak", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "Two"})).unwrap();
    s
}

fn headers(s: &Session) -> usize {
    s.doc.parts.values().filter(|p| matches!(p.kind, PartKind::Header | PartKind::Footer)).count()
}

/// #960 review: making a header is an edit — a read-only document refuses it (an existing
/// header can still be gone into), and Undo takes a made one away again.
#[test]
fn creating_a_header_is_an_undoable_protected_edit() {
    let mut s = two_pages();
    s.doc.settings.protection = Some("readOnly".into());
    assert!(s.run("insert.editHeader", &json!({"page": 0})).is_err(), "read only: no new header");
    assert!(s.run("insert.editFooter", &json!({})).is_err(), "read only: no new footer");
    assert_eq!(headers(&s), 0);
    s.doc.settings.protection = None;
    let id = s.run("insert.editHeader", &json!({"page": 1})).unwrap()["story"].as_u64().unwrap() as u32;
    assert!(s.doc.parts.contains_key(&id));
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(headers(&s), 0, "undo takes the new header away");
    assert_eq!(s.doc.last_section.headers, Default::default());
    // Going into one that is there is no edit: allowed read-only, and no undo step.
    let id = s.run("insert.editHeader", &json!({"page": 0})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Head"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    let steps = s.undo_labels().len();
    s.doc.settings.protection = Some("readOnly".into());
    assert_eq!(s.run("insert.editHeader", &json!({"page": 1})).unwrap()["story"].as_u64(), Some(id as u64));
    assert_eq!(s.undo_labels().len(), steps);
}

/// #960 review: a new header still empty isn't saved, even while it is open; and one an Undo
/// brings back after closing is taken away on the next close.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_empty_new_header_is_never_saved() {
    let dir = std::env::temp_dir().join(format!("doc4me-hf960-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("x.docx");
    let mut s = two_pages();
    s.run("insert.editHeader", &json!({"page": 0})).unwrap();
    s.run("file.save", &json!({"path": path.to_string_lossy()})).unwrap();
    let back = doc4me_docx::read(&std::fs::read(&path).unwrap()).unwrap();
    assert!(back.parts.values().all(|p| p.kind != PartKind::Header), "no empty header saved");
    assert_eq!(headers(&s), 1, "still open for typing");
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(headers(&s), 0);
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(headers(&s), 1, "undo brings it back");
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert_eq!(headers(&s), 0, "and the next close takes it away again");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Edit Header from the body on a later section's page makes the header in the first section,
/// linked through to every page, as on main: the caret's page selects the page, not the section.
#[test]
fn edit_header_from_the_body_links_to_previous_sections() {
    let mut s = two_pages();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("text.insert", &json!({"text": "Three"})).unwrap();
    let pages = s.layout().pages.len();
    assert!(pages >= 3 && s.layout().pages[pages - 1].section == 1, "a second section");
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Body));
    let id = s.run("insert.editHeader", &json!({})).unwrap()["story"].as_u64().unwrap() as u32;
    s.run("text.insert", &json!({"text": "Draft"})).unwrap();
    s.run("insert.closeHeader", &json!({})).unwrap();
    assert!(s.layout().pages.iter().all(|p| p.header_story == Some(id)), "every page shows it");
    assert_eq!(s.doc.sections()[0].1.headers.default, Some(id), "made in the first section");
    assert_eq!(s.doc.sections()[1].1.headers.default, None, "the later section inherits it");
}

/// Every bookmark mark in the body, in order: (paragraph, start or end, name).
fn bookmark_marks(s: &Session) -> Vec<(usize, bool, String)> {
    let mut out = Vec::new();
    for (i, path) in s.doc.para_paths(StoryRef::Body).iter().enumerate() {
        let p = s.doc.para(StoryRef::Body, path).unwrap();
        for off in p.object_offsets() {
            match p.object_at(off) {
                Some(InlineObject::BookmarkStart { name }) => out.push((i, true, name.clone())),
                Some(InlineObject::BookmarkEnd { name }) => out.push((i, false, name.clone())),
                _ => {}
            }
        }
    }
    out
}

/// Insert › Bookmark › Delete: a bookmark across two paragraphs loses both its marks,
/// the text and the selection stay where they were, and one undo brings it back. Go To
/// selects the bookmark's text, as in Word.
#[test]
fn deleting_a_bookmark_removes_its_start_and_end() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Alpha beta\ngamma delta"));
    s.sel = Selection { anchor: Pos::body(0, 6), focus: Pos::body(1, 5) };
    s.run("insert.bookmark", &json!({"name": "Across"})).unwrap();
    assert_eq!(bookmark_marks(&s), vec![(0, true, "Across".into()), (1, false, "Across".into())]);
    s.run("edit.goto", &json!({"bookmark": "Across"})).unwrap();
    let picked = s.selected_text();
    assert!(picked.starts_with("beta") && picked.ends_with("gamma"), "{picked:?}");
    s.run("select.text", &json!({"text": "delta"})).unwrap();
    s.run("insert.deleteBookmark", &json!({"name": "Across"})).unwrap();
    assert!(bookmark_marks(&s).is_empty(), "{:?}", bookmark_marks(&s));
    assert_eq!(s.doc.plain_text(StoryRef::Body), "Alpha beta\ngamma delta");
    assert_eq!(s.selected_text(), "delta", "the selection stays on its text");
    assert!(s.run("insert.deleteBookmark", &json!({"name": "Across"})).is_err(), "gone");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(bookmark_marks(&s).len(), 2, "one undo step");
}

/// Adding a bookmark under a name in use moves it, and the old end goes too — it was only
/// looked for in the start's paragraph, so a bookmark across paragraphs left a stray end.
#[test]
fn adding_a_bookmark_again_moves_all_of_it() {
    let mut s = Session::new(doc4me_doc::Document::from_text("Alpha beta\ngamma delta"));
    s.sel = Selection { anchor: Pos::body(0, 6), focus: Pos::body(1, 5) };
    s.run("insert.bookmark", &json!({"name": "Spot"})).unwrap();
    s.run("select.text", &json!({"text": "delta"})).unwrap();
    s.run("insert.bookmark", &json!({"name": "Spot"})).unwrap();
    assert_eq!(bookmark_marks(&s), vec![(1, true, "Spot".into()), (1, false, "Spot".into())]);
    assert_eq!(crate::cmd::references::bookmark_text(&s.doc, "Spot").as_deref(), Some("delta"));
}

#[test]
fn date_pictures_keep_quoted_text() {
    // Text in single quotes is shown as it is (Word's date-time picture); two quotes are one.
    assert_eq!(format_date_parts("H' o''clock'", 2026, 10, 21, (8, 0, 0), 0), "8 o'clock");
    assert_eq!(format_date_parts("'Day' d 'at' h", 2026, 10, 21, (17, 0, 0), 0), "Day 21 at 5");
    // An unclosed quote runs to the end.
    assert_eq!(format_date_parts("yyyy 'and so", 2026, 10, 21, (0, 0, 0), 0), "2026 and so");
    // Two quotes outside quoted text are one too (an apostrophe), not an empty quoted text.
    assert_eq!(format_date_parts("yyyy '' MM", 2026, 10, 21, (0, 0, 0), 0), "2026 ' 10");
    assert_eq!(format_date_parts("d''MM", 2026, 10, 21, (0, 0, 0), 0), "21'10");
    // Bare `a` is literal, not AM/PM.
    assert_eq!(format_date_parts("yyyy a", 2026, 10, 21, (14, 30, 0), 0), "2026 a");
}

#[test]
fn date_pictures() {
    // Word accepts either case for the day and year instructions.
    assert_eq!(format_date_parts("MM/DD/YYYY", 2026, 10, 21, (17, 27, 3), 0), "10/21/2026");
    assert_eq!(format_date_parts("D MMMM YYYY", 2026, 10, 21, (17, 27, 3), 0), "21 October 2026");
    // Both 12-hour instructions pad a single-digit hour; only the 12-hour one wraps at noon.
    assert_eq!(format_date_parts("hh:mm", 2026, 10, 21, (17, 27, 3), 0), "05:27");
    assert_eq!(format_date_parts("h:mm", 2026, 10, 21, (17, 27, 3), 0), "5:27");
    assert_eq!(format_date_parts("HH:mm", 2026, 10, 21, (5, 7, 3), 0), "05:07");
    let d = format_date("yyyy-MM-dd");
    assert_eq!(d.len(), 10);
    assert!(format_date("MMMM d, yyyy").contains(", "));
    let t = format_date("h:mm:ss am/pm");
    assert!(t.ends_with(" AM") || t.ends_with(" PM"), "{t}");
    assert_eq!(t.matches(':').count(), 2, "{t}");
    use super::super::references::date_picture;
    assert_eq!(date_picture(r#"DATE \@ "MMMM d, yyyy" \* MERGEFORMAT"#).as_deref(), Some("MMMM d, yyyy"));
    assert_eq!(date_picture(r#"TIME \@ HH:mm"#).as_deref(), Some("HH:mm"));
    assert_eq!(date_picture("DATE"), None);
}

/// #8384: Word accepts `A/P` and `a/p` as day-period tokens and displays the same `AM`/`PM` as
/// `am/pm` (Word's date-field reference). The token must not print as literal text.
#[test]
fn date_pictures_take_the_day_period_token() {
    let at = |h: u32, m: u32, pic: &str| format_date_parts(pic, 2026, 10, 21, (h, m, 0), 0);

    // Afternoon and morning, with the 12-hour clock's no-leading-zero hour.
    assert_eq!(at(17, 27, "h:mm A/P"), "5:27 PM");
    assert_eq!(at(5, 7, "h:mm A/P"), "5:07 AM");
    // Noon is PM, midnight is AM, and both show 12.
    assert_eq!(at(12, 0, "h:mm A/P"), "12:00 PM");
    assert_eq!(at(0, 0, "h:mm A/P"), "12:00 AM");

    // Lowercase and mixed-case tokens are accepted and print the same day period.
    assert_eq!(at(17, 27, "h:mm a/p"), "5:27 PM");
    assert_eq!(at(5, 7, "h:mm a/p"), "5:07 AM");
    assert_eq!(at(17, 27, "h:mm A/p"), "5:27 PM");
    assert_eq!(at(5, 7, "h:mm a/P"), "5:07 AM");

    // Quoted text stays literal.
    assert_eq!(at(17, 27, "h:mm 'A/P'"), "5:27 A/P");

    // The token is exactly three characters; the next one is not consumed.
    assert_eq!(at(17, 27, "h:mm A/Px"), "5:27 PMx");
    // A picture may begin with the token.
    assert_eq!(at(17, 27, "A/P h:mm"), "PM 5:27");

    // The existing `am/pm` token is unchanged, including noon and midnight.
    assert_eq!(at(17, 27, "h:mm am/pm"), "5:27 PM");
    assert_eq!(at(5, 7, "h:mm am/pm"), "5:07 AM");
    assert_eq!(at(12, 0, "h:mm am/pm"), "12:00 PM");
    assert_eq!(at(0, 0, "h:mm am/pm"), "12:00 AM");
}

/// The width of the first table's columns together.
fn new_table_width(s: &Session) -> f32 {
    s.doc.body.iter().find_map(|b| b.as_table()).map_or(0.0, |t| t.grid.iter().sum())
}

/// #6303: as in Word, Insert Table splits the text width of the section the caret is in among
/// the columns, not the first section's; in a section set in columns, the caret's column's.
#[test]
fn a_new_table_takes_the_width_of_the_caret_s_section_and_column() {
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    // A landscape second section: 9" of text, not the first section's 6.5".
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("text.insert", &json!({"text": "Portrait"})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.orientation", &json!({"value": "landscape"})).unwrap();
    let first = s.doc.sections().first().map(|(_, x)| x.text_width()).unwrap();
    let here = crate::cmd::page::sect(&s).text_width();
    assert!(close(first, 468.0) && close(here, 648.0), "{first} {here}");
    s.run("insert.table", &json!({"rows": 2, "cols": 3})).unwrap();
    assert!(close(new_table_width(&s), here), "{} in a section {here} wide", new_table_width(&s));

    // Narrow margins first, wide ones where the caret is: the table stays within them.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.margins", &json!({"preset": "narrow"})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.margins", &json!({"preset": "wide"})).unwrap();
    let here = crate::cmd::page::sect(&s).text_width();
    assert!(here < s.doc.sections().first().map(|(_, x)| x.text_width()).unwrap() - 100.0);
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(close(new_table_width(&s), here), "{} in a section {here} wide", new_table_width(&s));

    // Two equal columns: one column's width.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.columns", &json!({"count": 2, "space": 36.0})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(close(new_table_width(&s), 216.0), "{}", new_table_width(&s));

    // Unequal columns: the width of the column the caret is in.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.columns", &json!({"widths": [[144.0, 36.0], [288.0, 0.0]]})).unwrap();
    s.run("text.insert", &json!({"text": "Left"})).unwrap();
    s.run("layout.break", &json!({"kind": "column"})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(close(new_table_width(&s), 288.0), "{}", new_table_width(&s));
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.columns", &json!({"widths": [[144.0, 36.0], [288.0, 0.0]]})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(close(new_table_width(&s), 144.0), "{}", new_table_width(&s));

    // A single-section document is as before.
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("insert.table", &json!({"rows": 1, "cols": 4})).unwrap();
    assert!(close(new_table_width(&s), 468.0), "{}", new_table_width(&s));
}

/// #6303 review: Draft, Web and Outline views lay the text out in one column, but the table
/// still takes the width of the column the caret is in on the printed page, in a left-to-right
/// and in a right-to-left section.
#[test]
fn a_new_table_takes_the_caret_s_column_in_every_view() {
    use doc4me_layout::ViewMode;
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    for mode in [ViewMode::Print, ViewMode::Draft, ViewMode::Web, ViewMode::Outline] {
        for rtl in [false, true] {
            // The first column is 144 pt wide, the second 288, at either side.
            let (first, second) = (144.0, 288.0);
            for in_second in [false, true] {
                let mut s = Session::new(doc4me_doc::Document::new());
                s.run("layout.columns", &json!({"widths": [[144.0, 36.0], [288.0, 0.0]]})).unwrap();
                if rtl {
                    s.run("layout.sectionRtl", &json!({"value": true})).unwrap();
                }
                if in_second {
                    s.run("text.insert", &json!({"text": "First"})).unwrap();
                    s.run("layout.break", &json!({"kind": "column"})).unwrap();
                }
                s.view.mode = mode;
                s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
                let want = if in_second { second } else { first };
                assert!(close(new_table_width(&s), want), "{mode:?} rtl={rtl} second={in_second}: {}", new_table_width(&s));
            }
        }
    }
}

/// #6303 review: unequal columns with no space between them share an edge, where the caret
/// stands at the start of the second column. The table takes the second column's width.
#[test]
fn a_new_table_at_the_start_of_a_touching_column_takes_that_column_s_width() {
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.columns", &json!({"widths": [[144.0, 0.0], [324.0, 0.0]]})).unwrap();
    s.run("text.insert", &json!({"text": "Left"})).unwrap();
    s.run("layout.break", &json!({"kind": "column"})).unwrap();
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(close(new_table_width(&s), 324.0), "{}", new_table_width(&s));
}

/// #6303 review: with a selection across a section break, Insert Table first deletes the
/// selection; the table takes the width of the section it ends up in, whichever way the
/// selection was made.
#[test]
fn a_new_table_replacing_a_selection_across_sections_takes_its_own_section_s_width() {
    for backward in [false, true] {
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("text.insert", &json!({"text": "Portrait"})).unwrap();
        s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
        s.run("layout.orientation", &json!({"value": "landscape"})).unwrap();
        s.run("text.insert", &json!({"text": "Landscape"})).unwrap();
        let widths: Vec<f32> = s.doc.sections().iter().map(|(_, x)| x.text_width()).collect();
        assert_eq!(widths.len(), 2, "{widths:?}");
        let last = s.doc.body.len() as u32 - 1;
        let (a, b) = (Pos { story: StoryRef::Body, path: Path(vec![0]), off: 4 }, Pos { story: StoryRef::Body, path: Path(vec![last]), off: 4 });
        s.sel = if backward { Selection { anchor: b, focus: a } } else { Selection { anchor: a, focus: b } };
        let before = s.doc.plain_text(StoryRef::Body);
        s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
        let at = s.doc.body.iter().position(|b| b.as_table().is_some()).unwrap();
        let own = s.doc.sections().get(s.doc.section_index_of(at)).map(|(_, x)| x.text_width()).unwrap();
        assert!((new_table_width(&s) - own).abs() < 0.5, "backward={backward}: {} in a section {own} wide ({widths:?})", new_table_width(&s));
        // Deleting the selection and inserting the table are one step to undo.
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), before, "backward={backward}");
    }
}

/// #6303 review: in a right-to-left section the columns run leftwards, the first at the right.
/// The table takes the width of the column the caret is in, read by its left edge.
#[test]
fn a_new_table_in_a_right_to_left_section_takes_its_column_s_width() {
    let close = |a: f32, b: f32| (a - b).abs() < 0.5;
    for (widths, first, second) in [(json!([[144.0, 36.0], [288.0, 0.0]]), 144.0, 288.0), (json!([[144.0, 0.0], [324.0, 0.0]]), 144.0, 324.0)] {
        // The first column, at the right.
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("layout.columns", &json!({"widths": widths})).unwrap();
        s.run("layout.sectionRtl", &json!({"value": true})).unwrap();
        s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
        assert!(close(new_table_width(&s), first), "{widths}: first column, {}", new_table_width(&s));
        // The second, at the left.
        let mut s = Session::new(doc4me_doc::Document::new());
        s.run("layout.columns", &json!({"widths": widths})).unwrap();
        s.run("layout.sectionRtl", &json!({"value": true})).unwrap();
        s.run("text.insert", &json!({"text": "First"})).unwrap();
        s.run("layout.break", &json!({"kind": "column"})).unwrap();
        s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
        assert!(close(new_table_width(&s), second), "{widths}: second column, {}", new_table_width(&s));
    }
}

/// #6303 review: the caret's column is read from the pages as they are once the selection is
/// deleted, not as they were laid out before. A selection from a right-to-left section into a
/// left-to-right one leaves the caret's paragraph in the left-to-right section's first column.
#[test]
fn a_new_table_replacing_a_selection_reads_the_caret_s_column_after_the_deletion() {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.run("layout.columns", &json!({"widths": [[144.0, 36.0], [288.0, 0.0]]})).unwrap();
    s.run("layout.sectionRtl", &json!({"value": true})).unwrap();
    s.run("text.insert", &json!({"text": "Right"})).unwrap();
    s.run("layout.break", &json!({"kind": "nextPage"})).unwrap();
    s.run("layout.sectionRtl", &json!({"value": false})).unwrap();
    s.run("text.insert", &json!({"text": "Left"})).unwrap();
    let last = s.doc.body.len() as u32 - 1;
    s.sel = Selection {
        anchor: Pos { story: StoryRef::Body, path: Path(vec![0]), off: 2 },
        focus: Pos { story: StoryRef::Body, path: Path(vec![last]), off: 2 },
    };
    // The pages as the window last drew them.
    let _ = s.layout();
    s.run("insert.table", &json!({"rows": 1, "cols": 2})).unwrap();
    assert!(!crate::cmd::page::sect(&s).rtl, "the left-to-right section's properties are left");
    assert!((new_table_width(&s) - 144.0).abs() < 0.5, "{}", new_table_width(&s));
}
