use super::*;
use crate::WordApp;
use crate::window_rig::BuildApp as _;
use doc4me_engine::Session;
use egui::vec2;
use egui_kittest::kittest::By;
use egui_kittest::kittest::NodeT;
use egui_kittest::kittest::Queryable;
use serde_json::Value;
use serde_json::json;

pub(crate) type Harness = egui_kittest::Harness<'static, WordApp>;

pub(super) fn app_harness(mut app: WordApp, size: egui::Vec2) -> Harness {
    app.ui.language = "en".into();
    let mut h = crate::window_rig::builder().with_size(size).build_app(app);
    crate::window_rig::frames(&mut h, 4);
    h
}

/// A document window on `tab`, wide enough that no tab hides groups behind its scroll arrows.
pub(crate) fn tab_harness(app: WordApp, tab: &str) -> Harness {
    let mut app = app;
    app.run("ui.tab", json!({"tab": tab})).unwrap();
    app_harness(app, vec2(2560.0, 900.0))
}

/// Click the ribbon button named `name` (role Button, exact name first).
pub(crate) fn click_button(h: &mut Harness, name: &str) {
    let node = h
        .query_all(By::new().role(egui::accesskit::Role::Button).label(name))
        .next()
        .or_else(|| h.query_all(By::new().role(egui::accesskit::Role::Button).label_contains(name)).next())
        .unwrap_or_else(|| panic!("a button named {name}"));
    node.click();
    crate::window_rig::frames(h, 3);
}

/// The menu rows (plain, radio or check) whose label contains `label`: the same words also name
/// controls outside the menu, e.g. the status bar's language button.
pub(crate) fn menu_row(label: &str) -> By<'_> {
    use egui::accesskit::Role;
    By::new().predicate(move |n| {
        matches!(n.role(), Role::MenuItem | Role::MenuItemRadio | Role::MenuItemCheckBox) && n.label().is_some_and(|l| l.contains(label))
    })
}

/// Click the menu row or gallery tile named `name`: framework menu rows are not buttons, so no role filter.
pub(crate) fn click_row(h: &mut Harness, name: &str) {
    let node = h
        .query_all(menu_row(name))
        .next()
        .or_else(|| h.query_all(By::new().label(name)).next())
        .or_else(|| h.query_all(By::new().label_contains(name)).next())
        .unwrap_or_else(|| panic!("a row named {name}"));
    node.click();
    crate::window_rig::frames(h, 3);
}

/// The names of the checked rows and buttons now shown.
pub(crate) fn checked(h: &Harness) -> Vec<String> {
    h.query_all(By::new().predicate(|n| n.toggled() == Some(egui::accesskit::Toggled::True))).filter_map(|n| n.accesskit_node().label()).collect()
}

/// The size of the selected object, in points.
pub(crate) fn object_size(a: &WordApp) -> Option<(f32, f32)> {
    doc4me_engine::cmd::objects::selected(&a.session).and_then(|(_, o)| o.frame().map(|(w, h, _)| (w, h)))
}

/// A 1440 pt window shows the Home tab's Paragraph group whole, not collapsed into one button: its font box and
/// size box are a ribbon's short fields and its buttons sit flat and close.
#[test]
fn home_shows_the_paragraph_group_whole_in_a_1440_point_window() {
    let app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
    let h = app_harness(app, vec2(1440.0, 900.0));
    let shown = |name: &str| h.query_all(By::new().label(name)).next().is_some();
    assert!(shown("Bullets"), "the Paragraph group shows its Bullets button");
    assert!(shown("Borders"), "and its Borders button");
}

pub(crate) fn png_data() -> String {
    let img = image::RgbaImage::from_pixel(40, 20, image::Rgba([200, 30, 30, 255]));
    doc4me_engine::cmd::insert::base64_encode(
        &crate::window_rig::encode_format(&image::DynamicImage::ImageRgba8(img), image::ImageFormat::Png).unwrap(),
    )
}

/// Margins, Orientation, Size and Columns mark the caret section's setting, as Word
/// does. Every value differs from a new document's, so a default can't satisfy it.
#[test]
fn page_setup_menus_mark_the_current_setting() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
    app.run("layout.margins", json!({"preset": "narrow"})).unwrap();
    app.run("layout.orientation", json!({"value": "landscape"})).unwrap();
    app.run("layout.size", json!({"name": "A4"})).unwrap();
    app.run("layout.columns", json!({"preset": "right"})).unwrap();
    let mut h = tab_harness(app, "Layout");
    for (button, want) in [("Margins", "Narrow"), ("Orientation", "Landscape"), ("Size", "A4"), ("Columns", "Right")] {
        click_button(&mut h, button);
        let rows = checked(&h);
        let first_words: Vec<&str> = rows.iter().filter_map(|l| l.trim_start_matches('✓').split_whitespace().next()).collect();
        assert_eq!(first_words.iter().filter(|w| **w == want).count(), 1, "{button}: {want} is the checked row: {rows:?}");
        h.key_press(egui::Key::Escape);
        crate::window_rig::frames(&mut h, 3);
    }
}

/// Each contextual tab shows on the tab strip while its object is selected and leaves with the
/// selection.
#[test]
fn contextual_tabs_follow_the_selection() {
    let cases: [(&str, Vec<(&str, Value)>); 4] = [
        ("Picture Format", vec![("insert.picture", json!({"data": png_data()}))]),
        ("Shape Format", vec![("insert.shape", json!({"kind": "rectangle"}))]),
        ("SmartArt Design", vec![("insert.smartArt", json!({"layout": "cycle"}))]),
        ("Chart Design", vec![("insert.chart", json!({"type": "doughnut"}))]),
    ];
    for (tab, setup) in cases {
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
        assert!(!contextual_tabs(&app.session).contains(&tab), "{tab}: none before the selection");
        for (command, params) in setup {
            app.run(command, params).unwrap();
        }
        assert!(contextual_tabs(&app.session).contains(&tab), "{tab}: offered with its object");
        app.run("ui.tab", json!({"tab": tab})).unwrap();
        let mut h = app_harness(app, vec2(1440.0, 900.0));
        let name = crate::i18n::tr(crate::i18n::Lang::EN, tab);
        let on_strip = |h: &Harness| h.query(By::new().role(egui::accesskit::Role::Tab).label(name)).is_some();
        assert!(on_strip(&h), "{tab} is on the strip");
        h.state_mut().run("select.collapse", json!({"end": true})).unwrap();
        h.state_mut().run("text.insert", json!({"text": "x"})).unwrap();
        // The tab leaves through its presence; step until it has gone, within a bound.
        for _ in 0..300 {
            if !on_strip(&h) {
                break;
            }
            h.step();
        }
        assert!(!contextual_tabs(&h.state().session).contains(&tab), "{tab}: gone with the selection");
        assert!(!on_strip(&h), "{tab} left the strip");
    }
}

/// Showing Picture Format never resizes a picture whose size is outside the
/// fields' range (a 1×1 px spacer is 0.75 pt): the field shows the value unsettled and writes nothing.
#[test]
fn picture_format_leaves_a_tiny_picture_alone() {
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    let img = image::RgbaImage::from_pixel(1, 1, image::Rgba([0, 0, 0, 255]));
    let png = crate::window_rig::encode_format(&image::DynamicImage::from(img.clone()), image::ImageFormat::Png).unwrap();
    a.run("insert.picture", json!({"data": doc4me_engine::cmd::insert::base64_encode(&png)})).unwrap();
    assert_eq!(object_size(&a), Some((0.75, 0.75)));
    let undo = a.session.undo_depth();
    let mut h = tab_harness(a, "Picture Format");
    crate::window_rig::frames(&mut h, 6);
    assert_eq!(object_size(h.state()), Some((0.75, 0.75)), "shown, not resized");
    assert_eq!(h.state().session.undo_depth(), undo, "no undo step");
}

/// Align used to run `arrange.align` directly with no `value`, which always centers
/// (`crates/engine/src/cmd/objects.rs`) — there was no way to reach Left or Right from the
/// ribbon short of dragging. Align now opens a menu, like Word's own Align dropdown.
#[test]
fn align_menu_reaches_left_and_right_not_just_center() {
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("insert.picture", json!({"data": png_data()})).unwrap();
    let frame = |a: &crate::WordApp| doc4me_engine::cmd::objects::selected(&a.session).and_then(|(_, o)| o.frame().map(|(_, _, f)| (f.wrap, f.x)));
    assert!(matches!(frame(&a), Some((doc4me_doc::para::Wrap::Inline, _))), "a freshly inserted picture is inline");
    let mut h = tab_harness(a, "Picture Format");
    click_button(&mut h, "Align");
    assert!(h.query(By::new().label_contains("Align Left")).is_some(), "Align opens a menu, instead of running arrange.align with no value");
    click_row(&mut h, "Align Right");
    let (wrap, right_x) = frame(h.state()).unwrap();
    assert_eq!(wrap, doc4me_doc::para::Wrap::Square, "aligning floats an inline picture, as arrange.align already does");
    // A positive x alone doesn't pin Right down: Center's x is positive too whenever the
    // picture is narrower than the text column, so Right could silently dispatch Center.
    click_button(&mut h, "Align");
    click_row(&mut h, "Align Center");
    let center_x = frame(h.state()).unwrap().1;
    click_button(&mut h, "Align");
    click_row(&mut h, "Align Left");
    let left_x = frame(h.state()).unwrap().1;
    assert!(left_x < center_x && center_x < right_x, "Left, Center and Right each land at a distinct x: {left_x} < {center_x} < {right_x}");
}

/// Shape Format and Chart Design leave sizes outside their fields' ranges alone
/// too (a 0.5 pt high line; a chart narrower than 36 pt), as Picture Format does.
#[test]
fn shape_and_chart_formats_leave_out_of_range_sizes_alone() {
    let shown = |a: crate::WordApp, tab: &str| {
        let mut h = tab_harness(a, tab);
        crate::window_rig::frames(&mut h, 6);
        let a = h.state();
        (object_size(a), a.session.undo_depth())
    };
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    a.run("picture.size", json!({"width": 3000.0, "height": 1.0, "lockAspect": false})).unwrap();
    let before = (object_size(&a), a.session.undo_depth());
    assert_eq!(before.0, Some((3000.0, 1.0)));
    assert_eq!(shown(a, "Shape Format"), before, "Shape Format shown, the shape untouched");

    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("insert.chart", json!({"type": "doughnut"})).unwrap();
    a.run("picture.size", json!({"width": 20.0, "height": 2500.0, "lockAspect": false})).unwrap();
    let before = (object_size(&a), a.session.undo_depth());
    assert_eq!(before.0, Some((20.0, 2500.0)));
    assert_eq!(shown(a, "Chart Design"), before, "Chart Design shown, the chart untouched");
}

/// A screen reader hears menu rows as items of a menu, ticked or not, and not as buttons.
#[test]
fn menu_rows_say_they_are_menu_items() {
    use egui::accesskit::{Role, Toggled};
    let app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
    let mut h = tab_harness(app, "Layout");
    click_button(&mut h, "Orientation");
    let row = |h: &Harness, name: &str| {
        let n = h.get(By::new().role(Role::MenuItemCheckBox).label(name)).accesskit_node();
        n.toggled()
    };
    assert_eq!((row(&h, "Portrait"), row(&h, "Landscape")), (Some(Toggled::True), Some(Toggled::False)));
    h.key_press(egui::Key::Escape);
    crate::window_rig::frames(&mut h, 3);
    click_button(&mut h, "Breaks");
    assert!(h.query(menu_row("Column")).is_some_and(|n| n.accesskit_node().toggled().is_none()), "a plain row has no tick to tell");
}

/// SmartArt Design › Size shows the graphic's size as Chart Design does: a size outside the
/// field's range stays, and typing a width changes that side alone, in one undo step.
#[test]
fn smart_art_design_shows_the_size_and_changes_one_side() {
    use egui::accesskit::Role;
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("file.options", json!({"units": "points"})).unwrap();
    a.run("insert.smartArt", json!({"layout": "cycle"})).unwrap();
    a.run("picture.size", json!({"width": 20.0, "height": 2500.0, "lockAspect": false})).unwrap();
    let depth = a.session.undo_depth();
    let mut h = tab_harness(a, "SmartArt Design");
    crate::window_rig::frames(&mut h, 6);
    assert_eq!((object_size(h.state()), h.state().session.undo_depth()), (Some((20.0, 2500.0)), depth), "only shown, nothing changes");

    h.state_mut().run("picture.size", json!({"width": 200.0, "height": 100.0, "lockAspect": false})).unwrap();
    crate::window_rig::frames(&mut h, 3);
    let depth = h.state().session.undo_depth();
    h.get_by_role_and_label(Role::SpinButton, tl!("Width:")).click();
    crate::window_rig::frames(&mut h, 3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("150".into()));
    h.key_press(egui::Key::Enter);
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(object_size(h.state()), Some((150.0, 100.0)));
    assert_eq!(h.state().session.undo_depth(), depth + 1);
}

/// The Shading arrow's name: "Shading options", in the interface language.
pub(crate) fn shading_options() -> String {
    crate::i18n::fmt(tl!("{name} options"), &[("name", tl!("Shading"))])
}

pub(crate) fn first_cell_shading(app: &WordApp) -> Option<doc4me_doc::Rgb> {
    app.session.doc.body.iter().find_map(|b| b.as_table()).unwrap().rows[0].cells[0].props.shading
}

/// The arrow opens the real colour menu without applying the remembered colour;
/// picking a swatch remembers it, and the command half reapplies it after one-step undo.
#[test]
fn table_shading_split_keeps_palette_and_apply_separate() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("insert.table", json!({"rows": 2, "cols": 2})).unwrap();
    app.canvas.last_shading = "0070C0".into();
    let mut h = tab_harness(app, "Table Design");
    let palette_open = |h: &Harness| h.query_by_label_contains("No Color").is_some();
    // A swatch of the document theme's palette (the Craft theme has no pure red); swatches are named by their hex.
    let red = doc4me_doc::Rgb(0xE9, 0x71, 0x32);
    let original = first_cell_shading(h.state());
    click_button(&mut h, &shading_options());
    assert_eq!(first_cell_shading(h.state()), original, "opening the palette must not apply the last colour");
    assert!(palette_open(&h), "the arrow opens the shading palette");
    click_row(&mut h, "E97132");
    assert_eq!(first_cell_shading(h.state()), Some(red));
    assert_eq!(h.state().canvas.last_shading, "E97132");
    assert!(!palette_open(&h), "a colour pick closes the palette");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(first_cell_shading(h.state()), original);
    click_button(&mut h, "Shading");
    assert_eq!(first_cell_shading(h.state()), Some(red));
    assert!(!palette_open(&h), "the command half must not open the palette");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(first_cell_shading(h.state()), original);
    click_button(&mut h, "Shading");
    assert_eq!(first_cell_shading(h.state()), Some(red));
    click_button(&mut h, &shading_options());
    click_row(&mut h, "No Color");
    assert_eq!(first_cell_shading(h.state()), None);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(first_cell_shading(h.state()), Some(red), "No Color is undone in one step");
}

/// A document with two tracked insertions, "new " at the start and " end" at the end, and the
/// caret on the first one.
pub(crate) fn two_tracked_insertions() -> WordApp {
    let mut s = Session::new(doc4me_doc::Document::new());
    s.view.proofing = false;
    s.author = "Ana".into();
    s.run("document.setText", &json!({"text": "one two three"})).unwrap();
    s.run("review.trackChanges", &json!({"value": true})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": "new "})).unwrap();
    s.run("caret.docEnd", &json!({})).unwrap();
    s.run("text.insert", &json!({"text": " end"})).unwrap();
    s.run("caret.docStart", &json!({})).unwrap();
    WordApp::new(s, crate::Services::default())
}

pub(crate) fn tracked_changes(app: &mut WordApp) -> usize {
    app.session.run("review.changes", &json!({})).unwrap().as_array().map_or(0, Vec::len)
}

/// Review › Accept and Reject are split buttons: the face runs Accept and Move to Next (Reject and
/// Move to Next), and the arrow opens the menu without resolving anything.
#[test]
fn accept_and_reject_buttons_move_to_the_next_change() {
    for (verb, text) in [("Accept", "new one two three end"), ("Reject", "one two three end")] {
        let mut h = tab_harness(two_tracked_insertions(), "Review");
        click_button(&mut h, verb);
        assert_eq!(tracked_changes(h.state_mut()), 1, "{verb}: the first insertion is resolved");
        assert_eq!(h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body), text, "{verb}");
        let (a, b) = h.state().session.sel.ordered();
        let end = text.len();
        assert_eq!((a.off, b.off), (end - 4, end), "{verb}: the insertion at the end is selected");

        let options = crate::i18n::fmt(tl!("{name} options"), &[("name", tl!(verb))]);
        click_button(&mut h, &options);
        assert!(h.query_by_label_contains(&format!("{verb} All Changes and Stop Tracking")).is_some(), "{verb}: the menu opens");
        assert_eq!(tracked_changes(h.state_mut()), 1, "{verb}: opening the menu resolves nothing");
    }
}

/// The compact menu and split buttons of Home › Font and Home › Paragraph show their icons
/// alone (keeping their names for access and tooltips) even in a wide window, leaving room for all
/// six tiles of the Styles gallery at 1920 pt.
#[test]
fn home_font_and_paragraph_buttons_stay_icon_only_and_styles_shows_six_tiles() {
    use egui::accesskit::Role;

    let button_width = |h: &Harness, name: &str| {
        h.query_all(By::new().role(Role::Button).label(name)).next().unwrap_or_else(|| panic!("a button named {name}")).rect().width()
    };

    // Wide enough that the ribbon keeps every group at GroupLevel::Full: without `icon_only`, both
    // Font and Paragraph render their full text labels, making longer names much wider than shorter
    // ones and wider than text-labelled buttons like Replace.
    let app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
    let wide = tab_harness(app, "Home");
    let replace_w = button_width(&wide, "Replace");

    let menu_buttons = ["Change Case", "Text Effects and Typography", "Line and Paragraph Spacing"];
    let menu_widths: Vec<(&str, f32)> = menu_buttons.iter().map(|&n| (n, button_width(&wide, n))).collect();
    let base_menu_w = menu_widths[0].1;
    for &(name, w) in &menu_widths {
        assert!((w - base_menu_w).abs() < 1.0, "{name} ({w:.1} pt) differs from icon-only menu width ({base_menu_w:.1} pt): {menu_widths:?}");
        assert!(w < replace_w, "{name} ({w:.1} pt) should be narrower than a labelled button like Replace ({replace_w:.1} pt)");
    }

    let split_buttons = ["Underline", "Text Highlight Color", "Font Color", "Bullets", "Numbering", "Multilevel List", "Shading", "Borders"];
    let split_widths: Vec<(&str, f32)> = split_buttons.iter().map(|&n| (n, button_width(&wide, n))).collect();
    let base_split_w = split_widths[0].1;
    for &(name, w) in &split_widths {
        assert!((w - base_split_w).abs() < 1.0, "{name} ({w:.1} pt) differs from icon-only split width ({base_split_w:.1} pt): {split_widths:?}");
        assert!(w < replace_w, "{name} ({w:.1} pt) should be narrower than a labelled button like Replace ({replace_w:.1} pt)");
    }

    // At 1920 pt, Font no longer starves the Styles gallery: all six default quick styles show.
    let app = WordApp::new(Session::new(doc4me_engine::sample::sample_document()), crate::Services::default());
    let full_hd = app_harness(app, vec2(1920.0, 900.0));
    let shown = |name: &str| full_hd.query_all(By::new().label(name)).next().is_some();
    for style in ["Normal", "No Spacing", "Heading 1", "Title", "Heading 2", "Subtitle"] {
        assert!(shown(style), "Home › Styles should show {style} at 1920 pt");
    }
}

/// The field displays hundredths of an inch but still accepts a finer stored measurement.
#[test]
fn the_width_box_distinguishes_its_displayed_value_from_a_finer_edit() {
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("file.options", json!({"units": "inches"})).unwrap();
    app.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    app.run("table.columnWidth", json!({"width": 144.0})).unwrap();
    let (path, _, _) = app.session.sel.focus.path.cell().unwrap();
    let width = |h: &Harness| h.state().session.doc.table(doc4me_doc::StoryRef::Body, &path).unwrap().grid[0];
    let mut h = tab_harness(app, "Table Layout");
    let undo = h.state().session.undo_depth();

    for typed in ["2.00", "2.0000003"] {
        h.get_by_role_and_label(Role::SpinButton, "Width:").click();
        crate::window_rig::frames(&mut h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        crate::window_rig::frames(&mut h, 2);
        h.event(egui::Event::Text(typed.into()));
        crate::window_rig::frames(&mut h, 2);
        assert_eq!(width(&h), 144.0, "the table waits for Enter");
        h.key_press(egui::Key::Enter);
        crate::window_rig::frames(&mut h, 3);
        if typed == "2.00" {
            assert_eq!(width(&h), 144.0);
            assert_eq!(h.state().session.undo_depth(), undo, "the displayed value is a no-op");
        }
    }

    assert!(width(&h) > 144.0, "the finer value survives the field's display rounding");
    assert_eq!(h.state().session.undo_depth(), undo + 1);

    let (finer, undo) = (width(&h), h.state().session.undo_depth());
    h.get_by_role_and_label(Role::SpinButton, "Width:").click();
    crate::window_rig::frames(&mut h, 2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text("2.00".into()));
    crate::window_rig::frames(&mut h, 2);
    h.key_press(egui::Key::Tab);
    crate::window_rig::frames(&mut h, 3);
    assert_eq!((width(&h), h.state().session.undo_depth()), (finer, undo), "leaving with the displayed value is a no-op");
}

/// The wheel over the focused Width box steps the column once a notch, from the finer stored value
/// too, and the box keeps the keyboard; so does an arrow key.
#[test]
fn the_width_box_steps_by_wheel_and_arrow() {
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("file.options", json!({"units": "inches"})).unwrap();
    app.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    app.run("table.columnWidth", json!({"width": 143.8})).unwrap();
    let (path, _, _) = app.session.sel.focus.path.cell().unwrap();
    let width = |h: &Harness| h.state().session.doc.table(doc4me_doc::StoryRef::Body, &path).unwrap().grid[0];
    let mut h = tab_harness(app, "Table Layout");
    let stored = width(&h);
    let at = h.get_by_role_and_label(Role::SpinButton, "Width:").rect().center();
    h.get_by_role_and_label(Role::SpinButton, "Width:").click();
    h.event(egui::Event::PointerMoved(at));
    crate::window_rig::frames(&mut h, 2);
    h.key_press(egui::Key::ArrowUp);
    crate::window_rig::frames(&mut h, 3);
    assert!(width(&h) > stored, "an arrow key steps the width: {}", width(&h));
    h.state_mut().run("edit.undo", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(width(&h), stored);
    let focus = h.ctx.memory(|m| m.focused());
    assert!(focus.is_some(), "the box keeps the keyboard");
    let mut last = stored;
    for _ in 0..2 {
        h.event(egui::Event::MouseWheel {
            source: egui::MouseWheelSource::Unknown,
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        crate::window_rig::frames(&mut h, 3);
        assert!(width(&h) > last, "each notch widens the column: {} after {last}", width(&h));
        assert_eq!(h.ctx.memory(|m| m.focused()), focus, "the box keeps the keyboard");
        last = width(&h);
    }
}

/// Review › Language marks the text's language however it is written, and lists it when the short
/// list doesn't have it.
#[test]
fn the_language_menu_marks_the_language_of_the_text() {
    for (tag, name) in [("en-US", "English (United States)"), ("ces", "Czech"), ("de-AT", "German (Austria)"), ("pt-AO", "Portuguese (Angola)")] {
        let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Text")), crate::Services::default());
        app.run("select.all", json!({})).unwrap();
        app.run("review.language", json!({"lang": tag})).unwrap();
        app.run("caret.docEnd", json!({})).unwrap();
        let list = menu_languages(&app, tag);
        assert_eq!(list.iter().filter(|(t, n)| crate::language_names::same(t, tag) && n == name).count(), 1, "{tag}: {list:?}");
        assert_eq!(caret_language(&app), name);
    }
}

/// Typing the shown value and leaving the field by a click or a shortcut is as much a no-op as Enter or Tab.
#[test]
fn the_width_box_ignores_the_shown_value_when_left_by_a_click_or_shortcut() {
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("file.options", json!({"units": "inches"})).unwrap();
    app.run("insert.table", json!({"rows": 2, "cols": 3})).unwrap();
    app.run("table.columnWidth", json!({"width": 143.8})).unwrap();
    let (path, _, _) = app.session.sel.focus.path.cell().unwrap();
    let width = |h: &Harness| h.state().session.doc.table(doc4me_doc::StoryRef::Body, &path).unwrap().grid[0];
    let mut h = tab_harness(app, "Table Layout");
    let (stored, undo) = (width(&h), h.state().session.undo_depth());

    for leave in ["click", "shortcut"] {
        h.get_by_role_and_label(Role::SpinButton, "Width:").click();
        crate::window_rig::frames(&mut h, 2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        crate::window_rig::frames(&mut h, 2);
        h.event(egui::Event::Text("2.00".into()));
        crate::window_rig::frames(&mut h, 2);
        if leave == "click" {
            h.get_by_role_and_label(Role::SpinButton, "Height:").click();
        } else {
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::B);
        }
        crate::window_rig::frames(&mut h, 3);
        // The shortcut's own command, Bold, is an undo step of its own.
        let steps = usize::from(leave == "shortcut");
        assert_eq!((width(&h), h.state().session.undo_depth()), (stored, undo + steps), "leaving by a {leave} with the shown value is a no-op");
    }
}

/// Height preserves automatic rows until the user commits a change, and scrubs live as one step.
#[test]
fn the_height_box_commits_typing_and_scrubs_live() {
    use doc4me_doc::props::HeightRule;
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("file.options", json!({"units": "points"})).unwrap();
    app.run("insert.table", json!({"rows": 3, "cols": 2})).unwrap();
    let index = app.session.doc.body.iter().position(|block| block.as_table().is_some()).expect("inserted table");
    let cell = |row| json!({"story": "body", "path": [index, row, 0, 0], "off": 0});
    let select = |app: &mut WordApp, row| {
        app.run("select.range", json!({"anchor": cell(row), "focus": cell(row)})).unwrap();
    };
    select(&mut app, 2);
    app.run("table.rowHeight", json!({"height": 40, "rule": "exact"})).unwrap();
    select(&mut app, 1);
    app.run("table.rowHeight", json!({"height": 30, "rule": "atLeast"})).unwrap();

    let mut h = tab_harness(app, "Table Layout");
    let rows = |app: &WordApp| {
        app.session.doc.body[index].as_table().unwrap().rows.iter().map(|r| (r.props.height, r.props.height_rule)).collect::<Vec<_>>()
    };
    let before = rows(h.state());
    let undo = h.state().session.undo_depth();
    assert_eq!(before, [(None, HeightRule::Auto), (Some(30.0), HeightRule::AtLeast), (Some(40.0), HeightRule::Exact)]);

    let at = h.get_by_role_and_label(Role::SpinButton, "Height:").rect().center();
    let pointer = |pos, pressed| egui::Event::PointerButton { pos, pressed, button: egui::PointerButton::Primary, modifiers: egui::Modifiers::NONE };
    h.event(egui::Event::PointerMoved(at));
    h.event(pointer(at, true));
    crate::window_rig::frames(&mut h, 2);
    let mut last = 30.0;
    for distance in [12.0, 24.0] {
        h.event(egui::Event::PointerMoved(at + vec2(distance, 0.0)));
        crate::window_rig::frames(&mut h, 2);
        let after = rows(h.state());
        let height = after[1].0.expect("scrubbed height");
        assert!(height > last, "each move changes the height before release");
        assert_eq!(after[1].1, HeightRule::AtLeast);
        assert_eq!([after[0], after[2]], [before[0], before[2]]);
        last = height;
    }
    h.event(pointer(at + vec2(24.0, 0.0), false));
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(rows(h.state())[1], (Some(last), HeightRule::AtLeast));
    assert_eq!(h.state().session.undo_depth(), undo + 1, "one scrub, one undo step");
    h.state_mut().run("edit.undo", json!({})).unwrap();
    assert_eq!(rows(h.state()), before);

    for (row, rule) in [(0, HeightRule::AtLeast), (1, HeightRule::AtLeast), (2, HeightRule::Exact)] {
        select(h.state_mut(), row);
        h.state_mut().run("table.selectRow", json!({})).unwrap();
        crate::window_rig::frames(&mut h, 2);
        h.get_by_role_and_label(Role::SpinButton, "Height:").click();
        crate::window_rig::frames(&mut h, 2);
        h.key_press(egui::Key::End);
        h.key_press(egui::Key::Delete);
        crate::window_rig::frames(&mut h, 2);
        assert_eq!((rows(h.state()), h.state().session.undo_depth()), (before.clone(), undo), "Delete at the end changes nothing");
        h.key_press(egui::Key::Enter);
        crate::window_rig::frames(&mut h, 3);
        assert_eq!((rows(h.state()), h.state().session.undo_depth()), (before.clone(), undo), "committing unchanged text keeps Auto and undo depth");
        h.get_by_role_and_label(Role::SpinButton, "Height:").click();
        crate::window_rig::frames(&mut h, 2);

        let type_height = |h: &mut Harness| {
            let focused = h.ctx.memory(|m| m.focused()).expect("Height took keyboard focus");
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            crate::window_rig::frames(h, 2);
            for digit in ["5", "6"] {
                h.event(egui::Event::Text(digit.into()));
                crate::window_rig::frames(h, 2);
                assert_eq!((rows(h.state()), h.state().session.undo_depth()), (before.clone(), undo), "typing stays in the draft");
                assert_eq!(h.ctx.memory(|m| m.focused()), Some(focused), "Height keeps the keyboard while typing");
            }
        };
        type_height(&mut h);
        h.key_press(egui::Key::Escape);
        crate::window_rig::frames(&mut h, 3);
        assert_eq!((rows(h.state()), h.state().session.undo_depth()), (before.clone(), undo), "Escape discards the draft");

        h.get_by_role_and_label(Role::SpinButton, "Height:").click();
        crate::window_rig::frames(&mut h, 2);
        type_height(&mut h);
        h.key_press(egui::Key::Enter);
        crate::window_rig::frames(&mut h, 3);
        let mut expected = before.clone();
        expected[row] = (Some(56.0), rule);
        assert_eq!((rows(h.state()), h.state().session.undo_depth()), (expected, undo + 1), "only the selected row changes");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(rows(h.state()), before, "one Undo restores the original row height and rule");
    }
}

pub(crate) const RIBBON_HALF_PAGE: doc4me_doc::para::RelSize = doc4me_doc::para::RelSize { from: doc4me_doc::para::SizeFrom::Page, pct: 50_000 };

pub(crate) fn ribbon_sized_object(picture: bool, relative: bool) -> Harness {
    let mut doc = doc4me_doc::Document::from_text("Anchor");
    doc.last_section.page_w = 600.0;
    doc.last_section.page_h = 800.0;
    let mut a = WordApp::new(Session::new(doc), crate::Services::default());
    a.run("file.options", json!({"units": "points"})).unwrap();
    if picture {
        a.run("insert.picture", json!({"data": png_data()})).unwrap();
    } else {
        a.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    }
    a.run("picture.size", json!({"width": 100.0, "height": 50.0, "lockAspect": false})).unwrap();
    a.run("arrange.bounds", json!({"page": 0, "x": 72.0, "y": 100.0})).unwrap();
    if relative {
        let (at, _) = doc4me_engine::cmd::objects::selected(&a.session).unwrap();
        let para = a.session.doc.para_mut(at.story, &at.path).unwrap();
        let float = para.objects.first_mut().unwrap().float_mut().unwrap();
        float.wrap = doc4me_doc::para::Wrap::InFrontOfText;
        float.rel_w = Some(RIBBON_HALF_PAGE);
        float.rel_h = Some(RIBBON_HALF_PAGE);
        para.touch();
        a.session.touch();
    }
    tab_harness(a, if picture { "Picture Format" } else { "Shape Format" })
}

pub(crate) fn ribbon_drawing_state(h: &mut Harness) -> ((f32, f32), [Option<doc4me_doc::para::RelSize>; 2]) {
    let session = &mut h.state_mut().session;
    let (at, object) = doc4me_engine::cmd::objects::selected(session).unwrap();
    let (_, _, float) = object.frame().unwrap();
    let rect = session.layout().object(&at, session.page_hint).unwrap().rect;
    ((rect.w, rect.h), [float.rel_w, float.rel_h])
}

pub(crate) fn assert_ribbon_drawing_size(h: &Harness, (width, height): (f32, f32)) {
    use egui::accesskit::Role;
    for (field, points) in [("Width:", width), ("Height:", height)] {
        let node = h.get_by_role_and_label(Role::SpinButton, field);
        assert_eq!(node.accesskit_node().numeric_value(), Some(f64::from(points)), "{field}");
    }
}

pub(crate) fn type_ribbon_width(h: &mut Harness) {
    use egui::accesskit::Role;
    h.get_by_role_and_label(Role::SpinButton, "Width:").click();
    crate::window_rig::frames(h, 2);
    h.get_by_role_and_label(Role::SpinButton, "Width:").type_text("150 pt");
    crate::window_rig::frames(h, 2);
    h.key_press(egui::Key::Enter);
    crate::window_rig::frames(h, 3);
}

#[test]
fn shape_ribbon_shows_drawn_size_and_commits_one_side() {
    let mut h = ribbon_sized_object(false, true);
    let before = ((300.0, 400.0), [Some(RIBBON_HALF_PAGE); 2]);
    assert_eq!(object_size(h.state()), Some((100.0, 50.0)));
    assert_eq!(ribbon_drawing_state(&mut h), before);
    assert_ribbon_drawing_size(&h, before.0);

    let undo = h.state().session.undo_depth();
    type_ribbon_width(&mut h);
    assert_eq!(ribbon_drawing_state(&mut h), ((150.0, 400.0), [None, Some(RIBBON_HALF_PAGE)]));
    assert_ribbon_drawing_size(&h, (150.0, 400.0));
    assert_eq!(h.state().session.undo_depth(), undo + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(ribbon_drawing_state(&mut h), before);
    assert_ribbon_drawing_size(&h, before.0);

    let fixed = ribbon_sized_object(false, false);
    assert_ribbon_drawing_size(&fixed, (100.0, 50.0));
}

#[test]
fn picture_ribbon_shows_drawn_size_and_locks_its_proportions() {
    let mut h = ribbon_sized_object(true, true);
    let before = ((300.0, 400.0), [Some(RIBBON_HALF_PAGE); 2]);
    assert_eq!(object_size(h.state()), Some((100.0, 50.0)));
    assert_eq!(ribbon_drawing_state(&mut h), before);
    assert_ribbon_drawing_size(&h, before.0);

    let undo = h.state().session.undo_depth();
    type_ribbon_width(&mut h);
    assert_eq!(ribbon_drawing_state(&mut h), ((150.0, 200.0), [None, None]));
    assert_ribbon_drawing_size(&h, (150.0, 200.0));
    assert_eq!(h.state().session.undo_depth(), undo + 1);
    h.state_mut().run("edit.undo", json!({})).unwrap();
    crate::window_rig::frames(&mut h, 2);
    assert_eq!(ribbon_drawing_state(&mut h), before);
    assert_ribbon_drawing_size(&h, before.0);
}

/// Insert › Page Break on the ribbon leaves the caret at the start of the new page with
/// the page still holding the keyboard, so typing goes on there at once.
#[test]
fn typing_right_after_the_page_break_button_goes_on_the_new_page() {
    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Short paragraph.")), crate::Services::default());
    app.run("caret.docEnd", json!({})).unwrap();
    let mut h = tab_harness(app, "Insert");
    h.state_mut().canvas.want_focus = true;
    crate::window_rig::frames(&mut h, 4);
    click_button(&mut h, "Page Break");
    let focus = h.state().session.sel.focus.clone();
    assert_eq!(focus, doc4me_doc::Pos::body(2, 0), "the caret starts the paragraph after the break");
    assert_eq!(h.state_mut().session.layout().caret(&focus).map(|c| c.page), Some(1), "on the new page");
    assert!(h.state().canvas.focused, "the page keeps the keyboard");
    h.event(egui::Event::Text("Page two".into()));
    crate::window_rig::frames(&mut h, 2);
    let text = h.state().session.doc.plain_text(doc4me_doc::StoryRef::Body);
    assert_eq!(text.trim_end_matches(['\r', '\n']), format!("Short paragraph.\n{}\nPage two", doc4me_doc::para::PAGE_BREAK));
}

#[test]
fn picture_format_offers_multi_picture_commands_for_a_shape_first_selection() {
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    app.run("insert.picture", json!({"data": png_data()})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    app.run("caret.docStart", json!({})).unwrap();
    app.run("select.addObject", json!({"index": 1})).unwrap();
    assert!(!contextual_tabs(&app.session).contains(&"Picture Format"));
    app.run("select.addObject", json!({"index": 0})).unwrap();
    let tabs = contextual_tabs(&app.session);
    assert!(tabs.contains(&"Picture Format") && tabs.contains(&"Shape Format"));
    let mut h = tab_harness(app, "Picture Format");
    let border = h.get_by_role_and_label(Role::Button, "Picture border");
    assert!(!border.accesskit_node().is_disabled());
    assert!(h.query_by_role_and_label(Role::Button, "Change Picture").is_none());
    assert!(h.query_by_label("Crop").is_none());
    h.get_by_role_and_label(Role::Button, "Picture border").click();
    crate::window_rig::frames(&mut h, 3);
    assert!(h.query(By::new().label_contains("Thin")).is_some(), "the Picture Border menu can be opened");
}

#[test]
fn picture_format_offers_border_for_a_shape_first_text_range() {
    use doc4me_doc::Pos;
    use egui::accesskit::Role;

    let mut app = WordApp::new(Session::new(doc4me_doc::Document::from_text("Lead ")), crate::Services::default());
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("insert.shape", json!({"kind": "rectangle"})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("insert.picture", json!({"data": png_data()})).unwrap();
    app.run("caret.docEnd", json!({})).unwrap();
    app.run("text.insert", json!({"text": " tail"})).unwrap();
    let focus = app.session.doc.end_of(doc4me_doc::StoryRef::Body);
    app.run("select.range", json!({"anchor": Pos::body(0, 0), "focus": focus})).unwrap();

    assert!(app.session.also_selected.is_empty());
    let tabs = contextual_tabs(&app.session);
    assert!(tabs.contains(&"Picture Format") && tabs.contains(&"Shape Format"));
    let mut h = tab_harness(app, "Picture Format");
    assert!(!h.get_by_role_and_label(Role::Button, "Picture border").accesskit_node().is_disabled());
    assert!(h.query_by_role_and_label(Role::Button, "Change Picture").is_none());
    assert!(h.query_by_label("Crop").is_none());
    h.get_by_role_and_label(Role::Button, "Picture border").click();
    crate::window_rig::frames(&mut h, 3);
    assert!(h.query(By::new().label_contains("Thin")).is_some(), "the Picture Border menu can be opened");
}

/// #4281: the Numbering drop-down lists "a. b. c." and applies it, then switching to another
/// preset changes the list instead of turning it off.
#[test]
fn the_numbering_menu_offers_a_dot_b_dot_c_dot() {
    use egui_kittest::kittest::{By, Queryable};
    let item = |label: &'static str| By::new().label_contains(label);
    let mut a = crate::WordApp::new(Session::new(doc4me_doc::Document::new()), crate::Services::default());
    a.run("text.insert", json!({"text": "One"})).unwrap();
    let mut h = app_harness(a, vec2(2560.0, 900.0));
    let label = |h: &mut egui_kittest::Harness<'_, crate::WordApp>| {
        let l = h.state_mut().session.layout();
        l.pages.iter().flat_map(|p| &p.items).find_map(|i| match i {
            doc4me_layout::Placed::Lines { para, l0: 0, .. } => para.label.as_ref().map(|lb| lb.text.clone()),
            _ => None,
        })
    };
    h.query_all(By::new().role(egui::accesskit::Role::Button).label("Numbering options")).last().expect("the Numbering arrow").click();
    crate::window_rig::frames(&mut h, 3);
    for want in ["1. 2. 3.", "a) b) c)", "a. b. c.", "i. ii. iii."] {
        assert!(h.query(item(want)).is_some(), "the menu lists {want}");
    }
    h.get(item("a. b. c.")).click();
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(label(&mut h).as_deref(), Some("a."));
    h.query_all(By::new().role(egui::accesskit::Role::Button).label("Numbering options")).last().expect("the Numbering arrow").click();
    crate::window_rig::frames(&mut h, 3);
    h.get(item("A. B. C.")).click();
    crate::window_rig::frames(&mut h, 3);
    assert_eq!(label(&mut h).as_deref(), Some("A."), "another preset changes the list");
}
