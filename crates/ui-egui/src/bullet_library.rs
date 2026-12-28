//! The Bullet Library (Home › Paragraph › Bullets): the bullets the menu offers as tiles, each a
//! Define New Bullet definition. It is saved in the preferences as `bulletLibrary`; a library that
//! was never changed isn't saved and shows [`BUILTIN`].

use egui::{Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::dialogs_bullet::{ALIGNMENTS, DefineBulletForm};
use crate::theme::Tokens;

/// The bullets of a library nobody changed, in tile order. The fifth is written as an escape
/// because the interface fonts lack it.
pub(crate) const BUILTIN: [&str; 7] = ["•", "○", "▪", "◆", "\u{27A2}", "✓", "–"];

/// How many bullets the library keeps; adding to a full library drops the last one.
pub(crate) const MAX_ENTRIES: usize = 64;

/// Tiles in a row of the menu.
const PER_ROW: usize = 7;
const TILE: egui::Vec2 = vec2(28.0, 26.0);

/// The saved library: `None` is the built-in one.
pub(crate) type Saved = Option<Vec<DefineBulletForm>>;

/// The bullets the library shows.
pub(crate) fn shown(saved: &Saved) -> Vec<DefineBulletForm> {
    match saved {
        Some(list) => list.clone(),
        None => BUILTIN.iter().map(|c| DefineBulletForm::plain(c)).collect(),
    }
}

/// `def` as the library keeps it, so that one bullet is written one way. `None` when it has no
/// character `para.defineBullet` takes.
fn clean(def: &DefineBulletForm) -> Option<DefineBulletForm> {
    let mut chars = def.ch.chars();
    let ch = chars.next().filter(|c| !c.is_control() && chars.next().is_none())?;
    let font = def.font.trim();
    // 14, 14.0 and " 14 " are one size.
    let size = def.size.trim().parse::<f64>().ok().filter(|pt| (1.0..=1638.0).contains(pt));
    Some(DefineBulletForm {
        ch: ch.to_string(),
        font: if font.len() <= 256 { font.to_string() } else { String::new() },
        size: size.map(|pt| pt.to_string()).unwrap_or_default(),
        bold: def.bold,
        italic: def.italic,
        color: doc4me_doc::Rgb::parse(&def.color).map(|c| c.hex()).unwrap_or_default(),
        align: ALIGNMENTS.iter().find(|(key, _)| *key == def.align).map_or("left", |(key, _)| key).to_string(),
    })
}

/// The saved `bulletLibrary`, read leniently: entries that are no bullet and repeats are dropped,
/// and the list is cut at [`MAX_ENTRIES`]. A value with no bullet in it reads as no saved library.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Saved, D::Error> {
    let v = Value::deserialize(d)?;
    let Some(list) = v.as_array() else { return Ok(None) };
    let mut out: Vec<DefineBulletForm> = Vec::new();
    for entry in list {
        let Some(def) = DefineBulletForm::deserialize(entry).ok().and_then(|d| clean(&d)) else { continue };
        if out.len() < MAX_ENTRIES && !out.contains(&def) {
            out.push(def);
        }
    }
    Ok((!out.is_empty()).then_some(out))
}

/// Puts `def` first in the library, taking an identical entry from where it was.
pub(crate) fn add(saved: &mut Saved, def: &DefineBulletForm) {
    let Some(def) = clean(def) else { return };
    let mut list = shown(saved);
    list.retain(|d| *d != def);
    list.insert(0, def);
    list.truncate(MAX_ENTRIES);
    *saved = Some(list);
}

/// Whether `def` is a built-in bullet in the text's own formatting.
fn is_builtin(def: &DefineBulletForm) -> bool {
    BUILTIN.contains(&def.ch.as_str()) && *def == DefineBulletForm::plain(&def.ch)
}

/// What a tile runs. Only the built-in bullets use `para.bullets`, which reuses a list and keeps
/// its levels as they are; any other bullet is defined at the paragraph's own level.
fn apply_command(def: &DefineBulletForm) -> (&'static str, Value) {
    if is_builtin(def) { ("para.bullets", json!({"kind": def.ch})) } else { ("para.defineBullet", def.params()) }
}

/// The tile's name: its character and what sets it apart from another bullet with the same one.
fn describe(def: &DefineBulletForm) -> String {
    let mut parts = vec![def.ch.clone()];
    if !def.font.is_empty() {
        parts.push(def.font.clone());
    }
    if def.bold {
        parts.push(tl!("Bold").to_string());
    }
    if def.italic {
        parts.push(tl!("Italic").to_string());
    }
    if !def.color.is_empty() {
        parts.push(format!("{} {}", tl!("Color"), def.color));
    }
    if !def.size.is_empty() {
        parts.push(format!("{} {}", tl!("Size"), def.size));
    }
    if let Some((_, name)) = ALIGNMENTS.iter().find(|(key, _)| *key == def.align && *key != "left") {
        parts.push(tl!(name).to_string());
    }
    parts.join(", ")
}

/// The library as rows of tiles. A click applies the bullet and closes the menu.
pub(crate) fn tiles(app: &mut WordApp, ui: &mut Ui) {
    let defs = shown(&app.ui.bullet_library);
    let mut picked = None;
    egui::ScrollArea::vertical().id_salt("bullet_library").max_height(TILE.y * 6.0).show(ui, |ui| {
        for row in defs.chunks(PER_ROW) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for def in row {
                    if tile(app, ui, def).clicked() {
                        picked = Some(def.clone());
                    }
                }
            });
        }
    });
    if let Some(def) = picked {
        let (id, params) = apply_command(&def);
        if let Err(error) = app.run(id, params) {
            app.status(error);
        }
        ui.close();
    }
}

fn tile(app: &mut WordApp, ui: &mut Ui, def: &DefineBulletForm) -> Response {
    let t = Tokens::get(ui.ctx());
    let (r, resp) = ui.allocate_exact_size(TILE, Sense::click());
    let name = describe(def);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &name));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(r, 3.0, t.hover);
    }
    if is_builtin(def) {
        if def.ch == "\u{27A2}" {
            // The interface fonts have no such arrowhead, so its tile draws one.
            let m = r.center();
            let [a, b, c, d] = [(-4.0, -5.0), (5.0, 0.0), (-4.0, 5.0), (-1.5, 0.0)].map(|(x, y)| m + vec2(x, y));
            ui.painter().add(egui::Shape::convex_polygon(vec![a, b, d], t.text, Stroke::NONE));
            ui.painter().add(egui::Shape::convex_polygon(vec![d, b, c], t.text, Stroke::NONE));
        } else {
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, &def.ch, crate::theme::regular(16.0), t.text);
        }
        return resp;
    }
    // Laid out like document text: the interface fonts may lack its character. The bullet's own
    // size is for the page, so every tile's glyph is as large as the others.
    let ppp = ui.ctx().pixels_per_point();
    let key = format!("bullet:{}:{ppp}", def.params());
    let texture = app.previews.get_or(ui.ctx(), &key, || {
        let mut chr = def.chr();
        chr.size = Some(14.0);
        let mut p = doc4me_doc::Paragraph::with_text(&def.ch, chr);
        p.props.align = Some(doc4me_doc::props::Align::Center);
        p.props.space_before = Some(0.0);
        p.props.space_after = Some(0.0);
        crate::previews::snippet(&doc4me_doc::Document::new(), p, TILE.x - 4.0, TILE.y - 4.0, ppp, 0.0)
    });
    if let Some(texture) = texture {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), r.shrink(2.0), uv, crate::previews::preview_tint(&t, false));
    }
    resp.on_hover_text(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tile gives the paragraph the bullet's whole definition; only a built-in one reuses
    /// `para.bullets`.
    #[test]
    fn tiles_run_the_command_that_gives_the_bullets_look() {
        assert_eq!(apply_command(&DefineBulletForm::plain("•")).0, "para.bullets");
        let bold = DefineBulletForm { bold: true, ..DefineBulletForm::plain("•") };
        for def in [DefineBulletForm::plain("†"), bold] {
            assert_eq!(apply_command(&def), ("para.defineBullet", def.params()));
        }
    }

    #[test]
    fn a_defined_bullet_goes_first_once_and_the_library_is_bounded() {
        let mut lib = None;
        let look = DefineBulletForm { size: " 14.0 ".into(), color: "auto".into(), ..DefineBulletForm::plain("†") };
        add(&mut lib, &look);
        add(&mut lib, &DefineBulletForm::plain("★"));
        add(&mut lib, &DefineBulletForm { size: "14".into(), ..DefineBulletForm::plain("†") });
        let chars: Vec<String> = shown(&lib).into_iter().map(|d| d.ch).collect();
        assert_eq!(chars, ["†", "★", "•", "○", "▪", "◆", "\u{27A2}", "✓", "–"]);
        for i in 0..100 {
            add(&mut lib, &DefineBulletForm::plain(&char::from_u32(0x4E00 + i).unwrap().to_string()));
        }
        assert_eq!(shown(&lib).len(), MAX_ENTRIES);
        add(&mut lib, &DefineBulletForm::plain("two"));
        assert_eq!(shown(&lib)[0].ch, "\u{4E63}", "no bullet: nothing is added");
    }

    #[test]
    fn a_saved_library_drops_junk() {
        let read = |v: Value| serde_json::from_value::<crate::UiState>(json!({"bulletLibrary": v})).unwrap().bullet_library;
        let kept = read(json!([{"ch": "★"}, 7, {"ch": "ab"}, {"ch": "★"}, {"ch": "\n"}, {"ch": "†", "bold": true}])).unwrap();
        assert_eq!(kept.iter().map(|d| (d.ch.as_str(), d.bold)).collect::<Vec<_>>(), [("★", false), ("†", true)]);
        for junk in [json!("x"), json!([]), json!([1])] {
            assert_eq!(read(junk), None);
        }
    }
}
