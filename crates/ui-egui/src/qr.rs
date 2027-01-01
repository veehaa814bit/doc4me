//! Insert › QR Code: the dialog. It opens with the web link at the caret, else the selected text,
//! else a web link on the clipboard. Insert runs `insert.qrCode` (one undo step), Save as PNG or
//! SVG writes a file, Copy Picture puts the code on the clipboard. Ported from KhianKrub
//! (Chanon Sarasuk, MIT OR Apache-2.0); the codes are made by [`doc4me_engine::qr`], on this
//! computer.

use std::sync::Arc;

use doc4me_engine::qr;
use egui::{Color32, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::file_dialogs::{AfterPick, Asked, FileDialogRequest, SaveTypes};
use crate::widgets::SteadyPick as _;

const COLOUR_NAMES: [&str; 4] = ["Black", "Dark Blue", "Dark Red", "Green"];
const PREVIEW: f32 = 188.0;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QrForm {
    pub text: String,
    /// Index into [`qr::SIZES_CM`].
    pub size: usize,
    /// Index into [`qr::COLOURS`].
    pub colour: usize,
    /// The text in a line under the code.
    pub caption: bool,
    /// The logo's file name.
    pub logo_name: String,
    /// Index into [`qr::LOGO_SIZES`].
    pub logo_size: usize,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(skip)]
    logo: Option<Arc<qr::Logo>>,
    #[serde(skip)]
    preview: Option<(PreviewKey, TextureHandle)>,
}

/// What the preview shows: text, colour, the logo's pixels, its size.
type PreviewKey = (String, usize, usize, usize);

impl std::fmt::Debug for QrForm {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("QrForm").field("text", &self.text).field("logo", &self.logo_name).finish_non_exhaustive()
    }
}

impl QrForm {
    pub fn new(app: &WordApp) -> QrForm {
        QrForm {
            text: prefill(app),
            size: 1,
            colour: 0,
            caption: true,
            logo_name: String::new(),
            logo_size: qr::DEFAULT_LOGO_SIZE,
            message: String::new(),
            logo: None,
            preview: None,
        }
    }

    fn rgb(&self) -> [u8; 3] {
        qr::COLOURS.get(self.colour).copied().unwrap_or([0; 3])
    }

    fn logo_arg(&self) -> Option<(&qr::Logo, usize)> {
        self.logo.as_deref().map(|l| (l, self.logo_size))
    }

    /// Put the picture in `bytes` (a file called `name`) in the middle; one that can't be a logo
    /// leaves it as it was and says why.
    pub(crate) fn set_logo(&mut self, bytes: &[u8], name: &str) {
        match qr::Logo::from_bytes(bytes) {
            Ok(logo) => {
                self.logo = Some(Arc::new(logo));
                self.logo_name = std::path::Path::new(name).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.message.clear();
                self.preview = None;
            }
            Err(qr::LogoError::TooLarge) => self.message = "picture is too large to edit".into(),
            Err(qr::LogoError::Unreadable) => self.message = "Select a picture first.".into(),
        }
    }

    /// `insert.qrCode`'s params.
    fn params(&self) -> Value {
        let [r, g, b] = self.rgb();
        let size = qr::cm_to_pt(qr::SIZES_CM.get(self.size).copied().unwrap_or(4.0));
        let mut v = json!({"text": qr::clean(&self.text), "size": size, "color": format!("{r:02X}{g:02X}{b:02X}"), "caption": self.caption});
        if let Some(logo) = &self.logo {
            v["logo"] = json!(logo.to_base64());
            v["logoSize"] = json!(self.logo_size);
        }
        v
    }
}

/// What the dialog opens with.
fn prefill(app: &WordApp) -> String {
    if let Some(link) = link_at_caret(app) {
        return link;
    }
    let sel = app.session.selected_text();
    let sel = sel.trim();
    if !sel.is_empty() && qr::matrix(sel).is_ok() {
        return sel.to_string();
    }
    app.services.clipboard_text.as_ref().and_then(|f| f()).filter(|t| qr::looks_like_link(t)).map(|t| t.trim().to_string()).unwrap_or_default()
}

/// The web or mail link on the character at (or just before) the selection's start.
fn link_at_caret(app: &WordApp) -> Option<String> {
    let (a, _) = app.session.sel.ordered();
    let para = app.session.doc.para_at(&a)?;
    [a.off, para.prev_boundary(a.off)]
        .into_iter()
        .filter(|off| *off < para.len())
        .find_map(|off| para.props_of_char(off).link.clone().filter(|l| doc4me_doc::link::is_web_or_mail_link(l)))
}

impl WordApp {
    /// Hand `bytes` to the browser as a download, or write them where the person picks.
    fn save_qr(&mut self, name: String, bytes: Vec<u8>) {
        if let Some(d) = &self.services.download {
            if let Err(e) = d(&name, &bytes) {
                self.status(crate::i18n::fmt(tl!("Couldn't download {name}: {error}"), &[("name", &name), ("error", &e)]));
            }
            return;
        }
        if let Asked::Done(Err(e)) = self.ask_file(FileDialogRequest::Save { name, dir: None, types: SaveTypes::Own }, AfterPick::SaveBytes { bytes })
        {
            self.status(e);
        }
    }
}

fn preview(ui: &mut Ui, f: &mut QrForm) {
    let key: PreviewKey = (qr::clean(&f.text).to_string(), f.colour, f.logo.as_ref().map_or(0, |l| Arc::as_ptr(l) as usize), f.logo_size);
    if f.preview.as_ref().is_none_or(|(k, _)| *k != key) {
        f.preview = qr::matrix_for(&key.0, f.logo.is_some()).ok().map(|m| {
            let img = qr::rgba_with(&m, f.rgb(), qr::scale_for(&m, 400), f.logo_arg());
            let size = [img.width() as usize, img.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
            (key, ui.ctx().load_texture("qr-preview", image, egui::TextureOptions::LINEAR))
        });
    }
    let (r, resp) = ui.allocate_exact_size(vec2(PREVIEW, PREVIEW), Sense::hover());
    ui.painter().rect(r, 4.0, Color32::WHITE, Stroke::new(1.0, Color32::from_gray(190)), StrokeKind::Inside);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tl!("Preview")));
    match &f.preview {
        Some((_, tex)) => {
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(tex.id(), r.shrink(4.0), uv, Color32::WHITE);
        }
        None => crate::icons::paint(
            ui.painter(),
            Rect::from_center_size(r.center(), vec2(56.0, 56.0)),
            "qrCode",
            Color32::from_gray(170),
            Color32::from_gray(190),
        ),
    }
}

/// Returns true to close.
pub fn body(app: &mut WordApp, ui: &mut Ui, f: &mut QrForm) -> bool {
    if let Some(path) = app.dialog_pick.take() {
        match doc4me_engine::io::read_file(&path) {
            Ok(bytes) => f.set_logo(&bytes, &path),
            Err(_) => f.message = "Select a picture first.".into(),
        }
    }
    let check = qr::check_for(&f.text, f.logo.is_some());
    let unit = app.session.units();
    let mut pick = false;
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(320.0);
            let label = ui.label(tl!("Link"));
            ui.add(crate::widgets::text_line(&mut f.text).desired_width(310.0).hint_text("https://")).labelled_by(label.id);
            let (hint, bad) = match &check {
                Err(qr::QrError::Empty) | Ok(None) => (String::new(), false),
                Err(e) => (tl!(e.message()).to_string(), true),
                Ok(Some(w)) => (tl!(w).to_string(), true),
            };
            let ink = if bad { ui.visuals().error_fg_color } else { ui.visuals().weak_text_color() };
            ui.add(egui::Label::new(RichText::new(hint).small().color(ink)).wrap());
            ui.add_space(8.0);
            crate::rtl::Grid::new("qr_code").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                let size_label = |i: usize| {
                    let pt = qr::cm_to_pt(qr::SIZES_CM.get(i).copied().unwrap_or(4.0));
                    unit.format(pt)
                };
                ui.label(tl!("Size"));
                egui::ComboBox::from_id_salt("qr_size").selected_text(size_label(f.size)).width(150.0).show_ui(ui, |ui| {
                    for i in 0..qr::SIZES_CM.len() {
                        ui.pick_value(&mut f.size, i, size_label(i));
                    }
                });
                ui.end_row();
                ui.label(tl!("Color"));
                let name = |i: usize| tl!(COLOUR_NAMES.get(i).copied().unwrap_or("Black"));
                egui::ComboBox::from_id_salt("qr_colour").selected_text(name(f.colour)).width(150.0).show_ui(ui, |ui| {
                    for i in 0..qr::COLOURS.len() {
                        ui.pick_value(&mut f.colour, i, name(i));
                    }
                });
                ui.end_row();
                ui.label(tl!("Picture"));
                ui.horizontal(|ui| {
                    pick = ui.button(tl!("Browse…")).on_hover_text(&f.logo_name).clicked();
                    if f.logo.is_some() && ui.button(tl!("Remove")).clicked() {
                        f.logo = None;
                        f.logo_name.clear();
                    }
                });
                ui.end_row();
                if f.logo.is_some() {
                    ui.label(tl!("Size"));
                    let name = |i: usize| format!("{:.0}%", qr::LOGO_SIZES.get(i).copied().unwrap_or(0.2) * 100.0);
                    egui::ComboBox::from_id_salt("qr_logo_size").selected_text(name(f.logo_size)).width(150.0).show_ui(ui, |ui| {
                        for i in 0..qr::LOGO_SIZES.len() {
                            ui.pick_value(&mut f.logo_size, i, name(i));
                        }
                    });
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            ui.checkbox(&mut f.caption, tl!("Caption"));
        });
        ui.add_space(10.0);
        ui.vertical(|ui| {
            preview(ui, f);
            ui.add_space(6.0);
            let ready = check.is_ok();
            if ui.add_enabled(ready, egui::Button::new(tl!("Copy"))).clicked()
                && let Ok(m) = qr::matrix_for(&f.text, f.logo.is_some())
            {
                let img = qr::rgba_with(&m, f.rgb(), qr::scale_for(&m, 600), f.logo_arg());
                let size = [img.width() as usize, img.height() as usize];
                ui.ctx().copy_image(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()));
            }
            ui.horizontal(|ui| {
                let stem = qr::file_stem(&f.text);
                ui.label(tl!("Save As…"));
                if ui.add_enabled(ready, egui::Button::new("PNG")).clicked()
                    && let Ok(png) = qr::png_with(&f.text, f.rgb(), qr::PNG_TARGET, f.logo_arg())
                {
                    app.save_qr(format!("{stem}.png"), png);
                }
                if ui.add_enabled(ready, egui::Button::new("SVG")).clicked()
                    && let Ok(svg) = qr::svg_with(&f.text, f.rgb(), f.caption.then(|| qr::clean(&f.text)), f.logo_arg())
                {
                    app.save_qr(format!("{stem}.svg"), svg.into_bytes());
                }
            });
        });
    });
    if pick {
        app.pick_dialog_picture();
    }
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let (ok, cancel) = crate::dialogs_insert::buttons(ui, "Insert", "Cancel", check.is_ok());
    if ok && let Err(e) = app.run("insert.qrCode", f.params()) {
        f.message = e;
        return false;
    }
    ok || cancel
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialogs::Dialog;
    use crate::dialogs_insert::InsertDialog;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default())
    }

    fn form(a: &mut WordApp) -> &mut QrForm {
        let Some(Dialog::Insert(d)) = &mut a.dialog else { panic!("no dialog") };
        let InsertDialog::QrCode(f) = &mut **d else { panic!("another dialog") };
        f
    }

    fn logo() -> Vec<u8> {
        qr::encode_png(&image::RgbaImage::from_pixel(12, 12, image::Rgba([10, 120, 10, 255])))
    }

    #[test]
    fn it_opens_with_the_link_the_selection_or_the_clipboard() {
        let mut a = app();
        a.run("insert.link", json!({"url": "https://example.com/a", "text": "here"})).unwrap();
        a.run("caret.left", json!({})).unwrap();
        assert_eq!(a.run("insert.qrCode", json!({})).unwrap()["pending"], "qrCode");
        assert_eq!(form(&mut a).text, "https://example.com/a");
        let mut a = app();
        a.services.clipboard_text = Some(Box::new(|| Some(" https://example.com/b\n".into())));
        a.run("ui.dialog", json!({"name": "qrCode"})).unwrap();
        assert_eq!(form(&mut a).text, "https://example.com/b");
        a.services.clipboard_text = Some(Box::new(|| Some("just words".into())));
        a.run("ui.dialog", json!({"name": "qrCode"})).unwrap();
        assert_eq!(form(&mut a).text, "");
    }

    #[test]
    fn a_picked_logo_goes_to_the_dialog_not_the_text() {
        let mut a = app();
        a.services.inbox = Some(Default::default());
        let push =
            |a: &WordApp| a.services.inbox.as_ref().unwrap().lock().unwrap().push((format!("{}logo.png", crate::DIALOG_PICTURE_INBOX), logo()));
        a.run("insert.qrCode", json!({})).unwrap();
        push(&a);
        a.drain_inbox();
        assert!(a.session.doc.media.is_empty(), "the logo went into the text");
        let f = form(&mut a);
        assert_eq!(f.logo_name, "logo.png");
        f.text = "https://example.com".into();
        let params = f.params();
        assert_eq!(params["logoSize"], 1);
        a.run("insert.qrCode", params).unwrap();
        assert_eq!(a.session.doc.media.len(), 1);
        // Picked, then the dialog was closed: nothing happens.
        a.dialog = None;
        push(&a);
        a.drain_inbox();
        assert_eq!(a.session.doc.media.len(), 1);
    }

    #[test]
    fn a_picture_that_cannot_be_a_logo_says_why() {
        let mut f = QrForm::new(&app());
        f.set_logo(&logo(), "/a/b.png");
        f.set_logo(b"nope", "c.txt");
        assert!(f.logo_name == "b.png" && f.logo.is_some() && !f.message.is_empty());
    }
}
