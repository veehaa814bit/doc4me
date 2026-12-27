//! Page numbers in fields: of the page each part of a paragraph is on, in the section's number
//! format, and PAGEREF in headers and footers. Ported from WordCraft (MIT OR Apache-2.0).

use super::*;
use doc4me_doc::para::InlineObject;
use doc4me_doc::{PartKind, para_block};

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// The fields' text in each page's footer, joined with "/".
fn footer_shown(l: &DocLayout) -> Vec<String> {
    l.pages
        .iter()
        .map(|p| {
            p.footer
                .iter()
                .flat_map(|it| if let Placed::Lines { para, .. } = it { para.shown.iter().map(|s| s.1.clone()).collect() } else { vec![] })
                .collect::<Vec<_>>()
                .join("/")
        })
        .collect()
}

fn mark(d: &mut Document, path: &Path, off: usize, name: &str) {
    d.para_mut(StoryRef::Body, path).unwrap().insert_object(off, InlineObject::BookmarkStart { name: name.into() }, &Default::default()).unwrap();
}

/// A footer of `PAGEREF` fields to `marks` (stored result "9"), set on the last section.
fn page_ref_footer(d: &mut Document, marks: &[&str]) -> u32 {
    let mut p = Paragraph::new();
    for mark in marks {
        let n = p.len();
        let field = InlineObject::Field {
            instr: format!("PAGEREF {mark}"),
            result: "9".into(),
            locked: false,
            dirty: false,
            code: false,
            form: Default::default(),
        };
        p.insert_object(n, field, &Default::default()).unwrap();
    }
    let id = d.add_part(PartKind::Footer, vec![para_block(p)]);
    d.last_section.footers.default = Some(id);
    id
}

/// helpers: a body paragraph with a PAGE field after each piece of `pieces` (a piece may
/// hold a page break), after `before` paragraphs that each start a new page.
fn page_field_doc(before: usize, pieces: &[&str]) -> Document {
    let mut d = Document::new();
    let mut body = Vec::new();
    for i in 0..before {
        let mut q = doc4me_doc::Paragraph::with_text(&format!("Filler {i}"), Default::default());
        q.props.page_break_before = Some(i > 0);
        body.push(doc4me_doc::para_block(q));
    }
    let mut p = doc4me_doc::Paragraph::new();
    for piece in pieces {
        let n = p.len();
        p.insert_text(n, piece, &Default::default()).unwrap();
        let n = p.len();
        p.insert_object(
            n,
            InlineObject::Field { instr: "PAGE".into(), result: String::new(), locked: false, dirty: false, code: false, form: Default::default() },
            &Default::default(),
        )
        .unwrap();
    }
    p.props.page_break_before = Some(before > 0);
    body.push(doc4me_doc::para_block(p));
    d.body = body;
    d
}

/// The placed pieces of a paragraph cover its text once, in order.
fn assert_contiguous(ranges: &[std::ops::Range<usize>], len: usize) {
    let mut at = 0;
    for r in ranges {
        assert_eq!(r.start, at, "piece {r:?} doesn't follow on from {at}: {ranges:?}");
        at = r.end;
    }
    assert_eq!(at, len, "the text up to {len} is placed: {ranges:?}");
}

///: the field results drawn on each page (only the lines placed there), and the text
/// ranges of body paragraph `block` placed on each page, in order.
fn shown_and_ranges(l: &DocLayout, block: u32) -> (Vec<Vec<String>>, Vec<std::ops::Range<usize>>) {
    let mut shown = Vec::new();
    let mut ranges = Vec::new();
    for page in &l.pages {
        let mut on = Vec::new();
        for it in &page.items {
            let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } = it else { continue };
            if path.0 != [block] {
                continue;
            }
            let (Some(f), Some(e)) = (para.lines.get(*l0), l1.checked_sub(1).and_then(|k| para.lines.get(k))) else { continue };
            on.extend(para.shown.iter().filter(|s| s.0 >= f.c0 && s.0 < e.c1).map(|s| s.1.clone()));
            ranges.push(f.start..e.stop);
        }
        shown.push(on);
    }
    (shown, ranges)
}

///: a paragraph running over onto the next page shows that page's number in its tail.
#[test]
fn page_field_in_a_split_paragraph_tail_shows_its_page() {
    let long = "words that fill the page ".repeat(400);
    let d = page_field_doc(0, &["Head", &long]);
    let l = lay(&d);
    assert!(l.pages.len() >= 2, "{} pages", l.pages.len());
    let (shown, ranges) = shown_and_ranges(&l, 0);
    assert_eq!(shown.first().unwrap(), &["1"]);
    let last = l.pages.len().to_string();
    assert_eq!(shown.last().unwrap(), &[last]);
    assert_contiguous(&ranges, d.para(StoryRef::Body, &Path::top(0)).map(|p| p.len()).unwrap_or(0));
}

///: a PAGE field after a page break inside its paragraph shows the page it is on.
#[test]
fn page_field_after_intra_paragraph_break_shows_its_page() {
    let brk = doc4me_doc::para::PAGE_BREAK;
    let d = page_field_doc(0, &["A", &format!("{brk}B")]);
    let l = lay(&d);
    assert_eq!(l.pages.len(), 2);
    let (shown, _) = shown_and_ranges(&l, 0);
    assert_eq!(shown, [vec!["1".to_string()], vec!["2".to_string()]]);
}

///: from page 9 to page 10 every field gets a digit wider; the lines on page 10 are broken
/// again for the wider results, and the paragraph's text is still placed exactly once.
#[test]
fn page_fields_from_page_nine_to_ten_rebreak_the_rest() {
    let pieces: Vec<String> = (0..900).map(|i| format!(" word{i}")).collect();
    let pieces: Vec<&str> = pieces.iter().map(String::as_str).collect();
    let d = page_field_doc(8, &pieces);
    let l = lay(&d);
    assert!(l.pages.len() >= 10, "{} pages", l.pages.len());
    let (shown, ranges) = shown_and_ranges(&l, 8);
    let nine = shown.get(8).unwrap();
    let ten = shown.get(9).unwrap();
    assert!(!nine.is_empty() && nine.iter().all(|s| s == "9"), "page 9: {nine:?}");
    assert!(!ten.is_empty() && ten.iter().all(|s| s == "10"), "page 10: {ten:?}");
    assert_eq!(shown.iter().map(Vec::len).sum::<usize>(), 900, "every field drawn once");
    assert_contiguous(&ranges, d.para(StoryRef::Body, &Path::top(8)).map(|p| p.len()).unwrap_or(0));
    // No line overflows its column with the wider results: each ends with the space after a field
    // (which may hang), so the field before it ends within the line's right edge.
    for (pi, page) in l.pages.iter().enumerate() {
        for it in &page.items {
            let Placed::Lines { story: StoryRef::Body, path, para, l0, l1, .. } = it else { continue };
            if path.0 != [8] {
                continue;
            }
            for line in para.lines.get(*l0..*l1).unwrap_or(&[]) {
                let ink = line.xs.len().checked_sub(2).and_then(|k| line.xs.get(k)).copied().unwrap_or(0.0);
                assert!(ink <= line.right + 0.5, "page {}: a line runs to {ink} past its right edge {}", pi + 1, line.right);
            }
        }
    }
}

/// A footnote's PAGE field, referenced from the part of a paragraph on its second page,
/// shows the page the footnote is on (the paragraph's own page map doesn't leak into it).
#[test]
fn footnote_page_field_from_a_split_paragraph_shows_its_page() {
    let long = "words that fill the page ".repeat(160);
    let mut d = page_field_doc(0, &["Head", &long, "Tail"]);
    let end = d.end_of(StoryRef::Body);
    // A custom mark, so the note marks aren't mistaken for page numbers.
    let id = d.add_part(
        doc4me_doc::PartKind::Footnote,
        vec![doc4me_doc::para_block(doc4me_doc::Paragraph::with_text("Note on page ", Default::default()))],
    );
    d.insert_object(&end, InlineObject::NoteRef { kind: doc4me_doc::para::NoteKind::Footnote, id, custom: "*".into() }, &Default::default()).unwrap();
    let note = d.para_mut(StoryRef::Part(id), &Path::top(0)).unwrap();
    let n = note.len();
    note.insert_object(
        n,
        InlineObject::Field { instr: "PAGE".into(), result: String::new(), locked: false, dirty: false, code: false, form: Default::default() },
        &Default::default(),
    )
    .unwrap();
    let l = lay(&d);
    assert_eq!(l.pages.len(), 2, "the paragraph runs onto a second page");
    // The PAGE results drawn in `story`, by page (not the "*" note marks).
    let fields_in = |story: StoryRef| -> Vec<(usize, String)> {
        let mut out = Vec::new();
        for (pi, page) in l.pages.iter().enumerate() {
            for it in page.items.iter().chain(page.footer.iter()) {
                let Placed::Lines { story: s, para, l0, l1, .. } = it else { continue };
                let (Some(f), Some(e)) = (para.lines.get(*l0), l1.checked_sub(1).and_then(|k| para.lines.get(k))) else { continue };
                if *s != story {
                    continue;
                }
                out.extend(para.shown.iter().filter(|x| x.0 >= f.c0 && x.0 < e.c1 && x.1 != "*").map(|x| (pi, x.1.clone())));
            }
        }
        out
    };
    let body = fields_in(StoryRef::Body);
    assert_eq!(body.first(), Some(&(0, "1".to_string())), "{body:?}");
    assert!(body.iter().all(|(pi, t)| *t == (pi + 1).to_string()), "{body:?}");
    assert_eq!(body.last().map(|x| x.0), Some(1), "{body:?}");
    let in_note = fields_in(StoryRef::Part(id));
    assert_eq!(in_note, [(1, "2".to_string())], "the note is on page 2 and says so");
}

/// A body PAGE field shows the page number in the section's number format, as Word does (a
/// cardinal-text section shows "one"), and `\*` overrides it.
#[test]
fn body_page_field_uses_the_section_number_format() {
    let mut d = Document::from_text("Page \nPage ");
    d.last_section.page_num_format = doc4me_doc::section::NumFormat::CardinalText;
    for (i, instr) in ["PAGE", "PAGE \\* Upper"].into_iter().enumerate() {
        let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
        let off = p.len();
        let field =
            InlineObject::Field { instr: instr.into(), result: "1".into(), locked: false, dirty: false, code: false, form: Default::default() };
        p.insert_object(off, field, &Default::default()).unwrap();
    }
    let l = lay(&d);
    let shown: Vec<String> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| if let Placed::Lines { para, .. } = it { Some(para.shown.iter().map(|x| x.1.clone()).collect::<String>()) } else { None })
        .collect();
    assert_eq!(shown, ["one", "ONE"], "{shown:?}");
}

#[test]
fn reflow_page_field_uses_the_current_section_number_format() {
    let mut d = Document::from_text("First section\nSecond section");
    let first = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
    d.last_section.page_num_format = doc4me_doc::section::NumFormat::CardinalText;
    let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    let off = p.len();
    p.insert_object(
        off,
        InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: Default::default() },
        &Default::default(),
    )
    .unwrap();

    for view in [ViewMode::Web, ViewMode::Draft, ViewMode::Read, ViewMode::Outline] {
        let mut cache = LayoutCache::new();
        let layout = layout(&d, &mut cache, &LayoutOptions { view, ..Default::default() });
        let shown: Vec<_> = layout
            .pages
            .iter()
            .flat_map(|page| {
                page.items.iter().filter_map(move |item| {
                    if let Placed::Lines { para, path, .. } = item {
                        (path == &Path::top(1)).then(|| (page.number, para.shown.iter().map(|x| x.1.as_str()).collect::<String>()))
                    } else {
                        None
                    }
                })
            })
            .collect();
        assert!(!shown.is_empty(), "{view:?}: no second-section text");
        for (number, text) in shown {
            let expected = doc4me_doc::section::NumFormat::CardinalText.format(number).to_lowercase();
            assert!(text.ends_with(&expected), "{view:?}, page {number}: {text:?}, expected {expected:?}");
        }
    }
}

/// A PAGE field in a table that opens the body uses the section's number format too: the table
/// is placed without the paragraph path that sets it.
#[test]
fn table_cell_page_field_uses_the_section_number_format() {
    use doc4me_doc::Table;
    let mut d = Document::from_text("after");
    d.last_section.page_num_format = doc4me_doc::section::NumFormat::CardinalText;
    let mut t = Table::new(1, 1, 200.0);
    let mut p = doc4me_doc::Paragraph::with_text("", Default::default());
    let field = InlineObject::Field { instr: "PAGE".into(), result: "1".into(), locked: false, dirty: false, code: false, form: Default::default() };
    p.insert_object(0, field, &Default::default()).unwrap();
    if let Some(c) = t.rows.first_mut().and_then(|r| r.cells.first_mut()) {
        c.blocks = vec![para_block(p)];
    }
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    let l = lay(&d);
    let shown: String = l.pages[0]
        .items
        .iter()
        .filter_map(|it| {
            if let Placed::Lines { para, path, .. } = it {
                (path.0.len() > 1).then(|| para.shown.iter().map(|x| x.1.clone()).collect::<String>())
            } else {
                None
            }
        })
        .collect();
    assert_eq!(shown, "one");
}

/// Page totals in the body show the document's page count (the stale cached result is
/// ignored), on every page, like the same fields in the footer.
#[test]
fn shared_section_page_totals() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    #[derive(Clone, Copy)]
    enum FieldPlace {
        BodyAndFooter,
        FooterOnly,
    }

    for place in [FieldPlace::BodyAndFooter, FieldPlace::FooterOnly] {
        let mut doc = Document::from_text("A\nB shared\nB second\nC");
        let field = |instr: &str| InlineObject::Field {
            instr: instr.into(),
            result: "999".into(),
            locked: false,
            dirty: true,
            code: false,
            form: Default::default(),
        };
        let mut footer = Paragraph::new();
        for instr in ["PAGE", "SECTIONPAGES"] {
            footer.insert_object(footer.len(), field(instr), &Default::default()).unwrap();
        }
        let id = doc.add_part(doc4me_doc::PartKind::Footer, vec![doc4me_doc::para_block(footer)]);
        for index in 0..4 {
            let p = doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap();
            p.props.line_spacing = Some(LineSpacing::Exactly(12.0));
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p.props.page_break_before = Some(index == 2);
            if matches!(place, FieldPlace::BodyAndFooter) {
                for instr in ["PAGE", "SECTIONPAGES"] {
                    p.insert_object(p.len(), field(instr), &Default::default()).unwrap();
                }
            }
        }
        for (index, start) in [(0, SectionStart::NextPage), (2, SectionStart::Continuous)] {
            let mut section = SectionProps { start, ..Default::default() };
            section.footers.default = Some(id);
            doc.para_mut(StoryRef::Body, &Path::top(index)).unwrap().section = Some(Box::new(section));
        }
        doc.last_section.start = SectionStart::NextPage;
        doc.last_section.footers.default = Some(id);
        let laid = lay(&doc);
        assert_eq!(laid.pages.len(), 3);
        assert_eq!(laid.pages.iter().map(|p| p.section).collect::<Vec<_>>(), [0, 1, 2]);
        let shown = |items: &[Placed]| {
            items
                .iter()
                .flat_map(|item| match item {
                    Placed::Lines { para, .. } => para.shown.iter().map(|s| s.1.clone()).collect::<Vec<_>>(),
                    _ => Vec::new(),
                })
                .collect::<Vec<_>>()
        };
        for (page, expected) in laid.pages.iter().zip([["1", "1"], ["2", "2"], ["3", "1"]]) {
            assert_eq!(shown(&page.footer), expected);
        }
        if matches!(place, FieldPlace::BodyAndFooter) {
            for (page, expected) in laid.pages.iter().zip([vec!["1", "1", "1", "2"], vec!["2", "2"], vec!["3", "1"]]) {
                assert_eq!(shown(&page.items), expected);
            }
        }
    }
}

/// Bookmarks in the second half of a paragraph split over two pages, in a table cell and in a
/// section numbered in roman numerals are found on the page and in the format they land in.
#[test]
fn page_references_find_bookmarks_in_split_paragraphs_tables_and_roman_sections() {
    // One long paragraph over two pages, marked at its start and its end.
    let mut d = Document::from_text(&"Long paragraph text running on. ".repeat(130));
    let n = d.para(StoryRef::Body, &Path::top(0)).unwrap().len();
    mark(&mut d, &Path::top(0), n, "End");
    mark(&mut d, &Path::top(0), 0, "Start");
    page_ref_footer(&mut d, &["Start", "End"]);
    let l = lay(&d);
    assert_eq!(l.pages.len(), 2, "the paragraph runs over two pages");
    assert_eq!(footer_shown(&l), ["1/2", "1/2"]);

    // A table cell on the second page.
    let mut d = Document::from_text("First\nSecond");
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
    d.insert_block(StoryRef::Body, &Path::top(2), Block::Table(doc4me_doc::Table::new(1, 1, 300.0))).unwrap();
    let cell = Path(vec![2, 0, 0, 0]);
    d.para_mut(StoryRef::Body, &cell).unwrap().insert_text(0, "In a cell", &Default::default()).unwrap();
    mark(&mut d, &cell, 0, "Cell");
    page_ref_footer(&mut d, &["Cell"]);
    assert_eq!(footer_shown(&lay(&d)), ["2", "2"]);

    // The second section numbers its pages in lower-case roman numerals.
    let mut d = Document::from_text("Arabic\nRoman 1\nRoman 2");
    d.para_mut(StoryRef::Body, &Path::top(2)).unwrap().props.page_break_before = Some(true);
    let n = d.para(StoryRef::Body, &Path::top(2)).unwrap().len();
    mark(&mut d, &Path::top(2), n, "End");
    let first = d.last_section.clone();
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
    d.last_section.page_num_start = Some(1);
    d.last_section.page_num_format = doc4me_doc::section::NumFormat::LowerRoman;
    page_ref_footer(&mut d, &["End"]);
    assert_eq!(footer_shown(&lay(&d)), ["", "ii", "ii"], "the first section has no footer of its own");

    // Two bookmarks of the same name: the first in the document counts.
    let mut d = Document::from_text("First\nSecond");
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
    mark(&mut d, &Path::top(1), 0, "Twice");
    mark(&mut d, &Path::top(0), 0, "Twice");
    page_ref_footer(&mut d, &["Twice"]);
    assert_eq!(footer_shown(&lay(&d)), ["1", "1"]);
}

/// A text box in a footer resolves its page references; one in the body keeps its result.
#[test]
fn page_references_in_footer_text_boxes_are_resolved() {
    use doc4me_doc::para::{Float, ShapeKind, Wrap};
    let text_box = |d: &mut Document| {
        let mut p = Paragraph::new();
        let field = InlineObject::Field {
            instr: "PAGEREF End".into(),
            result: "9".into(),
            locked: false,
            dirty: false,
            code: false,
            form: Default::default(),
        };
        p.insert_object(0, field, &Default::default()).unwrap();
        let story = d.add_part(PartKind::TextBox, vec![para_block(p)]);
        InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: 100.0,
            h: 40.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float: Float { wrap: Wrap::Inline, ..Default::default() },
            story: Some(story),
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        }
    };
    let box_text = |l: &DocLayout, story: Option<u32>| -> Vec<String> {
        l.pages
            .iter()
            .flat_map(|p| p.items.iter().chain(&p.footer))
            .flat_map(|it| match it {
                Placed::Lines { story: StoryRef::Part(id), para, .. } if Some(*id) == story => para.shown.iter().map(|s| s.1.clone()).collect(),
                _ => vec![],
            })
            .collect()
    };
    let mut d = Document::from_text("First\nSecond");
    d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
    let n = d.para(StoryRef::Body, &Path::top(1)).unwrap().len();
    mark(&mut d, &Path::top(1), n, "End");
    let in_footer = text_box(&mut d);
    let footer_box = in_footer.text_box();
    let mut fp = Paragraph::with_text("Footer ", Default::default());
    let n = fp.len();
    fp.insert_object(n, in_footer, &Default::default()).unwrap();
    let id = d.add_part(PartKind::Footer, vec![para_block(fp)]);
    d.last_section.footers.default = Some(id);
    let in_body = text_box(&mut d);
    let body_box = in_body.text_box();
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(0, in_body, &Default::default()).unwrap();
    let l = lay(&d);
    assert!(box_text(&l, footer_box).iter().all(|t| t == "2") && !box_text(&l, footer_box).is_empty(), "{:?}", box_text(&l, footer_box));
    assert_eq!(box_text(&l, body_box), ["9"]);
}

/// A letter per section, each restarting its page numbers, with "Page X of Y" in its footer
/// where Y is a `PAGEREF` to a bookmark at the letter's end (how mail-merged letters count their
/// own pages). The footer shows each letter's last page, not the file's stale result.
#[test]
fn page_references_in_footers_show_their_bookmarks_page() {
    let field = |instr: &str| InlineObject::Field {
        instr: instr.into(),
        result: "9".into(),
        locked: false,
        dirty: false,
        code: false,
        form: Default::default(),
    };
    let footer = |d: &mut Document, mark: &str| {
        let mut p = Paragraph::with_text("Page  of ", Default::default());
        p.insert_object(5, field("PAGE"), &Default::default()).unwrap();
        let n = p.len();
        p.insert_object(n, field(&format!("PAGEREF {mark} \\* Arabic \\* MERGEFORMAT")), &Default::default()).unwrap();
        d.add_part(PartKind::Footer, vec![para_block(p)])
    };
    let mut d = Document::from_text("Letter A 1\nLetter A 2\nLetter A 3\nLetter B 1\nLetter B 2");
    let (fa, fb) = (footer(&mut d, "End_A"), footer(&mut d, "End_B"));
    for i in [1, 2, 4] {
        d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.page_break_before = Some(true);
    }
    for (i, mark) in [(2, "End_A"), (4, "End_B")] {
        let p = d.para_mut(StoryRef::Body, &Path::top(i)).unwrap();
        let n = p.len();
        p.insert_object(n, InlineObject::BookmarkStart { name: mark.into() }, &Default::default()).unwrap();
    }
    let restart = |id| SectionProps {
        page_num_start: Some(1),
        footers: doc4me_doc::section::HeaderSet { default: Some(id), ..Default::default() },
        ..d.last_section.clone()
    };
    let (a, b) = (restart(fa), restart(fb));
    d.para_mut(StoryRef::Body, &Path::top(2)).unwrap().section = Some(Box::new(a));
    d.last_section = b;
    let shown = |l: &DocLayout| -> Vec<String> {
        l.pages
            .iter()
            .map(|p| {
                p.footer
                    .iter()
                    .flat_map(|it| if let Placed::Lines { para, .. } = it { para.shown.iter().map(|s| s.1.clone()).collect() } else { vec![] })
                    .collect::<Vec<_>>()
                    .join("/")
            })
            .collect()
    };
    let mut cache = LayoutCache::new();
    let l = layout(&d, &mut cache, &LayoutOptions::default());
    assert_eq!(shown(&l), ["1/3", "2/3", "3/3", "1/2", "2/2"]);
    // The bookmark moves to the letter's first page: only the reference changes, and the
    // footers laid out before (same page, same totals) aren't reused.
    let last = d.para_mut(StoryRef::Body, &Path::top(4)).unwrap();
    let n = last.len();
    last.delete(n - '\u{FFFC}'.len_utf8(), n).unwrap();
    let first = d.para_mut(StoryRef::Body, &Path::top(3)).unwrap();
    let n = first.len();
    first.insert_object(n, InlineObject::BookmarkStart { name: "End_B".into() }, &Default::default()).unwrap();
    assert_eq!(shown(&layout(&d, &mut cache, &LayoutOptions::default())), ["1/3", "2/3", "3/3", "1/1", "2/1"]);
    // In the body, a page reference keeps its result until fields are updated.
    let mut body = Document::from_text("Intro\nSee page ");
    let p = body.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p.insert_object(0, InlineObject::BookmarkStart { name: "Intro".into() }, &Default::default()).unwrap();
    let p = body.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    let n = p.len();
    p.insert_object(n, field("PAGEREF Intro"), &Default::default()).unwrap();
    // The footer's reference to the same bookmark is resolved.
    let mut fp = Paragraph::new();
    fp.insert_object(0, field("PAGEREF Intro"), &Default::default()).unwrap();
    let id = body.add_part(PartKind::Footer, vec![para_block(fp)]);
    body.last_section.footers.default = Some(id);
    let l = lay(&body);
    assert_eq!(footer_shown(&l), ["1"]);
    let texts: Vec<String> = l.pages[0]
        .items
        .iter()
        .flat_map(|it| if let Placed::Lines { para, .. } = it { para.shown.iter().map(|s| s.1.clone()).collect() } else { vec![] })
        .collect();
    assert_eq!(texts, ["9"]);
}
