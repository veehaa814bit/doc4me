//! Text boxes' text direction, alignment and linked boxes (Shape Format › Text).

use super::*;
use doc4me_doc::props::{TextVert, VAlign};
use doc4me_doc::{PartKind, Pos, TextBody, para_block};

/// Word's default text box margins: 0.1" left and right, 0.05" top and bottom.
const BOX_INSET_X: f32 = 7.2;
const BOX_INSET_Y: f32 = 3.6;

fn lay(doc: &Document) -> DocLayout {
    let mut c = LayoutCache::new();
    layout(doc, &mut c, &LayoutOptions::default())
}

/// A text box `w` × `h` showing `text`, inline at the end of body paragraph `para`; its story id.
fn text_box(d: &mut Document, para: usize, text: &str, w: f32, h: f32, body: TextBody) -> u32 {
    text_box_with(d, para, text, w, h, body, Default::default())
}

/// [`text_box`], placed and sized as `float` says.
fn text_box_with(d: &mut Document, para: usize, text: &str, w: f32, h: f32, body: TextBody, float: doc4me_doc::para::Float) -> u32 {
    let id = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text(text, Default::default()))]);
    if let Some(p) = d.parts.get_mut(&id) {
        p.body = body;
    }
    let shape = InlineObject::Shape {
        kind: doc4me_doc::para::ShapeKind::TextBox,
        w,
        h,
        fill: None,
        stroke: None,
        stroke_width: 1.0,
        float,
        story: Some(id),
        effects: Default::default(),
        freeform: None,
        extra: Default::default(),
    };
    let off = d.para(StoryRef::Body, &Path::top(para)).map_or(0, |p| p.len());
    d.insert_object(&Pos::body(para, off), shape, &Default::default()).unwrap();
    id
}

/// The lines of story `id` on the first page: (x, y, turn, l0, l1).
fn lines(l: &DocLayout, id: u32) -> Vec<(f32, f32, TextDirection, usize, usize)> {
    l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Part(s), x, y, turn, l0, l1, .. } if *s == id => Some((*x, *y, *turn, *l0, *l1)),
            _ => None,
        })
        .collect()
}

fn frame_of(l: &DocLayout, id: u32) -> Rect {
    l.find_object(0, |o| o.text_box == Some(id)).unwrap().rect
}

#[test]
fn align_text_and_text_direction_place_the_text_in_the_box() {
    let at = |body: TextBody| {
        let mut d = Document::from_text("x");
        let id = text_box(&mut d, 0, "Hi", 144.0, 144.0, body);
        let l = lay(&d);
        (lines(&l, id)[0], frame_of(&l, id))
    };
    let ((_, top, turn, ..), r) = at(TextBody::default());
    assert_eq!(turn, TextDirection::Horizontal);
    assert!((top - (r.y + BOX_INSET_Y)).abs() < 1.0, "top-aligned text starts under the top inset: {top} in {r:?}");
    let ((_, mid, ..), _) = at(TextBody { anchor: VAlign::Center, ..Default::default() });
    let ((_, bottom, ..), _) = at(TextBody { anchor: VAlign::Bottom, ..Default::default() });
    assert!(mid > top + 40.0 && bottom > mid + 40.0, "{top} {mid} {bottom}");
    assert!(bottom < r.bottom() - BOX_INSET_Y, "the line stays inside the box");
    // Rotated 90°: lines run down from the top right corner; 270°: up from the bottom left.
    let ((x, y, turn, ..), r) = at(TextBody { vert: TextVert::Vert, ..Default::default() });
    assert_eq!(turn, TextDirection::Down);
    assert!((x - (r.right() - BOX_INSET_X)).abs() < 1.0 && (y - (r.y + BOX_INSET_Y)).abs() < 1.0, "{x},{y} in {r:?}");
    let ((x, y, turn, ..), r) = at(TextBody { vert: TextVert::Vert270, anchor: VAlign::Bottom, ..Default::default() });
    assert_eq!(turn, TextDirection::Up);
    assert!(x > r.x + 100.0 && (y - (r.bottom() - BOX_INSET_Y)).abs() < 1.0, "bottom-aligned turned text sits at the far side: {x},{y} in {r:?}");
    // The box's own margins (`lIns`…): none at all puts the text at the box's corner.
    let ((x, y, ..), r) = at(TextBody { insets: Some([0, 0, 0, 0]), ..Default::default() });
    assert!((x - r.x).abs() < 0.5 && (y - r.y).abs() < 1.0, "{x},{y} in {r:?}");
    let ((x, ..), r) = at(TextBody { insets: Some([254_000, 0, 0, 0]), ..Default::default() });
    assert!((x - (r.x + 20.0)).abs() < 0.5, "a 20pt left margin: {x} in {r:?}");
    // Stacked: one letter to a line, upright.
    let mut d = Document::from_text("x");
    let id = text_box(&mut d, 0, "Hi", 144.0, 144.0, TextBody { vert: TextVert::Stacked, ..Default::default() });
    let l = lay(&d);
    let (.., l0, l1) = lines(&l, id)[0];
    assert_eq!(l1 - l0, 2, "two letters, two lines");
}

#[test]
fn linked_boxes_continue_the_text() {
    let mut d = Document::from_text("one\ntwo");
    let text = "Words that run on well past the first little box. ".repeat(6);
    let a = text_box(&mut d, 0, &text, 144.0, 48.0, TextBody::default());
    let b = text_box(&mut d, 1, "", 144.0, 400.0, TextBody::default());
    let unlinked = lay(&d);
    let shown = |l: &DocLayout| lines(l, a).iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>();
    let in_a = shown(&unlinked);
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    let l = lay(&d);
    // Both boxes show (and edit) the first box's story.
    let frames: Vec<Rect> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Object { rect, text_box: Some(s), .. } if *s == a => Some(*rect),
            _ => None,
        })
        .collect();
    assert_eq!(frames.len(), 2);
    let rb = frames[1];
    let ls = lines(&l, a);
    // The first box shows what fits; the second picks up at the next line, at its top.
    let (first, rest): (Vec<(f32, f32, TextDirection, usize, usize)>, Vec<_>) = ls.iter().partition(|(_, y, ..)| *y < rb.y);
    assert_eq!(first.iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>(), in_a);
    let (_, y, _, l0, _) = rest[0];
    assert_eq!(l0, in_a, "continues with the first line the first box couldn't show");
    assert!((y - (rb.y + BOX_INSET_Y)).abs() < 1.0);
    // Every line shows once.
    let total = ls.iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>();
    let all = l.pages[0].items.iter().find_map(|it| match it {
        Placed::Lines { story: StoryRef::Part(s), para, .. } if *s == a => Some(para.lines.len()),
        _ => None,
    });
    assert_eq!(Some(total), all);
}

#[test]
fn hostile_link_chains_stay_bounded() {
    // Boxes linking in a circle show their own text; a box linking to itself too.
    let mut d = Document::from_text("one\ntwo\nthree");
    let a = text_box(&mut d, 0, "A", 72.0, 36.0, TextBody::default());
    let b = text_box(&mut d, 1, "B", 72.0, 36.0, TextBody::default());
    let c = text_box(&mut d, 2, "C", 72.0, 36.0, TextBody::default());
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    d.parts.get_mut(&b).unwrap().body.next = Some(a);
    d.parts.get_mut(&c).unwrap().body.next = Some(c);
    assert!(d.text_box_chains().is_empty());
    let l = lay(&d);
    for id in [a, b, c] {
        assert_eq!(lines(&l, id).len(), 1, "box {id} shows its own text");
    }
}

#[test]
fn a_text_box_that_does_not_wrap_keeps_each_paragraph_on_one_line() {
    // zenodo-163: a 207 pt footer box with wrap="none" shows its 30-word line whole, running past
    // the box's right edge; wrapping, the same text takes several lines and loses its end.
    let text = "RAQAMLI IQTISODIYOT ILMIY-ELEKTRON JURNALI | 15-SON | 2026 ".repeat(3);
    let make = |no_wrap| {
        let mut d = Document::from_text("anchor");
        let id = text_box(&mut d, 0, text.trim_end(), 144.0, 120.0, TextBody { no_wrap, ..Default::default() });
        (lay(&d), id)
    };
    let (unwrapped, uid) = make(true);
    let (wrapped, wid) = make(false);
    let count = |l: &DocLayout, id| lines(l, id).iter().map(|(.., a, b)| b - a).sum::<usize>();
    assert_eq!(count(&unwrapped, uid), 1, "one line without wrapping");
    assert!(count(&wrapped, wid) > 1, "the default box wraps");
    let x = lines(&unwrapped, uid)[0].0;
    assert!((x - frame_of(&unwrapped, uid).x - BOX_INSET_X).abs() < 0.5, "the line starts at the left margin");

    // A centred line too (a watermark): it is measured by its own width, so it stays in the box.
    let mut d = Document::from_text("anchor");
    let id = text_box(&mut d, 0, "DRAFT", 300.0, 120.0, TextBody { no_wrap: true, ..Default::default() });
    if let Some(Block::Para(p)) = d.parts.get_mut(&id).and_then(|p| p.blocks.first_mut()).map(Arc::make_mut) {
        p.props.align = Some(doc4me_doc::props::Align::Center);
    }
    let l = lay(&d);
    let frame = frame_of(&l, id);
    let text_x: Vec<f32> = l.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Part(s), x, para, l0, .. } if *s == id => {
                para.lines.get(*l0).and_then(|line| line.xs.first()).map(|lx| x + lx)
            }
            _ => None,
        })
        .collect();
    assert_eq!(text_x.len(), 1, "the centred line is shown");
    assert!(text_x[0] >= frame.x - 0.5 && text_x[0] < frame.right(), "text at {} in {frame:?}", text_x[0]);
}

#[test]
fn a_floating_auto_fit_text_box_grows_instead_of_losing_its_last_line() {
    let make = |auto_fit| {
        let mut d = Document::from_text("anchor");
        let id = text_box(&mut d, 0, &"Words filling several lines. ".repeat(12), 144.0, 36.0, TextBody { auto_fit, ..Default::default() });
        if let Some(InlineObject::Shape { float, .. }) = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().objects.first_mut() {
            float.wrap = doc4me_doc::para::Wrap::InFrontOfText;
        }
        let l = lay(&d);
        (l, id)
    };
    let (fixed, fixed_id) = make(false);
    let (grown, grown_id) = make(true);
    let count = |l: &DocLayout, id| lines(l, id).iter().map(|(.., a, b)| b - a).sum::<usize>();
    assert!(frame_of(&grown, grown_id).h > frame_of(&fixed, fixed_id).h + 50.0);
    assert!(count(&grown, grown_id) > count(&fixed, fixed_id));
    let rendered = grown.pages[0]
        .items
        .iter()
        .filter_map(|it| match it {
            Placed::Lines { story: StoryRef::Part(id), para, l1, .. } if *id == grown_id => {
                l1.checked_sub(1).and_then(|i| para.lines.get(i)).map(|l| l.end)
            }
            _ => None,
        })
        .next_back();
    assert_eq!(rendered, Some(crate::para::LineEnd::Para));
}

#[test]
fn auto_fit_does_not_measure_a_linked_boxes_unused_story() {
    let mut d = Document::from_text("one\ntwo");
    let a = text_box(&mut d, 0, "Short", 144.0, 36.0, TextBody::default());
    let b = text_box(&mut d, 1, &"Unused story. ".repeat(50), 144.0, 36.0, TextBody { auto_fit: true, ..Default::default() });
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    let obj = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().objects.first_mut().unwrap();
    if let InlineObject::Shape { float, .. } = obj {
        float.wrap = doc4me_doc::para::Wrap::InFrontOfText;
    }
    let l = lay(&d);
    let rect = l.pages[0]
        .items
        .iter()
        .find_map(|it| match it {
            Placed::Object { path, rect, .. } if *path == Path::top(1) => Some(*rect),
            _ => None,
        })
        .unwrap();
    assert!((rect.h - 36.0).abs() < 0.01);
}

/// Where box `id` is drawn on page `page`.
fn first_frame(l: &DocLayout, page: usize, id: u32) -> Rect {
    let of = |items: &[Placed]| {
        items.iter().find_map(|it| match it {
            Placed::Object { rect, text_box: Some(s), .. } if *s == id => Some(*rect),
            _ => None,
        })
    };
    of(&l.pages[page].items).or_else(|| of(&l.pages[page].header)).unwrap()
}

/// a linked box sized as a share of the page or a margin takes its share of the chain's
/// text at the size it is drawn, as a box drawn that size by its own width does.
#[test]
fn a_linked_box_sized_by_a_share_splits_the_text_at_its_drawn_size() {
    use doc4me_doc::para::{Float, RelSize, SizeFrom};
    let text = "Words that run on well past the first little box. ".repeat(12);
    let chain = |rel: bool| {
        let mut d = Document::from_text("one\ntwo");
        let w = if rel { 72.0 } else { d.last_section.text_width() };
        let rel_w = rel.then_some(RelSize { from: SizeFrom::Margin, pct: 100_000 });
        let a = text_box_with(&mut d, 0, &text, w, 60.0, TextBody::default(), Float { rel_w, ..crate::tests::page_float(72.0, 72.0) });
        let b = text_box_with(&mut d, 1, "", 144.0, 400.0, TextBody::default(), crate::tests::page_float(72.0, 300.0));
        d.parts.get_mut(&a).unwrap().body.next = Some(b);
        let l = lay(&d);
        // The lines both boxes show: fewer when the first box takes more of the text.
        (first_frame(&l, 0, a).w, lines(&l, a).iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>())
    };
    let (drawn_w, drawn) = chain(true);
    let (own_w, own) = chain(false);
    assert!((drawn_w - own_w).abs() < 0.01, "{drawn_w} {own_w}");
    assert_eq!(drawn, own, "the first box takes the text that fits the width it is drawn at");
}

/// a linked box in line with text keeps its own size whatever share of the page or a margin
/// it holds: it is drawn at that size, and its part of the text is split there.
#[test]
fn an_inline_linked_box_splits_the_text_at_its_own_size() {
    use doc4me_doc::para::{Float, RelSize, SizeFrom};
    let text = "Words that run on well past the first little box. ".repeat(12);
    let chain = |rel: bool| {
        let mut d = Document::from_text("one\ntwo");
        let rel_w = rel.then_some(RelSize { from: SizeFrom::Margin, pct: 100_000 });
        let a = text_box_with(&mut d, 0, &text, 72.0, 60.0, TextBody::default(), Float { rel_w, ..Default::default() });
        let b = text_box_with(&mut d, 1, "", 144.0, 400.0, TextBody::default(), crate::tests::page_float(72.0, 300.0));
        d.parts.get_mut(&a).unwrap().body.next = Some(b);
        let l = lay(&d);
        (first_frame(&l, 0, a).w, lines(&l, a).iter().map(|(.., l0, l1)| l1 - l0).sum::<usize>())
    };
    let (shared_w, shared) = chain(true);
    assert!((shared_w - 72.0).abs() < 0.01, "{shared_w}");
    assert_eq!(shared, chain(false).1);
}

/// a linked box on an even page, sized as a share of the inside margin, takes its part of
/// the text at its size there: with a left margin of 90 pt and a right one of 54, the inside one
/// is 90 pt on page 2 (54 on an odd page).
#[test]
fn a_linked_box_on_an_even_page_splits_the_text_at_its_size_there() {
    use doc4me_doc::para::{Float, RelSize, SizeFrom};
    let text = "Words that run on well past the first little box. ".repeat(12);
    let chain = |rel: bool| {
        let mut d = Document::from_text("one\ntwo\nthree");
        d.last_section.margin_left = 90.0;
        d.last_section.margin_right = 54.0;
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().props.page_break_before = Some(true);
        let w = if rel { 20.0 } else { 90.0 };
        let rel_w = rel.then_some(RelSize { from: SizeFrom::InsideMargin, pct: 100_000 });
        let a = text_box_with(&mut d, 1, &text, w, 200.0, TextBody::default(), Float { rel_w, ..crate::tests::page_float(0.0, 72.0) });
        let b = text_box_with(&mut d, 2, "", 144.0, 400.0, TextBody::default(), crate::tests::page_float(200.0, 300.0));
        d.parts.get_mut(&a).unwrap().body.next = Some(b);
        let l = lay(&d);
        let w = first_frame(&l, 1, a).w;
        let shown: usize = l.pages[1]
            .items
            .iter()
            .filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Part(s), l0, l1, .. } if *s == a => Some(l1 - l0),
                _ => None,
            })
            .sum();
        (w, shown)
    };
    let (drawn_w, drawn) = chain(true);
    let (own_w, own) = chain(false);
    assert_eq!(drawn_w, own_w, "drawn 90 pt wide on page 2");
    assert!(drawn > 0);
    assert_eq!(drawn, own, "the first box takes the text that fits it on page 2");
}

/// a linked box in a header sized as a share of the margin takes its part of the chain's
/// text at the size it is drawn in the header, as a box that size by its own width does.
#[test]
fn a_linked_box_in_a_header_sized_by_a_share_splits_the_text_at_its_drawn_size() {
    use doc4me_doc::para::{Float, RelSize, SizeFrom};
    let text = "Words that run on well past the first little box. ".repeat(12);
    let chain = |rel: bool| {
        let mut d = Document::from_text("one\ntwo");
        let w = if rel { 72.0 } else { d.last_section.text_width() };
        let rel_w = rel.then_some(RelSize { from: SizeFrom::Margin, pct: 100_000 });
        let a = text_box_with(&mut d, 0, &text, w, 60.0, TextBody::default(), Float { rel_w, ..crate::tests::page_float(72.0, 72.0) });
        let b = text_box_with(&mut d, 1, "", 144.0, 400.0, TextBody::default(), crate::tests::page_float(72.0, 300.0));
        d.parts.get_mut(&a).unwrap().body.next = Some(b);
        // Both boxes' paragraphs become the header's.
        let blocks = std::mem::replace(&mut d.body, Document::from_text("body").body);
        let hid = d.add_part(PartKind::Header, blocks);
        d.last_section.headers.default = Some(hid);
        let l = lay(&d);
        let header = &l.pages[0].header;
        let w = header
            .iter()
            .filter_map(|it| match it {
                Placed::Object { rect, text_box: Some(s), .. } if *s == a => Some(*rect),
                _ => None,
            })
            .min_by(|p, q| (p.y, p.x).partial_cmp(&(q.y, q.x)).unwrap())
            .unwrap()
            .w;
        // The lines both boxes show: fewer when the first box takes more of the text.
        let shown: usize = header
            .iter()
            .filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Part(s), l0, l1, .. } if *s == a => Some(l1 - l0),
                _ => None,
            })
            .sum();
        (w, shown)
    };
    let (drawn_w, drawn) = chain(true);
    let (own_w, own) = chain(false);
    assert!((drawn_w - own_w).abs() < 0.01, "{drawn_w} {own_w}");
    assert!(drawn > 0);
    assert_eq!(drawn, own, "the first box takes the text that fits the width it is drawn at in the header");
}

/// A header repeated on pages of both kinds splits its linked boxes' text at the size each page
/// draws them at, and a list in that text numbers the same on every page.
#[test]
fn a_header_chain_splits_its_text_for_odd_and_even_pages() {
    use doc4me_doc::para::{Float, RelSize, SizeFrom};
    let text = "Words that run on well past the first little box. ".repeat(12);
    let shown = |own: Option<f32>| {
        let mut d = Document::from_text("one\ntwo");
        let rel_w = own.is_none().then_some(RelSize { from: SizeFrom::InsideMargin, pct: 100_000 });
        let a =
            text_box_with(&mut d, 0, &text, own.unwrap_or(30.0), 60.0, TextBody::default(), Float { rel_w, ..crate::tests::page_float(0.0, 72.0) });
        let b = text_box_with(&mut d, 1, "", 144.0, 400.0, TextBody::default(), crate::tests::page_float(200.0, 300.0));
        d.parts.get_mut(&a).unwrap().body.next = Some(b);
        let pages = Document::from_text("1\n2\n3\n4").body;
        let blocks = std::mem::replace(&mut d.body, pages);
        for i in 1..4 {
            d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.page_break_before = Some(true);
        }
        let hid = d.add_part(PartKind::Header, blocks);
        d.last_section.headers.default = Some(hid);
        (d.last_section.margin_left, d.last_section.margin_right) = (108.0, 54.0);
        let l = lay(&d);
        // Where the text of the first box ends.
        let end = |p: &crate::Page| -> usize {
            let first = p.header.iter().filter_map(|it| match it {
                Placed::Lines { story: StoryRef::Part(s), para, l1, x, .. } if *s == a && *x < 200.0 => para.lines.get(l1 - 1).map(|l| l.stop),
                _ => None,
            });
            first.max().unwrap()
        };
        l.pages.iter().map(end).collect::<Vec<_>>()
    };
    // The inside margin is the right one on an odd page and the left one on an even page.
    let (odd, even) = (shown(Some(54.0)), shown(Some(108.0)));
    assert_eq!(odd.len(), 4);
    assert_ne!(odd[0], even[0]);
    assert_eq!(shown(None), [odd[0], even[0], odd[0], even[0]]);
}

/// A chain whose story holds one of its own boxes still shows the story's text: laying the inner
/// box out, which shows nothing, doesn't stand for the whole chain.
#[test]
fn a_chain_box_inside_its_own_story_keeps_the_outer_text() {
    let mut d = Document::from_text("one\ntwo");
    let a = text_box(&mut d, 0, "Outer text", 200.0, 100.0, TextBody::default());
    let b = text_box(&mut d, 1, "", 100.0, 60.0, TextBody::default());
    d.parts.get_mut(&a).unwrap().body.next = Some(b);
    let inner = d.para(StoryRef::Body, &Path::top(1)).unwrap().objects[0].clone();
    d.insert_object(&Pos { story: StoryRef::Part(a), path: Path::top(0), off: 5 }, inner, &Default::default()).unwrap();
    assert!(!lines(&lay(&d), a).is_empty());
}

/// A warped text box inside a group (WordArt in a Word 2007 locked canvas) is drawn bent
/// and stretched over its frame, as one on its own is, by the PDF export too (it draws the page
/// one item at a time); without the warp its text is plain.
#[test]
fn a_warped_text_box_in_a_group_is_drawn_bent() {
    use doc4me_doc::para::{Anchor, Float, GroupChild, ShapeKind, Wrap};
    use kurbo::Shape as _;
    let drawn = |warp: Option<doc4me_doc::wordart::TextWarp>| {
        let mut d = Document::from_text("Under the group.");
        let id = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Wide", Default::default()))]);
        let member = InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: 200.0,
            h: 60.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float: Float::default(),
            story: Some(id),
            effects: Default::default(),
            freeform: None,
            extra: doc4me_doc::connector::ShapeExtra { warp, ..Default::default() },
        };
        let float = Float { wrap: Wrap::InFrontOfText, h_rel: Anchor::Column, v_rel: Anchor::Paragraph, x: 20.0, y: 20.0, ..Default::default() };
        let group = InlineObject::Group {
            w: 240.0,
            h: 100.0,
            float,
            ch_w: 240.0,
            ch_h: 100.0,
            children: vec![GroupChild { x: 20.0, y: 20.0, obj: member }],
            canvas: None,
        };
        d.insert_object(&Pos::body(0, 0), group, &Default::default()).unwrap();
        let l = lay(&d);
        let page = &l.pages[0];
        let arts = |draws: Vec<crate::display::Draw>| {
            draws
                .into_iter()
                .filter_map(|i| match i {
                    crate::display::Draw::Art { path, .. } => Some(path.bounding_box()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        // The page as drawn on screen, and one item at a time as the PDF export draws it.
        let shown = crate::display::ItemDisplay::new(&d, page);
        let opts = Default::default();
        let per_item = page.header.iter().chain(&page.footer).chain(&page.items).flat_map(|it| shown.draws(it, &opts)).collect();
        (arts(crate::display::page_display(&d, page, &opts)), arts(per_item))
    };
    let (bent, per_item) = drawn(doc4me_doc::wordart::TextWarp::new("textChevron"));
    let [art] = bent.as_slice() else { panic!("one bent text: {bent:?}") };
    // Stretched over the 200 pt frame inside its 7.2 pt margins.
    assert!((art.width() - 185.6).abs() < 2.0, "{art:?}");
    assert_eq!(per_item, bent, "the PDF export draws it bent too");
    assert_eq!(drawn(None), (Vec::new(), Vec::new()), "plain text without a warp");
}
