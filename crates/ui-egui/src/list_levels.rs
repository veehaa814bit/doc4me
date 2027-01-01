//! Change List Level › of the Bullets, Numbering and Multilevel List menus: a row for each level
//! the paragraph's list defines, drawn as a small page with the level's bullet or number where the
//! level puts it and a grey line for its text. The paragraph's level is marked.
//!
//! The drawing follows WordCraft's (MIT OR Apache-2.0).

use doc4me_doc::numbering::{Counters, LevelSuffix};
use doc4me_doc::props::{Align, CharProps};
use egui::{Color32, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use serde_json::json;

use crate::WordApp;
use crate::theme::Tokens;

const TILE: egui::Vec2 = vec2(200.0, 26.0);
/// A tile's margin to its left and right.
const PAD: f32 = 6.0;
/// The room a text line keeps at a tile's right end.
const MIN_BAR: f32 = 8.0;

/// One level of the caret's list, as its tile draws it.
struct LevelTile {
    level: u8,
    /// The label, with the formatting it takes and its alignment.
    label: Option<String>,
    chr: CharProps,
    align: Align,
    /// Where the label and the text are, in points from the margin, and what is between them.
    at: f32,
    text_at: f32,
    suffix: LevelSuffix,
}

/// The number of the list the paragraph at the caret is in by its own formatting, the one
/// `para.listLevel` changes (a style's numbering it leaves alone), and the paragraph's level.
fn own_list(app: &WordApp) -> Option<(u32, u8)> {
    let s = &app.session;
    s.doc.para_at(&s.sel.focus)?.props.numbering.filter(|n| n.num != 0).map(|n| (n.num, n.level))
}

/// The levels list `num` defines. A file's list can define fewer than nine, or none: a paragraph
/// moved to a level that is missing would lose its label.
fn defined_levels(doc: &doc4me_doc::Document, num: u32) -> Vec<LevelTile> {
    let points = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
    (0..9u8)
        .filter_map(|level| {
            let def = doc.numbering.level(num, level)?;
            // Every level above at its start value, as the Define dialogs show it.
            let label = Counters::default().next_label(&doc.numbering, num, level).map(|(s, _)| s).filter(|s| !s.trim().is_empty());
            Some(LevelTile {
                level,
                label,
                chr: def.chr.clone(),
                align: def.align,
                at: points(def.indent - def.hanging),
                text_at: points(def.indent),
                suffix: def.suffix,
            })
        })
        .collect()
}

/// Change List Level ›, off where the paragraph is in no list with a level to move to.
pub(crate) fn submenu(app: &mut WordApp, ui: &mut Ui) {
    let on = own_list(app).is_some_and(|(num, _)| (0..9u8).any(|k| app.session.doc.numbering.level(num, k).is_some()))
        && app.session.why_disabled("para.listLevel").is_none();
    ui.add_enabled_ui(on, |ui| {
        crate::ribbon_keys::sub_menu(ui, tl!("Change List Level"), |ui| tiles(app, ui));
    });
}

/// Number format ›: what the level's number looks like, and the list's digits.
pub(crate) fn number_style_submenu(app: &mut WordApp, ui: &mut Ui) {
    use crate::ribbon::{mi_check, mi_text};
    use doc4me_doc::section::NumFormat;
    const ID: &str = "list.levelStyle";
    let on = app.session.why_disabled(ID).is_none();
    ui.add_enabled_ui(on, |ui| {
        crate::ribbon_keys::sub_menu(ui, tl!("Number format"), |ui| {
            let levels = doc4me_engine::cmd::lists::caret_list(&app.session).and_then(|n| doc4me_engine::cmd::lists::levels_of(&app.session, n));
            let thai = levels.is_some_and(|l| l.iter().any(|l| l.format == NumFormat::ThaiNumbers));
            let digits = |arabic: &'static str, in_thai: &'static str| if thai { in_thai } else { arabic };
            for (label, style) in [
                (digits("1.1.1", "๑.๑.๑"), "joined"),
                (digits("1. 2. 3.", "๑. ๒. ๓."), "decimalDot"),
                (digits("(1) (2) (3)", "(๑) (๒) (๓)"), "parenDecimal"),
                ("ก. ข. ค.", "thaiLetterDot"),
                ("ก) ข) ค)", "thaiLetterParen"),
                ("(ก) (ข) (ค)", "parenThaiLetters"),
            ] {
                mi_text(ui, app, label, ID, json!({"style": style}));
            }
            ui.separator();
            mi_check(ui, app, "Thai Digits", thai, ID, json!({"digits": if thai { "arabic" } else { "thai" }}));
        });
    });
}

/// A row per level. A click, or the level's number on the keyboard, moves the paragraph there and
/// closes the menu.
fn tiles(app: &mut WordApp, ui: &mut Ui) {
    let Some((num, current)) = own_list(app) else { return };
    let levels = defined_levels(&app.session.doc, num);
    let scale = level_scale(&levels, TILE.x);
    let mut picked = typed_level(ui).filter(|k| levels.iter().any(|l| l.level == *k));
    ui.spacing_mut().item_spacing.y = 0.0;
    for level in &levels {
        let key = format!("Change to Level {}", level.level + 1);
        let name = tl!(&key);
        let on = level.level == current;
        let (r, resp) = ui.allocate_exact_size(TILE, Sense::click());
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        paint(app, ui, r, level, scale, on, resp.hovered() || resp.has_focus());
        if resp.on_hover_text(name).clicked() {
            picked = Some(level.level);
        }
    }
    if let Some(level) = picked {
        if let Err(error) = app.run("para.listLevel", json!({"level": level})) {
            app.status(error);
        }
        ui.close();
    }
}

/// The level whose number was typed this frame, taken so that it isn't typed on the page.
fn typed_level(ui: &Ui) -> Option<u8> {
    use egui::Key;
    let keys = [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9];
    ui.input_mut(|i| {
        let level = keys.iter().position(|k| i.consume_key(egui::Modifiers::NONE, *k)).and_then(|k| u8::try_from(k).ok())?;
        let digit = char::from(b'1'.saturating_add(level));
        i.events.retain(|e| !matches!(e, egui::Event::Text(t) if t.chars().eq([digit])));
        Some(level)
    })
}

/// The width a label gets in its tile.
fn label_width(label: &str) -> f32 {
    label.chars().count() as f32 * 7.5
}

/// How far a point of indent moves a level in a tile `width` wide: the deepest level's label and
/// its text line still fit.
fn level_scale(levels: &[LevelTile], width: f32) -> f32 {
    let avail = (width - 2.0 * PAD).max(0.0);
    let mut scale = 0.6f32;
    for l in levels {
        let label_end = l.label.as_deref().map_or(0.0, |s| label_width(s).max(18.0) + 3.0);
        for (at, room) in [(l.at, label_end + MIN_BAR), (l.text_at, MIN_BAR)] {
            if at > 0.0 {
                scale = scale.min(((avail - room) / at).max(0.0));
            }
        }
    }
    scale
}

/// Where a tile draws its label, aligned at `x`: room for all of a long number (`1.1.1.1.1.`),
/// moved in from the tile's right edge.
fn label_rect(label: &str, align: Align, x: f32, tile: Rect) -> Rect {
    let h = (tile.height() - 4.0).max(8.0);
    let (min, max) = (tile.left() + 1.0, tile.right() - PAD);
    let w = label_width(label).max(h).min((max - min).max(1.0));
    let left = match align {
        Align::Center => x - w / 2.0,
        Align::Right => x - w,
        _ => x,
    };
    Rect::from_min_size(pos2(left.min(max - w).max(min), tile.center().y - h / 2.0), vec2(w, h))
}

/// The text line of a level in `tile`, and its label's place.
fn places(level: &LevelTile, scale: f32, tile: Rect) -> (Option<Rect>, Rect) {
    let left = tile.left() + PAD;
    let avail = (tile.width() - 2.0 * PAD).max(0.0);
    let x_of = |v: f32| left + (v * scale).min(avail);
    let label = level.label.as_deref().map(|s| label_rect(s, level.align, x_of(level.at), tile));
    let text_x = match (label, level.suffix) {
        (None, _) => x_of(level.text_at),
        (Some(r), LevelSuffix::Tab) => x_of(level.text_at).max(r.right() + 2.0),
        (Some(r), LevelSuffix::Space) => r.right() + 3.0,
        (Some(r), LevelSuffix::Nothing) => r.right(),
    };
    let y = tile.center().y;
    (label, Rect::from_min_max(pos2(text_x, y - 2.0), pos2((tile.right() - PAD).max(text_x), y + 2.0)))
}

fn paint(app: &mut WordApp, ui: &Ui, r: Rect, level: &LevelTile, scale: f32, on: bool, hot: bool) {
    let t = Tokens::get(ui.ctx());
    if hot {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    let tile = r.shrink2(vec2(2.0, 2.0));
    // The page of the galleries' previews, white or dimmed in the dark theme.
    let page = crate::previews::preview_tint(&t, false);
    let border = if on { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.border) };
    ui.painter().rect(tile, 1.0, page, border, StrokeKind::Inside);
    let (label, bar) = places(level, scale, tile);
    if let (Some(label), Some(at)) = (&level.label, label) {
        // Laid out like document text, at a size that fits the tile whatever the level's own is.
        let ppp = ui.ctx().pixels_per_point();
        let chr = CharProps { size: Some(at.height() * 0.62), ..level.chr.clone() };
        // (The label's box is where its alignment puts it: the label is at that edge of it.)
        let align = match level.align {
            a @ (Align::Center | Align::Right) => a,
            _ => Align::Left,
        };
        let key = format!("listlevel:{label}:{chr:?}:{align:?}:{}x{}:{ppp}", at.width(), at.height());
        let texture = app.previews.get_or(ui.ctx(), &key, || {
            let mut p = doc4me_doc::Paragraph::with_text(label, chr);
            p.props.align = Some(align);
            p.props.space_before = Some(0.0);
            p.props.space_after = Some(0.0);
            crate::previews::snippet(&doc4me_doc::Document::new(), p, at.width(), at.height(), ppp, 0.0)
        });
        if let Some(texture) = texture {
            ui.painter().image(texture.id(), at, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), page);
        }
    }
    if bar.width() > 0.0 {
        ui.painter().rect_filled(bar, 1.0, if on { t.accent } else { Color32::from_gray(0x76) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::accesskit::{Role, Toggled};
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn app(command: &str, params: serde_json::Value) -> WordApp {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("One")), crate::Services::default());
        a.run(command, params).unwrap();
        a
    }

    fn harness(a: WordApp) -> Harness<'static, WordApp> {
        let mut h = Harness::builder().with_size(vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        h.run_steps(4);
        h
    }

    /// The Home tab with the menu `name` open, and Change List Level › in it.
    fn open_menu(a: WordApp, name: &str) -> Harness<'static, WordApp> {
        let mut h = harness(a);
        h.get_by_label(&format!("{name} options")).click();
        h.run_steps(4);
        h
    }

    fn open_levels(a: WordApp, name: &str) -> Harness<'static, WordApp> {
        let mut h = open_menu(a, name);
        item(&h).unwrap().click();
        h.run_steps(4);
        h
    }

    /// The menu's Change List Level › (Undo names the command too, after its own word).
    fn item<'h>(h: &'h Harness<'_, WordApp>) -> Option<egui_kittest::Node<'h>> {
        h.query_all_by_label_contains("Change List Level").find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with("Change List Level")))
    }

    fn row(n: usize) -> String {
        format!("Change to Level {n}")
    }

    fn shown(h: &Harness<'_, WordApp>, n: usize) -> bool {
        h.query_all_by_label(&row(n)).any(|x| x.accesskit_node().role() == Role::RadioButton)
    }

    fn level(h: &Harness<'_, WordApp>) -> Option<u8> {
        own_list(h.state()).map(|(_, level)| level)
    }

    /// The places the tiles of the paragraph's list draw to, first level first.
    fn drawn(a: &WordApp) -> Vec<(Option<Rect>, Rect)> {
        let (num, _) = own_list(a).unwrap();
        let levels = defined_levels(&a.session.doc, num);
        let scale = level_scale(&levels, TILE.x - 4.0);
        let tile = Rect::from_min_size(pos2(2.0, 2.0), TILE - vec2(4.0, 4.0));
        levels.iter().map(|l| places(l, scale, tile)).collect()
    }

    #[test]
    fn a_tile_for_each_level_marks_the_paragraphs_and_moves_it() {
        for (command, menu) in [("para.bullets", "Bullets"), ("para.numbering", "Numbering"), ("para.multilevel", "Multilevel List")] {
            let mut a = app(command, json!({}));
            a.run("para.listLevel", json!({"level": 1})).unwrap();
            let mut h = open_levels(a, menu);
            for n in 1..=9 {
                let want = if n == 2 { Toggled::True } else { Toggled::False };
                assert_eq!(h.get_by_label(&row(n)).accesskit_node().toggled(), Some(want), "{menu}: level {n}");
            }
            h.get_by_label(&row(4)).click();
            h.run_steps(4);
            assert_eq!(level(&h), Some(3), "{menu}: the paragraph moved");
            assert!(!shown(&h, 4) && item(&h).is_none(), "{menu}: and the menus closed");
        }
    }

    #[test]
    fn a_typed_number_moves_the_paragraph_and_is_not_typed_on_the_page() {
        let mut h = open_levels(app("para.bullets", json!({})), "Bullets");
        let press = egui::Event::Key { key: egui::Key::Num4, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::NONE };
        h.input_mut().events.extend([press, egui::Event::Text("4".into())]);
        h.run_steps(4);
        assert_eq!(level(&h), Some(3));
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body).trim(), "One");
        assert!(!shown(&h, 4), "the menu closed");
        // Escape changes nothing.
        let mut h = open_levels(app("para.bullets", json!({})), "Bullets");
        h.key_press(egui::Key::Escape);
        h.run_steps(4);
        assert!(!shown(&h, 4));
        assert_eq!(level(&h), Some(0));
    }

    #[test]
    fn it_is_off_without_a_list_that_defines_levels() {
        let disabled = |h: &Harness<'_, WordApp>| item(h).unwrap().accesskit_node().is_disabled();
        let mut plain = app("para.bullets", json!({}));
        plain.run("para.bullets", json!({"off": true})).unwrap();
        assert!(disabled(&open_menu(plain, "Bullets")), "no list");
        let mut undefined = app("para.bullets", json!({}));
        let numbering = std::sync::Arc::make_mut(&mut undefined.session.doc.numbering);
        numbering.abstracts.clear();
        numbering.nums.iter_mut().for_each(|n| n.level_overrides.clear());
        assert!(disabled(&open_menu(undefined, "Bullets")), "a list with no definition");
        assert!(!disabled(&open_menu(app("para.bullets", json!({})), "Bullets")));
    }

    #[test]
    fn only_the_levels_a_list_defines_are_listed() {
        let mut a = app("para.numbering", json!({}));
        std::sync::Arc::make_mut(&mut a.session.doc.numbering).abstracts.iter_mut().for_each(|d| d.levels.truncate(2));
        let h = open_levels(a, "Numbering");
        assert_eq!((1..=9).filter(|n| shown(&h, *n)).collect::<Vec<_>>(), [1, 2]);
    }

    /// The deepest levels of a legal list have long numbers: they are drawn whole, their text lines
    /// keep room, and no level steps back.
    #[test]
    fn long_numbers_and_their_text_lines_fit() {
        for kind in ["legal", "outline", "thaiLegal"] {
            let a = app("para.multilevel", json!({"kind": kind}));
            let places = drawn(&a);
            assert_eq!(places.len(), 9);
            for (label, bar) in &places {
                assert!(bar.width() >= 4.0 && bar.right() < TILE.x, "{kind}: {bar:?}");
                assert!(label.is_some_and(|l| l.left() >= 2.0 && l.right() <= bar.left()), "{kind}: {label:?} {bar:?}");
            }
            assert!(places.windows(2).all(|p| p[1].1.left() >= p[0].1.left()), "{kind}: {places:?}");
        }
        let tile = Rect::from_min_size(pos2(3.0, 3.0), vec2(194.0, 22.0));
        let legal = "1.1.1.1.1.1.1.1.1.";
        for (align, x) in [(Align::Left, 9.0), (Align::Left, 160.0), (Align::Center, 190.0), (Align::Right, 20.0)] {
            let r = label_rect(legal, align, x, tile);
            assert!(r.width() >= legal.len() as f32 * 7.5 && r.left() > tile.left() && r.right() < tile.right(), "{align:?} at {x}: {r:?}");
        }
        assert_eq!(label_rect("•", Align::Left, 9.0, tile).left(), 9.0);
    }

    #[test]
    fn a_level_with_no_label_has_its_text_line_at_its_indent() {
        let mut a = app("para.numbering", json!({}));
        for d in &mut std::sync::Arc::make_mut(&mut a.session.doc.numbering).abstracts {
            for l in &mut d.levels {
                (l.format, l.text) = (doc4me_doc::section::NumFormat::None, String::new());
            }
        }
        let places = drawn(&a);
        assert!(places.iter().all(|(label, _)| label.is_none()));
        assert!(places.windows(2).all(|p| p[1].1.left() > p[0].1.left()), "{places:?}");
    }

    /// A file's levels can hold any numbers: nothing is drawn outside the tile.
    #[test]
    fn hostile_indents_stay_in_the_tile() {
        for (indent, hanging) in [(f32::NAN, 1.0), (f32::INFINITY, 0.0), (1.0e30, -1.0e30), (-500.0, 500.0), (0.0, 0.0)] {
            let mut a = app("para.numbering", json!({}));
            for d in &mut std::sync::Arc::make_mut(&mut a.session.doc.numbering).abstracts {
                for l in &mut d.levels {
                    (l.indent, l.hanging, l.text) = (indent, hanging, "%1".repeat(200));
                }
            }
            for (label, bar) in drawn(&a) {
                for r in label.into_iter().chain([bar]) {
                    assert!(r.is_finite() && r.left() >= 2.0 && r.right() <= TILE.x && r.width() >= 0.0, "{indent}/{hanging}: {r:?}");
                }
            }
        }
    }
}
