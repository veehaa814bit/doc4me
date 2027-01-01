//! Position and size labels for floating objects while dragging.

use doc4me_geom::Unit;
use egui::{Color32, Painter, Pos2, Rect, vec2};

pub fn readout_text(unit: Unit, resizing: bool, r: doc4me_geom::Rect) -> String {
    let n = |pt: f32| crate::options::length_in(unit, pt);
    if resizing {
        format!("{} {}   {} {}", tl!("W:"), n(r.w), tl!("H:"), n(r.h))
    } else {
        format!("{} {}   {} {}", tl!("Left:"), n(r.x), tl!("Top:"), n(r.y))
    }
}

pub fn paint_readout(painter: &Painter, text: String, frame: Rect, page: Rect) {
    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE);
    let (pad, gap) = (5.0, 6.0);
    let size = galley.size() + vec2(pad * 2.0, pad);
    let mut min = Pos2::new(frame.min.x, frame.max.y + gap);
    if min.y + size.y > page.max.y {
        min.y = (frame.min.y - gap - size.y).max(page.min.y);
    }
    min.x = min.x.min(page.max.x - size.x).max(page.min.x);
    let rect = Rect::from_min_size(min, size);
    painter.rect_filled(rect, egui::CornerRadius::same(4), Color32::from_rgba_unmultiplied(28, 28, 32, 232));
    painter.galley(rect.min + vec2(pad, pad / 2.0), galley, Color32::WHITE);
}

pub fn menu_lines(app: &mut crate::WordApp) -> Option<[String; 2]> {
    doc4me_engine::cmd::objects::selected(&app.session)?;
    let layout = app.session.layout();
    // The canvas member picked on its own has a frame of its own.
    let (object, _) = crate::objects::active(app, &layout)?;
    let page = layout.pages.get(object.page)?;
    let unit = crate::options::unit();
    let page_width = (page.w - page.markup).max(0.0);
    Some([
        readout_text(unit, false, object.rect),
        format!(
            "{} {}   {} {}",
            tl!("Right:"),
            crate::options::length_in(unit, page_width - object.rect.x - object.rect.w),
            tl!("Bottom:"),
            crate::options::length_in(unit, page.h - object.rect.y - object.rect.h)
        ),
    ])
}

/// How long (seconds) the guides and distances stay after an arrow key moved an object.
const NUDGE_SHOWN: f64 = 1.5;

fn nudge_id() -> egui::Id {
    egui::Id::unique("drag_readout_nudge")
}

/// An arrow key just moved the selected object: its distances show for a moment, as in a drag.
pub fn mark_nudge(ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    ctx.data_mut(|d| d.insert_temp(nudge_id(), now));
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(NUDGE_SHOWN + 0.05));
}

/// Whether [`mark_nudge`] was called within the last moment.
pub fn nudged_recently(ctx: &egui::Context) -> bool {
    let now = ctx.input(|i| i.time);
    ctx.data(|d| d.get_temp::<f64>(nudge_id())).is_some_and(|t| now - t < NUDGE_SHOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An arrow-key nudge shows the distances for a moment, then they go.
    #[test]
    fn a_nudge_shows_the_distances_for_a_moment() {
        let ctx = egui::Context::default();
        assert!(!nudged_recently(&ctx));
        let frame = |time: f64, f: &dyn Fn(&egui::Context)| {
            let mut out = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| f(ui.ctx()));
            out.textures_delta.clear();
        };
        frame(10.0, &mark_nudge);
        frame(10.5, &|ctx| assert!(nudged_recently(ctx)));
        frame(12.0, &|ctx| assert!(!nudged_recently(ctx)));
    }

    #[test]
    fn positions_and_sizes_use_the_selected_unit() {
        let cm = 72.0 / 2.54;
        let rect = doc4me_geom::Rect::new(1.5 * cm, 3.0 * cm, 10.0 * cm, 2.0 * cm);
        let position = readout_text(Unit::Centimeters, false, rect);
        let size = readout_text(Unit::Millimeters, true, rect);
        assert!(position.contains("1.5 cm") && position.contains("3 cm"), "{position}");
        assert!(size.contains("100 mm") && size.contains("20 mm"), "{size}");
    }
}
