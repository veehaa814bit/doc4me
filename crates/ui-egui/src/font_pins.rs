//! What a font box's list adds to the plain names: fonts pinned to its top, and a filter by where
//! the Thai and open fonts come from. (After KhianKrub's font list.)

use egui::{Rect, Sense, Ui, pos2, vec2};
use serde_json::Value;

use crate::theme::Tokens;
use crate::widgets::SteadyPick as _;

const MAX_PINS: usize = 50;
const MAX_NAME: usize = 120;
/// Width of a row's pin.
pub(crate) const ROOM: f32 = 24.0;

/// `list` without blank, overlong or repeated names (ignoring case), at most [`MAX_PINS`].
pub(crate) fn clean(list: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for name in list {
        let name = name.trim();
        let plain = !name.is_empty() && name.len() <= MAX_NAME && !name.chars().any(char::is_control);
        if out.len() < MAX_PINS && plain && !is_pinned(&out, name) {
            out.push(name.to_string());
        }
    }
    out
}

/// The saved pins: junk entries are dropped, not the whole settings file.
pub(crate) fn lenient<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let v = <Value as serde::Deserialize>::deserialize(d)?;
    Ok(clean(v.as_array().into_iter().flatten().filter_map(Value::as_str).take(4 * MAX_PINS).map(str::to_string)))
}

pub(crate) fn is_pinned(pins: &[String], name: &str) -> bool {
    pins.iter().any(|p| p.to_lowercase() == name.to_lowercase())
}

/// Pin `name` after the fonts already pinned, or take its pin out.
pub(crate) fn toggle(pins: &mut Vec<String>, name: &str) {
    if is_pinned(pins, name) {
        pins.retain(|p| p.to_lowercase() != name.to_lowercase());
    } else {
        *pins = clean(std::mem::take(pins).into_iter().chain([name.to_string()]));
    }
}

fn pins_id() -> egui::Id {
    egui::Id::unique("doc4me.pinnedFonts")
}

fn clicked_id() -> egui::Id {
    egui::Id::unique("doc4me.pinnedFonts.clicked")
}

/// Take in the pin clicked last frame, and hand the pins to the font boxes of this one.
pub(crate) fn sync(ctx: &egui::Context, pins: &mut Vec<String>) {
    if let Some(name) = ctx.data_mut(|d| d.remove_temp::<String>(clicked_id())) {
        toggle(pins, &name);
    }
    let now = std::sync::Arc::new(pins.clone());
    ctx.data_mut(|d| d.insert_temp(pins_id(), now));
}

pub(crate) fn pinned(ctx: &egui::Context) -> std::sync::Arc<Vec<String>> {
    ctx.data(|d| d.get_temp(pins_id())).unwrap_or_default()
}

/// The pin at the end of a font's `row`: shown on the row pointed at and on pinned fonts. Returns
/// whether it was clicked.
pub(crate) fn pin_button(ui: &mut Ui, row: Rect, name: &str, id: egui::Id) -> bool {
    let pinned = is_pinned(&pinned(ui.ctx()), name);
    let size = vec2(ROOM - 4.0, row.height().min(20.0));
    let x = if crate::rtl::on() { row.left() + size.x / 2.0 } else { row.right() - size.x / 2.0 };
    let r = Rect::from_center_size(pos2(x, row.center().y), size);
    let resp = ui.interact(r, id, Sense::click());
    let tip = if pinned { tl!("Unpin") } else { tl!("Pin to Top") };
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{tip}: {name}")));
    if pinned || resp.hovered() || resp.has_focus() || ui.rect_contains_pointer(row) {
        let t = Tokens::get(ui.ctx());
        if resp.hovered() || resp.has_focus() {
            ui.painter().rect_filled(r, 3.0, t.hover);
        }
        let ink = if pinned { t.accent } else { t.icon };
        crate::icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(12.0, 12.0)), "pin", ink, t.accent);
    }
    let clicked = resp.on_hover_text(tip).clicked();
    if clicked {
        ui.data_mut(|d| d.insert_temp(clicked_id(), name.to_string()));
    }
    clicked
}

/// Where a font comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Source {
    #[default]
    All,
    Sipa,
    Tlwg,
    Google,
    Other,
}

impl Source {
    const ALL: [Source; 5] = [Source::All, Source::Sipa, Source::Tlwg, Source::Google, Source::Other];

    fn label(self) -> &'static str {
        match self {
            Source::All => tl!("All"),
            // Names of the projects that made the fonts, the same in every language.
            Source::Sipa => "SIPA",
            Source::Tlwg => "TLWG",
            Source::Google => "Google",
            Source::Other => tl!("Other"),
        }
    }

    pub(crate) fn of(name: &str) -> Source {
        const TLWG: [&str; 11] = ["Garuda", "Kinnari", "Laksaman", "Loma", "Norasi", "Purisa", "Sawasdee", "Tlwg", "Umpush", "Waree", "TlwgMono"];
        #[rustfmt::skip]
        const GOOGLE: [&str; 41] = [
            "Anuphan", "Arimo", "Athiti", "Bai Jamjuree", "Caladea", "Carlito", "Chakra Petch", "Charm", "Charmonman", "Chonburi", "Cousine",
            "Fahkwang", "IBM Plex", "Inter", "Itim", "JetBrains Mono", "K2D", "Kanit", "KoHo", "Kodchasan", "Krub", "Lato", "Mali", "Mitr",
            "Montserrat", "Niramit", "Noto", "Open Sans", "Pattaya", "Poppins", "Pridi", "Prompt", "Roboto", "Sarabun", "Source Sans",
            "Source Serif", "Sriracha", "Srisakdi", "Taviraj", "Tinos", "Trirong",
        ];
        // A family or one of its variants ("Noto Sans Thai"), not a longer word ("Interstate").
        let family = |f: &&str| name.strip_prefix(*f).is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '-']));
        if name.starts_with("TH ") || name.starts_with("THSarabun") {
            Source::Sipa
        } else if TLWG.iter().any(&family) {
            Source::Tlwg
        } else if GOOGLE.iter().any(family) {
            Source::Google
        } else {
            Source::Other
        }
    }
}

/// The filter over the list, where the fonts come from more than one place; returns the one chosen.
pub(crate) fn filter(ui: &mut Ui, items: &[String]) -> Source {
    let id = egui::Id::unique("doc4me.fontSource");
    let mut chosen: Source = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut found = [false; 5];
    for name in items {
        if let Some(seen) = found.get_mut(Source::of(name) as usize) {
            *seen = true;
        }
    }
    if found.iter().filter(|f| **f).count() < 2 {
        return Source::All;
    }
    found[0] = true;
    if !found.get(chosen as usize).copied().unwrap_or(false) {
        chosen = Source::All;
    }
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (source, _) in Source::ALL.into_iter().zip(found).filter(|(_, f)| *f) {
            if ui.pick_label(source == chosen, source.label()).clicked() {
                chosen = source;
            }
        }
    });
    ui.data_mut(|d| d.insert_temp(id, chosen));
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_pin_unpin_and_survive_junk_settings() {
        let mut pins = Vec::new();
        for name in ["Sarabun", "Tahoma", "  ", "sarabun"] {
            toggle(&mut pins, name);
        }
        assert_eq!(pins, ["Tahoma"], "pinned again, a font is unpinned");
        let saved: crate::UiState = serde_json::from_value(serde_json::json!({"pinnedFonts": ["Arial", 7, " arial ", "", "Tahoma"]})).unwrap();
        assert_eq!(saved.pinned_fonts, ["Arial", "Tahoma"]);
        let none: crate::UiState = serde_json::from_value(serde_json::json!({"pinnedFonts": 7})).unwrap();
        assert!(none.pinned_fonts.is_empty());
        let back: crate::UiState = serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
        assert_eq!(back.pinned_fonts, saved.pinned_fonts);
    }

    #[test]
    fn fonts_are_sorted_by_where_they_come_from() {
        for (name, source) in [
            ("TH Sarabun New", Source::Sipa),
            ("Loma", Source::Tlwg),
            ("Tlwg Typo", Source::Tlwg),
            ("Sarabun", Source::Google),
            ("Noto Sans Thai", Source::Google),
            ("Interstate", Source::Other),
            ("Arial", Source::Other),
        ] {
            assert_eq!(Source::of(name), source, "{name}");
        }
    }

    /// In the Font box's list: a click on a font's pin puts it under Pinned Fonts and leaves the
    /// list open; the filter keeps only the fonts of one source.
    #[test]
    fn the_font_list_pins_and_filters() {
        use egui_kittest::kittest::Queryable;
        let items: Vec<String> = ["Arial", "Sarabun", "Tahoma"].map(String::from).to_vec();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(500.0, 500.0)).build_ui_state(
            move |ui, pins: &mut Vec<String>| {
                crate::theme::apply(ui.ctx(), crate::theme::Appearance::Light);
                sync(ui.ctx(), pins);
                crate::widgets::font_combo(ui, "font", 150.0, "Arial", &items, None);
            },
            Vec::new(),
        );
        h.run_steps(3);
        h.get_by_label("Font options").click();
        h.run_steps(3);
        assert!(h.query_by_label("Pinned Fonts").is_none());
        h.get_by_label("Pin to Top: Tahoma").click();
        h.run_steps(3);
        assert_eq!(*h.state(), ["Tahoma"]);
        assert!(h.query_by_label("Pinned Fonts").is_some(), "the list stays open");
        h.get_by_label("Google").click();
        h.run_steps(3);
        assert!(h.query_by_label("Sarabun").is_some() && h.query_by_label("Tahoma").is_none());
    }
}
