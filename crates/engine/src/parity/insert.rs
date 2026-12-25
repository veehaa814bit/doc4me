use super::*;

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
