//! File › Info › Advanced Properties: the document's custom properties. The list is a copy; OK
//! applies what changed as one undo step, Cancel applies nothing. Only text properties are added or
//! changed: one of another type (a number, a date, another program's data) is listed and can be
//! deleted.

use doc4me_doc::CustomProp;
use doc4me_engine::cmd::file::{MAX_CUSTOM_NAME, MAX_CUSTOM_VALUE};
use egui::Ui;
use egui::accesskit::Live;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::WordApp;
use crate::dialogs::buttons;
use crate::widgets::SteadyPick as _;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertiesForm {
    pub props: Vec<CustomProp>,
    /// As the document had them: only what differs is applied.
    #[serde(skip)]
    was: Vec<CustomProp>,
    pub selected: usize,
    pub name: String,
    pub value: String,
    pub message: String,
}

/// Text, the type the engine writes.
const TEXT: &str = "lpwstr";

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

impl PropertiesForm {
    pub(crate) fn read(app: &WordApp) -> Self {
        let props = app.session.doc.custom_props.clone();
        let mut form = Self { was: props.clone(), props, ..Default::default() };
        form.select(0);
        form
    }

    /// Choose a property, which fills the boxes.
    fn select(&mut self, i: usize) {
        self.selected = i;
        self.message.clear();
        let prop = self.props.get(i);
        self.name = prop.map(|p| p.name.clone()).unwrap_or_default();
        self.value = prop.map(|p| p.value.clone()).unwrap_or_default();
    }

    /// The boxes, held to the engine's limits.
    fn typed(&self) -> Result<(String, String), String> {
        let name = self.name.trim();
        if name.is_empty() || name.chars().count() > MAX_CUSTOM_NAME {
            return Err(crate::i18n::fmt(tl!("Property names are 1–{max} characters."), &[("max", &MAX_CUSTOM_NAME.to_string())]));
        }
        if self.value.len() > MAX_CUSTOM_VALUE {
            return Err(crate::i18n::fmt(tl!("Property values are at most {max} bytes."), &[("max", &MAX_CUSTOM_VALUE.to_string())]));
        }
        Ok((name.to_string(), self.value.clone()))
    }

    /// Put the typed property in the list, in place of one of that name (in any case).
    fn add(&mut self) -> Result<(), String> {
        let (name, value) = self.typed()?;
        match self.props.iter_mut().enumerate().find(|(_, p)| same(&p.name, &name)) {
            Some((_, p)) if p.kind != TEXT => return Err(tl!("Only text properties can be changed.").into()),
            Some((i, p)) => {
                p.value = value;
                self.selected = i;
            }
            None => {
                self.selected = self.props.len();
                self.props.push(CustomProp { name, kind: TEXT.into(), value, link_target: None });
            }
        }
        Ok(())
    }

    /// Give the chosen property the typed name and value. A name another property has replaces that
    /// one; the bookmark the property is linked to goes with it.
    fn modify(&mut self) -> Result<(), String> {
        let (name, value) = self.typed()?;
        let taken = self.props.iter().enumerate().find(|(i, p)| *i != self.selected && same(&p.name, &name)).map(|(i, p)| (i, p.kind == TEXT));
        let Some(p) = self.props.get_mut(self.selected).filter(|p| p.kind == TEXT && taken.is_none_or(|(_, text)| text)) else {
            return Err(tl!("Only text properties can be changed.").into());
        };
        (p.name, p.value) = (name, value);
        if let Some((i, _)) = taken {
            // It takes the place of the one it replaces.
            let p = self.props.remove(self.selected);
            let i = if i > self.selected { i - 1 } else { i };
            if let Some(old) = self.props.get_mut(i) {
                *old = p;
            }
            self.selected = i;
        }
        Ok(())
    }

    fn delete(&mut self) {
        if self.selected < self.props.len() {
            self.props.remove(self.selected);
            self.select(self.selected.min(self.props.len().saturating_sub(1)));
        }
    }

    /// `custom` for `file.properties`: a property that went is null, one that is new or changed has its
    /// value and link. One left alone isn't sent, so it keeps its type and stored form.
    fn change(&self) -> Map<String, Value> {
        let mut custom = Map::new();
        for p in &self.was {
            // A name spelt another way is stored anew.
            if !self.props.iter().any(|q| q.name == p.name) {
                custom.insert(p.name.clone(), Value::Null);
            }
        }
        for p in self.props.iter().filter(|p| !self.was.contains(p)) {
            custom.insert(p.name.clone(), json!({"value": p.value, "linkTarget": p.link_target}));
        }
        custom
    }
}

/// A property as the list shows it: the start of its value, on one line.
fn row(p: &CustomProp) -> String {
    let mut value: String = p.value.chars().take(120).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if p.value.chars().nth(120).is_some() {
        value.push('…');
    }
    format!("{} = {value}", p.name)
}

pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, f: &mut PropertiesForm) -> bool {
    ui.set_min_width(380.0);
    if f.props.is_empty() {
        ui.label(egui::RichText::new(tl!("This document has no custom properties.")).weak());
    }
    let mut chosen = None;
    egui::ScrollArea::vertical().id_salt("custom_props").max_height(150.0).auto_shrink([false, true]).show(ui, |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        for (i, p) in f.props.iter().enumerate() {
            ui.push_id(i, |ui| {
                if ui.pick_label(i == f.selected, row(p)).clicked() {
                    chosen = Some(i);
                }
            });
        }
    });
    if let Some(i) = chosen {
        f.select(i);
    }
    ui.add_space(6.0);
    crate::rtl::Grid::new("custom_prop").num_columns(2).show(ui, |ui| {
        let label = ui.label(tl!("Name:"));
        ui.add(crate::widgets::text_line(&mut f.name).char_limit(MAX_CUSTOM_NAME).desired_width(260.0)).labelled_by(label.id);
        ui.end_row();
        let label = ui.label(tl!("Value:"));
        ui.add(crate::widgets::text_line(&mut f.value).desired_width(260.0)).labelled_by(label.id);
        ui.end_row();
    });
    ui.horizontal(|ui| {
        let done = if ui.button(tl!("Add")).clicked() {
            Some(f.add())
        } else if ui.add_enabled(f.selected < f.props.len(), egui::Button::new(tl!("Modify"))).clicked() {
            Some(f.modify())
        } else {
            None
        };
        if let Some(done) = done {
            f.message = done.err().unwrap_or_default();
        }
        if ui.add_enabled(f.selected < f.props.len(), egui::Button::new(tl!("Delete"))).clicked() {
            f.delete();
        }
    });
    if !f.message.is_empty() {
        let said = ui.colored_label(crate::theme::Tokens::get(ui.ctx()).red, crate::i18n::refusal(f.message.as_str()));
        ui.ctx().accesskit_node_builder(said.id, |node| node.set_live(Live::Assertive));
    }
    ui.label(egui::RichText::new(tl!("Properties that aren't text, such as numbers and dates, can only be deleted.")).small().weak());
    let (ok, cancel) = buttons(ui, tl!("OK"));
    if ok {
        let custom = f.change();
        if !custom.is_empty()
            && let Err(error) = app.run("file.properties", json!({"custom": custom}))
        {
            f.message = error;
            return false;
        }
        return true;
    }
    cancel
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(names: &[&str]) -> PropertiesForm {
        let props: Vec<_> =
            names.iter().map(|n| CustomProp { name: n.to_string(), kind: TEXT.into(), value: "draft".into(), link_target: None }).collect();
        let mut f = PropertiesForm { was: props.clone(), props, ..Default::default() };
        f.select(0);
        f
    }

    #[test]
    fn a_property_takes_the_place_of_the_one_whose_name_it_gets() {
        for (from, to, left) in [(0, "third", ["Second", "third"]), (2, "first", ["first", "Second"])] {
            let mut f = form(&["First", "Second", "Third"]);
            f.select(from);
            (f.name, f.value) = (to.into(), "final".into());
            f.modify().unwrap();
            assert_eq!(f.props.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), left);
            assert_eq!(f.props[f.selected].value, "final");
        }
    }

    #[test]
    fn a_property_of_another_type_is_only_deleted() {
        let mut f = form(&["Pages", "Status"]);
        f.props[0].kind = "i4".into();
        f.was = f.props.clone();
        f.select(0);
        assert!(f.add().is_err() && f.modify().is_err());
        f.select(1);
        f.name = "pages".into();
        assert!(f.modify().is_err(), "nor replaced");
        assert!(f.change().is_empty());
        f.select(0);
        f.delete();
        assert_eq!((f.change(), f.name.as_str()), ([("Pages".to_string(), Value::Null)].into_iter().collect(), "Status"));
        f.delete();
        assert_eq!((f.name.as_str(), f.value.as_str(), f.selected), ("", "", 0));
        f.delete();
    }

    #[test]
    fn names_and_values_have_limits_and_rows_are_one_short_line() {
        let mut f = form(&[]);
        for name in ["", "  ", &"x".repeat(MAX_CUSTOM_NAME + 1)] {
            f.name = name.into();
            assert!(f.add().is_err(), "{}", name.len());
        }
        (f.name, f.value) = ("ชื่อ".into(), "x".repeat(MAX_CUSTOM_VALUE + 1));
        assert!(f.add().is_err());
        f.value = format!("one\ntwo{}", "ก".repeat(300));
        f.add().unwrap();
        assert!(row(&f.props[0]).starts_with("ชื่อ = one two") && row(&f.props[0]).ends_with('…'));
    }
}
