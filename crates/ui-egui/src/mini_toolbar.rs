//! Word's floating mini toolbar: the small translucent bar over a non-collapsed text selection
//! with the most-used formatting controls. It mirrors Word's trigger (selection, not caret),
//! position (above, clamped to the viewport, flipping below when tight) and dismissal rules.

use egui::{Align, CornerRadius, Layout, Order, Rect, Sense, Vec2, pos2};
use serde_json::{Value, json};

use crate::theme::Tokens;
use crate::{WordApp, widgets};

/// Vertical gap between the bar and the selection's first line.
const VGAP: f32 = 8.0;
/// Distance from the selection's left edge at which the bar is centred.
const ANCHOR_INSET: f32 = 4.0;
/// Padding inside the bar.
const PAD_X: f32 = 4.0;
const PAD_Y: f32 = 3.0;
/// Height of one row of controls (the ribbon's 22 pt buttons plus a little air), and the gap
/// between the two rows.
const ROW_H: f32 = 24.0;
const ROW_GAP: f32 = 2.0;
/// Horizontal gap between neighbouring controls.
const SPACING: f32 = 1.0;
/// The ribbon's widget metrics: a small icon button, a split button (icon part plus its 11 pt
/// arrow, two allocations), a group divider and the size box.
const BTN_W: f32 = 24.0;
const SPLIT_W: f32 = 24.0 + SPACING + 11.0;
const SEP_W: f32 = 9.0;
const COMBO_SIZE_W: f32 = 52.0;
/// Gap between the size box and the grow/shrink buttons.
const GAP: f32 = 3.0;
/// Row 2, like Word's: B I U S | highlight, font colour | the four alignments. Fourteen
/// allocations, so thirteen gaps; the two inside the split buttons are counted in `SPLIT_W`.
const ROW2_W: f32 = 8.0 * BTN_W + 2.0 * SPLIT_W + 2.0 * SEP_W + 11.0 * SPACING;
/// Row 1: font, size, grow, shrink. The font box takes what row 2 leaves, so both rows end
/// together and the box starts at the bar's left edge.
const COMBO_FONT_W: f32 = ROW2_W - (COMBO_SIZE_W + GAP + 2.0 * BTN_W + 3.0 * SPACING);

/// The bar's size: fixed, so it never jitters as the selection changes, and wide enough for every
/// control of both rows (#535: one row of a fixed width cut off everything after Align Left).
pub const BAR_W: f32 = PAD_X * 2.0 + ROW2_W;
pub const BAR_H: f32 = PAD_Y * 2.0 + ROW_H * 2.0 + ROW_GAP;

/// Where the bar sits for a selection line and viewport; `None` for degenerate inputs (NaN
/// rects must never reach egui). Pure geometry, unit tested without a window.
pub fn anchor_rect(selection_top: f32, selection_left: f32, viewport: Rect) -> Option<Rect> {
    if !selection_top.is_finite() || !selection_left.is_finite() || !viewport.is_finite() || !viewport.is_positive() {
        return None;
    }
    // Horizontal: centre on the selection's start (a few points in), clamped inside the viewport.
    let cx = (selection_left + ANCHOR_INSET).clamp(viewport.left(), viewport.right());
    let x = (cx - BAR_W / 2.0).clamp(viewport.left(), (viewport.right() - BAR_W).max(viewport.left()));
    // Vertical: above the selection, unless there is no room, then below it.
    let above = selection_top - VGAP - BAR_H;
    let y = if above >= viewport.top() { above } else { selection_top + VGAP };
    Some(Rect::from_min_size(pos2(x, y), Vec2::new(BAR_W, BAR_H)))
}

/// Whether the selection starts in a right-to-left paragraph, whose lines start at the right.
pub(crate) fn reads_right_to_left(app: &WordApp) -> bool {
    app.session.doc.para_at(&app.session.sel.ordered().0).is_some_and(|p| app.session.doc.styles.resolve_para(&p.props).bidi)
}

/// What the bar stands by: of the selection's rects on screen, the topmost one inside `clip`, cut
/// at it. A right-to-left line has a rect for each run of it that reads one way, and starts at the
/// right of them all. `None` with nothing of the selection in view.
pub(crate) fn visible_anchor(rects: impl IntoIterator<Item = Rect>, clip: Rect, rtl: bool) -> Option<Rect> {
    let seen: Vec<Rect> = rects.into_iter().filter(|r| r.is_finite()).map(|r| r.intersect(clip)).filter(|r| r.is_positive()).collect();
    let top = seen.iter().copied().reduce(|a, b| if b.min.y < a.min.y { b } else { a })?;
    if !rtl {
        return Some(top);
    }
    Some(seen.into_iter().filter(|r| top.y_range().contains(r.center().y)).fold(top, Rect::union))
}

/// Where the bar and the controls in it were drawn last frame (`[bar, controls]`), kept in the
/// context's memory under this id so tests can check that no control spills out of the bar.
pub fn shown_id() -> egui::Id {
    egui::Id::unique("wc_mini_toolbar").with("shown")
}

/// Whether the bar may be shown for the current app state.
pub fn visible(app: &WordApp) -> bool {
    // Reading Mode permits text selection and copying, but never formatting controls.
    if app.session.view.read_mode {
        return false;
    }
    // Never over a modal dialog or the Backstage.
    if app.dialog.is_some() || app.colors.is_some() || app.ui.backstage {
        return false;
    }
    // Never while the right-click context menu is open: it owns the pointer and would double up.
    if app.canvas.context_menu_open {
        return false;
    }
    // Never while a drag-select is in progress (Word shows it on mouse-up).
    if app.canvas.drag_selecting() {
        return false;
    }
    // Never while keytips are showing: the ribbon owns the letters, and the bar's buttons reuse
    // the ribbon's widgets, so they would record duplicate badges.
    if app.ui.keytips != crate::keytips::Phase::Off {
        return false;
    }
    // Never for whole cells: above them it would cover the table's column selection areas, insert
    // buttons and move handle.
    if app.session.selected_table_cells().is_some() {
        return false;
    }
    // Never over a match that Find went to, or what the accessibility checker points at.
    if app.canvas.mini_dismissed.as_ref() == Some(&app.session.sel) {
        return false;
    }
    // Never for a collapsed caret.
    !app.session.sel.is_collapsed()
}

/// Keeps the bar away from the current selection: Find and the accessibility checker select text to show it, not to
/// format it. The next selection gets the bar as usual.
pub(crate) fn put_away(app: &mut WordApp) {
    app.canvas.mini_dismissed = Some(app.session.sel.clone());
}

/// [`put_away`] for a search, which leaves the selection at `before` when it finds nothing to go to.
pub(crate) fn put_away_if_moved(app: &mut WordApp, before: &doc4me_engine::Selection) {
    if app.session.sel != *before {
        put_away(app);
    }
}

/// The bar beside the text's shortcut menu.
pub(crate) struct MenuBar {
    rect: Rect,
    /// The selection it is for.
    sel: doc4me_engine::Selection,
    /// A click on it closed the menu: it stays.
    kept: bool,
}

/// Whether the text's shortcut menu has the bar beside it, as in Word: also at a caret, for the
/// text typed next. Objects and equations have their own menus.
fn beside_menu_allowed(app: &WordApp) -> bool {
    app.ui.mini_toolbar
        && !app.session.view.read_mode
        && app.session.math.is_none()
        && crate::objects::selected(app).is_none()
        && app.dialog.is_none()
        && app.colors.is_none()
        && !app.ui.backstage
}

/// Where the bar goes beside the shortcut menu `menu`: above it, else below, else at its right or
/// left; `None` when nowhere has room for it.
fn beside_rect(menu: Rect, window: Rect) -> Option<Rect> {
    if !menu.is_finite() || !window.is_finite() || window.width() < BAR_W {
        return None;
    }
    let x = menu.left().clamp(window.left(), window.right() - BAR_W);
    let y = menu.top().clamp(window.top(), (window.bottom() - BAR_H).max(window.top()));
    [pos2(x, menu.top() - VGAP - BAR_H), pos2(x, menu.bottom() + VGAP), pos2(menu.right() + VGAP, y), pos2(menu.left() - VGAP - BAR_W, y)]
        .into_iter()
        .map(|at| Rect::from_min_size(at, Vec2::new(BAR_W, BAR_H)))
        .find(|bar| window.contains_rect(*bar))
}

/// The text's shortcut menu is open at `menu`: the bar goes with it.
pub(crate) fn beside_menu(app: &mut WordApp, ctx: &egui::Context, menu: Rect) {
    let bar = beside_rect(menu, ctx.content_rect()).filter(|_| beside_menu_allowed(app));
    app.canvas.menu_bar = bar.map(|rect| MenuBar { rect, sel: app.session.sel.clone(), kept: false });
}

/// The bar the shortcut menu left behind: a click on it closes the menu and leaves the bar where it
/// is, as in Word, until the user goes on with something else.
fn left_by_menu(app: &mut WordApp, ctx: &egui::Context) -> Option<Rect> {
    let mut bar = app.canvas.menu_bar.take().filter(|bar| bar.sel == app.session.sel && beside_menu_allowed(app))?;
    let list_open = egui::Popup::is_any_open(ctx);
    let (on_bar, outside, typed) = ctx.input(|i| {
        let clicked = i.pointer.any_pressed() || i.pointer.any_released();
        let inside = i.pointer.interact_pos().is_some_and(|p| bar.rect.contains(p));
        let typed = i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Key { pressed: true, .. }));
        (clicked && inside, clicked && !inside, typed)
    });
    bar.kept |= on_bar;
    if !bar.kept || (outside && !list_open) || (typed && app.canvas.focused) {
        return None;
    }
    let rect = bar.rect;
    app.canvas.menu_bar = Some(bar);
    Some(rect)
}

/// Show the bar: `selection` is the screen rect of the selection's first line, `viewport` the
/// canvas area it must stay inside. The one that goes with the shortcut menu shows beside that.
pub fn show(app: &mut WordApp, ctx: &egui::Context, selection: Option<Rect>, viewport: Rect) {
    // A new selection brings the bar back, even one over the same text.
    if app.canvas.mini_dismissed.as_ref().is_some_and(|d| *d != app.session.sel) {
        app.canvas.mini_dismissed = None;
    }
    let beside = if app.canvas.context_menu_open { app.canvas.menu_bar.as_ref().map(|bar| bar.rect) } else { left_by_menu(app, ctx) };
    let bar = beside.or_else(|| {
        let line = selection.filter(|_| visible(app))?;
        // Word starts at the reading side: the right for a right-to-left paragraph.
        let start = if reads_right_to_left(app) { line.max.x - 2.0 * ANCHOR_INSET } else { line.min.x };
        anchor_rect(line.min.y, start, viewport)
    });
    let Some(bar) = bar else { return };
    let t = Tokens::get(ctx);
    // The bar sits above the document but below every popup, and is not movable: it is an overlay
    // pinned to the selection, so moving it would lose the association.
    // Draw the bar pinned above the selection. egui stops a click at the topmost widget, so a
    // click on the bar never reaches the document underneath.
    let _area = egui::Area::new(egui::Id::unique("wc_mini_toolbar")).order(Order::Middle).interactable(true).fixed_pos(bar.min);
    _area.show(ctx, |ui| {
        ui.set_clip_rect(bar);
        let painter = ui.painter();
        painter.rect_filled(bar.translate(Vec2::new(0.0, 2.0)), CornerRadius::same(6), t.page_shadow);
        painter.rect_filled(bar, CornerRadius::same(6), t.menu);
        painter.rect_stroke(bar, CornerRadius::same(6), egui::Stroke::new(1.0, t.border_strong), egui::StrokeKind::Inside);
        let inner = bar.shrink2(Vec2::new(PAD_X, PAD_Y));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(Layout::top_down(Align::Min)));
        child.spacing_mut().item_spacing = Vec2::new(SPACING, ROW_GAP);
        content(app, &mut child, &t);
        let used = child.min_rect();
        ctx.data_mut(|d| d.insert_temp(shown_id(), [bar, used]));
    });
    // The page was drawn before the bar: another frame shows this control's preview, or ends it.
    if app.canvas.command_preview.as_ref() != app.canvas.command_previewed() {
        ctx.request_repaint();
    }
}

/// Asks the page to show what `command` would do while the pointer is on the control `key`. Not
/// once it is clicked, until the pointer has left it: the page shows what the click did, and a
/// second preview of Bold would show it undone. Nor while the command is unavailable.
pub(crate) fn preview(app: &mut WordApp, key: &'static str, resp: Option<&egui::Response>, command: Option<(&str, Value)>) {
    // The bar beside the shortcut menu shows nothing on the page: the menu is about the text as it is.
    if app.canvas.context_menu_open {
        return;
    }
    if resp.is_some_and(egui::Response::clicked) {
        app.canvas.preview_spent = Some(key);
    }
    let Some((id, params)) = command else {
        if app.canvas.preview_spent == Some(key) {
            app.canvas.preview_spent = None;
        }
        return;
    };
    if app.canvas.preview_spent != Some(key) && widgets::enabled(app, id) {
        app.canvas.command_preview = Some((id.to_string(), params));
    }
}

/// The controls in two rows like Word's mini toolbar, reusing the ribbon's widgets so the bar
/// matches the ribbon exactly.
fn content(app: &mut WordApp, ui: &mut egui::Ui, t: &Tokens) {
    let st: Value = app.session.run("format.state", &json!({})).unwrap_or_default();
    let flag = |k: &str| st.get(k).and_then(Value::as_bool).unwrap_or(false);
    // As seen on the page, which is what the buttons set: a right-to-left paragraph starts at the right.
    let props = app.session.doc.para_at(&app.session.sel.focus).map(|p| app.session.doc.styles.resolve_para(&p.props));
    let align = props.map(|p| p.align.visual(p.bidi)).unwrap_or_default();
    // A button running `id`, previewed while it is pointed at.
    let button = |ui: &mut egui::Ui, app: &mut WordApp, icon: &str, tip: &str, id: &'static str, on: bool| {
        let resp = widgets::small(ui, app, icon, None, tip, id, json!({}), on);
        let over = resp.hovered();
        preview(app, id, Some(&resp), over.then(|| (id, json!({}))));
    };
    let row = |ui: &mut egui::Ui, app: &mut WordApp, add: &dyn Fn(&mut egui::Ui, &mut WordApp)| {
        ui.allocate_ui_with_layout(Vec2::new(ui.available_width(), ROW_H), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_height(ROW_H);
            add(ui, app);
        });
    };

    row(ui, app, &|ui, app| {
        let stored_font = st.get("font").and_then(Value::as_str).unwrap_or("").to_string();
        let warning = app.font_box_warning(&stored_font);
        let font = app.previews.font_shown(&stored_font);
        let fams = app.previews.families();
        let prev = app.previews.font_preview_fn();
        widgets::take_hover(ui.ctx());
        if let Some(f) = widgets::font_combo_warned(ui, "mini_font", COMBO_FONT_W, &font, &fams, Some(&*prev), warning.as_deref()) {
            let _ = if f == crate::widgets::ADD_FONT {
                app.run("font.add", json!({}))
            } else if f == crate::widgets::LOAD_SYSTEM_FONTS {
                app.run("font.loadSystem", json!({}))
            } else {
                let f = app.previews.font_stored(&f);
                app.run("format.font", json!({"name": f}))
            };
        } else if let Some(f) = widgets::take_hover(ui.ctx()) {
            let f = app.previews.font_stored(&f);
            preview(app, "mini_font", None, Some(("format.font", json!({"name": f}))));
        }
        let size =
            st.get("size").and_then(Value::as_f64).map(|s| if s.fract() == 0.0 { format!("{s:.0}") } else { s.to_string() }).unwrap_or_default();
        let sizes: Vec<String> =
            doc4me_engine::cmd::format::SIZES.iter().map(|s| if s.fract() == 0.0 { format!("{s:.0}") } else { s.to_string() }).collect();
        widgets::take_hover(ui.ctx());
        let picked = widgets::combo(ui, "mini_size", COMBO_SIZE_W, &size, &sizes, None);
        let over = widgets::take_hover(ui.ctx());
        if let Some(v) = picked {
            if let Some(x) = crate::numfield::parse_plain(&v) {
                let _ = app.run("format.size", json!({"size": x}));
            }
        } else if let Some(x) = over.and_then(|v| v.parse::<f64>().ok()) {
            preview(app, "mini_size", None, Some(("format.size", json!({"size": x}))));
        }
        ui.add_space(GAP);
        button(ui, app, "grow", "Increase Font Size", "format.growFont", false);
        button(ui, app, "shrink", "Decrease Font Size", "format.shrinkFont", false);
    });

    row(ui, app, &|ui, app| {
        button(ui, app, "bold", "Bold", "format.bold", flag("bold"));
        button(ui, app, "italic", "Italic", "format.italic", flag("italic"));
        button(ui, app, "underline", "Underline", "format.underline", flag("underline"));
        button(ui, app, "strike", "Strikethrough", "format.strikethrough", flag("strike"));
        sep(ui, t);

        let hl = app.canvas.last_highlight.clone();
        widgets::take_hover(ui.ctx());
        let main =
            widgets::split(ui, app, "highlight", "Text Highlight Color", "format.highlight", json!({"color": hl.clone()}), false, None, |ui, app| {
                highlight_menu(ui, app);
            });
        let color = widgets::take_hover(ui.ctx()).or_else(|| main.hovered().then_some(hl));
        preview(app, "format.highlight", Some(&main), color.map(|c| ("format.highlight", json!({"color": c}))));
        let fc = app.canvas.last_font_color.clone();
        let sw = doc4me_doc::Rgb::parse(&fc).map(crate::theme::c32);
        let main = widgets::split(ui, app, "fontcolor", "Font Color", "format.color", json!({"color": fc.clone()}), false, sw, |ui, app| {
            font_color_menu(ui, app);
        });
        let color = widgets::take_hover(ui.ctx()).or_else(|| main.hovered().then_some(fc));
        preview(app, "format.color", Some(&main), color.map(|c| ("format.color", json!({"color": c}))));
        sep(ui, t);

        use doc4me_doc::Align as A;
        button(ui, app, "alignLeft", "Align Left", "para.alignLeft", align == A::Left);
        button(ui, app, "alignCenter", "Center", "para.alignCenter", align == A::Center);
        button(ui, app, "alignRight", "Align Right", "para.alignRight", align == A::Right);
        button(ui, app, "justify", "Justify", "para.justify", align == A::Justify);
    });
}

/// A hairline divider between the bar's groups.
fn sep(ui: &mut egui::Ui, t: &Tokens) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(SEP_W, 20.0), Sense::hover());
    let p = ui.painter();
    p.vline(r.center().x, r.y_range().shrink(4.0), egui::Stroke::new(1.0, t.border));
}

/// Highlight colour grid, matching the ribbon's.
fn highlight_menu(ui: &mut egui::Ui, app: &mut WordApp) {
    egui::Grid::new("mini_hl").spacing(Vec2::new(3.0, 3.0)).show(ui, |ui| {
        for (i, h) in doc4me_doc::props::Highlight::ALL.iter().enumerate().skip(1) {
            let Some(c) = h.rgb() else { continue };
            let (r, resp) = ui.allocate_exact_size(Vec2::new(18.0, 18.0), Sense::click());
            ui.painter().rect_filled(r, 2.0, egui::Color32::from_rgb(c.0, c.1, c.2));
            widgets::note_hover(ui, &resp, h.ooxml());
            widgets::name_button(&resp, tl!(h.name()));
            if resp.on_hover_text(tl!(h.name())).clicked() {
                app.canvas.last_highlight = h.ooxml().to_string();
                widgets::run_from_ribbon(app, "format.highlight", json!({"color": h.ooxml()}));
                ui.close();
            }
            if i % 5 == 0 {
                ui.end_row();
            }
        }
    });
    crate::ribbon::no_highlight_item(ui, app);
}

/// Font colour: Automatic, the colour grid, Recent Colors and More Colors… (#606).
fn font_color_menu(ui: &mut egui::Ui, app: &mut WordApp) {
    egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
        crate::ribbon::automatic_color_item(ui, app);
        let theme = app.session.doc.settings.theme_colors.clone();
        let target = crate::colors::Target::cmd("format.color").remember(crate::colors::Remember::FontColor);
        crate::colors::menu(ui, app, &theme, target);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vp() -> Rect {
        Rect::from_min_size(pos2(100.0, 50.0), Vec2::new(1200.0, 700.0))
    }

    #[test]
    fn reading_mode_hides_formatting_even_with_an_existing_selection() {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        app.run("text.insert", json!({"text": "Selectable text"})).unwrap();
        app.run("select.all", json!({})).unwrap();
        assert!(!app.session.sel.is_collapsed());
        assert!(visible(&app), "selection shows the formatting bar in editing mode");

        app.run("view.readMode", json!({})).unwrap();
        assert!(!app.session.sel.is_collapsed(), "entering Reading Mode must preserve the selection");
        assert!(!visible(&app), "formatting bar must not be accessible in Reading Mode");

        app.run("view.printLayout", json!({})).unwrap();
        assert!(visible(&app), "returning to editing restores the formatting bar");
    }

    #[test]
    fn sits_above_the_selection_when_there_is_room() {
        let left = vp().center().x;
        let r = anchor_rect(400.0, left, vp()).unwrap_or(Rect::EVERYTHING);
        assert_eq!(r.size(), Vec2::new(BAR_W, BAR_H));
        assert!((r.max.y - (400.0 - VGAP)).abs() < 1e-3, "bar bottom should clear the selection by VGAP");
        assert!(r.max.y < 400.0, "the bar must be above the selection");
        assert!((r.center().x - (left + ANCHOR_INSET)).abs() < 1e-3, "bar should be centred on the selection's left edge");
    }

    #[test]
    fn centred_unless_the_viewport_forces_a_shift() {
        let left = vp().min.x + 20.0;
        let r = anchor_rect(400.0, left, vp()).unwrap_or(Rect::EVERYTHING);
        assert!((r.min.x - vp().min.x).abs() < 1e-3, "the bar must be pushed onto the viewport's left edge");
        let right = vp().max.x - 20.0;
        let r = anchor_rect(400.0, right, vp()).unwrap_or(Rect::EVERYTHING);
        assert!((r.max.x - vp().max.x).abs() < 1e-3, "the bar must be pushed onto the viewport's right edge");
    }

    #[test]
    fn flips_below_when_there_is_no_room_above() {
        let r = anchor_rect(60.0, 300.0, vp()).unwrap_or(Rect::EVERYTHING);
        assert!((r.min.y - (60.0 + VGAP)).abs() < 1e-3, "bar top should clear the selection by VGAP below");
        assert!(r.min.y > 60.0, "the bar must be below the selection");
    }

    #[test]
    fn never_leaves_the_viewport() {
        for left in [0.0, 130.0, 400.0, 2000.0, -500.0] {
            let r = anchor_rect(400.0, left, vp()).unwrap_or(Rect::EVERYTHING);
            assert!(r.min.x >= vp().min.x - 1e-3, "left {left}: bar left {} out of viewport", r.min.x);
            assert!(r.max.x <= vp().max.x + 1e-3, "left {left}: bar right {} out of viewport", r.max.x);
        }
    }

    #[test]
    fn degenerate_inputs_are_rejected_not_crashed() {
        assert!(anchor_rect(f32::NAN, 10.0, vp()).is_none());
        assert!(anchor_rect(10.0, f32::NAN, vp()).is_none());
        assert!(anchor_rect(f32::INFINITY, 10.0, vp()).is_none());
        assert!(anchor_rect(10.0, f32::NEG_INFINITY, vp()).is_none());
        assert!(anchor_rect(10.0, 10.0, Rect::EVERYTHING).is_none());
        assert!(anchor_rect(10.0, 10.0, Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(0.0, 100.0))).is_none());
    }

    #[test]
    fn a_viewport_narrower_than_the_bar_still_yields_a_rect() {
        let r = anchor_rect(10.0, 5.0, Rect::from_min_size(pos2(0.0, 0.0), Vec2::new(20.0, 20.0)));
        let r = r.unwrap_or(Rect::EVERYTHING);
        assert!(r.width() > 0.0 && r.height() > 0.0, "a tiny viewport must still place a positive-size bar");
        assert!(r.min.x.is_finite() && r.min.y.is_finite());
    }

    /// #535: the bar was one fixed-width row that cut off everything after Align Left. Draw it
    /// over a real selection: every control fits inside the bar, and the bar is no wider than its
    /// controls (both rows end together).
    #[test]
    fn every_control_fits_inside_the_bar() {
        use doc4me_engine::Session;
        let mut a = WordApp::new(Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": "The quick brown fox jumps over the lazy dog"})).unwrap();
        a.run("select.text", json!({"text": "brown fox"})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(Vec2::new(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        for _ in 0..6 {
            h.step();
        }
        let [bar, used] = h.ctx.data(|d| d.get_temp::<[Rect; 2]>(shown_id())).expect("the bar is shown over a selection");
        let inner = bar.shrink2(Vec2::new(PAD_X, PAD_Y));
        assert!(
            inner.expand(0.1).contains_rect(used),
            "controls {:?} spill out of the bar {:?}",
            [used.min.x, used.min.y, used.max.x, used.max.y],
            [inner.min.x, inner.min.y, inner.max.x, inner.max.y]
        );
        assert!((used.width() - inner.width()).abs() < 0.5, "the bar ({}) should be as wide as its controls ({})", inner.width(), used.width());
        assert!(used.min.x - inner.min.x < 0.5, "the font box starts at the bar's left edge");
    }

    type H = egui_kittest::Harness<'static, WordApp>;

    fn bar_over(text: &str, selected: &str) -> H {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), Default::default());
        a.run("text.insert", json!({"text": text})).unwrap();
        a.run("select.text", json!({"text": selected})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(Vec2::new(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        );
        frames(&mut h);
        h
    }

    fn frames(h: &mut H) {
        for _ in 0..6 {
            h.step();
        }
    }

    fn point(h: &mut H, at: egui::Pos2) {
        h.event(egui::Event::PointerMoved(at));
        frames(h);
    }

    fn click(h: &mut H, at: egui::Pos2) {
        point(h, at);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() });
            h.step();
        }
        frames(h);
    }

    /// Where the bar's control `k` of row `row` is (0-based, counting `x` points from its left).
    fn at(h: &H, row: usize, x: f32) -> egui::Pos2 {
        let [bar, _] = h.ctx.data(|d| d.get_temp::<[Rect; 2]>(shown_id())).expect("the bar is shown");
        pos2(bar.min.x + PAD_X + x, bar.min.y + PAD_Y + ROW_H / 2.0 + row as f32 * (ROW_H + ROW_GAP))
    }

    const AWAY: egui::Pos2 = pos2(5.0, 895.0);
    const BUTTON: f32 = BTN_W + SPACING;
    /// The left ends of the highlight and font colour buttons, and of the alignments.
    const HIGHLIGHT: f32 = 4.0 * BUTTON + SEP_W + SPACING;
    const FONT_COLOR: f32 = HIGHLIGHT + SPLIT_W + SPACING;
    const ALIGN: f32 = FONT_COLOR + SPLIT_W + SPACING + SEP_W + SPACING;

    fn shown(h: &H) -> Option<(String, Value)> {
        let c = &h.state().canvas;
        c.previewed().and_then(|_| c.command_previewed().cloned())
    }

    #[test]
    fn pointing_at_a_control_previews_its_command_and_changes_nothing() {
        let size = COMBO_FONT_W + SPACING + COMBO_SIZE_W + SPACING + GAP;
        for (row, x, id) in [
            (0, size + 12.0, "format.growFont"),
            (0, size + BUTTON + 12.0, "format.shrinkFont"),
            (1, 12.0, "format.bold"),
            (1, BUTTON + 12.0, "format.italic"),
            (1, 2.0 * BUTTON + 12.0, "format.underline"),
            (1, 3.0 * BUTTON + 12.0, "format.strikethrough"),
            (1, HIGHLIGHT + 12.0, "format.highlight"),
            (1, FONT_COLOR + 12.0, "format.color"),
            (1, ALIGN + BUTTON + 12.0, "para.alignCenter"),
            (1, ALIGN + 2.0 * BUTTON + 12.0, "para.alignRight"),
            (1, ALIGN + 3.0 * BUTTON + 12.0, "para.justify"),
        ] {
            let mut h = bar_over("The quick brown fox jumps over the lazy dog", "brown fox");
            let (doc, sel, rev) = (h.state().session.doc.clone(), h.state().session.sel.clone(), h.state().session.rev());
            let (undo, anchor) = (h.state().session.can_undo(), h.state().canvas.mini_anchor);
            let p = at(&h, row, x);
            point(&mut h, p);
            assert_eq!(shown(&h).map(|c| c.0).as_deref(), Some(id));
            assert!(h.state().canvas.previewed().is_some_and(|p| p.doc != doc), "{id}: the page shows the change");
            assert_eq!(h.state().canvas.mini_anchor, anchor, "{id}: the bar stays where it was");
            point(&mut h, AWAY);
            assert_eq!(shown(&h), None, "{id}: moving off ends the preview");
            let s = &h.state().session;
            assert!(s.doc == doc && s.sel == sel && s.rev() == rev && s.can_undo() == undo, "{id}: the document changed");
        }
    }

    #[test]
    fn a_clicked_control_previews_again_only_after_the_pointer_leaves_it() {
        let mut h = bar_over("The quick brown fox", "brown");
        let bold = at(&h, 1, 12.0);
        let on = |h: &mut H| h.state_mut().session.run("format.state", &json!({})).unwrap()["bold"] == json!(true);
        click(&mut h, bold);
        assert!(on(&mut h), "the click made it bold");
        assert_eq!(shown(&h), None, "the page shows what the click did");
        point(&mut h, AWAY);
        point(&mut h, bold);
        assert_eq!(shown(&h).map(|c| c.0).as_deref(), Some("format.bold"), "and pointed at again, Bold turned off");
        assert!(on(&mut h));
    }

    #[test]
    fn rows_and_swatches_of_the_bars_lists_are_previewed() {
        let mut h = bar_over("The quick brown fox", "brown");
        let arrow = at(&h, 0, COMBO_FONT_W + SPACING + COMBO_SIZE_W - 8.0);
        click(&mut h, arrow);
        point(&mut h, arrow + Vec2::new(-20.0, 60.0));
        let (id, params) = shown(&h).expect("a size is previewed");
        assert_eq!(id, "format.size");
        assert!(params["size"].as_f64().is_some_and(|s| s > 0.0), "{params}");
        h.key_press(egui::Key::Escape);
        frames(&mut h);
        assert_eq!(shown(&h), None, "closing the list ends it");

        let mut h = bar_over("The quick brown fox", "brown");
        let arrow = at(&h, 0, COMBO_FONT_W - 8.0);
        click(&mut h, arrow);
        point(&mut h, arrow + Vec2::new(-60.0, 80.0));
        let (id, params) = shown(&h).expect("a font is previewed");
        assert_eq!(id, "format.font");
        assert!(params["name"].as_str().is_some_and(|n| !n.is_empty()), "{params}");

        for (x, id, dy) in [(HIGHLIGHT, "format.highlight", 25.0), (FONT_COLOR, "format.color", 70.0)] {
            let mut h = bar_over("The quick brown fox", "brown");
            let arrow = at(&h, 1, x + BTN_W + SPACING + 5.0);
            click(&mut h, arrow);
            let mut seen = Vec::new();
            for dx in 0..6 {
                point(&mut h, arrow + Vec2::new(4.0 + 9.0 * dx as f32, dy));
                seen.extend(shown(&h).filter(|c| c.0 == id).and_then(|c| c.1["color"].as_str().map(str::to_string)));
            }
            seen.dedup();
            assert!(seen.len() > 1, "{id}: each swatch pointed at is previewed: {seen:?}");
        }
    }

    /// The first place along `y` where pointing previews `id`, and the preview's params.
    fn ribbon_preview(h: &mut H, y: f32, id: &str) -> Option<(egui::Pos2, Value)> {
        (8..180).map(|i| pos2(i as f32 * 8.0, y)).find_map(|p| {
            h.event(egui::Event::PointerMoved(p));
            h.step();
            h.step();
            shown(h).filter(|c| c.0 == id).map(|c| (p, c.1))
        })
    }

    #[test]
    fn the_ribbons_styles_are_previewed_on_the_page() {
        let mut h = bar_over("The quick brown fox", "brown");
        let (doc, rev) = (h.state().session.doc.clone(), h.state().session.rev());
        let (mut tile, mut style) = (AWAY, Value::Null);
        // Any tile but the paragraph's own style.
        let mut y = 80.0;
        while y < 160.0 && tile == AWAY {
            if let Some((p, params)) = ribbon_preview(&mut h, y, "para.style") {
                (tile, style) = (p, params);
            }
            y += 20.0;
        }
        assert!(tile != AWAY, "a style is previewed");
        tile.x += 76.0;
        point(&mut h, tile);
        let next = shown(&h).expect("the next tile too").1;
        assert_ne!(next, style);
        assert!(h.state().canvas.previewed().is_some_and(|p| p.doc != doc));
        assert!(h.state().session.doc == doc && h.state().session.rev() == rev, "the document is untouched");
        point(&mut h, AWAY);
        assert_eq!(shown(&h), None);
        click(&mut h, tile);
        assert_eq!(shown(&h), None, "clicked: the page shows the document");
        let para = h.state().session.doc.body[0].as_para().unwrap().props.style.clone();
        assert_eq!(para.as_deref(), next["style"].as_str());
    }

    #[test]
    fn the_ribbons_font_and_size_lists_are_previewed_on_selected_text() {
        let mut h = bar_over("The quick brown fox", "brown");
        for (combo, id, dy) in [("font", "format.font", 80.0), ("size", "format.size", 60.0)] {
            // The box's arrow is at the right end of its field.
            let field = h.ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique(("combo_rect", combo)))).expect("the box is drawn");
            let arrow = pos2(field.max.x + 8.0, field.center().y);
            click(&mut h, arrow);
            point(&mut h, arrow + Vec2::new(-24.0, dy));
            let (got, params) = shown(&h).unwrap_or_else(|| panic!("{id} is previewed"));
            assert_eq!(got, id);
            assert!(params["name"].is_string() || params["size"].is_f64(), "{params}");
            h.key_press(egui::Key::Escape);
            frames(&mut h);
            point(&mut h, AWAY);
            assert_eq!(shown(&h), None, "{id}: closing the list ends it");
        }
        // With nothing selected they are for what is typed next: the page stays as it is.
        h.state_mut().run("caret.docStart", json!({})).unwrap();
        let field = h.ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique(("combo_rect", "size")))).unwrap();
        let arrow = pos2(field.max.x + 8.0, field.center().y);
        click(&mut h, arrow);
        point(&mut h, arrow + Vec2::new(-24.0, 60.0));
        assert_eq!(shown(&h), None);
    }

    /// Larger text that would need another page isn't previewed: the pages would move under the
    /// pointer. The click still does it.
    #[test]
    fn a_preview_never_adds_a_page() {
        let mut h = bar_over("a", "a");
        let a = h.state_mut();
        a.run("layout.margins", json!({"top": 36, "bottom": 36, "left": 36, "right": 36})).unwrap();
        a.run("layout.size", json!({"width": 360, "height": 360})).unwrap();
        a.run("select.all", json!({})).unwrap();
        a.run("text.insert", json!({"text": "one\ntwo\nthree\nfour\nfive\nsix"})).unwrap();
        a.run("select.all", json!({})).unwrap();
        // The largest size that still fits one page.
        let mut fits = None;
        for size in [20, 22, 24, 26, 28, 36, 48, 72] {
            a.run("format.size", json!({"size": size})).unwrap();
            if a.session.layout().pages.len() > 1 {
                break;
            }
            fits = Some(size);
        }
        a.run("format.size", json!({"size": fits.expect("20 pt fits")})).unwrap();
        frames(&mut h);
        assert_eq!(h.state_mut().session.layout().pages.len(), 1);
        let grow = at(&h, 0, COMBO_FONT_W + SPACING + COMBO_SIZE_W + SPACING + GAP + 12.0);
        point(&mut h, grow);
        assert_eq!(h.state().canvas.command_previewed().map(|c| c.0.as_str()), Some("format.growFont"), "it was asked for");
        assert_eq!(shown(&h), None, "but not shown");
        click(&mut h, grow);
        assert_eq!(h.state_mut().session.layout().pages.len(), 2);
    }
}

#[cfg(test)]
#[path = "window_tests/mini_toolbar.rs"]
mod window_mini_toolbar;
