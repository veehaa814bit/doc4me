//! Layout › Arrange › Selection Pane: the pictures, shapes, charts and groups of the body text in a
//! list, front-most first, to select, lock, order, group and delete. (After KhianKrub's pane.)

use doc4me_doc::{InlineObject, para::Wrap};
use doc4me_engine::cmd::objects::{document_objects, object_lock_refuses, picked_objects};
use egui::Ui;
use serde_json::json;

use crate::WordApp;
use crate::widgets::SteadyPick as _;

struct Row {
    /// The number the select commands know the object by.
    index: usize,
    name: String,
    locked: bool,
    selected: bool,
}

pub(crate) fn show(app: &mut WordApp, ui: &mut Ui) {
    if !app.selection_pane {
        return;
    }
    crate::panes::dock(app, ui, "selection", "right", 260.0, |app, ui| {
        if crate::panes::header(ui, "Selection") {
            app.selection_pane = false;
            return;
        }
        let rows = rows(app);
        ui.horizontal_wrapped(|ui| {
            for (icon, tip, id) in [
                ("bringForward", "Bring Forward", "arrange.bringForward"),
                ("sendBackward", "Send Backward", "arrange.sendBackward"),
                ("group", "Group", "arrange.group"),
                ("ungroup", "Ungroup", "arrange.ungroup"),
                ("trash", "Delete", "object.delete"),
            ] {
                let on = rows.iter().any(|r| r.selected) && crate::widgets::enabled(app, id) && !object_lock_refuses(&app.session, id);
                ui.add_enabled_ui(on, |ui| {
                    if crate::widgets::icon_button(ui, icon, tl!(tip)).clicked() {
                        let _ = app.run(id, json!({}));
                    }
                });
            }
        });
        ui.separator();
        if rows.is_empty() {
            ui.label(tl!("None"));
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show_rows(ui, 24.0, rows.len(), |ui, shown| {
            for row in rows.get(shown).unwrap_or_default() {
                ui.push_id(row.index, |ui| show_row(app, ui, row));
            }
        });
    });
}

fn show_row(app: &mut WordApp, ui: &mut Ui, row: &Row) {
    ui.horizontal(|ui| {
        let (icon, tip) = if row.locked { ("protect", "Unlock") } else { ("lockOpen", "Lock") };
        let lock = format!("{} {}", tl!(tip), row.name);
        if crate::widgets::icon_button(ui, icon, &lock).clicked() && select(app, row.index) {
            let _ = app.run("shape.lock", json!({"locked": !row.locked}));
        }
        let picked = ui.pick_label(row.selected, row.name.as_str());
        if picked.clicked() {
            // Ctrl or Shift adds the object to those selected, or takes it out again.
            if ui.input(|i| i.modifiers.command || i.modifiers.shift) {
                let _ = app.run("select.addObject", json!({"index": row.index}));
            } else {
                select(app, row.index);
            }
        }
    });
}

/// Selects one object and brings its page into view.
fn select(app: &mut WordApp, index: usize) -> bool {
    let done = app.run("select.objects", json!({"index": index})).is_ok();
    app.canvas.scroll_to_caret |= done;
    done
}

/// The objects, what is over the text first, then those behind it, then those in the line of text.
fn rows(app: &WordApp) -> Vec<Row> {
    let picked = picked_objects(&app.session);
    let mut rows: Vec<((u8, std::cmp::Reverse<(u32, usize)>), Row)> = document_objects(&app.session)
        .into_iter()
        .enumerate()
        .filter_map(|(index, (pos, o))| {
            let (_, _, float) = o.frame()?;
            let layer = match float.wrap {
                Wrap::Inline => 2,
                Wrap::BehindText => 1,
                _ => 0,
            };
            // In the line of text there is no stack: those stay in reading order.
            let above = if layer == 2 { (0, usize::MAX - index) } else { (float.z_order, index) };
            let row = Row { index, name: name(index, &o), locked: float.locked, selected: picked.contains(&pos) };
            Some(((layer, std::cmp::Reverse(above)), row))
        })
        .collect();
    rows.sort_by_key(|(order, _)| *order);
    rows.into_iter().map(|(_, row)| row).collect()
}

/// An object's name: its description, or its kind with its number in the document.
fn name(index: usize, o: &InlineObject) -> String {
    let alt = o.alt_text().trim();
    if !alt.is_empty() {
        return alt.lines().next().unwrap_or(alt).to_string();
    }
    let kind = match o {
        InlineObject::Image { .. } => "Picture",
        InlineObject::Shape { story: Some(_), .. } => "Text Box",
        InlineObject::Graphic { graphic, .. } if graphic.chart.is_some() => "Chart",
        InlineObject::Graphic { graphic, .. } if graphic.smart_art.is_some() => "SmartArt",
        InlineObject::Group { .. } if o.is_canvas() => "Drawing Canvas",
        InlineObject::Group { .. } => "Group",
        InlineObject::Shape { .. } => "Shape",
        _ => "Drawing Object",
    };
    format!("{} {}", tl!(kind), index + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::kittest::Queryable;

    type Harness = egui_kittest::Harness<'static, WordApp>;

    fn harness() -> Harness {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        for x in [100, 260, 420] {
            a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
            a.run("arrange.bounds", json!({"page": 0, "x": x, "y": 200, "width": 80, "height": 40})).unwrap();
            a.run("select.collapse", json!({"end": true})).unwrap();
        }
        let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1400.0, 1000.0)).build_ui_state(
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

    fn names(h: &Harness) -> Vec<String> {
        rows(h.state()).into_iter().map(|r| r.name).collect()
    }

    /// The button furthest to the right: the pane is at the window's right side.
    fn press(h: &mut Harness, label: &str, modifiers: egui::Modifiers) {
        let node = h.get_all_by_label(label).max_by(|a, b| a.rect().left().total_cmp(&b.rect().left())).unwrap();
        node.click_modifiers(modifiers);
        h.run_steps(4);
    }

    /// The pane lists the objects front-most first, and selects, orders, locks, groups and
    /// deletes them.
    #[test]
    fn the_pane_selects_orders_locks_groups_and_deletes() {
        let plain = egui::Modifiers::NONE;
        let mut h = harness();
        h.state_mut().run("ui.selectionPane", json!({})).unwrap();
        h.run_steps(4);
        let first = names(&h);
        assert_eq!(first, ["Shape 3", "Shape 2", "Shape 1"]);
        press(&mut h, "Shape 1", plain);
        assert_eq!(picked_objects(&h.state().session).len(), 1);
        press(&mut h, "Bring Forward", plain);
        assert_eq!(names(&h), ["Shape 3", "Shape 1", "Shape 2"]);
        press(&mut h, "Lock Shape 1", plain);
        press(&mut h, "Delete", plain);
        assert_eq!(names(&h).len(), 3, "a locked object stays");
        press(&mut h, "Unlock Shape 1", plain);
        press(&mut h, "Shape 2", egui::Modifiers::COMMAND);
        assert_eq!(picked_objects(&h.state().session).len(), 2);
        press(&mut h, "Group", plain);
        assert_eq!(names(&h).len(), 2);
        press(&mut h, "Ungroup", plain);
        assert_eq!(names(&h).len(), 3);
        let all = names(&h);
        press(&mut h, &all[0], plain);
        press(&mut h, &all[1], egui::Modifiers::COMMAND);
        press(&mut h, "Delete", plain);
        assert_eq!(names(&h).len(), 1);
        h.state_mut().run("ui.selectionPane", json!({"value": false})).unwrap();
        assert!(!h.state().selection_pane);
    }

    /// Alt+F10 opens the pane, and again closes it.
    #[test]
    fn alt_f10_opens_the_pane() {
        let mut h = harness();
        for open in [true, false] {
            h.key_press_modifiers(egui::Modifiers::ALT, egui::Key::F10);
            h.run_steps(4);
            assert_eq!(h.state().selection_pane, open);
        }
    }
}
