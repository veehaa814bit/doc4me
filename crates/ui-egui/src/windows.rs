//! View › Window: more views of the open document, as in Word.
//!
//! Split divides the document area into two panes, each scrolled on its own (one selection, as
//! in Word's split window). New Window opens another window on the same document: a whole one,
//! with its own ribbon, dialogs, caret, zoom and view, where the system opens several; inside a
//! page or another window it is a second view with its own scroll position, which shares the
//! selection. The document and its undo history are always shared. Arrange All tiles the windows, View Side by Side puts two next to each other (with Synchronous Scrolling, which
//! scrolls them together), and Switch Windows brings one to the front.
//!
//! Each view keeps its own [`CanvasState`]; drawing one swaps it into `WordApp::canvas` for the
//! time it takes, so the canvas code works on whichever view it is drawing.

use egui::{Rect, Sense, Ui, UiBuilder, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use serde_json::{Value, json};

use crate::WordApp;
use crate::canvas::CanvasState;
use crate::doc_windows::WindowState;

/// Another window on the document (View › New Window).
pub struct DocWindow {
    /// 2, 3…: the number after the colon in its title; the first window is 1.
    pub number: u32,
    pub(crate) canvas: CanvasState,
    /// Its caret and how it shows the document, once it was drawn as a whole window.
    view: Option<doc4me_engine::WindowView>,
    /// Its ribbon tab, dialogs and so on, while another window is drawn.
    state: Option<Box<WindowState>>,
    /// The lower pane of its own Split, and the upper pane's share.
    split: (Option<Box<CanvasState>>, f32),
    /// The window it was opened from, by number, and where it opened, once it was drawn.
    from: u32,
    place: Option<Placement>,
    /// Its close button was pressed: dropped once the frame is drawn.
    closing: bool,
}

/// The document's views besides the main window's canvas.
pub struct Windows {
    /// The lower pane of View › Split (`None`: not split).
    pub(crate) split: Option<Box<CanvasState>>,
    /// The upper pane's share of the split document area.
    pub split_ratio: f32,
    /// More windows (View › New Window), in the order they opened.
    pub others: Vec<DocWindow>,
    /// View Side by Side is on.
    pub side_by_side: bool,
    /// The window side by side with the first one (`None`: the next one opened).
    compare_with: Option<u32>,
    /// Synchronous Scrolling is on (it only acts while side by side).
    pub sync_scroll: bool,
    /// The window last used: what belongs to the app (the file browser, Read Aloud…) shows there.
    front: u32,
    /// Scroll offset of each window (by number) last frame, for Synchronous Scrolling.
    last_offsets: Vec<(u32, egui::Vec2)>,
    /// Windows just scrolled along with another: their next move is that, not the user's.
    following: Vec<u32>,
    /// Bring this window to the front next frame.
    focus: Option<u32>,
    /// Arrange the windows next frame.
    arrange: Option<Arrange>,
}

impl Default for Windows {
    fn default() -> Self {
        Windows {
            split: None,
            split_ratio: 0.5,
            others: Vec::new(),
            side_by_side: false,
            compare_with: None,
            sync_scroll: true,
            front: 1,
            last_offsets: Vec::new(),
            following: Vec::new(),
            focus: None,
            arrange: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arrange {
    /// Arrange All: every window, stacked.
    All,
    /// View Side by Side: the first two windows, left and right.
    SideBySide,
}

/// The viewport of window `number` on the document shown (1 is the document's main window).
fn viewport_id(app: &WordApp, number: u32) -> ViewportId {
    if number <= 1 { app.doc_windows.viewport() } else { ViewportId::from_hash_of(("doc4me-window", app.shown_document, number)) }
}

/// Where Arrange All puts `n` windows on `screen`: stacked one above the other, each the full
/// width, as Word tiles them.
pub fn tiles(screen: Rect, n: usize) -> Vec<Rect> {
    let n = n.max(1);
    let h = screen.height() / n as f32;
    (0..n).map(|i| Rect::from_min_size(pos2(screen.min.x, screen.min.y + h * i as f32), vec2(screen.width(), h))).collect()
}

/// Where View Side by Side puts two windows on `screen`: the left and right halves.
pub fn halves(screen: Rect) -> [Rect; 2] {
    let w = screen.width() / 2.0;
    [Rect::from_min_size(screen.min, vec2(w, screen.height())), Rect::from_min_size(pos2(screen.min.x + w, screen.min.y), vec2(w, screen.height()))]
}

/// How far down and across a new window opens from the one before it.
const CASCADE: f32 = 26.0;

/// Where a new window opens. It is kept, as a window whose builder changes is moved and sized anew.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placement {
    /// `None`: where the system puts it.
    position: Option<egui::Pos2>,
    size: egui::Vec2,
    maximized: bool,
}

impl Placement {
    /// A little below and beside the window it was opened from, as large as that one, and
    /// maximized if that one is. `from`: the open windows, the one last used first, each with the
    /// place it was given (what is known of it before the system has shown it). `default`: the
    /// size where nothing is known of any.
    pub(crate) fn beside(ctx: &egui::Context, from: &[(ViewportId, Option<Placement>)], default: egui::Vec2) -> Placement {
        let sound = |r: Option<Rect>| r.filter(|r| r.is_finite() && r.is_positive() && r.size().is_finite());
        let mut maximized = None;
        for (id, given) in from {
            let info = ctx.input(|i| i.raw.viewports.get(id).cloned()).unwrap_or_default();
            // The last used window says whether the new one is maximized, also where the system
            // doesn't tell where windows are (Wayland).
            maximized = maximized.or(info.maximized).or(given.map(|g| g.maximized));
            let maximized = maximized.unwrap_or(false);
            let known = sound(info.outer_rect).zip(sound(info.inner_rect).map(|r| r.size()));
            let Some((outer, inner)) = known.or_else(|| given.and_then(|g| Some((Rect::from_min_size(g.position?, g.size), g.size)))) else {
                continue;
            };
            // A maximized window is as large as the screen: put back, the new one has its own size.
            let size = if maximized { default } else { inner };
            let frame = if maximized { size } else { outer.size().max(inner) };
            let mut at = outer.min + egui::Vec2::splat(CASCADE);
            if let Some(screen) = info.monitor_size.filter(|s| s.is_finite()) {
                // Back to the edge of the screen in the direction in which the new window would
                // leave it. (Only the first screen's place is known.)
                for axis in 0..2 {
                    if outer.max[axis] <= screen[axis] && at[axis] + frame[axis] > screen[axis] {
                        at[axis] = 0.0;
                    }
                }
            }
            return Placement { position: Some(at), size, maximized };
        }
        Placement { position: None, size: default, maximized: maximized.unwrap_or(false) }
    }

    pub(crate) fn builder(&self) -> ViewportBuilder {
        let mut b = ViewportBuilder::default().with_inner_size(self.size);
        if let Some(at) = self.position {
            b = b.with_position(at);
        }
        if self.maximized { b.with_maximized(true) } else { b }
    }
}

impl Windows {
    /// The open windows' numbers, the main window (1) first.
    pub fn numbers(&self) -> Vec<u32> {
        std::iter::once(1).chain(self.others.iter().map(|w| w.number)).collect()
    }

    fn open(&mut self) -> u32 {
        let number = self.others.iter().map(|w| w.number).max().unwrap_or(1) + 1;
        self.others.push(DocWindow {
            number,
            canvas: CanvasState::default(),
            view: None,
            state: None,
            split: (None, 0.5),
            from: self.front,
            place: None,
            closing: false,
        });
        self.focus = Some(number);
        number
    }
}

/// A View › Window request from a command (`{"window": "new" | "split" | "arrange" | "sideBySide"
/// | "syncScroll" | "switch", …}`).
pub(crate) fn request(app: &mut WordApp, req: &Value) {
    // The app window itself: Ctrl+F10 maximizes it or puts it back, Alt+F5 puts it back.
    if let Some(kind @ ("maximize" | "restore")) = req.get("window").and_then(Value::as_str) {
        if let Some(ctx) = app.ctx.clone() {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(kind == "maximize" && !maximized));
        }
        return;
    }
    let flag = |v: Option<&Value>, now: bool| v.and_then(Value::as_bool).unwrap_or(!now);
    let w = &mut app.windows;
    match req.get("window").and_then(Value::as_str) {
        Some("new") => {
            w.open();
        }
        Some("split") => {
            if !flag(req.get("value"), w.split.is_some()) {
                w.split = None;
            } else if w.split.is_none() {
                w.split = Some(Box::default());
            }
        }
        Some("arrange") => w.arrange = Some(Arrange::All),
        Some("sideBySide") => {
            w.side_by_side = flag(req.get("value"), w.side_by_side);
            if w.side_by_side {
                // Word needs a second window to compare with: open one on this document.
                if w.others.is_empty() {
                    w.open();
                }
                w.compare_with = req.get("with").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 1);
                w.arrange = Some(Arrange::SideBySide);
            }
        }
        Some("syncScroll") => w.sync_scroll = flag(req.get("value"), w.sync_scroll),
        Some("switch") => {
            let numbers = w.numbers();
            let now = numbers.iter().position(|n| Some(*n) == w.focus).unwrap_or(0);
            let to = match req.get("to") {
                // Ctrl+F6 and Ctrl+Shift+F6: the next or previous window, round the list.
                Some(Value::String(dir)) if dir == "next" => numbers.get((now + 1) % numbers.len()).copied(),
                Some(Value::String(dir)) if dir == "previous" => numbers.get((now + numbers.len() - 1) % numbers.len()).copied(),
                other => other.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| numbers.contains(n)),
            };
            if let Some(n) = to {
                w.focus = Some(n);
            }
        }
        _ => {}
    }
}

/// The state View › Window shows (`ui.windows`, and the ribbon's checked buttons).
pub fn state(app: &WordApp) -> Value {
    let w = &app.windows;
    json!({
        "windows": w.numbers(),
        "split": w.split.is_some(),
        "sideBySide": w.side_by_side || app.beside.is_some(),
        "syncScroll": app.beside.as_ref().map_or(w.sync_scroll, |b| b.sync),
        "beside": app.beside.as_ref().map(|b| b.doc),
        "documents": app.document_windows(),
    })
}

/// The document area: two documents side by side ([`crate::compare`]), one canvas, or the two panes of a split window with a bar between them
/// (drag it to move the split, double-click it to remove the split).
pub(crate) fn document_area(app: &mut WordApp, ui: &mut Ui) {
    if !crate::compare::show(app, ui) {
        active_document(app, ui, crate::canvas::MAIN);
    }
}

/// The active document in the area it has, its canvas (the upper one of a split) called `name`.
pub(crate) fn active_document(app: &mut WordApp, ui: &mut Ui, name: &str) {
    if app.session.md_source.is_some() {
        crate::md_source::show(app, ui);
        return;
    }
    let Some(mut lower) = app.windows.split.take() else {
        crate::canvas::show_as(app, ui, name);
        return;
    };
    const BAR: f32 = 6.0;
    let full = ui.available_rect_before_wrap();
    let ratio = app.windows.split_ratio.clamp(0.15, 0.85);
    let upper_h = ((full.height() - BAR) * ratio).max(0.0);
    let upper = Rect::from_min_size(full.min, vec2(full.width(), upper_h));
    let bar = Rect::from_min_size(pos2(full.min.x, upper.max.y), vec2(full.width(), BAR));
    let lower_rect = Rect::from_min_max(pos2(full.min.x, bar.max.y), full.max);
    ui.scope_builder(UiBuilder::new().max_rect(upper).id_salt("pane_upper"), |ui| crate::canvas::show_as(app, ui, name));
    let resp = ui.interact(bar, ui.scope_id().with("split_bar"), Sense::click_and_drag()).on_hover_cursor(egui::CursorIcon::ResizeVertical);
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.painter().rect_filled(bar, 0.0, if resp.hovered() || resp.dragged() { t.accent } else { t.border });
    if resp.dragged()
        && let Some(p) = resp.interact_pointer_pos()
        && full.height() > 0.0
    {
        app.windows.split_ratio = ((p.y - full.min.y) / full.height()).clamp(0.15, 0.85);
    }
    std::mem::swap(&mut app.canvas, &mut lower);
    ui.scope_builder(UiBuilder::new().max_rect(lower_rect).id_salt("pane_lower"), |ui| crate::canvas::show_as(app, ui, "lower_document_canvas"));
    std::mem::swap(&mut app.canvas, &mut lower);
    // A link clicked in the lower pane opens like one in the upper.
    if let Some(url) = lower.open_url.take() {
        app.canvas.open_url = Some(url);
    }
    if !resp.double_clicked() {
        app.windows.split = Some(lower);
    }
    ui.advance_cursor_after_rect(full);
}

/// Whether any view of the document has the keyboard (so the window's own shortcuts don't run
/// a second time).
pub(crate) fn any_canvas_focused(app: &WordApp) -> bool {
    // (A window with a view of its own handles its own shortcuts.)
    let inside = app.windows.others.iter().any(|w| w.view.is_none() && w.canvas.focused);
    app.canvas.focused || app.windows.split.as_ref().is_some_and(|c| c.focused) || inside
}

/// Whether the user clicked or typed in the window being drawn, or the system closes it.
fn used(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.events
            .iter()
            .any(|e| matches!(e, egui::Event::PointerButton { pressed: true, .. } | egui::Event::Key { pressed: true, .. } | egui::Event::Text(_)))
    })
}

/// Whether the window being drawn is the one last used of those on its document.
pub(crate) fn in_front(app: &mut WordApp, ctx: &egui::Context) -> bool {
    let number = app.view_window.unwrap_or(1);
    if used(ctx) {
        app.windows.front = number;
    }
    app.windows.front == number
}

/// Draw window `i` on the document as a whole window: its own state and view are traded with
/// the first window's for the time that takes.
fn draw_whole(app: &mut WordApp, ui: &mut Ui, i: usize) {
    let (home, doc) = (app.active_window(), app.session.document_id());
    let Some(w) = app.windows.others.get_mut(i) else { return };
    let number = w.number;
    let mut state = w.state.take().unwrap_or_else(|| Box::new(WindowState::for_new_view()));
    let mut canvas = std::mem::take(&mut w.canvas);
    let mut split = std::mem::take(&mut w.split);
    let view = w.view.take();
    let new = view.is_none();
    let mut view = view.unwrap_or_else(|| app.session.copy_view());
    state.exchange_view(app);
    std::mem::swap(&mut app.canvas, &mut canvas);
    std::mem::swap(&mut app.windows.split, &mut split.0);
    std::mem::swap(&mut app.windows.split_ratio, &mut split.1);
    app.session.swap_view(&mut view);
    if new {
        // It opens as a window even when the first one fills the screen.
        let v = &mut app.session.view;
        (v.full_screen, v.focus_mode, v.full_screen_view) = (false, false, false);
        app.canvas.want_focus = true;
    }
    app.view_window = Some(number);
    app.draw(ui);
    app.view_window = None;
    let closing = std::mem::take(&mut app.close_view) || ui.ctx().input(|inp| inp.viewport().close_requested());
    // The document's own first window gets its state back, wherever it is now: a command here can
    // have brought up another document.
    if let Some(windows) = app.windows_on(doc) {
        std::mem::swap(&mut windows.split, &mut split.0);
        std::mem::swap(&mut windows.split_ratio, &mut split.1);
    }
    if app.active_window() != home {
        app.restore_left_window(home, &mut state);
    } else if app.session.document_id() == doc && app.shown_document == doc {
        app.session.swap_view(&mut view);
        std::mem::swap(&mut app.canvas, &mut canvas);
        state.exchange_view(app);
        if let Some(w) = app.windows.others.iter_mut().find(|w| w.number == number) {
            (w.canvas, w.view, w.state, w.split) = (canvas, Some(view), Some(state), split);
            w.closing |= closing;
        }
    } else {
        // The new document's page stays; the rest of the window is the first one's again.
        let shown = std::mem::take(&mut app.canvas);
        state.exchange_view(app);
        if app.shown_document != doc {
            app.canvas = shown;
        }
    }
}

/// Whether the document shown has windows of its own besides the first one, so that the first can
/// close and leave it open in them.
pub(crate) fn others_show_it(app: &WordApp) -> bool {
    crate::doc_windows::supported(app) && app.windows.others.iter().any(|w| !w.closing)
}

/// Close the first window on a document that has more: the one last used of the others, with its
/// caret, place, ribbon tab and dialogs, takes its place. The document stays open, so there is
/// nothing to ask. `None` when it is the only one.
pub(crate) fn close_first(app: &mut WordApp) -> Option<u32> {
    if app.view_window.is_some() || !others_show_it(app) {
        return None;
    }
    let open = |w: &DocWindow| !w.closing;
    let front = app.windows.front;
    let at = app.windows.others.iter().position(|w| open(w) && w.number == front).or_else(|| app.windows.others.iter().position(open))?;
    let mut w = app.windows.others.remove(at);
    // (One that was never drawn has nothing of its own yet.)
    if let (Some(mut view), Some(mut state)) = (w.view.take(), w.state.take()) {
        app.session.swap_view(&mut view);
        state.exchange_view(app);
        app.canvas = w.canvas;
        (app.windows.split, app.windows.split_ratio) = w.split;
    }
    let windows = &mut app.windows;
    (windows.front, windows.focus) = (1, Some(1));
    windows.compare_with = windows.compare_with.filter(|n| *n != w.number);
    windows.side_by_side &= !windows.others.is_empty();
    app.canvas.want_focus = true;
    app.sent_title.clear();
    Some(w.number)
}

/// Draw the other windows (each a viewport of its own: a real window on the desktop, a window
/// inside the main one where the host can't open more), then arrange, focus and scroll them
/// together as asked.
pub(crate) fn show_others(app: &mut WordApp, ui: &mut Ui) {
    if app.view_window.is_some() {
        return;
    }
    let whole = crate::doc_windows::supported(app);
    let ctx = ui.ctx().clone();
    let title = app.title_stem();
    for i in 0..app.windows.others.len() {
        let Some(number) = app.windows.others.get(i).map(|w| w.number) else { continue };
        let name = format!("{title}:{number}");
        let place = app.windows.others.get(i).and_then(|w| w.place).unwrap_or_else(|| {
            if !whole {
                return Placement { position: None, size: vec2(960.0, 720.0), maximized: false };
            }
            // The window it was opened from, else the ones opened before it.
            let given = |n: u32| app.windows.others.iter().find(|w| w.number == n).and_then(|w| w.place);
            let first = app.windows.others.get(i).map(|w| w.from);
            let before = app.windows.others.iter().take(i).rev().map(|w| w.number).chain([1]);
            let from: Vec<_> = first.into_iter().chain(before).filter(|n| *n != number).map(|n| (viewport_id(app, n), given(n))).collect();
            Placement::beside(&ctx, &from, vec2(1200.0, 800.0))
        });
        if let Some(w) = app.windows.others.get_mut(i) {
            w.place = Some(place);
        }
        let builder = place.builder().with_title(name);
        let builder = if whole { builder.with_min_inner_size([480.0, 320.0]) } else { builder };
        ctx.show_viewport_immediate(viewport_id(app, number), builder, |ui, _class| {
            if whole {
                return draw_whole(app, ui, i);
            }
            let Some(w) = app.windows.others.get_mut(i) else { return };
            let mut canvas = std::mem::take(&mut w.canvas);
            std::mem::swap(&mut app.canvas, &mut canvas);
            let fill = crate::theme::Tokens::get(ui.ctx()).canvas;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(fill))
                .show(ui, |ui| crate::canvas::show_as(app, ui, ("document_canvas", number)));
            std::mem::swap(&mut app.canvas, &mut canvas);
            if let Some(url) = canvas.open_url.take() {
                app.canvas.open_url = Some(url);
            }
            let closing = ui.ctx().input(|inp| inp.viewport().close_requested());
            if let Some(w) = app.windows.others.get_mut(i) {
                w.canvas = canvas;
                w.closing |= closing;
            }
        });
    }
    let before = app.windows.others.len();
    app.windows.others.retain(|w| !w.closing);
    if app.windows.others.is_empty() && before > 0 {
        app.windows.side_by_side = false;
    }
    if !app.windows.numbers().contains(&app.windows.front) {
        app.windows.front = 1;
    }
    if let Some(n) = app.windows.focus.take() {
        app.windows.front = n;
        ctx.send_viewport_cmd_to(viewport_id(app, n), ViewportCommand::Focus);
    }
    if let Some(how) = app.windows.arrange.take() {
        arrange(app, &ctx, how);
    }
    sync_scroll(app);
}

/// Stack windows one above the other on the screen, as Arrange All does.
pub(crate) fn tile(ctx: &egui::Context, windows: Vec<ViewportId>) {
    let Some(size) = ctx.input(|i| i.viewport().monitor_size) else { return };
    let places = tiles(Rect::from_min_size(egui::Pos2::ZERO, size), windows.len());
    for (id, r) in windows.into_iter().zip(places) {
        ctx.send_viewport_cmd_to(id, ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(r.min));
        ctx.send_viewport_cmd_to(id, ViewportCommand::InnerSize(r.size()));
    }
}

/// Move and size the windows for Arrange All or View Side by Side.
fn arrange(app: &WordApp, ctx: &egui::Context, how: Arrange) {
    let Some(size) = ctx.input(|i| i.viewport().monitor_size) else { return };
    let screen = Rect::from_min_size(egui::Pos2::ZERO, size);
    let mut numbers = app.windows.numbers();
    // View Side by Side with a window the caller named: this one and that one.
    if matches!(how, Arrange::SideBySide)
        && let Some(with) = app.windows.compare_with.filter(|n| numbers.contains(n))
    {
        numbers = vec![1, with];
    }
    let places: Vec<Rect> = match how {
        Arrange::All => tiles(screen, numbers.len()),
        Arrange::SideBySide => halves(screen).to_vec(),
    };
    for (n, r) in numbers.iter().zip(places) {
        let id = viewport_id(app, *n);
        ctx.send_viewport_cmd_to(id, ViewportCommand::Maximized(false));
        ctx.send_viewport_cmd_to(id, ViewportCommand::OuterPosition(r.min));
        ctx.send_viewport_cmd_to(id, ViewportCommand::InnerSize(r.size()));
    }
}

/// Synchronous Scrolling: while side by side, a window the user scrolls takes the others along by
/// the same amount.
fn sync_scroll(app: &mut WordApp) {
    let views: Vec<(u32, egui::Vec2)> =
        std::iter::once((1, app.canvas.scroll_offset)).chain(app.windows.others.iter().map(|w| (w.number, w.canvas.scroll_offset))).collect();
    let on = app.windows.sync_scroll && app.windows.side_by_side && views.len() > 1;
    let last = std::mem::take(&mut app.windows.last_offsets);
    let following = std::mem::take(&mut app.windows.following);
    app.windows.last_offsets = views.clone();
    if !on {
        return;
    }
    let moved = views.iter().find_map(|(n, now)| {
        let was = last.iter().find(|(m, _)| m == n).map(|(_, o)| *o)?;
        (!following.contains(n) && (*now - was).length() > 0.5).then_some((*n, *now - was))
    });
    let Some((source, delta)) = moved else { return };
    for (n, now) in views {
        if n == source {
            continue;
        }
        let to = (now + delta).max(egui::Vec2::ZERO);
        if n == 1 {
            app.canvas.request_scroll(to);
        } else if let Some(w) = app.windows.others.iter_mut().find(|w| w.number == n) {
            w.canvas.request_scroll(to);
        }
        app.windows.following.push(n);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> WordApp {
        WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default())
    }

    #[test]
    fn window_commands_open_split_and_switch() {
        let mut a = app();
        assert_eq!(state(&a)["windows"], json!([1]));
        a.run("view.newWindow", json!({})).unwrap();
        a.run("view.newWindow", json!({})).unwrap();
        assert_eq!(state(&a)["windows"], json!([1, 2, 3]));
        a.run("view.split", json!({})).unwrap();
        assert_eq!(state(&a)["split"], true);
        a.run("view.split", json!({})).unwrap();
        assert_eq!(state(&a)["split"], false, "Split again removes it");
        a.run("view.switchWindows", json!({"window": 3})).unwrap();
        assert_eq!(a.windows.focus, Some(3));
        a.run("view.switchWindows", json!({"window": 9})).unwrap();
        assert_eq!(a.windows.focus, Some(3), "no window 9: nothing changes");
        a.run("view.arrangeAll", json!({})).unwrap();
        assert_eq!(a.windows.arrange, Some(Arrange::All));
    }

    #[test]
    fn side_by_side_opens_a_second_window_and_scrolls_together() {
        let mut a = app();
        a.run("view.sideBySide", json!({})).unwrap();
        assert_eq!(state(&a)["windows"], json!([1, 2]), "a window to compare with");
        assert_eq!((state(&a)["sideBySide"].clone(), state(&a)["syncScroll"].clone()), (json!(true), json!(true)));
        // The user scrolls window 2 by 120: window 1 follows by as much, once.
        sync_scroll(&mut a);
        a.windows.others[0].canvas.scroll_offset = vec2(0.0, 120.0);
        sync_scroll(&mut a);
        assert_eq!(a.canvas.scroll_request(), Some(vec2(0.0, 120.0)));
        a.canvas.scroll_offset = vec2(0.0, 120.0);
        sync_scroll(&mut a);
        assert_eq!(a.windows.others[0].canvas.scroll_request(), None, "following isn't scrolling");
        a.run("view.syncScroll", json!({})).unwrap();
        assert_eq!(state(&a)["syncScroll"], false);
        a.run("view.sideBySide", json!({})).unwrap();
        assert_eq!(state(&a)["sideBySide"], false);
    }

    /// Insert › Table's grid shows the table on the page, and leaves the document alone.
    #[test]
    fn the_table_grid_previews_on_the_page() {
        let mut a = app();
        let show = |a: &mut WordApp, size| {
            let ctx = a.ctx.clone().unwrap_or_default();
            for _ in 0..3 {
                ctx.run_ui(Default::default(), |ui| {
                    a.logic(&ui.ctx().clone());
                    a.canvas.table_preview = size;
                    a.ui(ui);
                })
                .textures_delta
                .clear();
            }
        };
        show(&mut a, None);
        let (rev, sel) = (a.session.rev(), a.session.sel.clone());
        show(&mut a, Some((3, 2)));
        let shown = a.canvas.previewed().expect("a preview");
        let cells = shown.layout.pages[0].items.iter().filter(|it| matches!(it, doc4me_layout::Placed::Cell { .. })).count();
        assert_eq!(cells, 6);
        assert_eq!((a.session.rev(), &a.session.sel, a.session.can_undo()), (rev, &sel, false));
        assert!(!a.session.layout().pages[0].items.iter().any(|it| matches!(it, doc4me_layout::Placed::Cell { .. })));
        show(&mut a, None);
        assert!(a.canvas.previewed().is_none());
    }

    #[test]
    fn arrange_all_stacks_and_side_by_side_halves() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 900.0));
        assert_eq!(
            tiles(screen, 3),
            [
                Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 300.0)),
                Rect::from_min_size(pos2(0.0, 300.0), vec2(1200.0, 300.0)),
                Rect::from_min_size(pos2(0.0, 600.0), vec2(1200.0, 300.0)),
            ]
        );
        assert_eq!(
            halves(screen),
            [Rect::from_min_size(pos2(0.0, 0.0), vec2(600.0, 900.0)), Rect::from_min_size(pos2(600.0, 0.0), vec2(600.0, 900.0))]
        );
    }

    #[test]
    fn split_and_other_windows_draw_their_own_views() {
        let mut a = app();
        a.run("view.split", json!({})).unwrap();
        a.run("view.newWindow", json!({})).unwrap();
        let mut h = egui_kittest::Harness::builder().with_size(vec2(1200.0, 800.0)).build_ui_state(
            |ui, a: &mut WordApp| {
                let ctx = ui.ctx().clone();
                a.logic(&ctx);
                a.ui(ui);
            },
            a,
        );
        for _ in 0..4 {
            h.step();
        }
        let a = h.state();
        assert!(a.windows.split.as_ref().is_some_and(|c| c.canvas_rect.is_some()), "the lower pane drew");
        assert!(a.windows.others[0].canvas.canvas_rect.is_some(), "window 2 drew");
        assert!(a.canvas.canvas_rect.is_some(), "the upper pane drew");
    }
}
