//! Faces for what people wrote, where the window shows it and the interface fonts can't draw it.
//!
//! The interface fonts cover the languages Doc4Me speaks and little more, so in a Thai or English
//! interface the title `会议记录.docx`, a Japanese comment or a heading in the Navigation pane was
//! a row of boxes. Once such a character is on screen a face for it is borrowed: the installed CJK
//! font the interface uses for Chinese and Japanese, then the fonts the document falls back on.

use std::collections::HashSet;

use egui::{Context, FontId, LayerId, Shape};

use crate::WordApp;

/// What was looked at already: each character costs one look, not one a frame.
#[derive(Default)]
pub(crate) struct ScreenGlyphs {
    seen: HashSet<char>,
    /// Frames until the faces just asked for draw.
    wait: u8,
}

/// Whether a face is worth looking for: not for characters that draw nothing, icons in private
/// use, or emoji, whose installed fonts are colour pictures the interface can't draw.
fn wanted(c: char) -> bool {
    !(c.is_ascii()
        || c.is_control()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{ad}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{e000}'..='\u{f8ff}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{fffd}'
                | '\u{1f000}'..='\u{1faff}'
                | '\u{e0000}'..
        ))
}

/// Chinese and Japanese characters: the installed CJK interface font has them.
fn is_cjk(c: char) -> bool {
    matches!(c, '\u{2e80}'..='\u{31ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}')
}

fn new_characters(shape: &Shape, seen: &HashSet<char>, out: &mut HashSet<char>) {
    match shape {
        Shape::Vec(shapes) => shapes.iter().for_each(|shape| new_characters(shape, seen, out)),
        Shape::Text(text) if !text.galley.text().is_ascii() => {
            out.extend(text.galley.text().chars().filter(|c| wanted(*c) && !seen.contains(c)));
        }
        _ => {}
    }
}

/// At the end of a frame: looks for characters on screen without a glyph, and asks for faces that have them. They draw
/// a frame or two later.
pub(crate) fn borrow(app: &mut WordApp, ctx: &Context) {
    if app.screen_glyphs.wait > 0 {
        app.screen_glyphs.wait -= 1;
        ctx.request_repaint();
        return;
    }
    let layers: Vec<LayerId> = std::iter::once(LayerId::background()).chain(ctx.memory(|m| m.layer_ids().collect::<Vec<_>>())).collect();
    let mut found = HashSet::new();
    ctx.graphics(|graphics| {
        for list in layers.iter().filter_map(|layer| graphics.get(*layer)) {
            list.all_entries().for_each(|entry| new_characters(&entry.shape, &app.screen_glyphs.seen, &mut found));
        }
    });
    if found.is_empty() {
        return;
    }
    let font = FontId::proportional(12.0);
    let lacking: Vec<char> = ctx.fonts_mut(|fonts| found.iter().copied().filter(|c| !fonts.has_glyph(&font, *c)).collect());
    app.screen_glyphs.seen.extend(found);
    if lacking.is_empty() {
        return;
    }
    if !app.fonts_system_cjk && lacking.iter().any(|c| is_cjk(*c)) {
        // `logic` adds that font; what it lacks too is looked for after it.
        app.want_system_cjk = true;
        lacking.iter().for_each(|c| {
            app.screen_glyphs.seen.remove(c);
        });
    } else {
        let text: String = lacking.into_iter().collect();
        let faces =
            crate::theme::faces_for_preedit(&text, &app.borrowed_faces, |_| false, |c| doc4me_fonts::FontDb::global().fallback_for(c, u32::MAX));
        if faces.is_empty() {
            return;
        }
        app.borrowed_faces.extend(faces);
        crate::theme::install_fonts_extra(ctx, app.fonts_hans, app.fonts_system_cjk, &app.borrowed_faces);
    }
    app.screen_glyphs.wait = 2;
    ctx.request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_characters_that_draw_something_are_looked_for() {
        assert!("会にéกשלΩ".chars().all(wanted));
        assert!(!"a \n\u{200b}\u{feff}\u{e010}\u{fe0f}\u{1f600}".chars().any(wanted));
        assert!("会に\u{3002}Ａ".chars().all(is_cjk) && !"éกשל한Ω".chars().any(is_cjk));
    }

    /// A name in a script the interface fonts lack asks for a face, once; Latin and Thai names never do.
    #[test]
    fn a_title_in_chinese_borrows_a_face() {
        let shown = |name: &str| {
            let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Hello")), Default::default());
            a.ui.language = "en".into();
            a.session.path = Some(std::env::temp_dir().join(name));
            let mut h = crate::window_app::harness(a);
            crate::window_rig::frames(&mut h, 12);
            h
        };
        for name in ["report.docx", "รายงานการประชุม.docx"] {
            let h = shown(name);
            assert!(!h.state().want_system_cjk && h.state().borrowed_faces.is_empty(), "{name}");
        }
        // U+3400 is in no interface face, whatever fonts this was built with.
        let name = "会议记录\u{3400}";
        let h = shown(&format!("{name}.docx"));
        assert!(h.state().want_system_cjk && h.state().fonts_system_cjk);
        assert_eq!(h.state().screen_glyphs.wait, 0, "it has settled");
        // With such a font installed, the title draws.
        let font = doc4me_fonts::system_cjk_ui_font(false, &name.chars().collect::<Vec<_>>());
        if let Some(font) = font {
            let drawn = h.ctx.fonts_mut(|fonts| fonts.has_glyph(&FontId::proportional(12.0), '记'));
            assert!(drawn, "{} draws it", font.family);
        }
    }
}
