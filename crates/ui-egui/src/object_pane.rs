//! Optional selection-aware controls for pictures, shapes, charts and SmartArt. The pane reuses
//! the same command IDs and object models as Doc4Me's contextual ribbon tabs.

use crate::widgets::SteadyPick as _;
use egui::{Ui, vec2};
use serde_json::json;

use crate::WordApp;
use crate::colors::Target;
use crate::options::MeasureExt;
use crate::ribbon::mi;

#[derive(Clone, Copy)]
enum Kind {
    Shape,
    Canvas,
    Picture,
    Chart,
    SmartArt,
}

pub fn show(app: &mut WordApp, ui: &mut Ui) {
    // Editing inside a text box opens the same shape controls without moving the caret.
    let text_box =
        doc4me_engine::cmd::objects::selected(&app.session).is_none() && doc4me_engine::cmd::objects::text_box_target(&app.session).is_some();
    let closed_id = egui::Id::unique(("editing_text_box_object_pane_closed", ui.ctx().viewport_id()));
    if !text_box {
        ui.ctx().data_mut(|data| data.remove::<bool>(closed_id));
    }
    let hidden = ui.ctx().data(|data| data.get_temp::<bool>(closed_id)).unwrap_or(false);
    let by_itself = opens_by_itself(ui.ctx(), text_box && !hidden);
    if !app.session.view.object_pane && !by_itself {
        return;
    }
    let kind = if doc4me_engine::cmd::smart_art::selected_smart_art(&app.session).is_some() {
        Some(Kind::SmartArt)
    } else {
        match doc4me_engine::cmd::objects::selected(&app.session) {
            Some((_, doc4me_doc::para::InlineObject::Image { .. })) => Some(Kind::Picture),
            Some((_, doc4me_doc::para::InlineObject::Graphic { graphic, .. })) if graphic.chart.is_some() => Some(Kind::Chart),
            Some((_, doc4me_doc::para::InlineObject::Shape { .. })) => Some(Kind::Shape),
            Some((_, object)) if object.is_canvas() => Some(Kind::Canvas),
            _ if text_box => Some(Kind::Shape),
            _ => None,
        }
    };
    let title = match kind {
        Some(Kind::Shape) => "Shape",
        Some(Kind::Canvas) => "Drawing Canvas",
        Some(Kind::Picture) => "Picture",
        Some(Kind::Chart) => "Chart",
        Some(Kind::SmartArt) => "SmartArt",
        None if app.session.view.object_pane => "Object Formatting",
        None => "Shape",
    };
    crate::panes::dock(app, ui, "formatShape", "right", 310.0, |app, ui| {
        if crate::panes::header(ui, title) {
            if text_box && !app.session.view.object_pane {
                ui.ctx().data_mut(|data| data.insert_temp(closed_id, true));
            } else {
                let _ = app.run("view.objectPane", json!({"value": false}));
            }
            return;
        }
        if kind.is_none() && !app.session.view.object_pane {
            return; // Closing (`opens_by_itself`).
        }
        let Some(kind) = kind else {
            ui.label(tl!("Select a picture, shape, chart or SmartArt graphic to edit its formatting."));
            return;
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            let previous = doc4me_engine::cmd::objects::pick_text_box(&mut app.session);
            let picked = app.session.sel.clone();
            let had_dialog = app.dialog.is_some();
            arrange_order(app, ui);
            match kind {
                Kind::Shape => shape(app, ui),
                Kind::Canvas => canvas(app, ui),
                Kind::Picture => picture(app, ui),
                Kind::Chart => chart(app, ui),
                Kind::SmartArt => smart_art(app, ui),
            }
            if let Some(caret) = previous
                && app.session.sel == picked
                && (had_dialog || app.dialog.is_none())
            {
                app.session.set_selection(caret);
            }
        });
    });
}

/// Whether the pane is open for the text box being edited, `wanted` or not. It opens and closes
/// once the mouse is done with the page: the page moves over to make room, so in the middle of a
/// click the rest of it (the second half of a double-click, or a button still held) would land
/// somewhere else.
fn opens_by_itself(ctx: &egui::Context, wanted: bool) -> bool {
    let id = egui::Id::unique(("editing_text_box_object_pane", ctx.viewport_id()));
    let open = ctx.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    if open == wanted {
        return open;
    }
    let delay = ctx.options(|o| o.input_options.max_double_click_delay);
    let (down, since) = ctx.input(|i| (i.pointer.any_down(), f64::from(i.pointer.time_since_last_click())));
    if down || since < delay {
        ctx.request_repaint_after(std::time::Duration::from_secs_f64((delay - since).clamp(0.02, 1.0)));
        return open;
    }
    ctx.data_mut(|data| data.insert_temp(id, wanted));
    wanted
}

fn arrange_order(app: &mut WordApp, ui: &mut Ui) {
    let floating = doc4me_engine::cmd::objects::selected(&app.session)
        .and_then(|(_, object)| object.frame().map(|(_, _, frame)| frame.wrap != doc4me_doc::para::Wrap::Inline))
        .unwrap_or(false);
    section(ui, "Arrange", |ui| {
        for (label, command) in [
            ("Bring to Front", "arrange.bringToFront"),
            ("Bring Forward", "arrange.bringForward"),
            ("Send Backward", "arrange.sendBackward"),
            ("Send to Back", "arrange.sendToBack"),
        ] {
            if ui.add_enabled(floating, egui::Button::new(tl!(label))).clicked() {
                let _ = app.run(command, json!({}));
            }
        }
        row(ui, |ui| {
            if ui.button(tl!("Bring in Front of Text")).clicked() {
                let _ = app.run("arrange.bringInFrontOfText", json!({}));
            }
            if ui.button(tl!("Send Behind Text")).clicked() {
                let _ = app.run("arrange.sendBehindText", json!({}));
            }
        });
    });
}

fn section(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) {
    ui.collapsing(tl!(name), add);
}

fn row(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        add(ui);
    });
}

/// A slider of one shadow or glow setting. The shape changes when the pointer lets go (or a key or
/// a typed value changes it), so one drag is one undo step.
fn effect_slider(app: &mut WordApp, ui: &mut Ui, label: &str, (effect, key): (&str, &str), value: f32, max: f32, suffix: &str) {
    // The document keeps transparency; people set opacity.
    let opacity = key == "transparency";
    let shown = if opacity { 100.0 - value } else { value };
    let id = ui.scope_id().with((effect, key));
    let mut v = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(shown);
    let min = if key == "size" { 0.1 } else { 0.0 };
    let name = ui.label(tl!(label));
    let out = ui
        .horizontal(|ui| {
            let slider = ui.add(egui::Slider::new(&mut v, min..=max).show_value(false)).labelled_by(name.id);
            crate::widgets::name_field(&slider, tl!(label));
            let field = ui
                .add(
                    egui::DragValue::new(&mut v)
                        .range(min..=max)
                        .clamp_existing_to_range(false)
                        .update_while_editing(false)
                        .max_decimals(1)
                        .suffix(suffix),
                )
                .labelled_by(name.id);
            crate::widgets::name_field(&field, tl!(label));
            slider.union(field)
        })
        .inner;
    ui.end_row();
    if out.dragged() {
        ui.data_mut(|d| d.insert_temp(id, v));
        return;
    }
    let let_go = out.drag_stopped();
    ui.data_mut(|d| d.remove::<f32>(id));
    if (let_go || crate::widgets::scrubbed(app, &out, true)) && (v - shown).abs() > 1e-3 {
        let v = if opacity { 100.0 - v } else { v };
        if let Err(error) = app.run("shape.effects", json!({"merge": true, effect: {key: v}})) {
            app.status(error);
        }
    }
}

/// The shape's shadow and glow: whether it has them, and their settings while it does.
fn effect_settings(app: &mut WordApp, ui: &mut Ui, effects: &doc4me_doc::effects::ShapeEffects) {
    use doc4me_doc::effects::{MAX_BLUR, MAX_DISTANCE, MAX_GLOW};
    let shadow = doc4me_doc::effects::SHADOW_PRESETS.first().map_or(json!(null), |(id, _)| json!(id));
    row(ui, |ui| {
        for (label, key, on, first) in [("Shadow", "shadow", effects.shadow.is_some(), shadow), ("Glow", "glow", effects.glow.is_some(), json!(8.0))]
        {
            let mut want = on;
            if ui.checkbox(&mut want, tl!(label)).changed() {
                let _ = app.run("shape.effects", json!({ key: if want { first } else { json!(null) } }));
            }
        }
    });
    if effects.shadow.is_none() && effects.glow.is_none() {
        return;
    }
    crate::rtl::Grid::new("shape_effects").num_columns(2).show(ui, |ui| {
        if let Some(s) = &effects.shadow {
            effect_slider(app, ui, "Shadow angle", ("shadow", "angle"), s.angle, 360.0, "°");
            effect_slider(
                app,
                ui,
                "Shadow distance",
                ("shadow", "distance"),
                s.distance,
                MAX_DISTANCE,
                &crate::options::suffix(doc4me_geom::Unit::Points),
            );
            effect_slider(app, ui, "Shadow blur", ("shadow", "blur"), s.blur, MAX_BLUR, &crate::options::suffix(doc4me_geom::Unit::Points));
            effect_slider(app, ui, "Shadow opacity", ("shadow", "transparency"), s.transparency, 100.0, "%");
        }
        if let Some(g) = &effects.glow {
            effect_slider(app, ui, "Glow size", ("glow", "size"), g.size, MAX_GLOW, &crate::options::suffix(doc4me_geom::Unit::Points));
            effect_slider(app, ui, "Glow opacity", ("glow", "transparency"), g.transparency, 100.0, "%");
        }
    });
}

fn shape(app: &mut WordApp, ui: &mut Ui) {
    let selected = doc4me_engine::cmd::objects::selected(&app.session).map(|(_, object)| object.clone());
    let Some(doc4me_doc::para::InlineObject::Shape { fill, stroke, stroke_width, effects, extra, kind, w, h, .. }) = selected else { return };
    let theme = app.session.doc.settings.theme_colors.clone();
    let locked = doc4me_engine::cmd::objects::selection_locked(&app.session);

    section(ui, "Shape Styles", |ui| {
        row(ui, |ui| {
            crate::widgets::menu_button(ui, app, "shading", Some("Shape Fill"), "Shape Fill", false, "shape.fill", |ui, app| {
                mi(ui, app, "No Color", "shape.fill", json!({"color": null}));
                crate::colors::menu(ui, app, &theme, Target::cmd("shape.fill"));
                ui.separator();
                crate::ribbon_keys::sub_menu(ui, tl!("Gradient"), |ui| crate::shape_gradient::menu(ui, app, false));
                for percent in [0, 25, 50, 75, 100] {
                    mi(ui, app, &format!("{}: {percent}%", tl!("Transparency")), "shape.fill", json!({"transparency": percent}));
                }
            });
            crate::widgets::menu_button(ui, app, "pen", Some("Shape Outline"), "Shape Outline", false, "shape.outline", |ui, app| {
                mi(ui, app, "No Color", "shape.outline", json!({"color": null}));
                crate::colors::menu(ui, app, &theme, Target::cmd("shape.outline"));
                ui.separator();
                crate::ribbon_keys::sub_menu(ui, tl!("Weight"), |ui| crate::ribbon::outline_weights(ui, app));
                let color = stroke.unwrap_or(doc4me_doc::Rgb::BLACK).hex();
                crate::ribbon::arrow_menu(ui, app, "startArrow", "Start", extra.arrow_start, extra.start_style, &json!({"color": color}));
                crate::ribbon::arrow_menu(ui, app, "endArrow", "End", extra.arrow_end, extra.end_style, &json!({"color": color}));
            });
            crate::widgets::menu_button(
                ui,
                app,
                "shapeEffects",
                Some("Shape Effects"),
                "Shadow, glow and soft edges",
                false,
                "shape.effects",
                |ui, app| {
                    mi(ui, app, "No Shadow", "shape.effects", json!({"shadow": null}));
                    for (id, label) in doc4me_doc::effects::SHADOW_PRESETS {
                        mi(ui, app, label, "shape.effects", json!({"shadow": id}));
                    }
                    ui.separator();
                    mi(ui, app, "No Glow", "shape.effects", json!({"glow": null}));
                    for size in [5.0, 8.0, 11.0, 18.0] {
                        mi(ui, app, &format!("{}: {size} pt", tl!("Glow")), "shape.effects", json!({"glow": size}));
                    }
                    let glow_size = effects.glow.map_or(8.0, |glow| glow.size.max(0.0));
                    crate::ribbon_keys::sub_menu(ui, tl!("Glow Colors"), |ui| {
                        let target = Target::at("shape.effects", json!({"glow": {"size": glow_size}}), "/glow/color");
                        crate::colors::menu(ui, app, &theme, target);
                    });
                    ui.separator();
                    for radius in [1.0, 2.5, 5.0, 10.0, 25.0, 50.0] {
                        mi(ui, app, &format!("{}: {radius} pt", tl!("Soft Edges")), "shape.effects", json!({"softEdge": radius}));
                    }
                },
            );
        });
        effect_settings(app, ui, &effects);
        if let Some(g) = &extra.gradient {
            crate::shape_gradient::editor(app, ui, g);
        }
        ui.label(
            egui::RichText::new(format!(
                "{} · {} · {} pt",
                fill.map_or_else(|| tl!("No Fill").to_string(), |color| color.hex()),
                stroke.map_or_else(|| tl!("No Line").to_string(), |color| color.hex()),
                stroke_width
            ))
            .small()
            .weak(),
        );
    });
    section(ui, "Line", |ui| crate::shape_line::section(app, ui));

    section(ui, "Size and Position", |ui| {
        let unit = crate::options::unit();
        let factor = unit.pt_per_unit();
        for (label, key, initial) in [("Width", "width", w), ("Height", "height", h)] {
            let mut value = initial / factor;
            ui.horizontal(|ui| {
                ui.label(tl!(label));
                if ui
                    .add(crate::numfield::NumField::new(&mut value).speed(1.0 / factor).range(0.05..=2000.0 / factor).measure(unit).max_decimals(2))
                    .changed()
                {
                    let _ = app.run("picture.size", json!({key: value * factor, "lockAspect": false}));
                }
            });
        }
        ui.horizontal(|ui| {
            crate::ribbon::rotation_field(ui, app);
        });
        row(ui, |ui| {
            crate::widgets::small(ui, app, "position", Some("Position"), "Position", "arrange.position", json!({}), false);
            crate::ribbon::wrap_menu(ui, app);
            crate::ribbon::align_menu(ui, app, Some("Align"));
            crate::ribbon::rotate_menu(ui, app, Some("Rotate"));
            crate::widgets::small(
                ui,
                app,
                if locked { "lock" } else { "unlock" },
                Some(if locked { "Unlock" } else { "Lock" }),
                "Lock selected object",
                "shape.lock",
                json!({"locked": !locked}),
                locked,
            );
        });
        if kind == doc4me_doc::para::ShapeKind::RoundedRectangle {
            let mut radius = doc4me_doc::connector::corner_radius(extra.corner, w, h) / factor;
            ui.horizontal(|ui| {
                ui.label(tl!("Corner Radius"));
                if ui.add(crate::numfield::NumField::new(&mut radius).range(0.0..=w.min(h) / 2.0 / factor).measure(unit).max_decimals(2)).changed() {
                    let _ = app.run("shape.cornerRadius", json!({"radius": radius * factor}));
                }
            });
        }
    });

    section(ui, "Text", |ui| {
        row(ui, |ui| {
            crate::widgets::menu_button(
                ui,
                app,
                "textDirection",
                Some("Text Direction"),
                "Text Direction",
                false,
                "shape.textDirection",
                |ui, app| {
                    for (label, dir) in [("Horizontal", "horz"), ("Rotate 90°", "vert"), ("Rotate 270°", "vert270"), ("Stacked", "wordArtVert")] {
                        mi(ui, app, label, "shape.textDirection", json!({"dir": dir}));
                    }
                },
            );
            crate::widgets::menu_button(ui, app, "alignText", Some("Align Text"), "Align Text", false, "shape.alignText", |ui, app| {
                for (label, anchor) in [("Top", "t"), ("Middle", "ctr"), ("Bottom", "b")] {
                    mi(ui, app, label, "shape.alignText", json!({"anchor": anchor}));
                }
            });
            crate::widgets::small(ui, app, "altText", Some("Alt Text"), "Alt Text", "view.altTextPane", json!({"value": true}), false);
        });
        if doc4me_engine::cmd::objects::text_box_target(&app.session).is_some() {
            row(ui, |ui| {
                crate::widgets::small(ui, app, "textBoxLink", Some("Create Link"), "Create Link", "ui.linkTextBox", json!({}), false);
                crate::widgets::small(ui, app, "textBoxUnlink", Some("Break Link"), "Break Link", "shape.breakLink", json!({}), false);
            });
        }
    });
    section(ui, "WordArt Styles", |ui| {
        crate::widgets::menu_button(ui, app, "wordArt", Some("Styles"), "WordArt Styles", false, "", |ui, app| {
            crate::wordart_menus::style_gallery(ui, app, "wordArt.style");
        });
        row(ui, |ui| {
            crate::widgets::menu_button(ui, app, "textFill", Some("Text Fill"), "Text Fill", false, "", |ui, app| {
                crate::wordart_menus::fill_menu(ui, app, &theme);
            });
            let outline = crate::wordart_menus::current_outline(app);
            crate::widgets::menu_button(ui, app, "textOutline", Some("Text Outline"), "Text Outline", false, "", |ui, app| {
                crate::wordart_menus::outline_menu(ui, app, &theme, outline);
            });
            crate::widgets::menu_button(ui, app, "transform", Some("Text Effects"), "Text Effects", false, "", |ui, app| {
                crate::wordart_menus::effects_menu(ui, app, &theme, true);
            });
        });
    });
}

/// A drawing canvas: its background and border, its size, and fitting it to its drawing.
fn canvas(app: &mut WordApp, ui: &mut Ui) {
    let theme = app.session.doc.settings.theme_colors.clone();
    section(ui, "Shape Styles", |ui| {
        row(ui, |ui| {
            crate::widgets::menu_button(ui, app, "shading", Some("Shape Fill"), "Shape Fill", false, "shape.fill", |ui, app| {
                mi(ui, app, "No Color", "shape.fill", json!({"color": null}));
                crate::colors::menu(ui, app, &theme, Target::cmd("shape.fill"));
            });
            crate::widgets::menu_button(ui, app, "pen", Some("Shape Outline"), "Shape Outline", false, "shape.outline", |ui, app| {
                mi(ui, app, "No Color", "shape.outline", json!({"color": null}));
                crate::colors::menu(ui, app, &theme, Target::cmd("shape.outline"));
            });
        });
    });
    section(ui, "Line", |ui| crate::shape_line::section(app, ui));
    section(ui, "Size and Position", |ui| {
        row(ui, |ui| {
            crate::widgets::small(ui, app, "canvas", Some("Fit"), "Fit Drawing Canvas", "canvas.fit", json!({}), false);
            crate::widgets::small(ui, app, "canvas", Some("Expand"), "Expand Drawing Canvas", "canvas.expand", json!({}), false);
            crate::widgets::small(ui, app, "altText", Some("Alt Text"), "Alt Text", "view.altTextPane", json!({"value": true}), false);
        });
        row(ui, |ui| {
            crate::widgets::small(ui, app, "position", Some("Position"), "Position", "arrange.position", json!({}), false);
            crate::ribbon::wrap_menu(ui, app);
            crate::ribbon::align_menu(ui, app, Some("Align"));
        });
    });
}

fn picture(app: &mut WordApp, ui: &mut Ui) {
    let selected = doc4me_engine::cmd::objects::selected(&app.session).map(|(_, object)| object.clone());
    let Some(doc4me_doc::para::InlineObject::Image { media, w, h, crop, alt, .. }) = selected else { return };
    let theme = app.session.doc.settings.theme_colors.clone();

    section(ui, "Adjust", |ui| {
        row(ui, |ui| {
            crate::widgets::menu_button(
                ui,
                app,
                "picture",
                Some("Corrections"),
                "Brightness, contrast and sharpness",
                false,
                "picture.corrections",
                |ui, app| {
                    for (label, brightness, contrast) in [
                        ("Brighter +20%", 20.0, 0.0),
                        ("Darker −20%", -20.0, 0.0),
                        ("More Contrast +20%", 0.0, 20.0),
                        ("Less Contrast −20%", 0.0, -20.0),
                    ] {
                        mi(ui, app, label, "picture.corrections", json!({"brightness": brightness, "contrast": contrast}));
                    }
                    mi(ui, app, "Sharpen", "picture.corrections", json!({"sharpen": 40.0}));
                    mi(ui, app, "Soften", "picture.corrections", json!({"sharpen": -40.0}));
                },
            );
            crate::widgets::menu_button(ui, app, "picture", Some("Color"), "Saturation and recolor", false, "picture.color", |ui, app| {
                for (label, value) in [("Full Saturation 100%", 100.0), ("Muted 50%", 50.0), ("Gray 0%", 0.0), ("Vivid 200%", 200.0)] {
                    mi(ui, app, label, "picture.color", json!({"mode": "saturation", "saturation": value}));
                }
                mi(ui, app, "Grayscale", "picture.color", json!({"mode": "grayscale"}));
                mi(ui, app, "Sepia", "picture.color", json!({"mode": "sepia"}));
                mi(ui, app, "Washout", "picture.color", json!({"mode": "washout"}));
            });
            crate::widgets::menu_button(
                ui,
                app,
                "picture",
                Some("Transparency"),
                "Picture transparency",
                false,
                "picture.transparency",
                |ui, app| {
                    for value in [0.0, 15.0, 30.0, 50.0, 65.0, 80.0, 95.0] {
                        mi(ui, app, &format!("{value:.0}%"), "picture.transparency", json!({"percent": value}));
                    }
                },
            );
            // Any other percentage.
            if let Some(shown) = doc4me_engine::cmd::objects::picture_transparency(&app.session) {
                let mut value = shown;
                let field = ui.add(
                    egui::DragValue::new(&mut value)
                        .range(0.0..=100.0)
                        .clamp_existing_to_range(false)
                        .update_while_editing(false)
                        .max_decimals(0)
                        .suffix("%"),
                );
                crate::widgets::name_field(&field, tl!("Transparency"));
                if crate::widgets::scrubbed(app, &field, value != shown) {
                    let _ = app.run("picture.transparency", json!({"percent": value}));
                }
            }
        });
        row(ui, |ui| {
            crate::widgets::menu_button(
                ui,
                app,
                "picture",
                Some("Icon Color"),
                "Recolor a one-color picture, such as an icon",
                false,
                "picture.iconColor",
                |ui, app| {
                    crate::colors::menu(ui, app, &theme, Target::cmd("picture.iconColor"));
                },
            );
            crate::widgets::menu_button(ui, app, "picture", Some("Picture Style"), "Frames and effects", false, "picture.style", |ui, app| {
                for (label, style) in [
                    ("Simple Frame", "simpleFrame"),
                    ("Thick Frame", "thickFrame"),
                    ("Rounded", "rounded"),
                    ("Soft Edge", "softEdge"),
                    ("Shadow", "shadow"),
                ] {
                    mi(ui, app, label, "picture.style", json!({"style": style}));
                }
            });
            crate::widgets::menu_button(ui, app, "picture", Some("Border"), "Picture border", false, "picture.border", |ui, app| {
                for (label, width) in [("Thin", 2), ("Medium", 4), ("Thick", 8)] {
                    mi(ui, app, label, "picture.border", json!({"width": width}));
                }
                crate::colors::menu(ui, app, &theme, Target::cmd("picture.border"));
            });
        });
        row(ui, |ui| {
            crate::widgets::small(ui, app, "picture", Some("Change"), "Change Picture", "ui.changePicture", json!({}), false);
            crate::widgets::small(ui, app, "picture", Some("Reset"), "Reset Picture", "picture.reset", json!({}), false);
            crate::widgets::small(ui, app, "altText", Some("Alt Text"), "Alt Text", "view.altTextPane", json!({"value": true}), false);
            crate::widgets::small(ui, app, "crop", Some("Crop"), "Crop", "ui.crop", json!({}), false);
        });
    });

    section(ui, "Size and Position", |ui| {
        let unit = crate::options::unit();
        let factor = unit.pt_per_unit();
        for (label, key, initial) in [("Width", "width", w), ("Height", "height", h)] {
            let mut value = initial / factor;
            ui.horizontal(|ui| {
                ui.label(tl!(label));
                if ui
                    .add(crate::numfield::NumField::new(&mut value).speed(1.0 / factor).range(0.05..=2000.0 / factor).measure(unit).max_decimals(2))
                    .changed()
                {
                    let _ = app.run("picture.size", json!({key: value * factor}));
                }
            });
        }
        row(ui, |ui| {
            crate::widgets::small(ui, app, "position", Some("Position"), "Position", "arrange.position", json!({}), false);
            crate::ribbon::wrap_menu(ui, app);
            crate::ribbon::rotate_menu(ui, app, Some("Rotate"));
            crate::ribbon::align_menu(ui, app, Some("Align"));
        });
        section(ui, "Crop", |ui| {
            for (label, index) in [("Left", 0), ("Top", 1), ("Right", 2), ("Bottom", 3)] {
                let mut value = crop[index] * 100.0;
                ui.horizontal(|ui| {
                    ui.label(tl!(label));
                    let field = ui.add(
                        egui::DragValue::new(&mut value)
                            .range(0.0..=crate::crop::most_percent(&crop, index))
                            .clamp_existing_to_range(false)
                            .update_while_editing(false)
                            .suffix("%"),
                    );
                    crate::widgets::name_field(&field, tl!(label));
                    if crate::widgets::scrubbed(app, &field, value != crop[index] * 100.0) {
                        crate::crop::set_side(app, crop, index, value);
                    }
                });
            }
            if ui.button(tl!("Reset Crop")).clicked() {
                let _ = app.run("picture.crop", json!({"left": 0.0, "top": 0.0, "right": 0.0, "bottom": 0.0}));
            }
        });
    });
    let _ = (media, alt);
}

fn chart(app: &mut WordApp, ui: &mut Ui) {
    let Some(chart) = doc4me_engine::cmd::chart::selected_chart(&app.session) else { return };
    section(ui, "Chart Layout", |ui| {
        row(ui, |ui| {
            crate::widgets::menu_button(ui, app, "chartTitle", Some("Chart Title"), "Chart Title", false, "chart.title", |ui, app| {
                mi(ui, app, "No Title", "chart.title", json!({"text": null}));
                mi(ui, app, "Above Chart", "chart.title", json!({"text": chart.title.clone().unwrap_or_else(|| tl!("Chart Title").to_string())}));
                mi(ui, app, "Edit Title…", "ui.dialog", json!({"name": "chartTitle"}));
            });
            crate::widgets::menu_button(ui, app, "legend", Some("Legend"), "Legend", false, "chart.legend", |ui, app| {
                mi(ui, app, "No Legend", "chart.legend", json!({"pos": "none"}));
                for (label, position) in [("Right", "right"), ("Top", "top"), ("Left", "left"), ("Bottom", "bottom")] {
                    mi(ui, app, label, "chart.legend", json!({"pos": position}));
                }
            });
            crate::widgets::small(
                ui,
                app,
                "dataLabels",
                Some(if chart.data_labels { "Hide Data Labels" } else { "Show Data Labels" }),
                "Data Labels",
                "chart.dataLabels",
                json!({"on": !chart.data_labels}),
                chart.data_labels,
            );
        });
        row(ui, |ui| {
            crate::widgets::small(ui, app, "chartData", Some("Edit Data"), "Edit Data", "chart.editData", json!({}), false);
            crate::widgets::small(ui, app, "changeChartType", Some("Change Chart Type"), "Change Chart Type", "chart.type", json!({}), false);
        });
    });
    section(ui, "Size", |ui| {
        if let Some((width, height)) = doc4me_engine::cmd::objects::selected_size(&mut app.session) {
            for (label, key, pt) in [("Width:", "width", width), ("Height:", "height", height)] {
                ui.horizontal(|ui| crate::ribbon::object_size_field(ui, app, label, key, pt, 24.0, json!({"lockAspect": false})));
            }
        }
    });
}

fn smart_art(app: &mut WordApp, ui: &mut Ui) {
    let Some(graphic) = doc4me_engine::cmd::smart_art::selected_smart_art(&app.session) else { return };
    let current = app.smart_art_item.filter(|index| *index < graphic.items.len());
    section(ui, "Create Graphic", |ui| {
        row(ui, |ui| {
            let params = current.map_or(json!({}), |index| json!({"after": index}));
            crate::widgets::small(ui, app, "addShape", Some("Add Shape"), "Add Shape", "smartArt.addShape", params, false);
            let params = current.map_or(json!({}), |index| json!({"index": index}));
            crate::widgets::small(ui, app, "promote", Some("Promote"), "Promote", "smartArt.promote", params.clone(), false);
            crate::widgets::small(ui, app, "demote", Some("Demote"), "Demote", "smartArt.demote", params, false);
            crate::widgets::small(
                ui,
                app,
                "textPane",
                Some("Text Pane"),
                "Text Pane",
                "smartArt.textPane",
                json!({}),
                app.session.view.smart_art_pane,
            );
        });
    });
    section(ui, "Layouts", |ui| {
        crate::rtl::Grid::new("object_pane_smart_art_layouts").num_columns(3).spacing(vec2(4.0, 4.0)).show(ui, |ui| {
            for (i, layout) in doc4me_doc::smart_art::SmartArtLayout::ALL.into_iter().enumerate() {
                if ui.pick_label(graphic.layout == layout, tl!(layout.label())).clicked() && graphic.layout != layout {
                    let _ = app.run("smartArt.layout", json!({"layout": layout.id()}));
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
        });
    });
    section(ui, "SmartArt Styles", |ui| {
        crate::widgets::menu_button(ui, app, "smartArtColors", Some("Change Colors"), "Change Colors", false, "smartArt.colors", |ui, app| {
            for colors in doc4me_doc::smart_art::SmartArtColors::ALL {
                let label = crate::dialogs_smart_art::colors_label(colors);
                if ui.pick_label(graphic.colors == colors, label).clicked() {
                    let _ = app.run("smartArt.colors", json!({"variant": colors.id()}));
                    ui.close();
                }
            }
        });
        row(ui, |ui| {
            crate::widgets::small(ui, app, "resetGraphic", Some("Reset Graphic"), "Reset Graphic", "smartArt.reset", json!({}), false);
        });
    });
}
