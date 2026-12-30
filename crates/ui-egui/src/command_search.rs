//! The command search (Alt+Q): every command by name, run as the ribbon runs it. A command that needs
//! more than its name opens where that is given.

use egui::{Ui, vec2};
use serde_json::json;

use crate::WordApp;

/// Commands that other parts of the program and scripts work with. Alone they do nothing one can see:
/// they answer a question, or need what only a box or a place on the page can give, which has a
/// command of its own.
const NOT_LISTED: [&str; 76] = [
    "arrange.copyTo",
    "caret.set",
    "design.themes",
    "document.inspect",
    "document.layout",
    "document.paragraph",
    "document.setText",
    "document.text",
    "draw.erase",
    "draw.removePen",
    "draw.stroke",
    "edit.clipboardItems",
    "edit.dropText",
    "edit.undoHistory",
    "edit.undoTo",
    "equation.deleteSurrounding",
    "equation.gallery",
    "equation.get",
    "equation.insertStructure",
    "equation.insertSymbol",
    "equation.set",
    "equation.structure",
    "equation.structureActions",
    "equation.type",
    "fields.selected",
    "file.copyFile",
    "file.findFiles",
    "file.strictReport",
    "font.list",
    "font.remove",
    "format.state",
    "hf.hidePageNumber",
    "hf.pageNumberState",
    "hf.state",
    "insert.autoText",
    "insert.autoTextComplete",
    "layout.pageNumberPosition",
    "layout.section",
    "link.targets",
    "outline.level",
    "outline.showLevel",
    "outline.state",
    "para.align",
    "readAloud.speed",
    "readAloud.status",
    "review.issues",
    "review.suggestions",
    "review.translateDocument",
    "select.addObject",
    "select.dragUnit",
    "select.range",
    "select.text",
    "shape.change",
    "smartArt.items",
    "smartArt.layout",
    "stamp.delete",
    "stamp.import",
    "stamp.options",
    "stamp.rename",
    "styles.inspect",
    "styles.inspectorClear",
    "styles.list",
    "table.fitColumn",
    "table.insertAt",
    "table.moveDrag",
    "table.resizeDrag",
    "table.selectAt",
    "text.insert",
    "text.typeCode",
    "view.readColumnWidth",
    "view.readLayout",
    "view.readLineSpacing",
    "view.readPageColor",
    "view.readTextSize",
    "view.state",
    "view.stylesPaneDock",
];

/// Whether the search offers a command.
pub(crate) fn listed(id: &str) -> bool {
    !NOT_LISTED.contains(&id)
}

/// Where a command that needs more than its name is worked.
enum Place {
    /// A File page; for Options, with its pane.
    File(&'static str, &'static str),
    /// Another command, which shows it.
    Command(&'static str),
    /// The menu of a ribbon button, by the button's command.
    Menu(&'static str),
    Tab(&'static str),
    Dialog(&'static str),
}

fn place(app: &WordApp, id: &'static str) -> Option<Place> {
    Some(match id {
        "file.exportPdf" | "file.exportPng" | "file.exportJpeg" => Place::File("export", ""),
        "file.newFromTemplate" | "file.listTemplates" => Place::File("new", ""),
        "file.saveTemplate" => Place::Command("ui.saveAsTemplate"),
        "file.privacyOptions" | "file.embedFonts" => Place::File("options", "save"),
        "file.setAuthor" => Place::File("options", "general"),
        "review.language.preferred" | "proof.installPack" | "proof.removePack" => Place::File("options", "language"),
        "para.style" => Place::Menu(id),
        "format.charStyle" | "styles.addToGallery" => Place::Command("styles.pane"),
        "references.list" => Place::Command("ui.listsPane"),
        // Without a word that isn't in the dictionary.
        "review.applySuggestion" => Place::Command("review.spelling"),
        "review.reply" | "review.editComment" | "review.resolveComment" => Place::Command("view.commentsPane"),
        "tools.updateStyles" if app.session.doc.settings.attached_template.is_none() => Place::Command("tools.templates"),
        "list.multilevelPreset" => Place::Menu("para.multilevel"),
        "stamp.save" => Place::Menu("insert.stamp"),
        "design.styleSet" => Place::Tab("Design"),
        "wordArt.style" | "wordArt.transform" | "table.style" | "picture.iconColor" | "smartArt.colors" => Place::Menu(id),
        "picture.altText" | "object.altText" => Place::Command("view.altTextPane"),
        "picture.change" => Place::Command("ui.changePicture"),
        "picture.save" => Place::Command("ui.savePicture"),
        "chart.format" => Place::Tab("Chart Design"),
        // The caret isn't on a word that is marked.
        "review.addToDictionary" if !doc4me_engine::cmd::review::on_issue(&app.session) => Place::Command("review.spelling"),
        _ => return None,
    })
}

/// Commands that alone only answer what is set, for the boxes that show it: found here, they open those.
fn shown_by(id: &str) -> Option<Place> {
    Some(match id {
        "arrange.bounds" | "shape.size" | "picture.size" => Place::Dialog("objectSize"),
        "picture.crop" => Place::Command("ui.crop"),
        "equation.functions" => Place::Dialog("mathFunctions"),
        "file.info" | "file.properties" | "file.inspect" | "file.compatibility" | "file.versions" => Place::File("info", ""),
        "file.privacy" | "file.fontEmbedding" => Place::File("options", "save"),
        "file.share" => Place::File("export", ""),
        "proof.packs" => Place::File("options", "language"),
        "view.interfaceTheme" => Place::File("options", "general"),
        "view.numeral" => Place::File("options", "display"),
        "hf.position" | "layout.differentFirstPage" | "layout.documentGrid" | "layout.sectionRtl" | "layout.verticalAlign" => {
            Place::Dialog("pageSetup")
        }
        "layout.pageNumberFormat" => Place::Dialog("pageNumbers"),
        "references.lists" => Place::Command("ui.listsPane"),
        "review.changes" => Place::Command("view.reviewingPane"),
        "review.comments" => Place::Command("view.commentsPane"),
        "table.modifyStyle" => Place::Dialog("modifyTableStyle"),
        _ => return None,
    })
}

/// A command run with nothing said goes where the rest is given, if it has such a place.
pub(crate) fn open_place(app: &mut WordApp, id: &str) -> Option<Result<serde_json::Value, String>> {
    let id = app.session.registry.get(id).map(|c| c.id)?;
    let place = place(app, id)?;
    Some(open(app, place).map(|_| json!({"pending": id})))
}

fn open(app: &mut WordApp, place: Place) -> Result<serde_json::Value, String> {
    match place {
        Place::File(page, "") => app.run("ui.backstage", json!({"value": true, "page": page})),
        Place::File(page, pane) => app.run("ui.backstage", json!({"value": true, "page": page, "pane": pane})),
        // A pane that is open stays open.
        Place::Command(command) if command.starts_with("view.") || command == "ui.listsPane" => app.run(command, json!({"value": true})),
        Place::Command(command) => app.run(command, json!({})),
        Place::Menu(command) => {
            // Where the ribbon doesn't show the gallery, the pane has the styles.
            if !crate::keytips::open_list_of(app, command) && command == "para.style" {
                return app.run("view.stylesPane", json!({"value": true}));
            }
            Ok(json!({"menu": command}))
        }
        Place::Tab(tab) => app.run("ui.tab", json!({ "tab": tab })),
        Place::Dialog(name) => app.run("ui.dialog", json!({ "name": name })),
    }
}

/// Runs a command found here. One that is a menu on the ribbon opens there: alone it would fail, or
/// put in the first thing the menu offers.
fn run(app: &mut WordApp, id: &str) {
    if let Some(place) = shown_by(id) {
        let _ = open(app, place);
    } else if !crate::keytips::open_menu(app, id) {
        let _ = app.run(id, json!({}));
    }
}

/// What Search Commands lists before anything is typed.
const SEARCH_SUGGESTIONS: [&str; 5] = ["insert.table", "insert.picture", "review.spelling", "review.wordCount", "file.print"];

/// Whether a command has every word of `query` in its name (as shown or in English), its id or its place on the ribbon.
pub(crate) fn finds(c: &doc4me_engine::CommandSpec, query: &str) -> bool {
    let english = format!("{}\n{}\n{}", c.id, c.label, c.location).to_lowercase();
    let shown = crate::i18n::lowercase(&format!("{}\n{}", tl!(c.label), crate::i18n::location(c.location)));
    query.split_whitespace().all(|w| english.contains(&w.to_lowercase()) || shown.contains(&crate::i18n::lowercase(w)))
}

/// Search Commands: the commands matching what is typed, and Find in the document. The arrow keys
/// and Tab choose a row and Enter runs it; the first command that can run now starts chosen.
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui, query: &mut String) -> bool {
    use egui::{Key, Modifiers};
    let (down, up, enter) = ui.input_mut(|i| {
        let mut pressed = |key| i.consume_key(Modifiers::NONE, key);
        let (down, up, enter) = (pressed(Key::ArrowDown), pressed(Key::ArrowUp), pressed(Key::Enter));
        // Tab goes on to the commands found, as Down does: the box has the keyboard all the time.
        // Shift+Tab is asked for first, as a plain Tab matches it too.
        let up = i.consume_key(Modifiers::SHIFT, Key::Tab) || up;
        (i.consume_key(Modifiers::NONE, Key::Tab) || down, up, enter)
    });
    let r = ui.add(crate::widgets::text_line(query).hint_text(tl!("Type a command, e.g. \"insert table\"")).desired_width(380.0));
    crate::widgets::name_field(&r, tl!("Search Commands"));
    // Asked for again every frame, it would cut short what an input method is composing.
    if !r.has_focus() {
        r.request_focus();
    }
    let q = query.to_lowercase();
    let localized_q = crate::i18n::lowercase(query);
    let reg = app.session.registry.clone();
    let mut hits: Vec<&doc4me_engine::CommandSpec> = if q.trim().is_empty() {
        ui.label(egui::RichText::new(tl!("Suggested")).small().weak());
        SEARCH_SUGGESTIONS.iter().filter_map(|id| reg.get(id)).collect()
    } else {
        reg.all().iter().filter(|c| listed(c.id)).filter(|c| finds(c, query)).collect()
    };
    // An exact command ID ("insert table" for insert.table) and common Insert actions come above
    // broad matches on the Insert location, even when additional commands are registered; then
    // the commands with the text in their name, before those with it in their place or id.
    let (typed, typed_localized) = (q.trim(), localized_q.trim());
    hits.sort_by_cached_key(|c| {
        let named = |has: fn(&str, &str) -> bool| has(&c.label.to_lowercase(), typed) || has(&crate::i18n::lowercase(tl!(c.label)), typed_localized);
        if c.id.eq_ignore_ascii_case(typed) || c.id.replace('.', " ").eq_ignore_ascii_case(typed) {
            0
        } else if typed == "insert" && matches!(c.id, "insert.table" | "insert.picture" | "insert.shape") {
            1
        } else if named(|name, typed| name == typed) {
            2
        } else if named(|name, typed| name.contains(typed)) {
            3
        } else {
            4
        }
    });
    hits.truncate(15);
    let find = query.trim().to_string();
    let rows = hits.len() + usize::from(!find.is_empty());
    let usable: Vec<bool> = hits.iter().map(|c| crate::widgets::enabled(app, c.id)).collect();
    // The chosen row, kept while the text stays the same.
    let key = ui.scope_id().with("chosen_command");
    let kept = ui.data(|d| d.get_temp::<(String, usize)>(key)).filter(|(q, _)| q == query).map(|(_, at)| at);
    let mut at = kept.unwrap_or_else(|| usable.iter().position(|on| *on).unwrap_or(hits.len()));
    if down {
        at = at.saturating_add(1);
    }
    if up {
        at = at.saturating_sub(1);
    }
    at = at.min(rows.saturating_sub(1));
    ui.data_mut(|d| d.insert_temp(key, (query.clone(), at)));
    let mut chosen = (enter && rows > 0).then_some(at);
    for (row, (c, on)) in hits.iter().zip(&usable).enumerate() {
        let sc = crate::widgets::shortcut_text(app, c.id);
        let label = format!("{}   —   {}", tl!(c.label), crate::i18n::location(c.location));
        if ui.add_enabled(*on, crate::widgets::menu_row(label, sc).selected(row == at).min_size(vec2(380.0, 0.0))).clicked() {
            chosen = Some(row);
        }
    }
    if !find.is_empty() {
        let label = crate::i18n::fmt(tl!("Find “{text}” in the document"), &[("text", &find)]);
        if ui.add(egui::Button::new(label).selected(at == hits.len()).truncate().min_size(vec2(380.0, 0.0))).clicked() {
            chosen = Some(hits.len());
        }
    }
    let Some(row) = chosen else { return ui.input(|i| i.key_pressed(Key::Escape)) };
    match hits.get(row) {
        Some(_) if !usable.get(row).copied().unwrap_or(false) => false,
        Some(c) => {
            run(app, c.id);
            true
        }
        None => {
            crate::panes::find_in_navigation(app, &find);
            true
        }
    }
}
