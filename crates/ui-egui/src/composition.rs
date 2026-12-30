//! The text an input method is composing (Japanese, Chinese, Korean …), drawn at the caret in the
//! font, size and place it will have once typed, as Word draws it.

use doc4me_doc::resolve::ResolvedChar;
use doc4me_doc::{CharProps, Document, Paragraph, Pos, StoryRef};
use doc4me_layout::{DocLayout, LayoutCache, LayoutOptions, Placed};
use egui::{Color32, Rect, Stroke, pos2, vec2};

use crate::WordApp;

/// Longest composition drawn (characters): input methods compose a phrase, hostile events more.
const MAX_CHARS: usize = 400;
/// Widest picture of a composition, device pixels (less where the graphics card takes less).
const MAX_PIXELS: usize = 4096;

/// A composition drawn in the document's font: an ink mask to tint, and where things are in it
/// (points, from the caret's point on the baseline).
pub(crate) struct Composed {
    look: (String, CharProps, u32),
    ink: egui::TextureHandle,
    /// The picture's area.
    area: Rect,
    width: f32,
    ascent: f32,
    descent: f32,
    /// The caret's place before each character, and after the last.
    carets: Vec<f32>,
}

/// What [`picture`] makes, before it is a texture.
struct Picture {
    ink: egui::ColorImage,
    area: Rect,
    width: f32,
    ascent: f32,
    descent: f32,
    carets: Vec<f32>,
}

/// The shape of text typed as `r`, said outright: colours, highlighting and effects are left out,
/// as the composition is drawn in the caret's colour.
fn plain_look(r: &ResolvedChar) -> CharProps {
    CharProps {
        font: Some(r.font.clone()),
        size: Some(r.size),
        bold: Some(r.bold),
        italic: Some(r.italic),
        vert_align: Some(r.vert_align),
        caps: Some(r.caps),
        small_caps: Some(r.small_caps),
        spacing: Some(r.spacing),
        scale: Some(r.scale),
        position: Some(r.position),
        lang: r.lang.clone(),
        no_proof: Some(true),
        rtl: Some(r.rtl),
        cs: Some(r.cs),
        font_cs: Some(r.font_cs.clone()),
        font_ea: r.font_ea.clone(),
        hint_ea: Some(r.hint_ea),
        size_cs: Some(r.size_cs),
        bold_cs: Some(r.bold_cs),
        italic_cs: Some(r.italic_cs),
        ..Default::default()
    }
}

/// How text typed at the caret looks, and the baseline (page points) it sits on. `None` in text
/// turned on its side.
fn typing_look(app: &WordApp, layout: &DocLayout) -> Option<(CharProps, f32)> {
    let s = &app.session;
    let (run, baseline) = layout.typing_run(&s.sel.focus, s.page_hint)?;
    // Formatting chosen for the next character counts before the text beside the caret.
    let look = if s.pending.is_some() {
        let style = s.doc.para_at(&s.sel.focus).and_then(|p| p.props.style.clone());
        plain_look(&s.doc.styles.resolve_char_in(style.as_deref(), None, &s.typing_props()))
    } else {
        plain_look(&run.rc)
    };
    Some((look, baseline))
}

/// Lay `text` out on one line in `look` and rasterise it at `scale` pixels per point, at most
/// `side` pixels a side.
fn picture(text: &str, look: &CharProps, scale: f32, side: usize) -> Option<Picture> {
    let mut d = Document::new();
    d.body = vec![doc4me_doc::para_block(Paragraph::with_text(text, look.clone()))];
    d.last_section.page_w = 20_000.0;
    d.last_section.page_h = 4_000.0;
    let l = doc4me_layout::layout(&d, &mut LayoutCache::new(), &LayoutOptions::default());
    let page = l.pages.first()?;
    let (para, y) = page.items.iter().find_map(|i| match i {
        Placed::Lines { story: StoryRef::Body, para, y, .. } => Some((para, *y)),
        _ => None,
    })?;
    let line = para.lines.first()?;
    let baseline = y + line.baseline - line.top;
    let (ascent, descent) = para.caret_metrics(0);
    let ends = std::iter::once(0).chain(text.char_indices().map(|(i, c)| i + c.len_utf8()));
    let at: Vec<f32> = ends.map(|off| l.caret(&Pos::body(0, off)).filter(|c| c.page == 0).map(|c| c.x)).collect::<Option<_>>()?;
    let left = at.iter().copied().fold(f32::INFINITY, f32::min);
    let width = at.iter().copied().fold(left, f32::max) - left;
    // Room for marks above and below the line and letters leaning out of it.
    let pad = (ascent + descent) * 0.4;
    let area = Rect::from_min_max(pos2(-pad, -ascent - pad), pos2(width + pad, descent + pad));
    // (A pixel less: the raster rounds up.)
    let side = side.clamp(2, MAX_PIXELS) as f32 - 1.0;
    let scale = scale.min(side / area.width().max(1.0)).min(side / area.height().max(1.0));
    if !(area.is_finite() && scale.is_finite() && scale > 0.0) {
        return None;
    }
    let mut opts = doc4me_render::RenderOptions::default();
    opts.display.placeholders = true;
    let img = doc4me_render::render_area(&d, page, left + area.min.x, baseline + area.min.y, area.width(), area.height(), scale, &opts);
    let mut ink = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.to_straight());
    crate::previews::ink_mask(&mut ink);
    // The raster is whole pixels: its area is what it covers.
    let area = Rect::from_min_size(area.min, vec2(img.width as f32, img.height as f32) / scale);
    Some(Picture { ink, area, width, ascent, descent, carets: at.into_iter().map(|x| x - left).collect() })
}

/// Draw the composition at the caret: `left` is the caret's place on screen, `top` its page's top
/// edge and `scale` screen points per page point. The paper colour behind it covers the text it
/// will push along. Returns the input method's caret in it (screen), or `None` where it can't be
/// drawn so (turned text), for the caller to draw it plainly.
pub(crate) fn paint(
    app: &mut WordApp,
    painter: &egui::Painter,
    layout: &DocLayout,
    (left, top, scale): (f32, f32, f32),
    (ink, paper): (Color32, Color32),
) -> Option<Rect> {
    let (look, baseline) = typing_look(app, layout)?;
    let text: String = app.canvas.ime_preedit.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect();
    let pixels = scale * painter.ctx().pixels_per_point();
    if text.is_empty() || !(pixels.is_finite() && pixels > 0.0) {
        return None;
    }
    let look = (text, look, pixels.to_bits());
    if app.canvas.ime_composed.as_ref().is_none_or(|c| c.look != look) {
        let p = picture(&look.0, &look.1, pixels, painter.ctx().input(|i| i.max_texture_side))?;
        let ink = painter.ctx().load_texture("composition", p.ink, egui::TextureOptions::LINEAR);
        app.canvas.ime_composed = Some(Composed { look, ink, area: p.area, width: p.width, ascent: p.ascent, descent: p.descent, carets: p.carets });
    }
    let c = app.canvas.ime_composed.as_ref()?;
    let origin = pos2(left, top + baseline * scale);
    let on_screen = |r: Rect| Rect::from_min_max(origin + r.min.to_vec2() * scale, origin + r.max.to_vec2() * scale);
    let line = on_screen(Rect::from_min_max(pos2(0.0, -c.ascent), pos2(c.width, c.descent)));
    painter.rect_filled(line, 0.0, paper);
    painter.image(c.ink.id(), on_screen(c.area), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), ink);
    painter.line_segment([line.left_bottom(), line.right_bottom()], Stroke::new(1.0, ink));
    // The input method's own caret, at the end of the part it is working on.
    let chars = c.carets.len().saturating_sub(1);
    let caret = app.canvas.ime_caret.unwrap_or(chars).min(chars);
    let x = (origin.x + c.carets.get(caret)? * scale).round() + 0.5;
    painter.line_segment([pos2(x, line.min.y), pos2(x, line.max.y)], Stroke::new(1.5, ink));
    Some(Rect::from_min_max(pos2(x, line.min.y), pos2(x + 1.0, line.max.y)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type H = egui_kittest::Harness<'static, WordApp>;

    fn window(mut app: WordApp) -> H {
        app.run("view.commentsPane", json!({"value": false})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1440.0, 900.0)).with_step_dt(1.0 / 60.0).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        for _ in 0..6 {
            h.step();
        }
        h
    }

    fn compose(h: &mut H, text: &str, caret: usize) {
        h.event(egui::Event::Ime(egui::ImeEvent::Preedit { text: text.into(), active_range_chars: Some(0..caret) }));
        h.step();
        h.step();
    }

    /// The composition is as wide and as high as the same text typed there, in the formatting
    /// chosen for it, and nothing is added to the document until it is committed.
    #[test]
    fn a_composition_has_the_look_of_the_typed_text() {
        let mut a = WordApp::new(doc4me_engine::Session::new(Document::from_text("Plain ")), Default::default());
        a.run("caret.docEnd", json!({})).unwrap();
        a.run("format.size", json!({"size": 36})).unwrap();
        a.run("format.bold", json!({})).unwrap();
        let mut h = window(a);
        compose(&mut h, "Hamburg", 3);
        let c = h.state().canvas.ime_composed.as_ref().expect("drawn in the document's font");
        assert_eq!((c.look.1.size, c.look.1.bold), (Some(36.0), Some(true)), "the size and weight chosen for the next letters");
        let (width, height, third) = (c.width, c.ascent + c.descent, c.carets[3]);
        assert_eq!(c.carets.len(), 8);
        assert!(c.ink.size()[0] > 0);
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Plain ");

        let x = |h: &mut H, off: usize| {
            let c = h.state_mut().session.layout().caret(&Pos::body(0, off)).unwrap();
            (c.x, c.height)
        };
        h.event(egui::Event::Ime(egui::ImeEvent::Commit("Hamburg".into())));
        h.step();
        h.step();
        assert_eq!(h.state().session.doc.plain_text(StoryRef::Body), "Plain Hamburg");
        assert!(h.state().canvas.ime_composed.is_none(), "the picture goes with the composition");
        let (start, (end, typed_height), (at_three, _)) = (x(&mut h, 6).0, x(&mut h, 13), x(&mut h, 9));
        assert!((width - (end - start)).abs() < 0.1, "as wide as typed: {width}, {}", end - start);
        assert!((third - (at_three - start)).abs() < 0.1, "the caret after three letters: {third}, {}", at_three - start);
        assert!((height - typed_height).abs() < 0.1, "as high as typed: {height}, {typed_height}");
    }

    /// The candidate window follows the input method's caret inside the composition.
    #[test]
    fn the_candidate_window_sits_at_the_caret_in_the_composition() {
        let mut h = window(WordApp::new(doc4me_engine::Session::new(Document::new()), Default::default()));
        let place = |h: &H| h.output().platform_output.ime.as_ref().map(|i| i.cursor_rect.min.x).expect("an editor is reported");
        compose(&mut h, "Hamburg", 0);
        let first = place(&h);
        compose(&mut h, "Hamburg", 4);
        let fourth = place(&h);
        compose(&mut h, "Hamburg", 7);
        let last = place(&h);
        assert!(first < fourth && fourth < last, "{first} {fourth} {last}");
        // A range past the text is the end of it.
        compose(&mut h, "Hamburg", 99);
        assert!((place(&h) - last).abs() < 0.01);
    }

    /// Text turned on its side keeps the plain composition, and odd characters are left out.
    #[test]
    fn turned_text_and_controls_draw_without_a_picture() {
        let mut a = WordApp::new(doc4me_engine::Session::new(Document::new()), Default::default());
        a.run("insert.table", json!({"rows": 1, "cols": 2})).unwrap();
        a.run("table.textDirection", json!({"value": "down"})).unwrap();
        let mut h = window(a);
        compose(&mut h, "Hamburg", 7);
        assert!(h.state().canvas.ime_composed.is_none());
        let mut h = window(WordApp::new(doc4me_engine::Session::new(Document::new()), Default::default()));
        compose(&mut h, "A\u{0}\u{7}\nB", 5);
        assert_eq!(h.state().canvas.ime_composed.as_ref().map(|c| c.look.0.as_str()), Some("AB"));
        let long = "字".repeat(MAX_CHARS * 3);
        compose(&mut h, &long, usize::MAX);
        assert_eq!(h.state().canvas.ime_composed.as_ref().map(|c| c.carets.len()), Some(MAX_CHARS + 1));
    }
}
