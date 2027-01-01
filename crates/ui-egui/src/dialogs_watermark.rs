//! Design › Watermark › Custom Watermark…: text (with its font, size and colour) or a picture
//! behind every page. The picture and the text's own look are ported from KhianKrub (Chanon
//! Sarasuk, MIT OR Apache-2.0).

use doc4me_doc::{Rgb, Watermark};
use egui::{Ui, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::widgets::SteadyPick as _;

/// The sizes offered besides Auto, points.
const SIZES: [f32; 11] = [36.0, 40.0, 44.0, 48.0, 54.0, 60.0, 66.0, 72.0, 90.0, 105.0, 144.0];
/// The picture scales offered besides Auto, percent.
const SCALES: [f32; 5] = [50.0, 100.0, 150.0, 200.0, 500.0];

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WatermarkForm {
    pub text: String,
    pub diagonal: bool,
    pub font: String,
    /// Points; `None` is Auto.
    pub size: Option<f32>,
    /// `RRGGBB`.
    pub color: String,
    pub semitransparent: bool,
    /// A picture rather than text.
    pub use_picture: bool,
    /// The picked picture's file name.
    pub picture_name: String,
    /// Percent; `None` is Auto.
    pub scale: Option<f32>,
    pub washout: bool,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// The document's watermark is a picture already.
    #[serde(skip)]
    has_picture: bool,
    #[serde(skip)]
    picked: Option<std::sync::Arc<Vec<u8>>>,
}

impl WatermarkForm {
    pub fn new(app: &WordApp) -> WatermarkForm {
        let wm = app.session.doc.settings.watermark.clone().unwrap_or_default();
        let pic = wm.picture.as_ref();
        WatermarkForm {
            text: "CONFIDENTIAL".into(),
            diagonal: true,
            size: wm.size.map(|[_, h]| h),
            color: wm.color.hex(),
            semitransparent: wm.semitransparent,
            use_picture: pic.is_some(),
            has_picture: pic.is_some(),
            picture_name: String::new(),
            scale: pic.and_then(|p| p.scale).map(|s| s * 100.0),
            washout: pic.is_none_or(|p| p.washout),
            font: wm.font,
            message: String::new(),
            picked: None,
        }
    }

    /// Use the picture in `bytes`, a file called `name`.
    pub(crate) fn set_picture(&mut self, bytes: &[u8], name: &str) {
        self.picked = Some(std::sync::Arc::new(bytes.to_vec()));
        self.picture_name = std::path::Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.message.clear();
    }

    /// `design.watermark`'s params.
    fn params(&self) -> Value {
        if self.use_picture {
            let scale = self.scale.map_or_else(|| json!("auto"), |s| json!(s / 100.0));
            let mut v = json!({"scale": scale, "washout": self.washout});
            if let Some(b) = &self.picked {
                v["picture"] = json!({"data": doc4me_engine::cmd::insert::base64_encode(b)});
            }
            return v;
        }
        json!({
            "text": self.text, "diagonal": self.diagonal, "font": self.font, "color": self.color, "semitransparent": self.semitransparent,
            "size": self.size.map_or_else(|| json!("auto"), |s| json!(s)),
        })
    }
}

/// Returns true to close.
pub fn body(app: &mut WordApp, ui: &mut Ui, f: &mut WatermarkForm) -> bool {
    if let Some(path) = app.dialog_pick.take() {
        match doc4me_engine::io::read_file(&path) {
            Ok(bytes) => f.set_picture(&bytes, &path),
            Err(e) => f.message = e,
        }
    }
    ui.set_min_width(360.0);
    ui.radio_value(&mut f.use_picture, false, tl!("Text"));
    ui.add_enabled_ui(!f.use_picture, |ui| text_fields(app, ui, f));
    ui.add_space(4.0);
    ui.radio_value(&mut f.use_picture, true, tl!("Picture"));
    let mut pick = false;
    ui.add_enabled_ui(f.use_picture, |ui| {
        ui.indent("watermark_picture", |ui| {
            ui.horizontal(|ui| {
                pick = ui.button(tl!("Browse…")).clicked();
                ui.label(&f.picture_name);
            });
            ui.horizontal(|ui| {
                ui.label(tl!("Scale"));
                let label = |s: Option<f32>| s.map_or_else(|| tl!("Auto").to_string(), |s| format!("{}%", s.round()));
                egui::ComboBox::from_id_salt("watermark_scale").selected_text(label(f.scale)).show_ui(ui, |ui| {
                    for s in std::iter::once(None).chain(SCALES.map(Some)) {
                        ui.pick_value(&mut f.scale, s, label(s));
                    }
                });
                ui.checkbox(&mut f.washout, tl!("Washout"));
            });
        });
    });
    if pick {
        app.pick_dialog_picture();
    }
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let ready = !f.use_picture || f.has_picture || f.picked.is_some();
    let (ok, cancel) = crate::dialogs_insert::buttons(ui, "OK", "Cancel", ready);
    if ok && let Err(e) = app.run("design.watermark", f.params()) {
        f.message = e;
        return false;
    }
    ok || cancel
}

fn text_fields(app: &mut WordApp, ui: &mut Ui, f: &mut WatermarkForm) {
    let theme = app.session.doc.settings.theme_colors.clone();
    let fams = app.previews.families();
    let prev = app.previews.font_preview_fn();
    ui.indent("watermark_text", |ui| {
        crate::rtl::Grid::new("watermark_grid").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
            let label = ui.label(tl!("Text:"));
            ui.add(crate::widgets::text_line(&mut f.text)).labelled_by(label.id);
            ui.end_row();
            ui.label(tl!("Font:"));
            let shown = app.previews.font_shown(&f.font);
            if let Some(pick) = crate::widgets::font_combo(ui, "watermark_font", 190.0, &shown, &fams, Some(&*prev)) {
                if pick == crate::widgets::ADD_FONT {
                    let _ = app.run("font.add", json!({}));
                } else if pick == crate::widgets::LOAD_SYSTEM_FONTS {
                    let _ = app.run("font.loadSystem", json!({}));
                } else {
                    f.font = app.previews.font_stored(&pick);
                }
            }
            ui.end_row();
            ui.label(tl!("Size:"));
            let label = |s: Option<f32>| s.map_or_else(|| tl!("Auto").to_string(), |s| format!("{}", (s * 10.0).round() / 10.0));
            egui::ComboBox::from_id_salt("watermark_size").selected_text(label(f.size)).show_ui(ui, |ui| {
                for s in std::iter::once(None).chain(SIZES.map(Some)) {
                    ui.pick_value(&mut f.size, s, label(s));
                }
            });
            ui.end_row();
            ui.label(tl!("Color:"));
            ui.horizontal(|ui| {
                crate::dialogs::color_menu(ui, tl!("Color:"), &theme, &mut f.color);
                ui.checkbox(&mut f.semitransparent, tl!("Transparency"));
            });
            ui.end_row();
        });
        ui.horizontal(|ui| {
            ui.radio_value(&mut f.diagonal, true, tl!("Diagonal"));
            ui.radio_value(&mut f.diagonal, false, tl!("Horizontal"));
        });
    });
    if Rgb::parse(&f.color).is_none() {
        f.color = Watermark::default().color.hex();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::Dialog;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default())
    }

    /// With nothing else touched, the dialog makes the watermark it always made.
    #[test]
    fn plain_ok_makes_the_default_look() {
        let mut a = app();
        let f = WatermarkForm::new(&a);
        a.run("design.watermark", f.params()).unwrap();
        let made = a.session.doc.settings.watermark.clone().unwrap();
        assert_eq!(made, Watermark { text: "CONFIDENTIAL".into(), ..Default::default() });
    }

    #[test]
    fn a_picked_picture_becomes_the_watermark() {
        let mut a = app();
        a.run("ui.dialog", json!({"name": "watermark"})).unwrap();
        a.services.inbox = Some(Default::default());
        let png = doc4me_engine::qr::encode_png(&image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 200, 255])));
        a.services.inbox.as_ref().unwrap().lock().unwrap().push((format!("{}b.png", crate::DIALOG_PICTURE_INBOX), png));
        a.drain_inbox();
        assert!(a.session.doc.media.is_empty());
        let Some(Dialog::Watermark { form }) = &mut a.dialog else { panic!("no dialog") };
        assert_eq!(form.picture_name, "b.png");
        form.use_picture = true;
        form.scale = Some(200.0);
        let params = form.params();
        a.run("design.watermark", params).unwrap();
        let pic = a.session.doc.settings.watermark.clone().unwrap().picture.unwrap();
        assert_eq!((pic.scale, pic.washout), (Some(2.0), true));
        // Reopened, the picture is there and can be rescaled without picking it again.
        let mut f = WatermarkForm::new(&a);
        assert!(f.use_picture && f.has_picture);
        f.scale = None;
        a.run("design.watermark", f.params()).unwrap();
        assert_eq!(a.session.doc.settings.watermark.clone().unwrap().picture.unwrap().media, pic.media);
    }
}
