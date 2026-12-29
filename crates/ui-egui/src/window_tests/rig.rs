//! What the whole-window tests share: a headless window over the app, frames, and what the tests
//! read of its state.

use egui_kittest::{Harness, HarnessBuilder};

use crate::WordApp;

pub(crate) type Window = Harness<'static, WordApp>;

pub(crate) fn builder<S>() -> HarnessBuilder<S> {
    Harness::builder()
}

pub(crate) fn frame(h: &mut Harness<'_, WordApp>) {
    h.step();
}

pub(crate) fn frames(h: &mut Harness<'_, WordApp>, n: usize) {
    for _ in 0..n {
        h.step();
    }
}

pub(crate) fn encode_format(img: &image::DynamicImage, f: image::ImageFormat) -> Result<Vec<u8>, image::ImageError> {
    let mut b = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut b), f)?;
    Ok(b)
}

pub(crate) trait BuildApp {
    fn build_app(self, app: WordApp) -> Window;
}

impl BuildApp for HarnessBuilder<WordApp> {
    fn build_app(self, app: WordApp) -> Window {
        self.build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        )
    }
}

/// Where the document is in the window.
pub(crate) trait Shown {
    /// The pages on screen: each one's number and place.
    fn shown_pages(&self) -> Vec<(usize, egui::Rect)>;
}

impl Shown for crate::canvas::CanvasState {
    fn shown_pages(&self) -> Vec<(usize, egui::Rect)> {
        self.page_rects.iter().copied().enumerate().filter(|(_, r)| self.canvas_rect.is_none_or(|c| c.intersects(*r))).collect()
    }
}

pub(crate) fn keytips_on(app: &WordApp) -> bool {
    app.ui.keytips != crate::keytips::Phase::Off
}
