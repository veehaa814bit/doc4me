//! Lookups that once rescanned the page, the paragraph or the document for every item they
//! looked up (#3692, #3706): an input 8x the size must cost about 8x as much, not 64x.

use super::tests::{SCALE, cost_ratio, layout_time_ratio};
use super::*;
use doc4me_doc::para::Run;
use doc4me_doc::{Pos, Table};

fn lay(d: &Document, opts: &LayoutOptions) -> DocLayout {
    layout(d, &mut LayoutCache::new(), opts)
}

fn assert_linear(what: &str, (t1, tk, ratio): (f64, f64, f64)) {
    eprintln!("{what}: t(n) {t1:.4} s, t(8n) {tk:.4} s, ratio {ratio:.1}");
    // Quadratic work shows as about 64x. Doc4Me's `CharProps` is larger than WordCraft's, so the
    // big input's runs fall out of the cache and a linear walk measures up to about 26x here.
    assert!(ratio < 32.0, "{what}: 8x the input took {ratio:.1}x the time ({t1:.4} s → {tk:.4} s): not linear");
}

/// [`cost_ratio`] of `f(big)` against `f(small)`, each repeated `reps` times so the timings are
/// long against the clock's tick.
fn ratio_of<T>(reps: usize, small: &T, big: &T, f: impl Fn(&T)) -> (f64, f64, f64) {
    cost_ratio(SCALE, || (0..reps).for_each(|_| f(small)), || (0..reps).for_each(|_| f(big)))
}

/// The first laid-out body paragraph on page 0.
fn first_para(l: &DocLayout) -> Option<&ParaLayout> {
    l.pages.first()?.items.iter().find_map(|it| match it {
        Placed::Lines { para, story: StoryRef::Body, .. } => Some(para.as_ref()),
        _ => None,
    })
}

/// Finding 29: proofing text found each character's run from the paragraph's first run.
#[test]
fn proof_text_walks_the_runs_once() {
    // One run per character, every other one deleted.
    let para = |n: usize| {
        let mut p = Paragraph::with_text(&"a".repeat(n), CharProps::default());
        p.runs = (0..n).map(|i| Run { len: 1, props: CharProps { del: (i % 2 == 1).then_some(0), ..Default::default() } }).collect();
        p
    };
    assert_eq!(para::proof_text(&para(5)), "a\u{1}a\u{1}a");
    let (small, big) = (para(50_000), para(SCALE * 50_000));
    assert_linear("proof_text", ratio_of(8, &small, &big, |p| drop(std::hint::black_box(para::proof_text(p)))));
}

/// A right-to-left paragraph whose one line holds `n` hidden letters: caret offsets with no width.
fn bidi_hidden(n: usize) -> Document {
    let head = "سلام ";
    let mut d = Document::from_text(&format!("{head}{} world", "x".repeat(n)));
    let at = Pos::body(0, 0);
    d.format_paragraphs(&at, &at, &|p| p.bidi = Some(true)).unwrap();
    d.format_range(&Pos::body(0, head.len()), &Pos::body(0, head.len() + n), &|c| c.hidden = Some(true)).unwrap();
    d
}

/// Finding 5: a click on a bidirectional line and a visual caret step measured every caret
/// offset from the line's first cluster.
#[test]
fn bidi_clicks_and_caret_steps_take_linear_time() {
    let opts = LayoutOptions { show_hidden: false, ..Default::default() };
    let (ds, db) = (bidi_hidden(5000), bidi_hidden(SCALE * 5000));
    let (ls, lb) = (lay(&ds, &opts), lay(&db, &opts));
    let (Some(ps), Some(pb)) = (first_para(&ls), first_para(&lb)) else { panic!("no paragraph") };
    assert_eq!(pb.lines.len(), 1, "the hidden letters stay on one line");
    let ratio = ratio_of(32, &(ps, &ls), &(pb, &lb), |(p, l)| {
        std::hint::black_box(p.off_at_x(0, 1.0));
        std::hint::black_box(l.visual_step(&Pos::body(0, 0), true, 0));
    });
    assert_linear("bidi hit test", ratio);
}

/// The carets of a line walked in one pass are where `x_of` puts each of them, on bidirectional
/// and left-to-right lines alike.
#[test]
fn line_carets_match_x_of() {
    let docs = [bidi_hidden(20), Document::from_text("Plain left-to-right text, long enough to wrap. ".repeat(6).as_str()), {
        let mut d = Document::from_text("سلام world 123 دنیا (مرحبا) end");
        let at = Pos::body(0, 0);
        d.format_paragraphs(&at, &at, &|p| p.bidi = Some(true)).unwrap();
        d
    }];
    for d in &docs {
        for show_hidden in [false, true] {
            let l = lay(d, &LayoutOptions { show_hidden, ..Default::default() });
            let Some(p) = first_para(&l) else { panic!("no paragraph") };
            for li in 0..p.lines.len() {
                let want: Vec<_> = p.line_offsets(li).into_iter().map(|off| (off, p.x_of(li, off))).collect();
                assert!(!want.is_empty());
                assert_eq!(p.line_carets(li), want, "line {li}");
            }
        }
    }
}

/// Finding 3: autofitting a table counted its grid's columns again for every spanning cell.
#[test]
fn autofit_tables_with_a_spanning_cell_in_every_row_lay_out_in_linear_time() {
    let doc = |n: usize| {
        let mut t = Table::new(n, 3, 468.0);
        for row in &mut t.rows {
            row.cells.truncate(2);
            if let Some(c) = row.cells.first_mut() {
                c.props.span = 2;
            }
        }
        let mut d = Document::from_text("x");
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
        d
    };
    assert_linear("spanning cells", layout_time_ratio(doc, 400, &LayoutOptions::default()));
}

/// Finding 13: each section's headers and footers were found by walking back through the
/// sections before it, for every section and again for every page.
#[test]
fn headers_inherited_through_many_sections_lay_out_in_linear_time() {
    let doc = |n: usize| {
        let mut d = Document::from_text(&vec!["x"; n].join("\n"));
        let head = d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(Paragraph::with_text("Head", CharProps::default()))]);
        for i in 0..n.saturating_sub(1) {
            let mut s = SectionProps { start: SectionStart::Continuous, ..Default::default() };
            if i == 0 {
                s.headers.default = Some(head);
            }
            d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().section = Some(Box::new(s));
        }
        d.last_section.start = SectionStart::Continuous;
        d
    };
    // Every page shows the first section's header.
    let l = lay(&doc(200), &LayoutOptions::default());
    assert!(l.pages.iter().all(|p| !p.header.is_empty()), "the header is inherited");
    assert_linear("sections", layout_time_ratio(doc, 2000, &LayoutOptions::default()));
}

/// `n` words, each inserted by its own author, at a size that fits them all on the first page.
fn tracked_words(n: usize) -> Document {
    let mut d = Document::from_text("x");
    let p = Paragraph {
        text: "word ".repeat(n),
        runs: (0..n).map(|i| Run { len: 5, props: CharProps { ins: u32::try_from(i).ok(), size: Some(1.0), ..Default::default() } }).collect(),
        ..Paragraph::with_text("", CharProps::default())
    };
    d.body = vec![doc4me_doc::para_block(p)];
    d.revisions = (0..n).map(|i| doc4me_doc::Revision::new(doc4me_doc::RevisionKind::Insert, format!("Author {i}"), "")).collect();
    d
}

/// Finding 30 (#3706): every tracked run ranked its author among all the document's revisions.
#[test]
fn drawing_tracked_changes_by_many_authors_takes_linear_time() {
    let (ds, db) = (tracked_words(1000), tracked_words(SCALE * 1000));
    let (ls, lb) = (lay(&ds, &LayoutOptions::default()), lay(&db, &LayoutOptions::default()));
    let opts = display::DisplayOptions { markup: true, ..Default::default() };
    assert_eq!(lb.pages.len(), 1);
    let ratio = ratio_of(4, &(&ds, &ls), &(&db, &lb), |(d, l)| drop(std::hint::black_box(display::page_display(d, &l.pages[0], &opts))));
    assert_linear("tracked runs", ratio);
}

/// Each author keeps the colour of their first revision's place among the authors.
#[test]
fn tracked_changes_colour_by_author_in_order_of_appearance() {
    let mut d = tracked_words(3);
    // Words 0 and 2 by Ana, word 1 by Ben: Ana first, Ben second.
    for (r, a) in d.revisions.iter_mut().zip(["Ana", "Ben", "Ana"]) {
        r.author = a.into();
    }
    let l = lay(&d, &LayoutOptions::default());
    let opts = display::DisplayOptions { markup: true, ..Default::default() };
    let colours: Vec<_> = display::page_display(&d, &l.pages[0], &opts)
        .into_iter()
        .filter_map(|i| if let display::Draw::Glyphs { color, .. } = i { Some(color) } else { None })
        .collect();
    let (ana, ben) = (display::revision_color(0), display::revision_color(1));
    assert_ne!(ana, ben);
    assert_eq!(colours, [ana, ben, ana]);
}

/// Finding 30 (#3706): every comment balloon ranked its author among all the comments.
#[test]
fn balloons_for_many_authors_lay_out_in_linear_time() {
    let doc = |n: usize| {
        let mut d = Document::from_text(&"word ".repeat(n));
        for i in (0..n).rev() {
            let part = d.add_part(doc4me_doc::PartKind::Comment, vec![doc4me_doc::para_block(Paragraph::with_text("c", CharProps::default()))]);
            let id = u32::try_from(i).unwrap();
            d.comments.insert(id, doc4me_doc::Comment { author: format!("Author {i}"), part, ..Default::default() });
            let p = CharProps::default();
            d.insert_object(&Pos::body(0, 5 * i + 4), InlineObject::CommentEnd { id }, &p).unwrap();
            d.insert_object(&Pos::body(0, 5 * i), InlineObject::CommentStart { id }, &p).unwrap();
        }
        d
    };
    let opts = LayoutOptions { comment_balloons: true, ..Default::default() };
    assert_linear("comment balloons", layout_time_ratio(doc, 120, &opts));
}

/// [`assert_linear`] for `f` on `make(SCALE * n)` against `make(n)`, each repeated `reps` times.
fn assert_linear_on<T>(what: &str, reps: usize, n: usize, make: impl Fn(usize) -> T, f: impl Fn(&T)) {
    assert_linear(what, ratio_of(reps, &make(n), &make(SCALE * n), f));
}

/// [`assert_linear`] for laying out `doc(n)`.
fn assert_layout_linear(what: &str, n: usize, doc: impl Fn(usize) -> Document, opts: &LayoutOptions) {
    assert_linear(what, layout_time_ratio(doc, n, opts));
}

/// A header of `n` short paragraphs.
fn tall_header(n: usize) -> (Document, u32) {
    let mut d = Document::from_text("Body");
    let paras = (0..n).map(|i| doc4me_doc::para_block(Paragraph::with_text(&format!("h{i}"), CharProps::default()))).collect();
    let id = d.add_part(doc4me_doc::PartKind::Header, paras);
    d.last_section.headers.default = Some(id);
    (d, id)
}

/// Selecting across a header looked through the whole page for each paragraph.
#[test]
fn selecting_a_long_header_takes_linear_time() {
    // The header laid out, and the selection from its first paragraph to its last.
    let laid = |n: usize| {
        let (d, id) = tall_header(n);
        let l = lay(&d, &LayoutOptions::default());
        let ends = (Pos::new(StoryRef::Part(id), Path::top(0), 0), Pos::new(StoryRef::Part(id), Path::top(n - 1), 2));
        (d, l, ends)
    };
    let (d, l, (a, b)) = laid(SCALE * 300);
    assert!(l.selection_rects(&d, &a, &b, 0).len() >= SCALE * 300, "a rectangle per paragraph");
    assert_linear_on("header selection", 10, 300, laid, |(d, l, (a, b))| drop(std::hint::black_box(l.selection_rects(d, a, b, 0))));
}

/// An endnote of `n` paragraphs, a few lines each, continued over many pages.
fn long_endnote(n: usize) -> (Document, u32) {
    let mut d = Document::from_text("Body");
    // One huge letter to a paragraph, one line high enough for a page, so the pages are as many as
    // the paragraphs and each paragraph costs next to nothing.
    let huge = CharProps { size: Some(400.0), ..Default::default() };
    let paras = (0..n).map(|_| doc4me_doc::para_block(Paragraph::with_text("n", huge.clone()))).collect();
    let id = d.add_part(doc4me_doc::PartKind::Endnote, paras);
    let r = InlineObject::NoteRef { kind: doc4me_doc::para::NoteKind::Endnote, id, custom: String::new() };
    d.insert_object(&Pos::body(0, 4), r, &Default::default()).unwrap();
    (d, id)
}

/// Selecting across an endnote over many pages probed the pages from the first for each
/// paragraph (paragraphs x pages).
#[test]
fn selecting_a_long_endnote_takes_linear_time() {
    let laid = |n: usize| {
        let (d, id) = long_endnote(n);
        let l = lay(&d, &LayoutOptions::default());
        let ends = (Pos::new(StoryRef::Part(id), Path::top(0), 0), Pos::new(StoryRef::Part(id), Path::top(n - 1), 2));
        (d, l, ends)
    };
    let (d, l, (a, b)) = laid(SCALE * 20);
    assert!(l.pages.len() >= SCALE * 20 / 2, "the endnote runs over many pages: {}", l.pages.len());
    assert!(l.selection_rects(&d, &a, &b, 0).len() >= SCALE * 20, "a rectangle per paragraph");
    assert_linear_on("endnote selection", 50, 20, laid, |(d, l, (a, b))| drop(std::hint::black_box(l.selection_rects(d, a, b, 0))));
}

/// One paragraph of `n` lines (a line break after each word), so it runs over many pages.
fn many_lines(n: usize) -> Document {
    let mut d = Document::from_text("");
    d.body = vec![doc4me_doc::para_block(Paragraph::with_text(&"x\n".repeat(n), CharProps::default()))];
    d
}

/// The piece of a long paragraph on each page looked through every line of the paragraph for the
/// pictures and shapes to draw with it.
#[test]
fn a_paragraph_over_many_pages_lays_out_in_linear_time() {
    let pages = lay(&many_lines(SCALE * 400), &LayoutOptions::default()).pages.len();
    assert!(pages > 40, "the paragraph runs over many pages: {pages}");
    assert_layout_linear("a paragraph over many pages", 400, many_lines, &LayoutOptions::default());
}

/// A table of `n` rows of 60 cells, each row exactly half a point high, so every cell clips its
/// (empty) paragraph and the whole table fits on the first page.
fn clipped_table(n: usize) -> Document {
    let mut t = Table::new(n, 60, 468.0);
    for row in &mut t.rows {
        row.props.height = Some(0.5);
        row.props.height_rule = HeightRule::Exact;
    }
    let mut d = Document::from_text("x");
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(t)).unwrap();
    d
}

/// Drawing a line in a clipped cell looked through every clipped cell on the page.
#[test]
fn drawing_many_clipped_cells_takes_linear_time() {
    let laid = |n: usize| {
        let d = clipped_table(n);
        let l = lay(&d, &LayoutOptions::default());
        (d, l)
    };
    let opts = display::DisplayOptions::default();
    let draw = |(d, l): &(Document, DocLayout)| l.pages.first().map(|p| display::page_display(d, p, &opts)).unwrap_or_default();
    let clips = draw(&laid(SCALE * 16)).iter().filter(|i| matches!(i, display::Draw::Clip { .. })).count();
    assert_eq!(clips, SCALE * 16 * 60, "every cell's line is clipped, all on the first page");
    assert_linear_on("clipped cells", 2, 16, laid, |dl| drop(std::hint::black_box(draw(dl))));
}

/// A paragraph of a decimal tab at 200 pt followed by `text`.
fn after_decimal_tab(text: &str) -> Document {
    use doc4me_doc::props::{TabAlign, TabStop};
    let mut d = Document::from_text(&format!("\t{text}"));
    let at = Pos::body(0, 0);
    d.format_paragraphs(&at, &at, &|p| p.tabs = Some(vec![TabStop { pos: 200.0, align: TabAlign::Decimal, leader: Default::default() }])).unwrap();
    d
}

/// The text after a decimal tab was looked at again from the tab for its '.' after each of its
/// clusters, so a long run of clusters without a '.' (soft hyphens take no room, so they stay on
/// one line) took quadratic time.
#[test]
fn text_after_a_decimal_tab_is_looked_at_once() {
    let opts = LayoutOptions::default();
    // The text after the tab still ends at the stop, where it ended before.
    let l = lay(&after_decimal_tab("12.5"), &opts);
    let (Some(end), Some(start)) = (l.caret(&Pos::body(0, 5)), l.caret(&Pos::body(0, 0))) else { panic!("no carets") };
    assert!((end.x - start.x - 200.0).abs() < 1.0, "the text ends at the stop: {} from {}", end.x, start.x);
    assert_layout_linear("decimal tab", 2000, |n| after_decimal_tab(&format!("1{}", "\u{AD}".repeat(n))), &opts);
    // Quadratic work that is cheap for each cluster stays under the limit at this size (the line
    // moved at every other cluster measured 29x); 32 000 clusters against 4 000 show it as 39x.
    assert_layout_linear("long decimal tab", 4000, |n| after_decimal_tab(&format!("1{}", "\u{AD}".repeat(n))), &opts);
}

/// A table whose first column is vertically merged in groups of five rows laid out the
/// whole table again for every merge that crossed a page break, taking quadratic time.
#[test]
fn grouped_vertical_merges_across_page_breaks_lay_out_in_linear_time() {
    use doc4me_doc::props::{TextDirection, VAlign, VMerge};
    let opts = LayoutOptions::default();
    let grouped = |n: usize, valign: VAlign, dir: TextDirection| {
        let mut t = Table::new(n, 2, 468.0);
        for (i, row) in t.rows.iter_mut().enumerate() {
            row.props.height = Some(40.0);
            row.props.height_rule = HeightRule::Exact;
            let start = i % 5 == 0;
            row.cells[0].props.vmerge = if start { VMerge::Restart } else { VMerge::Continue };
            if start {
                row.cells[0].props.valign = Some(valign);
                row.cells[0].props.text_direction = dir;
                row.cells[0].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("Group", CharProps::default()))];
            }
            row.cells[1].blocks = vec![doc4me_doc::para_block(Paragraph::with_text("item", CharProps::default()))];
        }
        let mut d = Document::from_text("before");
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
        d
    };
    let pages = lay(&grouped(SCALE * 80, VAlign::Center, TextDirection::Horizontal), &opts).pages.len();
    assert!(pages > 30, "the grouped table spans many pages: {pages}");
    for (name, valign, dir) in [
        ("grouped vertical merges (top)", VAlign::Top, TextDirection::Horizontal),
        ("grouped vertical merges (center)", VAlign::Center, TextDirection::Horizontal),
        ("grouped vertical merges (turned)", VAlign::Bottom, TextDirection::Up),
    ] {
        assert_layout_linear(name, 80, |n| grouped(n, valign, dir), &opts);
    }
}

/// Draws every item of the first page on its own, as the PDF export does.
fn draw_items((d, l): &(Document, DocLayout), opts: &display::DisplayOptions) -> usize {
    let Some(p) = l.pages.first() else { return 0 };
    let shown = display::ItemDisplay::new(d, p);
    p.header.iter().chain(&p.footer).chain(&p.items).map(|it| std::hint::black_box(shown.draws(it, opts)).len()).sum()
}

/// The PDF export draws a page one item at a time: each line in a clipped cell collected the page's
/// clipped cells again (WordCraft #3866).
#[test]
fn drawing_items_one_by_one_collects_the_clipped_cells_once() {
    let laid = |n: usize| {
        let d = clipped_table(n);
        let l = lay(&d, &LayoutOptions::default());
        (d, l)
    };
    let opts = display::DisplayOptions::default();
    assert_linear_on("clipped cells, items one by one", 2, 16, laid, |dl| {
        std::hint::black_box(draw_items(dl, &opts));
    });
}

/// Each line of a warped text box looked for the box's other lines on the whole page.
#[test]
fn drawing_a_warped_boxs_lines_one_by_one_finds_them_once() {
    use doc4me_doc::para::{Anchor, Float, ShapeKind, Wrap};
    let laid = |n: usize| {
        let mut d = Document::from_text("Under the box.");
        let line = |_| {
            let mut p = Paragraph::with_text("w", CharProps { size: Some(1.0), ..Default::default() });
            p.mark.size = Some(1.0);
            (p.props.space_before, p.props.space_after) = (Some(0.0), Some(0.0));
            doc4me_doc::para_block(p)
        };
        let id = d.add_part(doc4me_doc::PartKind::TextBox, (0..n).map(line).collect());
        let shape = InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: 200.0,
            h: 600.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float: Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, ..Default::default() },
            story: Some(id),
            effects: Default::default(),
            freeform: None,
            extra: doc4me_doc::connector::ShapeExtra { warp: doc4me_doc::wordart::TextWarp::new("textChevron"), ..Default::default() },
        };
        d.insert_object(&Pos::body(0, 0), shape, &Default::default()).unwrap();
        let l = lay(&d, &LayoutOptions::default());
        (d, l)
    };
    let lines = laid(SCALE * 30).1.pages[0].items.iter().filter(|it| matches!(it, Placed::Lines { story: StoryRef::Part(_), .. })).count();
    assert!(lines >= SCALE * 30, "the box's lines are all on the page: {lines}");
    let opts = display::DisplayOptions::default();
    // Bent text is drawn once, with its first line.
    let one = laid(5);
    let shown = display::ItemDisplay::new(&one.0, &one.1.pages[0]);
    let art = |it: &Placed| shown.draws(it, &opts).iter().filter(|d| matches!(d, display::Draw::Art { .. })).count();
    let arts: Vec<usize> = one.1.pages[0].items.iter().filter(|it| matches!(it, Placed::Lines { story: StoryRef::Part(_), .. })).map(art).collect();
    assert_eq!(arts, [5, 0, 0, 0, 0]);
    assert_linear_on("a warped box's lines drawn one by one", 4, 30, laid, |dl| {
        std::hint::black_box(draw_items(dl, &opts));
    });
}
