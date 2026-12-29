//! Text frames of the body (`w:framePr`): their place, the text around them, and the pictures,
//! footnotes and equations in them.

use doc4me_doc::para::{Anchor, FloatAlign};
use doc4me_doc::props::{FrameProps, FrameWrap, HeightRule};

use doc4me_doc::{Document, InlineObject, ParaProps, Paragraph, Path, Pos, StoryRef, Table};

use super::tests::{footnote, lay, page_float, para_boxes, rect_shape, shapes, text_box};
use crate::*;

/// The automatic equation numbers drawn in each body paragraph (from the layout of its last
/// piece, the one its last lines are drawn with), in order.
fn equation_numbers(l: &DocLayout) -> Vec<String> {
    let mut last: Vec<(u32, Arc<ParaLayout>)> = Vec::new();
    for it in l.pages.iter().flat_map(|p| p.items.iter()) {
        if let Placed::Lines { story: StoryRef::Body, path, para, .. } = it
            && let [b] = path.0[..]
        {
            match last.iter_mut().find(|e| e.0 == b) {
                Some(e) => e.1 = para.clone(),
                None => last.push((b, para.clone())),
            }
        }
    }
    last.sort_by_key(|e| e.0);
    let mut out = Vec::new();
    for (_, pl) in last {
        for (_, m) in &pl.maths {
            let all: String =
                m.items.iter().filter_map(|it| if let crate::math::MItem::Glyphs { text, .. } = it { Some(text.as_str()) } else { None }).collect();
            if let Some(at) = all.rfind('(') {
                out.push(all[at..].to_string());
            }
        }
    }
    out
}

/// A framed empty mark of another style closing a continuous section is still the paragraph
/// above: the same-style paragraph after it keeps its contextual space before (docxide-pdf
/// `continuous-context-frame1-same0-ctx1`, 12 pt kept in Word). Guards the framed path too: a mark
/// that skips the flow as a frame must still become the paragraph above (#2523 with #5455).
#[test]
fn a_framed_closing_mark_of_another_style_keeps_the_space_before_below_it() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    // From the first paragraph's baseline to the last's, less one 24 pt line.
    let gap = |contextual: bool| {
        let mut d = Document::new();
        for id in ["SpacingA", "SpacingB"] {
            Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: id.into(), name: id.into(), ..Default::default() });
        }
        let chr = doc4me_doc::CharProps { font: Some("Source Sans 3".into()), size: Some(12.0), ..Default::default() };
        let props = ParaProps {
            style: Some("SpacingA".into()),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line_spacing: Some(LineSpacing::Exactly(24.0)),
            ..Default::default()
        };
        let mut above = Paragraph::with_text("Above marker", chr.clone());
        above.props = props.clone();
        let mut mark = Paragraph::with_text("", chr.clone());
        mark.props = ParaProps {
            style: Some("SpacingB".into()),
            frame: Some(FrameProps {
                w: Some(150.0),
                x: 85.05,
                h_rel: Anchor::Column,
                v_rel: Anchor::Paragraph,
                wrap: FrameWrap::Auto,
                v_inline: true,
                ..Default::default()
            }),
            ..props.clone()
        };
        mark.section = Some(Box::new(SectionProps::default()));
        let mut below = Paragraph::with_text("Below marker", chr);
        below.props = ParaProps { space_before: Some(12.0), contextual_spacing: Some(contextual), ..props };
        d.body = vec![doc4me_doc::para_block(above), doc4me_doc::para_block(mark), doc4me_doc::para_block(below)];
        d.last_section.start = SectionStart::Continuous;
        let l = lay(&d);
        let baseline = |block: u32| {
            l.pages[0].items.iter().find_map(|i| match i {
                Placed::Lines { story: StoryRef::Body, path, para, y, .. } if path.0 == [block] => para.lines.first().map(|line| y + line.baseline),
                _ => None,
            })
        };
        let (Some(first), Some(last)) = (baseline(0), baseline(2)) else { panic!("no lines") };
        last - first - 24.0
    };
    let (with, without) = (gap(true), gap(false));
    assert!((with - without).abs() < 0.01, "contextual spacing dropped the space before: {with} with it, {without} without");
    assert!(without >= 12.0 - 0.01, "the 12 pt space before is kept: gap {without}");
}

/// A section starting a new page has nothing above it there, also after a continuous section that
/// started right under its paragraph above: the space after left on the page before doesn't raise
/// its first text above the body, with a page-anchored frame beside the text or without one.
#[test]
fn a_new_page_after_a_continuous_section_starts_at_the_body_top() {
    use doc4me_doc::props::LineSpacing;
    use doc4me_doc::section::{SectionProps, SectionStart};
    for framed in [false, true] {
        let mut d = Document::new();
        Arc::make_mut(&mut d.styles).upsert(doc4me_doc::Style { id: "SpacingA".into(), name: "SpacingA".into(), ..Default::default() });
        let para = |text: &str, section: Option<SectionProps>| {
            let mut p = Paragraph::with_text(text, Default::default());
            p.props = ParaProps {
                style: Some("SpacingA".into()),
                space_before: Some(0.0),
                space_after: Some(10.0),
                contextual_spacing: Some(true),
                line_spacing: Some(LineSpacing::Exactly(24.0)),
                ..Default::default()
            };
            p.section = section.map(Box::new);
            p
        };
        let continuous = SectionProps { start: SectionStart::Continuous, ..Default::default() };
        let mut body = vec![para("One", Some(SectionProps::default())), para("Two", Some(continuous))];
        if framed {
            let mut frame = para("Frame", None);
            frame.props.frame = Some(FrameProps {
                w: Some(100.0),
                x: 80.0,
                y: 300.0,
                h_rel: Anchor::Page,
                v_rel: Anchor::Page,
                wrap: FrameWrap::Around,
                ..Default::default()
            });
            body.push(frame);
        }
        body.push(para("Three", None));
        let last = body.len() - 1;
        d.body = body.into_iter().map(doc4me_doc::para_block).collect();
        d.last_section.start = SectionStart::NextPage;
        let l = lay(&d);
        let boxes = para_boxes(&l);
        let (page, _, top, _) = boxes[last];
        assert_eq!(page, 1, "framed={framed}: {boxes:?}");
        assert!((top - l.pages[1].body.y).abs() < 0.01, "framed={framed}: text at {top}, body at {}", l.pages[1].body.y);
    }
}

/// A text frame in a header, footer or cell (NIH's footers put the page number in one, centred,
/// with the footer text wrapping around it) is placed apart: it takes no room in the flow, sits
/// where its alignment says, and the text beside it keeps clear of it. WordCraft laid it out as
/// an ordinary paragraph, a line of its own above the footer text.
#[test]
fn a_text_frame_in_a_cell_floats_beside_the_text() {
    let mut d = Document::from_text("Above");
    let mut t = Table::new(1, 1, 300.0);
    let mut framed = Paragraph::with_text("7", Default::default());
    framed.props.frame = Some(FrameProps {
        h_align: Some(FloatAlign::End),
        h_rel: Anchor::Column,
        v_rel: Anchor::Paragraph,
        wrap: FrameWrap::Around,
        v_inline: true,
        ..Default::default()
    });
    let text = Paragraph::with_text("Cell text", Default::default());
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(framed), doc4me_doc::para_block(text)];
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let at = |i: u32| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, i]), off: 0 }).unwrap();
    let (frame, text) = (at(0), at(1));
    assert!((frame.top - text.top).abs() < 0.5, "the frame takes no room: {} vs {}", frame.top, text.top);
    assert!(frame.x > text.x + 200.0, "right-aligned in the cell: {} vs {}", frame.x, text.x);
}

/// A cell paragraph framed against the page (a divider page's floating table, its paragraphs
/// carrying the table's page position as a frame) stays in its cell in Word. WordCraft placed it
/// apart at the page offset, past the page's foot, and added a blank page per divider.
#[test]
fn a_page_anchored_frame_in_a_cell_stays_in_the_cell() {
    let mut d = Document::from_text("Above");
    let mut t = Table::new(1, 1, 300.0);
    let mut framed = Paragraph::with_text("Divider", Default::default());
    framed.props.frame = Some(FrameProps { y: 777.5, h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() });
    let text = Paragraph::with_text("Cell text", Default::default());
    t.rows[0].cells[0].blocks = vec![doc4me_doc::para_block(framed), doc4me_doc::para_block(text)];
    d.insert_block(StoryRef::Body, &Path::top(1), doc4me_doc::Block::Table(t)).unwrap();
    let l = lay(&d);
    let at = |i: u32| l.caret(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, i]), off: 0 }).unwrap();
    let (frame, text) = (at(0), at(1));
    assert!(text.top > frame.top + 5.0, "the framed paragraph takes its line: {} vs {}", frame.top, text.top);
    assert_eq!(l.pages.len(), 1, "no page for the frame's offset");
}

/// Word has no frames inside a text box: a paragraph there whose style carries a frame (a
/// letterhead's "Weld" and "Governor" styles, framed at the page's left) runs in the box's text
/// like any other. WordCraft placed each one apart at the frame's offset, so two of them in a row
/// were drawn over each other (#2357).
#[test]
fn a_frame_inside_a_text_box_flows_with_its_text() {
    let mut d = Document::from_text("Body");
    let id = text_box(&mut d, 0, "", 150.0, 120.0, Default::default());
    let frame = FrameProps { x: 27.3, y: 7.05, h_rel: Anchor::Page, v_rel: Anchor::Paragraph, wrap: FrameWrap::NotBeside, ..Default::default() };
    let para = |text: &str, framed: bool| {
        let mut p = Paragraph::with_text(text, Default::default());
        p.props.frame = framed.then_some(frame);
        doc4me_doc::para_block(p)
    };
    d.parts.get_mut(&id).unwrap().blocks = vec![para("Name", true), para("Secretary", true), para("Commissioner", false)];
    let l = lay(&d);
    let top = |i: usize| l.caret(&Pos { story: StoryRef::Part(id), path: Path::top(i), off: 0 }).unwrap().top;
    let (name, secretary, commissioner) = (top(0), top(1), top(2));
    assert!(secretary > name + 5.0, "the second framed paragraph goes under the first: {secretary} vs {name}");
    assert!(commissioner > secretary + 5.0, "the text after them follows: {commissioner} vs {secretary}");
}

/// Page-anchored body text frames use page coordinates; other anchors remain in body flow.
#[test]
fn a_body_text_frame_respects_its_anchors() {
    let mut d = Document::new();
    for i in 0..5 {
        d.insert_block(StoryRef::Body, &Path::top(i), (*doc4me_doc::para_block(Paragraph::with_text("Body line", Default::default()))).clone())
            .unwrap();
    }
    let mut framed = Paragraph::with_text("Framed line", Default::default());
    framed.props.frame = Some(FrameProps {
        w: Some(150.0),
        x: 340.0,
        y: 180.0,
        h_rel: Anchor::Page,
        v_rel: Anchor::Page,
        wrap: FrameWrap::NotBeside,
        ..Default::default()
    });
    d.insert_block(StoryRef::Body, &Path::top(5), (*doc4me_doc::para_block(framed)).clone()).unwrap();
    let note = footnote(&mut d, &Pos::body(5, "Framed line".len()), "Frame note payload.");
    let l = lay(&d);
    let at = l.caret(&Pos { story: StoryRef::Body, path: Path::top(5), off: 0 }).unwrap();
    assert!((at.x - 340.0).abs() < 0.5, "page-anchored frame x: {}", at.x);
    assert!((at.top - 180.0).abs() < 0.5, "page-anchored frame y: {}", at.top);
    assert!(l.caret(&d.start_of(StoryRef::Part(note))).is_some(), "the framed paragraph's footnote is placed");

    let mut flowing = Paragraph::with_text("Margin-anchored line", Default::default());
    flowing.props.frame = Some(FrameProps {
        w: Some(150.0),
        h_rel: Anchor::Margin,
        v_rel: Anchor::Page,
        wrap: FrameWrap::NotBeside,
        v_inline: true,
        ..Default::default()
    });
    d.insert_block(StoryRef::Body, &Path::top(6), (*doc4me_doc::para_block(flowing)).clone()).unwrap();
    let l = lay(&d);
    let at = l.caret(&Pos { story: StoryRef::Body, path: Path::top(6), off: 0 }).unwrap();
    assert!((at.x - 72.0).abs() < 0.5, "margin-anchored frame x: {}", at.x);
    assert!(at.top > 180.0, "margin-anchored frame should remain in body flow: {}", at.top);
}

/// Read view reflows the text onto pages as narrow as the window, where a page-anchored frame's
/// print-page position means nothing: it stays in the text flow, as in the continuous views,
/// instead of landing past the page's edge or over its text (#8533).
#[test]
fn a_page_anchored_frame_stays_in_the_flow_in_read_view() {
    let mut d = Document::from_text("Body line\nBody line\nBody line");
    let mut framed = Paragraph::with_text("Framed line", Default::default());
    framed.props.frame = Some(FrameProps {
        w: Some(150.0),
        x: 340.0,
        y: 180.0,
        h_rel: Anchor::Page,
        v_rel: Anchor::Page,
        wrap: FrameWrap::NotBeside,
        ..Default::default()
    });
    d.insert_block(StoryRef::Body, &Path::top(3), (*doc4me_doc::para_block(framed)).clone()).unwrap();
    let start = Pos { story: StoryRef::Body, path: Path::top(3), off: 0 };
    let end = Pos { off: "Framed line".len(), ..start.clone() };
    let opts = LayoutOptions { view: ViewMode::Read, web_width: 230.0, read_height: 390.0, ..Default::default() };
    let read = layout(&d, &mut LayoutCache::new(), &opts);
    let (a, b) = (read.caret(&start).unwrap(), read.caret(&end).unwrap());
    let page = &read.pages[a.page];
    assert!(a.x >= 0.0 && b.x <= page.w, "frame inside the {} pt page: {} to {}", page.w, a.x, b.x);
    let above = read.caret(&Pos { story: StoryRef::Body, path: Path::top(2), off: 0 }).unwrap();
    assert!(a.page > above.page || a.top >= above.top + above.height - 0.5, "frame below the text before it: {} vs {}", a.top, above.top);
    // Print Layout still puts it where its frame says, past the reading page's width.
    let print = lay(&d).caret(&start).unwrap();
    assert!(print.x > page.w && (print.top - a.top).abs() > 1.0, "print frame at its page position: {} {}", print.x, print.top);
}

/// A page-anchored body frame with no vertical offset or alignment (`<w:framePr w:wrap="around"/>`,
/// which reads as page anchors at 0) stays where its paragraph is: consecutive ones one below the
/// other, not all at the page's top edge (#10287).
#[test]
fn a_body_frame_with_no_vertical_position_stays_in_the_flow() {
    let mut d = Document::new();
    let texts = ["Body 1", "Body 2", "Body 3", "Framed 1", "Framed 2", "Framed 3", "After 1"];
    for (i, text) in texts.iter().enumerate() {
        let mut p = Paragraph::with_text(text, Default::default());
        if text.starts_with("Framed") {
            p.props.frame =
                Some(FrameProps { h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, v_inline: true, ..Default::default() });
        }
        d.insert_block(StoryRef::Body, &Path::top(i), (*doc4me_doc::para_block(p)).clone()).unwrap();
    }
    let l = lay(&d);
    let at = |i: usize| l.caret(&Pos { story: StoryRef::Body, path: Path::top(i), off: 0 }).unwrap();
    for i in 3..texts.len() {
        assert!(at(i).top > at(i - 1).top, "{:?} at {} is not below {:?} at {}", texts[i], at(i).top, texts[i - 1], at(i - 1).top);
    }
    for (i, text) in texts.iter().enumerate().filter(|(_, t)| t.starts_with("Framed")) {
        assert!((at(i).x - at(0).x).abs() < 0.5, "{text:?} starts at {}, the body at {}", at(i).x, at(0).x);
    }
}

/// A page-anchored body frame with an x offset and a width but no vertical position keeps its
/// horizontal place and width: it is placed at its x and its text wraps inside it, instead of
/// being laid out at the left margin across the column (#10379). An x alignment does the same.
#[test]
fn a_body_frame_with_x_but_no_y_keeps_its_horizontal_place() {
    let framed_doc = |frame: FrameProps, text: &str| {
        let mut d = Document::new();
        d.insert_block(StoryRef::Body, &Path::top(0), (*doc4me_doc::para_block(Paragraph::with_text("Body line", Default::default()))).clone())
            .unwrap();
        let mut framed = Paragraph::with_text(text, Default::default());
        framed.props.frame = Some(frame);
        d.insert_block(StoryRef::Body, &Path::top(1), (*doc4me_doc::para_block(framed)).clone()).unwrap();
        let l = lay(&d);
        (l.caret(&Pos { story: StoryRef::Body, path: Path::top(0), off: 0 }).unwrap(), l)
    };

    let text = "one two three four five six seven eight nine ten";
    let (body, l) = framed_doc(
        FrameProps {
            w: Some(150.0),
            x: 340.0,
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            wrap: FrameWrap::NotBeside,
            v_inline: true,
            ..Default::default()
        },
        text,
    );
    let start = l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: 0 }).unwrap();
    assert!((start.x - 340.0).abs() < 0.5, "frame with an x offset starts at its x: {}", start.x);
    assert!(start.x > body.x + 150.0, "frame starts well past the body margin, not at it: {} vs {}", start.x, body.x);
    let end = l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: text.len() }).unwrap();
    assert!(end.top > start.top, "its text wraps inside the frame width, so its end is below its start");
    assert!(end.x < start.x + 150.0 + 0.5, "its text ends inside the frame width: {}", end.x);

    let (body, l) = framed_doc(
        FrameProps {
            w: Some(150.0),
            h_align: Some(FloatAlign::End),
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            wrap: FrameWrap::NotBeside,
            v_inline: true,
            ..Default::default()
        },
        "Side note",
    );
    let at = l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: 0 }).unwrap();
    assert!(at.x > body.x + 300.0, "a right-aligned frame sits at the page's right, not the margin: {} vs {}", at.x, body.x);
}

/// Frames with no vertical position stand where their paragraphs are, the ones alike in one frame:
/// one below the other. The text after them goes beside or below as their wrapping says.
/// (WordCraft keeps such frames in the text, which goes on below them either way.)
#[test]
fn frames_with_no_vertical_position_stand_where_their_paragraphs_are() {
    let text = "one two three four five six seven eight nine ten";
    for (x, wrap) in [(340.0, FrameWrap::Around), (0.0, FrameWrap::Around), (340.0, FrameWrap::NotBeside), (0.0, FrameWrap::NotBeside)] {
        let frame = FrameProps { w: Some(150.0), x, h_rel: Anchor::Page, v_rel: Anchor::Page, wrap, v_inline: true, ..Default::default() };
        let mut d = Document::from_text(&["Body line", text, text, "After line"].join("\n"));
        for i in [1, 2] {
            d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.frame = Some(frame);
        }
        let l = lay(&d);
        let at = |i: usize, off: usize| l.caret(&Pos::body(i, off)).unwrap();
        let first = at(1, 0);
        assert!(first.top > at(0, 0).top && first.top < 120.0, "x {x}: the frame is below the line before it: {first:?}");
        assert!(at(2, 0).top > at(1, text.len()).top, "x {x}: the second paragraph is below the first in the frame");
        assert!((first.x - x).abs() < 0.5 && (at(2, 0).x - x).abs() < 0.5, "x {x}: {first:?}");
        let (after, end) = (at(3, 0), at(2, text.len()));
        if wrap == FrameWrap::Around {
            assert!((after.top - first.top).abs() < 0.5, "x {x}: the text after the frame goes beside it: {after:?}");
        } else {
            assert!(after.top > end.top, "x {x}: the text after the frame is below it: {after:?}");
        }
    }
}

/// Body text after a page-anchored text frame wraps around the frame as its wrap mode says:
/// below it for `notBeside`, beside it for `around`.
#[test]
fn body_text_wraps_around_a_page_anchored_text_frame() {
    let caret_after = |wrap: FrameWrap, h: f32| {
        let mut d = Document::new();
        let mut framed = Paragraph::with_text("Framed line", Default::default());
        framed.props.frame = Some(FrameProps {
            w: Some(150.0),
            h: Some(h),
            h_rule: HeightRule::Exact,
            x: 72.0,
            y: 72.0,
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            wrap,
            ..Default::default()
        });
        d.insert_block(StoryRef::Body, &Path::top(0), (*doc4me_doc::para_block(framed)).clone()).unwrap();
        d.insert_block(StoryRef::Body, &Path::top(1), (*doc4me_doc::para_block(Paragraph::with_text("Body line", Default::default()))).clone())
            .unwrap();
        let l = lay(&d);
        l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: 0 }).unwrap()
    };
    let below = caret_after(FrameWrap::NotBeside, 100.0);
    assert!(below.top >= 172.0 - 0.5, "text after a notBeside frame starts below it: {}", below.top);
    let beside = caret_after(FrameWrap::Around, 100.0);
    assert!(beside.x >= 222.0 - 0.5, "text after an around frame starts beside it: {}", beside.x);
    assert!(beside.top < 172.0, "text after an around frame stays beside it: {}", beside.top);
    // A frame down to the page's bottom edge leaves no room on its page: the text goes on to the
    // next page.
    let next = caret_after(FrameWrap::NotBeside, 720.0);
    assert_eq!(next.page, 1, "text after a frame that fills the page starts on the next page: {next:?}");
    assert!(next.top < 172.0, "text on the next page starts at its top: {}", next.top);
}

/// A page-anchored body frame with no width fits its text before right alignment.
#[test]
fn a_right_aligned_widthless_body_frame_fits_its_text() {
    let mut d = Document::from_text("Unframed\nImplicit\nExplicit\nFixed\nIn the flow");
    d.last_section.page_w = 432.0;
    d.last_section.page_h = 600.0;
    (d.last_section.margin_left, d.last_section.margin_right) = (36.0, 36.0);
    let page_frame = FrameProps { h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::None, v_inline: true, ..Default::default() };
    for (block, frame) in [
        (1, FrameProps { h_align: Some(FloatAlign::End), y: 110.0, v_inline: false, ..page_frame }),
        (2, FrameProps { h_align: Some(FloatAlign::End), y: 155.0, w: Some(80.0), v_inline: false, ..page_frame }),
        (3, FrameProps { x: 340.0, y: 205.0, w: Some(80.0), v_inline: false, ..page_frame }),
        (4, FrameProps { wrap: FrameWrap::Around, ..page_frame }),
    ] {
        d.para_mut(StoryRef::Body, &Path::top(block)).unwrap().props.frame = Some(frame);
    }

    let l = lay(&d);
    assert_eq!(l.pages.len(), 1);
    let caret = |block, off| l.caret(&Pos::body(block, off)).unwrap();
    let near = |value: f32, expected: f32| assert!((value - expected).abs() < 0.5, "{value} should be near {expected}");
    let implicit = caret(1, 0);
    near(implicit.top, 110.0);
    near(caret(1, "Implicit".len()).x, 432.0);
    assert!(implicit.x > 372.0, "the short frame starts near the right edge: {implicit:?}");

    let explicit = caret(2, 0);
    near(explicit.x, 352.0);
    near(explicit.top, 155.0);
    let fixed = caret(3, 0);
    near(fixed.x, 340.0);
    near(fixed.top, 205.0);
    let first = caret(0, 0);
    let flowing = caret(4, 0);
    near(first.x, 36.0);
    near(flowing.x, first.x);
    assert!(flowing.top > first.top && flowing.top < implicit.top, "the unpositioned frame stays in the body flow: {flowing:?}");
}

/// A page-anchored text frame is not content above the paragraph after it: a paragraph with a
/// page break before stays on the frame's page, and the frame's wrap area moves it below or
/// beside the frame.
#[test]
fn a_page_break_before_after_a_page_anchored_frame_keeps_one_page() {
    let caret_after = |wrap: FrameWrap| {
        let mut d = Document::new();
        let mut framed = Paragraph::with_text("Framed line", Default::default());
        framed.props.frame = Some(FrameProps {
            w: Some(150.0),
            h: Some(100.0),
            h_rule: HeightRule::Exact,
            x: 72.0,
            y: 72.0,
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            wrap,
            ..Default::default()
        });
        d.insert_block(StoryRef::Body, &Path::top(0), (*doc4me_doc::para_block(framed)).clone()).unwrap();
        let mut body = Paragraph::with_text("Body line", Default::default());
        body.props.page_break_before = Some(true);
        d.insert_block(StoryRef::Body, &Path::top(1), (*doc4me_doc::para_block(body)).clone()).unwrap();
        let l = lay(&d);
        (l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: 0 }).unwrap(), l.pages.len())
    };
    let (below, pages) = caret_after(FrameWrap::NotBeside);
    assert_eq!(below.page, 0, "a page break before after a frame stays on the frame's page");
    assert_eq!(pages, 1, "the frame's page is the only page: {pages}");
    assert!(below.top >= 172.0 - 0.5, "the text is below the frame: {}", below.top);
    let (beside, pages) = caret_after(FrameWrap::Around);
    assert_eq!(beside.page, 0, "a page break before after a frame stays on the frame's page");
    assert_eq!(pages, 1, "the frame's page is the only page: {pages}");
    assert!(beside.x >= 222.0 - 0.5, "the text is beside the frame: {}", beside.x);
}

/// A page-anchored text frame outside the column still blocks a paragraph whose negative indent
/// takes its text over the frame: the text goes on to the next page. A right-to-left paragraph's
/// leading indent is on the right.
#[test]
fn a_frame_beside_the_column_blocks_text_with_a_negative_indent() {
    let page_of_body = |frame_x: f32, rtl: bool| {
        let mut d = Document::new();
        let mut framed = Paragraph::with_text("Framed line", Default::default());
        framed.props.frame = Some(FrameProps {
            w: Some(50.0),
            h: Some(720.0),
            h_rule: HeightRule::Exact,
            x: frame_x,
            y: 72.0,
            h_rel: Anchor::Page,
            v_rel: Anchor::Page,
            wrap: FrameWrap::NotBeside,
            ..Default::default()
        });
        d.insert_block(StoryRef::Body, &Path::top(0), (*doc4me_doc::para_block(framed)).clone()).unwrap();
        let mut body = Paragraph::with_text("Body line", Default::default());
        body.props.indent_left = Some(-72.0);
        body.props.bidi = Some(rtl);
        d.insert_block(StoryRef::Body, &Path::top(1), (*doc4me_doc::para_block(body)).clone()).unwrap();
        let l = lay(&d);
        l.caret(&Pos { story: StoryRef::Body, path: Path::top(1), off: 0 }).unwrap().page
    };
    assert_eq!(page_of_body(0.0, false), 1, "text reaching left over the frame starts on the next page");
    assert_eq!(page_of_body(562.0, true), 1, "right-to-left text reaching right over the frame starts on the next page");
}

/// #8530: a body paragraph framed against the page draws its pictures and shapes at the frame, in
/// line with its text and floating (a letterhead's logo in a frame, say). They were left out.
#[test]
fn a_page_anchored_frame_draws_its_objects() {
    let mut d = Document::from_text("Logo \nBody");
    let frame =
        FrameProps { x: 300.0, y: 100.0, w: Some(200.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    d.insert_object(&Pos::body(0, 5), rect_shape(40.0, 20.0, Default::default()), &Default::default()).unwrap();
    d.insert_object(&Pos::body(0, 0), rect_shape(30.0, 30.0, page_float(400.0, 500.0)), &Default::default()).unwrap();
    let l = lay(&d);
    // The floating one is drawn where it says; the one in line is drawn with its line.
    let s = shapes(&l.pages[0].items);
    assert!(s.iter().any(|r| (r.x - 400.0).abs() < 0.5 && (r.y - 500.0).abs() < 0.5), "floating, where it says: {s:?}");
    // Both can be clicked and selected there: the one in line in the frame.
    let objects: Vec<Rect> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Object { rect, .. } => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(objects.len(), 2, "{objects:?}");
    assert!(
        objects.iter().any(|r| (r.w - 40.0).abs() < 0.5 && r.x >= 300.0 && r.x < 500.0 && r.y >= 99.0 && r.y < 140.0),
        "in line, in the frame: {objects:?}"
    );
}

/// #9835 review: the body text after a page-anchored framed paragraph wraps around the paragraph's
/// floating objects as their wrapping says, as it did when the paragraph flowed.
#[test]
fn body_text_wraps_around_a_page_anchored_frames_floats() {
    let mut d = Document::from_text("Logo\nBody text that runs along the top of the page beside the logo.");
    let frame =
        FrameProps { x: 400.0, y: 20.0, w: Some(100.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::Square, ..page_float(72.0, 72.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(150.0, 100.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let body = l.caret(&Pos::body(1, 0)).unwrap();
    assert!(body.x >= 222.0, "the body text starts right of the logo: {body:?}");
}

/// #9835 review: a page-anchored framed paragraph's own text goes around its floating objects as
/// their wrapping says, as the flow's does.
#[test]
fn a_page_anchored_frames_text_wraps_around_its_floats() {
    let mut d = Document::from_text("Framed text that runs over a few lines of the frame beside its picture.\nBody");
    let frame =
        FrameProps { x: 300.0, y: 20.0, w: Some(200.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::Square, ..page_float(300.0, 20.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(80.0, 60.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let first = l.caret(&Pos::body(0, 1)).unwrap();
    assert!(first.x >= 380.0, "the frame's first line starts right of its picture: {first:?}");
}

/// #9835 review: a page-anchored framed paragraph's object in front of the text is raised over
/// the text laid out after it, as the flow's floating objects are.
#[test]
fn a_page_anchored_frames_front_object_is_drawn_over_later_text() {
    let mut d = Document::from_text("Logo\nBody text under the logo.");
    let frame =
        FrameProps { x: 300.0, y: 20.0, w: Some(100.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::None, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    d.insert_object(&Pos::body(0, 0), rect_shape(150.0, 100.0, page_float(72.0, 72.0)), &Default::default()).unwrap();
    let l = lay(&d);
    let items = &l.pages[0].items;
    let shape = items.iter().position(|it| matches!(it, Placed::Shape { .. })).unwrap();
    let body = items.iter().position(|it| matches!(it, Placed::Lines { path, .. } if *path == Path::top(1))).unwrap();
    assert!(shape > body, "the shape ({shape}) comes after the body text ({body})");
}

/// #9835 review: a framed paragraph's float that covers the rest of the page is an obstruction at
/// the page's top as the frame is: the body text it pushes down goes on to the next page.
#[test]
fn a_frames_float_covering_the_page_moves_the_body_text_on() {
    let mut d = Document::from_text("Logo\nBody");
    let frame =
        FrameProps { x: 300.0, y: 20.0, w: Some(100.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::None, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::TopAndBottom, ..page_float(72.0, 72.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(200.0, 720.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let body = l.caret(&Pos::body(1, 0)).unwrap();
    assert_eq!(body.page, 1, "the body text below the float's foot is on the next page: {body:?}");
}

/// #9835 review: a float wrapped top and bottom over a frame's first line moves the frame's text
/// below it, as in the flow: the text is not drawn back at the frame's top, over the float.
#[test]
fn a_frames_top_and_bottom_float_moves_its_text_down() {
    let mut d = Document::from_text("Framed text.\nBody");
    let frame =
        FrameProps { x: 300.0, y: 100.0, w: Some(200.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::TopAndBottom, ..page_float(300.0, 100.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(200.0, 40.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let first = l.caret(&Pos::body(0, 1)).unwrap();
    assert!(first.top >= 140.0 - 0.5, "the frame's text starts below its float: {first:?}");
}

/// #9835 review: a frame aligned to the page's bottom moves up when its own float pushes its text
/// down; its text is laid out again around the float where the frame ends up, not where it was.
#[test]
fn a_bottom_aligned_frames_text_keeps_clear_of_its_float() {
    let mut d = Document::from_text("Framed text that runs over a few lines at the foot of the page here.\nBody");
    let frame = FrameProps {
        w: Some(150.0),
        v_align: Some(FloatAlign::End),
        h_rel: Anchor::Page,
        v_rel: Anchor::Page,
        wrap: FrameWrap::Around,
        x: 300.0,
        ..Default::default()
    };
    d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().props.frame = Some(frame);
    let page_h = d.last_section.page_h;
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::TopAndBottom, ..page_float(300.0, page_h - 30.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(150.0, 20.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let (top, bottom) = (page_h - 30.0, page_h - 10.0);
    let len = d.para(StoryRef::Body, &Path::top(0)).unwrap().len();
    for off in 1..len {
        let c = l.caret(&Pos::body(0, off)).unwrap();
        assert!(c.top + c.height <= top + 0.5 || c.top >= bottom - 0.5, "a line at {off} overlaps the float ({top}..{bottom}): {c:?}");
    }
}

/// #9835 review: laying a framed paragraph out again for its floats doesn't count its automatic
/// equation number again: it and the next paragraph's read (1) and (2).
#[test]
fn a_frame_laid_out_again_keeps_its_equation_number() {
    let eq = |s: &str| InlineObject::Equation {
        linear: s.into(),
        display: true,
        math: doc4me_doc::math::Math { nodes: doc4me_doc::math::parse_linear(s), ..Default::default() },
    };
    let mut d = Document::from_text("\nAfter");
    let frame =
        FrameProps { x: 300.0, y: 100.0, w: Some(200.0), h_rel: Anchor::Page, v_rel: Anchor::Page, wrap: FrameWrap::Around, ..Default::default() };
    let p0 = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
    p0.props.frame = Some(frame);
    p0.insert_object(0, eq("a=b#"), &Default::default()).unwrap();
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::Square, ..page_float(300.0, 100.0) };
    d.insert_object(&Pos::body(0, 0), rect_shape(40.0, 40.0, float), &Default::default()).unwrap();
    let p1 = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
    let n = p1.len();
    p1.insert_object(n, eq("c=d#"), &Default::default()).unwrap();
    assert_eq!(equation_numbers(&lay(&d)), ["(1)", "(2)"]);
}

/// A header's text frame: its floating object stands where it says on the page, not that far from
/// the frame, and the frame's text goes around it.
#[test]
fn a_float_in_a_headers_frame_is_placed_on_the_page() {
    let mut d = Document::from_text("Body");
    let frame = FrameProps { x: 200.0, y: 20.0, w: Some(200.0), h_rel: Anchor::Page, v_rel: Anchor::Page, ..Default::default() };
    let mut p = Paragraph::with_text("Framed text beside the logo of the letterhead.", Default::default());
    p.props.frame = Some(frame);
    let id = d.add_part(doc4me_doc::PartKind::Header, vec![doc4me_doc::para_block(p), doc4me_doc::para_block(Paragraph::default())]);
    d.last_section.headers.default = Some(id);
    let float = doc4me_doc::para::Float { wrap: doc4me_doc::para::Wrap::Square, ..page_float(200.0, 20.0) };
    let start = Pos { story: StoryRef::Part(id), path: Path::top(0), off: 0 };
    d.insert_object(&start, rect_shape(80.0, 60.0, float), &Default::default()).unwrap();
    let l = lay(&d);
    let logo = shapes(&l.pages[0].header);
    assert!(logo.iter().any(|r| (r.x - 200.0).abs() < 0.5 && (r.y - 20.0).abs() < 0.5), "{logo:?}");
    let first = l.caret_on(&Pos { off: 1, ..start }, 0).unwrap();
    assert!(first.x >= 280.0 - 0.5, "the frame's text starts right of its logo: {first:?}");
}

/// A heading kept with the next paragraph counts what comes after a frame between them, not the
/// frame: it takes no room in the text.
#[test]
fn a_frame_takes_no_room_in_a_keep_with_next_chain() {
    let page_of_heading = |framed: bool| {
        (5..60).find(|&fill| {
            let mut lines = vec!["Line".to_string(); fill];
            lines.extend(["Heading".into(), "Framed ".repeat(60), "Text".into()]);
            let mut d = Document::from_text(&lines.join("\n"));
            d.para_mut(StoryRef::Body, &Path::top(fill)).unwrap().props.keep_next = Some(true);
            let q = d.para_mut(StoryRef::Body, &Path::top(fill + 1)).unwrap();
            q.props.keep_next = Some(true);
            q.props.keep_lines = Some(true);
            if framed {
                q.props.frame = Some(FrameProps {
                    x: 20.0,
                    y: 20.0,
                    w: Some(500.0),
                    wrap: FrameWrap::None,
                    h_rel: Anchor::Page,
                    v_rel: Anchor::Page,
                    ..Default::default()
                });
            }
            let l = lay(&d);
            l.caret(&Pos::body(fill, 0)).unwrap().page == 1
        })
    };
    let (framed, plain) = (page_of_heading(true).unwrap(), page_of_heading(false).unwrap());
    assert!(framed > plain + 2, "the heading moves on after {framed} lines before a frame, {plain} before the same text in the flow");
}
