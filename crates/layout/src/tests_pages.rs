//! Page geometry: mirrored margins, headers and footers taller than their margin (also when
//! linked to the previous section), endnotes continuing over pages, and the caret in a footnote
//! continued on the next page.
use super::*;
use doc4me_doc::para::{InlineObject, NoteKind};
use doc4me_doc::{PartKind, Pos, Table, para_block};

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

fn paras(text: &str, n: usize) -> Vec<Arc<Block>> {
    (1..=n).map(|i| para_block(Paragraph::with_text(&format!("{text} {i}"), Default::default()))).collect()
}

/// Top and bottom of the lines of `story` among `items`.
fn extent(items: &[Placed], story: StoryRef) -> Option<(f32, f32)> {
    items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: s, y, para, l0, l1, .. } if *s == story => Some((*y, item_bottom(*y, para, *l0, *l1)?)),
            _ => None,
        })
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}

/// The left edge of the body text on each page.
fn body_left(l: &DocLayout) -> Vec<f32> {
    l.pages
        .iter()
        .map(|p| p.items.iter().find_map(|it| if let Placed::Lines { story: StoryRef::Body, x, .. } = it { Some(*x) } else { None }).unwrap())
        .collect()
}

#[test]
fn mirrored_margins_put_the_inside_margin_toward_the_binding() {
    // #452: inside 108 (plus a 10pt gutter), outside 36. Odd pages: inside on the left; even
    // pages: on the right.
    let mut d = Document::from_text(&"Body line\n".repeat(90));
    d.last_section.margin_left = 108.0;
    d.last_section.margin_right = 36.0;
    d.last_section.gutter = 10.0;
    let plain = body_left(&lay(&d));
    assert!(plain.len() >= 2 && plain.iter().all(|x| (x - 118.0).abs() < 0.01), "not mirrored: {plain:?}");
    d.settings.mirror_margins = true;
    let l = lay(&d);
    let lefts = body_left(&l);
    for (i, (x, p)) in lefts.iter().zip(&l.pages).enumerate() {
        let want = if p.number % 2 == 1 { 118.0 } else { 36.0 };
        assert!((x - want).abs() < 0.01, "page {i} (number {}): text at {x}, want {want}", p.number);
        assert!((p.body.x - want).abs() < 0.01 && (p.body.w - d.last_section.text_width()).abs() < 0.01, "page {i}: {:?}", p.body);
    }
}

#[test]
fn multiple_spacing_can_put_leading_in_the_margin_but_not_in_a_tall_footer() {
    for multiple in [1.15, 1.5, 2.0] {
        for footer in [false, true] {
            let (d, desc) = leading_probe(multiple, footer);
            let l = lay(&d);
            let Some(Placed::Lines { para, l0, l1, .. }) =
                l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
            else {
                panic!("missing body lines")
            };
            assert_eq!(l1 - l0, if footer { 2 } else { 4 }, "multiple={multiple}, footer={footer}");
            assert!((para.lines[*l0].text_desc - desc).abs() < 0.01, "the stored descent agrees with the font's metrics");
        }
    }
}

#[test]
fn a_footers_own_multiple_spacing_under_its_last_line_leaves_the_body_room() {
    // zenodo-106: the page number (1.15 spacing) reaches above the bottom margin; Word's body runs
    // to the top of its text line, not of its whole line box.
    use doc4me_doc::props::LineSpacing;
    let body_bottom = |spacing: LineSpacing| {
        let mut d = Document::from_text(&"Body line\n".repeat(80));
        d.last_section.margin_bottom = 20.0;
        d.last_section.footer = 18.0;
        let mut p = Paragraph::with_text("1", CharProps { size: Some(11.0), ..Default::default() });
        p.props.line_spacing = Some(spacing);
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let id = d.add_part(PartKind::Footer, vec![doc4me_doc::para_block(p)]);
        d.last_section.footers.default = Some(id);
        lay(&d).pages[0]
            .items
            .iter()
            .filter_map(|it| {
                if let Placed::Lines { story: StoryRef::Body, y, para, l0, l1, .. } = it {
                    Some(y + para.lines[*l0..*l1].iter().map(|l| l.height).sum::<f32>())
                } else {
                    None
                }
            })
            .fold(0.0f32, f32::max)
    };
    let single = body_bottom(LineSpacing::Multiple(1.0));
    let wide = body_bottom(LineSpacing::Multiple(2.0));
    // The doubled spacing's extra leading sits under the footer's text and doesn't push the body up.
    assert!((wide - single).abs() < 0.01, "single {single}, double {wide}");
}

fn leading_probe(multiple: f32, footer: bool) -> (Document, f32) {
    use doc4me_doc::props::LineSpacing;

    let family = "Source Sans 3";
    let face = doc4me_fonts::word::resolve(family, false, false);
    let (asc, desc) = doc4me_fonts::word::single_line(family, &face.face, face.substituted, 12.0);
    let natural = (asc + desc) as f32;
    let props = CharProps { font: Some(family.into()), size: Some(12.0), ..Default::default() };
    let mut p = Paragraph::with_text(&"Several words wrap onto many lines of a long paragraph. ".repeat(60), props.clone());
    p.mark = props;
    p.props.line_spacing = Some(LineSpacing::Multiple(multiple));
    p.props.space_before = Some(0.0);
    p.props.space_after = Some(0.0);
    p.props.widow_control = Some(false);
    let mut d = Document::new();
    d.body = vec![doc4me_doc::para_block(p)];
    d.last_section.page_w = 240.0;
    d.last_section.margin_left = 20.0;
    d.last_section.margin_right = 20.0;
    d.last_section.margin_top = 20.0;
    d.last_section.margin_bottom = 20.0;
    // Four lines' text fits, but four complete line boxes do not.
    d.last_section.page_h = 40.0 + natural * (3.0 * multiple + 1.0) + 0.5;
    if footer {
        // Leave room for a third line's text but only two whole line boxes. The footer must
        // keep the extra leading out, unlike an otherwise empty bottom margin.
        let delta = natural * (multiple + 1.0) / 2.0 + 0.5;
        let mut p = Paragraph::with_text("Footer", CharProps { font: Some(family.into()), size: Some(8.0), ..Default::default() });
        p.props.line_spacing = Some(LineSpacing::Exactly(delta + 10.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let id = d.add_part(PartKind::Footer, vec![doc4me_doc::para_block(p)]);
        d.last_section.footers.default = Some(id);
        d.last_section.footer = 10.0;
    }
    (d, desc as f32)
}

#[test]
fn multiple_spacing_keeps_the_complete_line_clear_of_footnotes() {
    use doc4me_doc::para::{InlineObject, NoteKind};
    use doc4me_doc::props::LineSpacing;

    for before in (0..=18).step_by(3) {
        let (mut d, _) = leading_probe(2.0, false);
        let mut note = Paragraph::with_text("Note", CharProps { font: Some("Source Sans 3".into()), size: Some(6.0), ..Default::default() });
        note.props.line_spacing = Some(LineSpacing::Exactly(8.0));
        note.props.space_before = Some(0.0);
        note.props.space_after = Some(0.0);
        let id = d.add_part(PartKind::Footnote, vec![doc4me_doc::para_block(note)]);
        d.insert_object(&Pos::body(0, 0), InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() }, &Default::default())
            .unwrap();
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.space_before = Some(before as f32);
        let l = lay(&d);
        let page = &l.pages[0];
        let separator =
            page.items.iter().find_map(|it| if let Placed::Rule { y0, y1, .. } = it { (*y0 == *y1).then_some(*y0) } else { None }).unwrap();
        let Some(Placed::Lines { para, y, l0, l1, .. }) = page.items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
        else {
            panic!("missing body lines")
        };
        let bottom = y + para.lines[l1 - 1].top + para.lines[l1 - 1].height - para.lines[*l0].top;
        assert!(bottom <= separator + 0.01, "before {before}: full line ends at {bottom}, separator {separator}");
    }
}

#[test]
fn header_drawings_wrap_body_starts_and_continuations_on_first_even_and_default_pages() {
    use doc4me_doc::para::Wrap;

    for continued in [false, true] {
        for wrap in [Wrap::Tight, Wrap::BehindText, Wrap::InFrontOfText] {
            let mut d = Document::new();
            let mut p = Paragraph::with_text("Body line", CharProps { font: Some("Arial".into()), size: Some(12.0), ..Default::default() });
            p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(18.0));
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p.props.widow_control = Some(false);
            if continued {
                let props = p.runs[0].props.clone();
                p = Paragraph { props: p.props, ..Paragraph::with_text(&vec!["Body line"; 160].join("\n"), props) };
                d.body = vec![para_block(p)];
            } else {
                d.body = (0..160).map(|_| para_block(p.clone())).collect();
            }
            add_wrapping_headers(&mut d, wrap);
            let l = lay(&d);
            assert!(l.pages.len() >= 3);
            for (i, page) in l.pages.iter().enumerate() {
                let y = page
                    .items
                    .iter()
                    .find_map(|it| match it {
                        Placed::Lines { story: StoryRef::Body, y, .. } => Some(*y),
                        _ => None,
                    })
                    .unwrap();
                let want = if wrap == Wrap::Tight {
                    if i == 0 {
                        108.0
                    } else if i % 2 == 1 {
                        96.0
                    } else {
                        84.0
                    }
                } else {
                    72.0
                };
                assert!((y - want).abs() < 0.01, "continued={continued}, {wrap:?}, page {}: {y}, want {want}", i + 1);
            }
        }
    }
}

fn add_wrapping_headers(d: &mut Document, wrap: doc4me_doc::para::Wrap) {
    use doc4me_doc::para::{Anchor, Float, ShapeKind};

    let mut add = |height| {
        let mut p = Paragraph { mark: CharProps { font: Some("Arial".into()), size: Some(8.0), ..Default::default() }, ..Default::default() };
        p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(10.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let float = Float { wrap, h_rel: Anchor::Page, v_rel: Anchor::Page, x: 72.0, y: 60.0, ..Default::default() };
        p.insert_object(
            0,
            InlineObject::Shape {
                kind: ShapeKind::Rectangle,
                w: 468.0,
                h: height,
                fill: None,
                stroke: None,
                stroke_width: 0.0,
                float,
                story: None,
                freeform: None,
                effects: Default::default(),
                extra: Default::default(),
            },
            &Default::default(),
        )
        .unwrap();
        d.add_part(PartKind::Header, vec![para_block(p)])
    };
    let (default, even, first) = (add(24.0), add(36.0), add(48.0));
    d.last_section.headers = doc4me_doc::section::HeaderSet { default: Some(default), even: Some(even), first: Some(first) };
    d.last_section.title_page = true;
    d.settings.even_odd_headers = true;
}

#[test]
fn a_header_clearance_still_allows_an_oversized_continued_line_to_make_progress() {
    use doc4me_doc::para::{ShapeKind, Wrap};

    let mut d = Document::new();
    let mut p = Paragraph::with_text("First\u{000C}", Default::default());
    p.props.widow_control = Some(false);
    p.insert_object(
        p.len(),
        InlineObject::Shape {
            kind: ShapeKind::Rectangle,
            w: 100.0,
            h: 1000.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float: Default::default(),
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        },
        &Default::default(),
    )
    .unwrap();
    d.body = vec![para_block(p)];
    add_wrapping_headers(&mut d, Wrap::Tight);
    assert_eq!(lay(&d).pages.len(), 2, "the line overflows once instead of advancing forever below the header");
}

#[test]
fn keep_with_next_uses_the_same_margin_fit_as_the_following_blank_line() {
    use doc4me_doc::props::LineSpacing;

    let family = "Arial";
    let face = doc4me_fonts::word::resolve(family, false, false);
    let (asc, desc) = doc4me_fonts::word::single_line(family, &face.face, face.substituted, 12.0);
    let natural = (asc + desc) as f32;
    let props = CharProps { font: Some(family.into()), size: Some(12.0), ..Default::default() };
    let make = |text: &str| {
        let mut p = Paragraph::with_text(text, props.clone());
        p.mark = props.clone();
        p.props.line_spacing = Some(LineSpacing::Multiple(1.5));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        p
    };
    for next_text in ["", "A nonempty next paragraph"] {
        let mut filler = make("Filler");
        filler.props.line_spacing = Some(LineSpacing::Exactly(40.0));
        let mut heading = make("Heading");
        heading.props.keep_next = Some(true);
        let blank = make(next_text);
        let following = make("Following paragraph");
        let mut d = Document::new();
        d.body = vec![para_block(filler), para_block(heading), para_block(blank), para_block(following)];
        d.last_section.page_h = 40.0 + 40.0 + 2.5 * natural + 0.25;
        d.last_section.margin_top = 20.0;
        d.last_section.margin_bottom = 20.0;
        let l = lay(&d);
        let page_of = |block| {
            l.pages
                .iter()
                .position(|page| {
                    page.items.iter().any(|it| {
                        matches!(it,
            Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(block))
                    })
                })
                .unwrap()
        };
        // Empty or not, the next paragraph's line fits once its extra leading runs into the
        // margin, so the heading stays (zenodo-093's empty paragraph; zenodo-113's and
        // zenodo-146's text lines in Word's PDFs).
        assert_eq!((page_of(1), page_of(2), page_of(3)), (0, 0, 1), "{next_text:?}");
    }
}

#[test]
fn a_tall_footer_pushes_the_body_up() {
    // #453: an eight-line footer reaches far above the 72pt bottom margin.
    let mut d = Document::from_text(&"Body line\n".repeat(60));
    let id = d.add_part(PartKind::Footer, paras("Footer line", 8));
    d.last_section.footers.default = Some(id);
    let l = lay(&d);
    assert!(l.pages.len() >= 2);
    let foot_top = extent(&l.pages[0].footer, StoryRef::Part(id)).unwrap().0;
    assert!(foot_top < 792.0 - 72.0, "the footer is taller than the margin: {foot_top}");
    for (i, p) in l.pages.iter().enumerate() {
        let (_, body_bottom) = extent(&p.items, StoryRef::Body).unwrap();
        let (top, _) = extent(&p.footer, StoryRef::Part(id)).unwrap();
        assert!(body_bottom <= top + 0.01, "page {i}: body ends at {body_bottom}, footer starts at {top}");
        assert!(p.body.bottom() <= top + 0.01, "page {i}: {:?}", p.body);
    }
    // Every body paragraph is still there, once.
    let placed: usize = l.pages.iter().flat_map(|p| &p.items).filter(|it| matches!(it, Placed::Lines { story: StoryRef::Body, l0: 0, .. })).count();
    assert_eq!(placed, d.body.len());
    // A one-line footer fits in the margin: the body keeps its full height.
    d.parts.insert(id, doc4me_doc::Part { kind: PartKind::Footer, blocks: paras("Footer", 1), body: Default::default() });
    let l = lay(&d);
    assert!((l.pages[0].body.bottom() - (792.0 - 72.0)).abs() < 0.01, "{:?}", l.pages[0].body);
}

/// A picture the footer's text wraps around counts down to its bottom: the body ends above the
/// footer's top by as much as the picture reaches below the footer's last line (govuk-061's
/// first-page footer logo in Word's PDF).
#[test]
fn a_wrapped_picture_in_the_footer_pushes_the_body_up() {
    let body_bottom_at = |h: f32, v_rel: doc4me_doc::para::Anchor, y: f32| {
        let mut d = Document::from_text(&"Body line\n".repeat(80));
        let mut foot = doc4me_doc::Paragraph::with_text("Footer", Default::default());
        let float =
            doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::Square, h_rel: doc4me_doc::para::Anchor::Column, v_rel, y, ..Default::default() };
        let shape = InlineObject::Shape {
            kind: doc4me_doc::para::ShapeKind::Rectangle,
            w: 40.0,
            h,
            fill: None,
            stroke: None,
            stroke_width: 1.0,
            float,
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        foot.insert_object(6, shape, &Default::default()).unwrap();
        let id = d.add_part(PartKind::Footer, vec![doc4me_doc::para_block(foot)]);
        d.last_section.footers.default = Some(id);
        lay(&d).pages[0].body.bottom()
    };
    let body_bottom = |h: f32| body_bottom_at(h, doc4me_doc::para::Anchor::Paragraph, 0.0);
    let (small, tall) = (body_bottom(5.0), body_bottom(100.0));
    assert!((small - (792.0 - 72.0)).abs() < 0.01, "a small picture fits in the margin: {small}");
    assert!(tall < 792.0 - 36.0 - 99.0, "a 100 pt picture pushes the body above it: {tall}");
    // One placed from the page, far from the footer's text, doesn't (zenodo-029).
    let away = body_bottom_at(100.0, doc4me_doc::para::Anchor::Page, 300.0);
    assert!((away - (792.0 - 72.0)).abs() < 0.01, "{away}");
}

/// An empty header reaching past the top margin moves the body for a file saved by Word 2013 or
/// earlier (govuk-009), not for one from a later Word or another program (govuk-018).
#[test]
fn an_empty_header_pushes_the_body_in_files_from_word_2013_and_earlier() {
    let top = |app: Option<u16>| {
        let mut d = Document::from_text("Body");
        d.last_section.margin_top = 20.0;
        d.last_section.header = 30.0;
        let id = d.add_part(PartKind::Header, vec![doc4me_doc::para_block(doc4me_doc::Paragraph::new())]);
        d.last_section.headers.default = Some(id);
        d.settings.app_version = app;
        lay(&d).pages[0].body.y
    };
    assert!((top(None) - 20.0).abs() < 0.01, "{}", top(None));
    assert!((top(Some(16)) - 20.0).abs() < 0.01, "{}", top(Some(16)));
    assert!(top(Some(15)) > 40.0, "{}", top(Some(15)));
}

/// An empty header paragraph in a style other than Header is there to make room, and moves the
/// body whichever Word saved the file: govuk-036's inherited header, one empty Body Text paragraph
/// (12 pt after), starts the body 61.25 pt down in Word's PDF, past the 56.75 pt margin; an empty
/// Header-style paragraph, Word's own unused header, doesn't (govuk-017, govuk-018).
#[test]
fn an_empty_header_paragraph_in_a_body_style_pushes_the_body() {
    let top = |style: &str| {
        let mut d = Document::from_text("Body");
        d.last_section.margin_top = 20.0;
        d.last_section.header = 30.0;
        let mut p = doc4me_doc::Paragraph::new();
        p.props.style = Some(style.into());
        let id = d.add_part(PartKind::Header, vec![doc4me_doc::para_block(p)]);
        d.last_section.headers.default = Some(id);
        d.settings.app_version = Some(16);
        lay(&d).pages[0].body.y
    };
    assert!((top("Header") - 20.0).abs() < 0.01, "{}", top("Header"));
    assert!(top("Normal") > 40.0, "{}", top("Normal"));
}

#[test]
fn a_linked_tall_header_pushes_the_next_sections_body_down() {
    // #454: section 2 has no header of its own and shows section 1's (link to previous).
    let mut d = Document::from_text("First section\nSecond section");
    let id = d.add_part(PartKind::Header, paras("Header line", 8));
    let first = SectionProps { headers: doc4me_doc::section::HeaderSet { default: Some(id), ..Default::default() }, ..d.last_section.clone() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
    let l = lay(&d);
    assert_eq!(l.pages.len(), 2);
    for (i, p) in l.pages.iter().enumerate() {
        assert_eq!(p.header_story, Some(id), "page {i}");
        let (_, header_bottom) = extent(&p.header, StoryRef::Part(id)).unwrap();
        assert!(header_bottom > 72.0, "the header reaches past the top margin");
        let (body_top, _) = extent(&p.items, StoryRef::Body).unwrap();
        assert!(body_top >= header_bottom - 0.01, "page {i}: body at {body_top}, header ends at {header_bottom}");
    }
    assert_eq!(l.pages[0].body.y, l.pages[1].body.y, "same header, same body top");
}

#[test]
fn long_endnotes_continue_on_new_pages() {
    // #456: an 80-paragraph endnote after a one-line body.
    let mut d = Document::from_text("Body");
    let id = d.add_part(PartKind::Endnote, paras("Endnote paragraph", 80));
    d.insert_object(&Pos::body(0, 4), InlineObject::NoteRef { kind: NoteKind::Endnote, id, custom: String::new() }, &Default::default()).unwrap();
    let l = lay(&d);
    assert!(l.pages.len() >= 2, "{} pages", l.pages.len());
    let mut seen = Vec::new();
    for (i, p) in l.pages.iter().enumerate() {
        if let Some((top, bottom)) = extent(&p.items, StoryRef::Part(id)) {
            assert!(top >= p.body.y - 0.01 && bottom <= p.body.bottom() + 0.01, "page {i}: note at {top}..{bottom}, body {:?}", p.body);
        }
        for it in &p.items {
            if let Placed::Lines { story: StoryRef::Part(s), path, l0: 0, .. } = it
                && *s == id
            {
                seen.push(path.0.clone());
            }
        }
    }
    assert_eq!(seen, (0..80u32).map(|i| vec![i]).collect::<Vec<_>>(), "every paragraph once, in order");
    // The caret reaches the last paragraph, on a page.
    let c = l.caret(&Pos { story: StoryRef::Part(id), path: Path::top(79), off: 0 }).unwrap();
    assert!(c.top < 792.0 - 72.0, "{c:?}");
}

#[test]
fn caret_in_a_continued_footnote_is_found_on_its_page() {
    // #457: one long footnote paragraph split over pages 1 and 2.
    let mut d = Document::from_text(&"Body text line.\n".repeat(16));
    let id = d.add_part(
        PartKind::Footnote,
        vec![para_block(Paragraph::with_text(&"A long footnote that runs on and on. ".repeat(100), Default::default()))],
    );
    d.insert_object(&Pos::body(4, 4), InlineObject::NoteRef { kind: NoteKind::Footnote, id, custom: String::new() }, &Default::default()).unwrap();
    let l = lay(&d);
    // The first line of the piece on page 2.
    let (para, k) = l.pages[1]
        .items
        .iter()
        .find_map(|it| match it {
            Placed::Lines { story: StoryRef::Part(s), para, l0, .. } if *s == id && *l0 > 0 => Some((para.clone(), *l0)),
            _ => None,
        })
        .expect("the note continues on page 2");
    let at = |off: usize| Pos { story: StoryRef::Part(id), path: Path::top(0), off };
    let cont = at(para.lines[k + 1].start);
    for hint in [0, 1] {
        assert_eq!(l.caret_on(&at(0), hint).map(|c| c.page), Some(0), "start, hint {hint}");
        let c = l.caret_on(&cont, hint).unwrap_or_else(|| panic!("no caret with hint {hint}"));
        assert_eq!(c.page, 1, "hint {hint}");
        // Up goes to the line above, not to the note's start.
        let (up, _, page) = l.vertical(&cont, None, -1, hint).unwrap();
        assert_eq!(page, 1, "hint {hint}");
        assert_eq!(para.line_of(up.off), k, "hint {hint}: {up:?}");
    }
}

/// The pages a body paragraph's lines are on, in order, with how many lines each holds.
fn line_pages(l: &DocLayout, path: &Path) -> Vec<(usize, usize)> {
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (pi, page) in l.pages.iter().enumerate() {
        for it in &page.items {
            if let Placed::Lines { story: StoryRef::Body, path: p, l0, l1, .. } = it
                && p == path
            {
                match out.last_mut() {
                    Some((last, n)) if *last == pi => *n += l1 - l0,
                    _ => out.push((pi, l1 - l0)),
                }
            }
        }
    }
    out
}

fn long_para(words: usize) -> Arc<Block> {
    para_block(Paragraph::with_text(&"word ".repeat(words), Default::default()))
}

/// Widow/orphan control: wherever the page ends, a three-line paragraph is never split (a 2 + 1
/// split leaves a widow, 1 + 2 an orphan), and a four-line one only splits 2 + 2.
#[test]
fn widow_control_never_leaves_one_line_of_a_short_paragraph() {
    // Word counts that make three and four lines.
    let lines = |words: usize| {
        let mut d = Document::from_text("");
        d.body.insert(0, long_para(words));
        line_pages(&lay(&d), &Path::top(0)).iter().map(|(_, k)| k).sum::<usize>()
    };
    let three_words = (5..200).find(|w| lines(*w) == 3).expect("three lines");
    let four_words = (5..200).find(|w| lines(*w) == 4).expect("four lines");
    for n in 30..60 {
        let mut d = Document::from_text(&"Body line\n".repeat(n));
        let three = n;
        d.body.insert(three, long_para(three_words));
        d.body.insert(three + 1, long_para(four_words));
        let l = lay(&d);
        let first = line_pages(&l, &Path::top(three));
        assert_eq!(first.len(), 1, "{n} lines before: a three-line paragraph split {first:?}");
        for (path, what) in [(three, "first"), (three + 1, "second")] {
            let pages = line_pages(&l, &Path::top(path));
            if pages.len() > 1 {
                assert!(pages.first().is_some_and(|(_, k)| *k >= 2) && pages.last().is_some_and(|(_, k)| *k >= 2), "{n}: {what} {pages:?}");
            }
        }
    }
}

/// Keep with next runs on: two headings that keep with the next paragraph stay on the page of
/// that paragraph's first lines, wherever the page ends.
#[test]
fn a_chain_of_keep_with_next_headings_stays_with_the_text() {
    for n in 30..60 {
        let mut d = Document::from_text(&"Body line\n".repeat(n));
        let mut h1 = Paragraph::with_text("Heading one", Default::default());
        h1.props.keep_next = Some(true);
        let mut h2 = Paragraph::with_text("Heading two", Default::default());
        h2.props.keep_next = Some(true);
        d.body.insert(n, para_block(h1));
        d.body.insert(n + 1, para_block(h2));
        d.body.insert(n + 2, long_para(60));
        let l = lay(&d);
        let page = |i: usize| line_pages(&l, &Path::top(i)).first().map(|(p, _)| *p);
        assert_eq!((page(n), page(n + 1)), (page(n + 2), page(n + 2)), "{n} lines before");
    }
}

/// A table row whose paragraphs keep with the next goes to the next page with that row (a heading
/// row with the rows it heads), and a page break typed in a cell starts a new page there.
#[test]
fn table_rows_keep_with_next_and_page_breaks_in_cells() {
    let build = |n: usize, keep: bool| {
        let mut d = Document::from_text(&"Body line\n".repeat(n));
        let mut t = Table::new(2, 1, 468.0);
        let mut head = Paragraph::with_text("Section heading", Default::default());
        head.props.keep_next = Some(keep);
        t.rows[0].cells[0].blocks = vec![para_block(head)];
        t.rows[1].cells[0].blocks = paras("Row text", 6);
        t.rows[1].props.cant_split = true;
        d.insert_block(StoryRef::Body, &Path::top(n), Block::Table(t)).unwrap();
        d
    };
    let page_of = |l: &DocLayout, path: Vec<u32>| l.caret(&Pos { story: StoryRef::Body, path: Path(path), off: 0 }).map(|c| c.page);
    // Where, without Keep with next, the heading row ends page 1 and the next row starts page 2.
    let n = (20..60)
        .find(|n| {
            let l = lay(&build(*n, false));
            page_of(&l, vec![*n as u32, 0, 0, 0]).map(|p| p + 1) == page_of(&l, vec![*n as u32, 1, 0, 0])
        })
        .expect("a page end between the rows");
    let l = lay(&build(n, true));
    assert_eq!(page_of(&l, vec![n as u32, 0, 0, 0]), page_of(&l, vec![n as u32, 1, 0, 0]), "the heading row goes with the next one");

    let mut d = Document::from_text("Before");
    let mut t = Table::new(1, 1, 468.0);
    t.rows[0].cells[0].blocks = vec![
        para_block(Paragraph::with_text("Top part", Default::default())),
        para_block(Paragraph::with_text(&format!("{}After the break", doc4me_doc::para::PAGE_BREAK), Default::default())),
    ];
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t.clone())).unwrap();
    let l = lay(&d);
    let text_page =
        |l: &DocLayout, para: u32, off: usize| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, para]), off }).map(|c| c.page);
    let top = text_page(&l, 0, 0).expect("laid out");
    assert_eq!(text_page(&l, 1, 1), Some(top + 1), "the text after the break starts the next page");
    // Not in a row of exact height, which never breaks.
    t.rows[0].props.height = Some(200.0);
    t.rows[0].props.height_rule = doc4me_doc::props::HeightRule::Exact;
    let mut d = Document::from_text("Before");
    d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(t)).unwrap();
    let l = lay(&d);
    assert_eq!(text_page(&l, 1, 1), text_page(&l, 0, 0));
}

/// Keep with next on a long paragraph ties only its last lines to the next paragraph: wherever
/// the page ends, its last line shares a page with the next one's first, and it may break
/// across pages (Word doesn't move it whole).
#[test]
fn a_long_keep_with_next_paragraph_breaks_and_keeps_its_end_with_the_next() {
    let mut split_seen = false;
    for n in 25..60 {
        let mut d = Document::from_text(&"Body line\n".repeat(n));
        let mut long = Paragraph::with_text(&"word ".repeat(140), Default::default());
        long.props.keep_next = Some(true);
        d.body.insert(n, para_block(long));
        d.body.insert(n + 1, long_para(30));
        let l = lay(&d);
        let first = line_pages(&l, &Path::top(n));
        let next = line_pages(&l, &Path::top(n + 1));
        assert_eq!(first.last().map(|(p, _)| *p), next.first().map(|(p, _)| *p), "{n}: {first:?} / {next:?}");
        split_seen |= first.len() > 1;
    }
    assert!(split_seen, "the long paragraph never broke across pages");
}

/// Word's automatic (HTML) spacing: 14 pt between paragraphs, none between the items of a list
/// nor above the document's first paragraph.
#[test]
fn automatic_spacing_skips_list_items_and_the_first_paragraph() {
    let mut d = Document::from_text("");
    let num = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    let auto = |text: &str, list: bool| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props.space_before_auto = Some(true);
        p.props.space_after_auto = Some(true);
        p.props.space_before = Some(5.0);
        p.props.space_after = Some(5.0);
        p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Multiple(1.0));
        if list {
            p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        }
        para_block(p)
    };
    d.body = vec![auto("Title", false), auto("Intro", false), auto("One", true), auto("Two", true), auto("After", false)];
    let l = lay(&d);
    let top = |i: u32| l.caret(&Pos { story: StoryRef::Body, path: Path::top(i as usize), off: 0 }).unwrap().top;
    let line = top(3) - top(2);
    assert!((top(0) - d.last_section.margin_top).abs() < 6.0, "no space above the first paragraph: {}", top(0));
    assert!((top(2) - top(1) - line - 14.0).abs() < 0.5, "14 pt between paragraphs: {} vs line {line}", top(2) - top(1));
    assert!((top(4) - top(3) - line - 14.0).abs() < 0.5, "14 pt after the list");
    let height = l.caret(&Pos { story: StoryRef::Body, path: Path::top(2), off: 0 }).unwrap().height;
    assert!((line - height).abs() < 1.0, "no space between list items: {line} for a {height} pt line");
}

/// The first item of a list keeps its automatic (HTML) space before after a paragraph that isn't
/// a list item: zenodo-083's bulleted lists start 14 pt below a Heading 4 that has no space
/// after, in Word's PDF. Between the items there is none.
#[test]
fn automatic_spacing_stays_above_a_list_after_another_paragraph() {
    let mut d = Document::from_text("");
    let num = std::sync::Arc::make_mut(&mut d.numbering).add_list(doc4me_doc::ListKind::Bullet);
    let mut heading = Paragraph::with_text("Popular Algorithms Used:", Default::default());
    heading.props.space_before = Some(0.0);
    heading.props.space_after = Some(0.0);
    let item = |text: &str| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props.space_before_auto = Some(true);
        p.props.space_after_auto = Some(true);
        p.props.numbering = Some(doc4me_doc::props::NumRef { num, level: 0 });
        para_block(p)
    };
    d.body = vec![para_block(heading), item("Random Forest"), item("Support Vector Machines")];
    let l = lay(&d);
    let top = |i: usize| l.caret(&Pos { story: StoryRef::Body, path: Path::top(i), off: 0 }).unwrap().top;
    let line = top(2) - top(1);
    assert!((top(1) - top(0) - line - 14.0).abs() < 0.5, "14 pt above the list: {} vs line {line}", top(1) - top(0));
}

/// Lines of Cambria Math text step by Cambria's line (1.172 em), as in Word's PDF of zenodo-082,
/// even where the face drawing it lacks Greek letters and a fallback face draws them; East Asian
/// letters in the same run keep their fallback face's own line.
#[test]
fn cambria_math_lines_keep_cambrias_spacing_over_fallback_letters() {
    use doc4me_doc::props::LineSpacing;

    let line_height = |family: &str, text: &str| {
        let props = CharProps { font: Some(family.into()), size: Some(10.5), ..Default::default() };
        let mut p = Paragraph::with_text(text, props.clone());
        p.mark = props;
        p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let mut d = Document::new();
        d.body = vec![para_block(p)];
        let l = lay(&d);
        let Some(Placed::Lines { para, l0, .. }) = l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
        else {
            panic!("missing body lines")
        };
        para.lines[*l0].height
    };
    let cambria = 10.5 * (1946.0 + 455.0) / 2048.0;
    for family in ["Cambria Math", "Cambria"] {
        let latin = line_height(family, "M = 2N + 1/3");
        let greek = line_height(family, "δRμ/Rμ = ζμ·εi ≡ hi/Ri, Δmμ ≈ π");
        assert!((latin - cambria).abs() < 0.01, "{family}: Latin line {latin}, Cambria {cambria}");
        assert!((greek - cambria).abs() < 0.01, "{family}: Greek line {greek}, Cambria {cambria}");
    }
    // East Asian letters aren't held to Cambria's line: they keep their fallback face's own, so
    // the line is never shorter than Cambria's (taller where a CJK face's line is).
    let cjk = line_height("Cambria Math", "M 漢字");
    assert!(cjk >= cambria - 0.01, "East Asian line {cjk}");
}

/// A Wingdings bullet drawn as a standard character (▪ for U+F0A7) by another face keeps
/// Wingdings's line, which is shorter than Calibri's: Word steps zenodo-156's bulleted 11 pt
/// Calibri lines 13.44 pt, as if there were no bullet. Decisive where a taller face draws the ▪
/// (Source Sans 3 from craft-fonts: 14.59 pt without the rule); `covered_fallback_line`'s unit test
/// pins the rule with the bundled fonts alone.
#[test]
fn a_wingdings_bullet_keeps_wingdings_line() {
    use doc4me_doc::props::LineSpacing;

    let height = |runs: &[(&str, &str)]| {
        let mut p = Paragraph::with_text("", Default::default());
        for (font, text) in runs {
            let props = CharProps { font: Some((*font).into()), size: Some(11.0), ..Default::default() };
            let at = p.text.len();
            p.insert_text(at, text, &props).unwrap();
        }
        p.mark = CharProps { font: Some("Calibri".into()), size: Some(11.0), ..Default::default() };
        p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let mut d = Document::new();
        d.body = vec![para_block(p)];
        let l = lay(&d);
        let Some(Placed::Lines { para, l0, .. }) = l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
        else {
            panic!("missing body lines")
        };
        para.lines[*l0].height
    };
    let calibri = height(&[("Calibri", "Deux classes")]);
    for bullet in ["\u{25AA}", "\u{F0A7}", "\u{2022}"] {
        let with_bullet = height(&[("Wingdings", bullet), ("Calibri", " Deux classes")]);
        assert!((with_bullet - calibri).abs() < 0.01, "{bullet:?}: {with_bullet} against Calibri's {calibri}");
    }
}

/// A check box set in MS Gothic keeps MS Gothic's line, with the external leading Word gives East
/// Asian fonts (1.297 em), whatever face draws the box: Word steps govuk-016's 12 pt "☐ Yes" lines
/// at single spacing 15.54 pt apart and zenodo-053's 11 pt ones at 1.15 lines 16.4 pt apart.
#[test]
fn a_check_box_in_ms_gothic_keeps_ms_gothics_line() {
    use doc4me_doc::props::LineSpacing;
    for name in ["MS Gothic", "\u{FF2D}\u{FF33} \u{30B4}\u{30B7}\u{30C3}\u{30AF}"] {
        let mut p = Paragraph::with_text("", Default::default());
        let gothic = CharProps { font: Some(name.into()), size: Some(12.0), ..Default::default() };
        p.insert_text(0, "\u{2610}", &gothic).unwrap();
        let arial = CharProps { font: Some("Arial".into()), size: Some(12.0), ..Default::default() };
        let at = p.text.len();
        p.insert_text(at, " Yes", &arial).unwrap();
        p.mark = arial;
        p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let mut d = Document::new();
        d.body = vec![para_block(p)];
        let l = lay(&d);
        let Some(Placed::Lines { para, l0, .. }) = l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
        else {
            panic!("missing body lines")
        };
        let h = para.lines[*l0].height;
        assert!((h - 12.0 * 332.0 / 256.0).abs() < 0.02, "{name}: line {h}");
    }
}

/// Characters an installed font lacks are drawn in its font-table alternate (`w:altName`) before
/// any other face, as Word for Windows, without that font, draws them: zenodo-008's "●" bullets
/// in Noto Sans Symbols (altName Calibri) step their 12 pt Calibri lines by Calibri's line in
/// Word's PDF. (Where Noto Sans Symbols isn't installed the alternate draws the whole run.)
#[test]
fn characters_the_font_lacks_are_drawn_in_its_font_table_alternate() {
    use doc4me_doc::props::LineSpacing;

    let height = |runs: &[(&str, &str)], alias: bool| {
        let mut p = Paragraph::with_text("", Default::default());
        for (font, text) in runs {
            let props = CharProps { font: Some((*font).into()), size: Some(12.0), ..Default::default() };
            let at = p.text.len();
            p.insert_text(at, text, &props).unwrap();
        }
        p.mark = CharProps { font: Some("Calibri".into()), size: Some(12.0), ..Default::default() };
        p.props.line_spacing = Some(LineSpacing::Multiple(1.0));
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        let mut d = Document::new();
        if alias {
            d.font_aliases.insert(
                "noto sans symbols".into(),
                doc4me_doc::FontAlias { font: "Noto Sans Symbols".into(), alternate: "Calibri".into(), mac_charset: false },
            );
        }
        d.body = vec![para_block(p)];
        let l = lay(&d);
        let Some(Placed::Lines { para, l0, .. }) = l.pages[0].items.iter().find(|it| matches!(it, Placed::Lines { story: StoryRef::Body, .. }))
        else {
            panic!("missing body lines")
        };
        para.lines[*l0].height
    };
    let calibri = height(&[("Calibri", "Understand what")], false);
    // A font drawn by a substitute keeps the substitute's fallback: MS Gothic (BIZ UDPGothic
    // here) with the alternate Calibri lays out as without it.
    let gothic = |alias: bool| {
        let mut d = Document::new();
        let props = CharProps { font: Some("MS Gothic".into()), size: Some(12.0), ..Default::default() };
        let mut p = Paragraph::with_text("", Default::default());
        p.insert_text(0, "\u{2610} box", &props).unwrap();
        if alias {
            d.font_aliases
                .insert("ms gothic".into(), doc4me_doc::FontAlias { font: "MS Gothic".into(), alternate: "Calibri".into(), mac_charset: false });
        }
        d.body = vec![para_block(p)];
        let l = lay(&d);
        l.pages[0].items.iter().find_map(|it| if let Placed::Lines { para, l0, .. } = it { Some(para.lines[*l0].height) } else { None }).unwrap()
    };
    if doc4me_fonts::FontDb::global().has_family("BIZ UDPGothic") {
        assert!((gothic(true) - gothic(false)).abs() < 0.01, "{} against {}", gothic(true), gothic(false));
    }
    let with_bullet = height(&[("Noto Sans Symbols", "\u{25CF}"), ("Calibri", " Understand what")], true);
    assert!((with_bullet - calibri).abs() < 0.01, "{with_bullet} against Calibri's {calibri}");
}

/// An empty paragraph that only ends a continuous section takes no room, not even its spacing:
/// zenodo-125's Normal (Web) section marks with automatic spacing leave 14 pt between the
/// paragraphs around them in Word's PDF, not 28. The paragraph before keeps its space after.
#[test]
fn an_empty_continuous_section_mark_takes_no_room_or_spacing() {
    let gap = |mark: bool| {
        let auto = |text: &str| {
            let mut p = Paragraph::with_text(text, Default::default());
            p.props.space_before_auto = Some(true);
            p.props.space_after_auto = Some(true);
            p
        };
        let mut d = Document::from_text("");
        let mut body = vec![auto("Intro")];
        if mark {
            let mut m = Paragraph::with_text("", Default::default());
            m.section = Some(Box::new(doc4me_doc::SectionProps { start: doc4me_doc::section::SectionStart::Continuous, ..Default::default() }));
            body.push(m);
        }
        body.push(auto("Text"));
        d.body = body.into_iter().map(para_block).collect();
        d.last_section.start = doc4me_doc::section::SectionStart::Continuous;
        let l = lay(&d);
        let n = d.body.len();
        let top = |i: usize| l.caret(&Pos { story: StoryRef::Body, path: Path::top(i), off: 0 }).unwrap().top;
        top(n - 1) - top(0)
    };
    assert!((gap(true) - gap(false)).abs() < 0.01, "the mark adds nothing: {} vs {}", gap(true), gap(false));
}

/// The empty mark of a continuous section break straight after a table keeps its line and space
/// after: it is the paragraph Word always puts below a table. zenodo-155's text below Table 2
/// starts a blank line and 10 pt further down in Word's PDF.
#[test]
fn an_empty_continuous_section_mark_after_a_table_keeps_its_line() {
    let gap = |mark: bool| {
        let mut d = Document::from_text("");
        let mut t = Table::new(1, 1, 468.0);
        t.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("Cell", Default::default()))];
        let mut body = vec![Arc::new(Block::Table(t))];
        if mark {
            let mut m = Paragraph::with_text("", Default::default());
            m.props.space_after = Some(10.0);
            m.section = Some(Box::new(doc4me_doc::SectionProps { start: doc4me_doc::section::SectionStart::Continuous, ..Default::default() }));
            body.push(para_block(m));
        }
        body.push(para_block(Paragraph::with_text("Text", Default::default())));
        d.body = body;
        d.last_section.start = doc4me_doc::section::SectionStart::Continuous;
        let l = lay(&d);
        let n = d.body.len();
        let top = |path: Path| l.caret(&Pos { story: StoryRef::Body, path, off: 0 }).unwrap().top;
        top(Path::top(n - 1)) - top(Path(vec![0, 0, 0, 0]))
    };
    let (with, without) = (gap(true), gap(false));
    assert!(with - without > 15.0, "the mark keeps its line and its space after: {with} vs {without}");
}

#[test]
fn keep_with_next_counts_a_short_widow_controlled_paragraph_whole() {
    // zenodo-090: a Heading 2 (keep with next) above a three-line paragraph with widow control,
    // which can't leave two lines on each page, so all three have to fit after the heading. Word
    // takes the heading to the next page; Doc4Me used to count two lines and leave it alone.
    let mut d = Document::new();
    let line = |t: &str| {
        let mut p = Paragraph::with_text(t, Default::default());
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(20.0));
        p
    };
    let mut filler = line("Filler");
    filler.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(100.0));
    let mut heading = line("Heading");
    heading.props.keep_next = Some(true);
    let mut body =
        line("one two three four five six seven eight nine ten eleven twelve thirteen fourteen fifteen sixteen seventeen eighteen nineteen twenty");
    body.props.widow_control = Some(true);
    d.body = vec![para_block(filler), para_block(heading), para_block(body)];
    d.last_section.page_h = 100.0 + 20.0 + 45.0 + 40.0;
    d.last_section.margin_top = 20.0;
    d.last_section.margin_bottom = 20.0;
    d.last_section.page_w = 300.0;
    d.last_section.margin_left = 20.0;
    d.last_section.margin_right = 20.0;
    let l = lay(&d);
    let lines_of = |page: usize, block: usize| -> usize {
        l.pages.get(page).map_or(0, |pg| {
            pg.items
                .iter()
                .filter_map(|it| match it {
                    Placed::Lines { story: StoryRef::Body, path, l0, l1, .. } if *path == Path::top(block) => Some(l1 - l0),
                    _ => None,
                })
                .sum()
        })
    };
    let body_lines: usize = (0..l.pages.len()).map(|p| lines_of(p, 2)).sum();
    assert_eq!(body_lines, 3, "the paragraph has three lines");
    assert_eq!(lines_of(0, 1), 0, "the heading leaves the first page");
    assert_eq!((lines_of(1, 1), lines_of(1, 2)), (1, 3), "and stands with the whole paragraph");
}

#[test]
fn a_keep_with_next_run_longer_than_a_page_stays_where_it_falls() {
    // zenodo-128: Heading 1 paragraphs that all keep with the next (each a 200pt block, empty
    // ones between). Their run is longer than a page, so Word doesn't move the second block off
    // the first one's page even though the second, with what follows it, would fit a page.
    let block = |h: f32| {
        let mut p = Paragraph::with_text("x", Default::default());
        p.props.keep_next = Some(true);
        p.props.keep_lines = Some(true);
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        p.props.line_spacing = Some(doc4me_doc::props::LineSpacing::Exactly(h));
        p
    };
    let mut d = Document::new();
    // Page body 600pt: blocks of 200, 20, 20, 200 (520), then 20, 20, 200, ... all keep with next.
    d.body = vec![
        para_block(block(200.0)),
        para_block(block(20.0)),
        para_block(block(20.0)),
        para_block(block(200.0)),
        para_block(block(20.0)),
        para_block(block(20.0)),
        para_block(block(200.0)),
        para_block(block(20.0)),
        para_block(Paragraph::with_text("end", Default::default())),
    ];
    d.last_section.page_h = 600.0 + 144.0;
    let l = lay(&d);
    let page_of = |b: usize| {
        l.pages
            .iter()
            .position(|pg| pg.items.iter().any(|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(b))))
            .unwrap()
    };
    assert_eq!(page_of(3), 0, "the second block stays with the first");
}

/// Keep with next allows the fraction of a point a line may run past the room left, as placing
/// the line does: zenodo-071's heading stays with its next line 0.2 pt short of the room in Word.
#[test]
fn keep_with_next_allows_a_fraction_of_a_point() {
    use doc4me_doc::props::LineSpacing;
    let pages = |over: f32| {
        let make = |text: &str| {
            let mut p = Paragraph::with_text(text, CharProps::default());
            p.props.line_spacing = Some(LineSpacing::Exactly(20.0));
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            p
        };
        let mut filler = make("Filler");
        filler.props.line_spacing = Some(LineSpacing::Exactly(40.0));
        let mut heading = make("Heading");
        heading.props.keep_next = Some(true);
        let mut d = Document::new();
        d.body = vec![para_block(filler), para_block(heading), para_block(make("Next")), para_block(make("Last"))];
        d.last_section.margin_top = 20.0;
        d.last_section.margin_bottom = 20.0;
        d.last_section.page_h = 40.0 + 40.0 + 40.0 - over;
        let l = lay(&d);
        l.pages
            .iter()
            .position(|page| page.items.iter().any(|it| matches!(it, Placed::Lines { story: StoryRef::Body, path, .. } if *path == Path::top(1))))
            .unwrap()
    };
    assert_eq!(pages(0.2), 0, "0.2 pt short: the heading stays");
    assert_eq!(pages(1.0), 1, "1 pt short: it goes on with its next line");
}

/// #12284: the table is measured before we know which rows will move.
#[test]
fn table_page_fields_follow_their_rows_past_repeated_headings() {
    for repeat in [false, true] {
        let mut d = Document::from_text("after");
        d.last_section.page_num_start = Some(9);
        let mut table = doc4me_doc::Table::new(60, 1, 200.0);
        for (i, row) in table.rows.iter_mut().enumerate() {
            if repeat && i == 0 {
                row.props.header = true;
                row.cells[0].blocks = paras("Heading", 1);
                continue;
            }
            if i % 2 == 0 {
                row.props.height_rule = HeightRule::Exact;
                row.props.height = Some(32.0);
            } else {
                row.props.cant_split = true;
            }
            let mut p = Paragraph::default();
            p.insert_object(0, pageref("PAGE", "stale"), &Default::default()).unwrap();
            row.cells[0].blocks = vec![para_block(p)];
        }
        d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
        let layout = lay(&d);
        let mut count = 0;
        for (i, page) in layout.pages.iter().enumerate() {
            let shown = shown_in(&layout, i, StoryRef::Body);
            if i < 2 {
                assert!(!shown.is_empty());
            }
            for number in shown {
                assert_eq!(number, page.number.to_string(), "repeat={repeat} on page {i}");
                count += 1;
            }
        }
        assert_eq!(count, 60 - usize::from(repeat));
    }
}

#[test]
fn page_fields_in_one_split_table_cell_use_the_pages_of_their_lines() {
    let mut d = Document::from_text("after");
    let mut table = doc4me_doc::Table::new(1, 1, 200.0);
    let mut p = Paragraph::default();
    let props = CharProps::default();
    p.insert_object(0, pageref("PAGE", ""), &props).unwrap();
    p.insert_text(p.len(), &" Kilns and clay ".repeat(200), &props).unwrap();
    p.insert_object(p.len(), pageref("PAGE", ""), &props).unwrap();
    table.rows[0].cells[0].blocks = vec![para_block(p)];
    d.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table)).unwrap();
    let layout = lay(&d);
    let mut fields = Vec::new();
    for page in &layout.pages {
        for item in &page.items {
            let Placed::Lines { para, l0, l1, .. } = item else { continue };
            for line in &para.lines[*l0..*l1] {
                for (cluster, text, _) in &para.shown {
                    if (line.c0..line.c1).contains(cluster) {
                        assert_eq!(text, &page.number.to_string());
                        fields.push(page.number);
                    }
                }
            }
        }
    }
    assert_eq!(fields.len(), 2);
    assert!(fields[0] < fields[1]);
}

/// The field results shown on page `page` by the lines of `story`.
fn shown_in(l: &DocLayout, page: usize, story: StoryRef) -> Vec<String> {
    l.pages[page]
        .items
        .iter()
        .flat_map(|it| match it {
            Placed::Lines { story: s, para, .. } if *s == story => para.shown.iter().map(|s| s.1.clone()).collect(),
            _ => vec![],
        })
        .collect()
}

/// A page reference field showing `result` until it is updated.
fn pageref(instr: &str, result: &str) -> InlineObject {
    InlineObject::Field { instr: instr.into(), result: result.into(), locked: false, dirty: false, code: false, form: Default::default() }
}
