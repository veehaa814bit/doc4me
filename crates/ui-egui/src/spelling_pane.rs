//! Review › Spelling & Grammar: the pane that walks through the issues one at a time.
//!
//! `review.spelling` selects the next issue; this pane shows it in its sentence with what can be
//! done about it. Scripts and agents get the command's result instead (`WordApp::execute`).

use doc4me_engine::Selection;
use egui::Ui;
use serde_json::{Value, json};

use crate::WordApp;
use crate::panes::header;
use crate::theme::{Tokens, regular, semibold};
use crate::widgets::{icon_button, text_line};

/// Characters of the sentence shown on each side of the flagged words.
const CONTEXT: usize = 90;
/// Longest typed replacement, characters.
const MAX_TYPED: usize = 1024;

/// The issue the pane is on.
#[derive(Clone, Debug)]
pub struct SpellingForm {
    issue: Value,
    /// The words typed for Change.
    replacement: String,
    message: String,
    before: String,
    after: String,
    /// The Change to box is open.
    manual: bool,
    document: u64,
    selection: Selection,
}

/// What the user asked for in one pass; it runs once the pane is drawn.
enum Ask {
    CheckAgain,
    ReadAloud,
    Change(String),
    Type(String),
    AddToAutoCorrect(String),
    AutoCorrectOptions,
    IgnoreOnce,
    IgnoreAll,
    AddToDictionary,
}

fn stale() -> String {
    tl!("The document or selection changed. Check again to continue.").to_string()
}

impl SpellingForm {
    /// The form for what `review.spelling` returned.
    pub fn new(app: &WordApp, issue: Value) -> Self {
        let replacement = issue["suggestions"].get(0).and_then(Value::as_str).unwrap_or("").to_string();
        let (a, b) = app.session.sel.ordered();
        let text = |p: &doc4me_doc::Pos| app.session.doc.para_at(p).map(|p| p.text.as_str()).unwrap_or("");
        let before = text(&a).get(..a.off).unwrap_or("").rsplit(['.', '!', '?']).next().unwrap_or("").trim_start();
        let mut before: Vec<char> = before.chars().rev().take(CONTEXT).collect();
        before.reverse();
        let after = text(&b).get(b.off..).unwrap_or("").split_inclusive(['.', '!', '?']).next().unwrap_or("");
        Self {
            issue,
            replacement,
            message: String::new(),
            before: before.into_iter().collect(),
            after: after.chars().take(CONTEXT).collect(),
            manual: false,
            document: app.session.document_id(),
            selection: app.session.sel.clone(),
        }
    }

    /// The words offered instead of the flagged ones.
    pub(crate) fn suggestions(&self) -> Vec<String> {
        self.issue["suggestions"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_string).collect()
    }

    fn done(&self) -> bool {
        self.issue["done"] == true
    }

    /// The issue is still there, and still what is selected.
    fn current(&self, app: &mut WordApp) -> bool {
        self.document == app.session.document_id()
            && self.selection == app.session.sel
            && app.session.run("review.suggestions", &json!({})).ok().as_ref() == Some(&self.issue)
    }

    fn next(&mut self, app: &mut WordApp, wrap: bool) {
        match app.execute("review.spelling", json!({"wrap": wrap})) {
            Ok(issue) => *self = Self::new(app, issue),
            Err(e) => self.message = e,
        }
    }

    /// Run `command` on the issue, then go to the next one.
    fn act(&mut self, app: &mut WordApp, command: Option<(&str, Value)>) {
        if !self.current(app) {
            self.message = stale();
            return;
        }
        if let Some((command, params)) = command
            && let Err(e) = app.run(command, params)
        {
            self.message = e;
            return;
        }
        self.next(app, false);
    }
}

/// The pane's body, in [`crate::panes::dock`].
pub fn show(app: &mut WordApp, ui: &mut Ui) {
    // The form leaves the app while the body runs, so the body can run commands.
    let Some(mut form) = app.spelling.take() else { return };
    // Another document came to the front: this check was the other one's.
    if form.document != app.session.document_id() || header(ui, "Spelling & Grammar") {
        app.canvas.want_focus = true;
        return;
    }
    let ask = egui::ScrollArea::vertical().show(ui, |ui| body(ui, &mut form)).inner;
    if let Some(ask) = ask {
        run(app, &mut form, ask);
    }
    app.spelling = Some(form);
}

fn body(ui: &mut Ui, form: &mut SpellingForm) -> Option<Ask> {
    let mut ask = None;
    if form.done() {
        ui.label(tl!("The spelling and grammar check is complete."));
        if ui.button(tl!("Check Again")).clicked() {
            ask = Some(Ask::CheckAgain);
        }
        return ask;
    }
    let t = Tokens::get(ui.ctx());
    let spelling = form.issue["kind"] == "spelling";
    let heading = ui.label(egui::RichText::new(if spelling { tl!("Spelling") } else { tl!("Grammar") }).font(semibold(14.0)));
    if let Some(lang) = form.issue["lang"].as_str().filter(|l| !l.is_empty()) {
        heading.on_hover_text(lang);
    }
    let message =
        if spelling { tl!("Not in Dictionary").to_string() } else { crate::i18n::proof_message(form.issue["message"].as_str().unwrap_or("")) };
    ui.label(egui::RichText::new(message).weak());
    ui.add_space(4.0);

    let flagged = form.issue["text"].as_str().unwrap_or("").to_string();
    let mut job = egui::text::LayoutJob::default();
    let plain = egui::TextFormat { font_id: regular(13.0), color: t.text, ..Default::default() };
    let marked = egui::TextFormat {
        font_id: semibold(13.0),
        color: t.text,
        underline: egui::Stroke::new(1.5, if spelling { t.red } else { t.blue }),
        ..Default::default()
    };
    job.append(&form.before, 0.0, plain.clone());
    job.append(&flagged, 0.0, marked);
    job.append(&form.after, 0.0, plain);
    job.wrap.max_width = ui.available_width();
    ui.label(job);
    if ui.button(tl!("Read Aloud")).clicked() {
        ask = Some(Ask::ReadAloud);
    }
    ui.separator();

    ui.label(egui::RichText::new(tl!("Suggestions")).weak());
    let suggestions = form.suggestions();
    if suggestions.is_empty() {
        ui.label(egui::RichText::new(tl!("(no suggestions)")).italics());
    }
    for (k, s) in suggestions.iter().enumerate() {
        ui.push_id(k, |ui| {
            ui.horizontal(|ui| {
                if ui.button(s).clicked() {
                    ask = Some(Ask::Change(s.clone()));
                }
                let more = icon_button(ui, "more", tl!("More options"));
                egui::Popup::menu(&more).show(crate::rtl::inside(|ui| {
                    if ui.button(tl!("Change…")).clicked() {
                        ask = Some(Ask::Type(s.clone()));
                        ui.close();
                    }
                    if spelling && ui.button(tl!("Add to AutoCorrect")).clicked() {
                        ask = Some(Ask::AddToAutoCorrect(s.clone()));
                        ui.close();
                    }
                    if ui.button(tl!("AutoCorrect Options…")).clicked() {
                        ask = Some(Ask::AutoCorrectOptions);
                        ui.close();
                    }
                }));
            });
        });
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        if ui.button(tl!("Ignore Once")).clicked() {
            ask = Some(Ask::IgnoreOnce);
        }
        if spelling && ui.button(tl!("Ignore All")).clicked() {
            ask = Some(Ask::IgnoreAll);
        }
        if spelling && ui.button(tl!("Add to Dictionary")).clicked() {
            ask = Some(Ask::AddToDictionary);
        }
        if suggestions.is_empty() && !form.manual && ui.button(tl!("Change…")).clicked() {
            ask = Some(Ask::Type(flagged.clone()));
        }
    });

    if form.manual {
        ui.add_space(4.0);
        let label = ui.label(tl!("Change to:"));
        let r = ui.add(text_line(&mut form.replacement).char_limit(MAX_TYPED).desired_width(f32::INFINITY)).labelled_by(label.id);
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button(tl!("Change")).clicked() || enter {
            ask = Some(Ask::Change(form.replacement.clone()));
        }
    }
    if !form.message.is_empty() {
        ui.add_space(4.0);
        ui.colored_label(t.red, crate::i18n::refusal(&form.message));
        if ui.button(tl!("Check Again")).clicked() {
            ask = Some(Ask::CheckAgain);
        }
    }
    ask
}

fn run(app: &mut WordApp, form: &mut SpellingForm, ask: Ask) {
    match ask {
        Ask::CheckAgain => form.next(app, true),
        Ask::Change(text) => form.act(app, Some(("review.applySuggestion", json!({"text": text})))),
        Ask::Type(text) => {
            form.replacement = text;
            form.manual = true;
        }
        Ask::IgnoreOnce => form.act(app, None),
        Ask::IgnoreAll => form.act(app, Some(("review.ignoreAll", json!({})))),
        Ask::AddToDictionary => form.act(app, Some(("review.addToDictionary", json!({})))),
        Ask::AutoCorrectOptions => app.dialog = crate::dialogs::Dialog::open("autoCorrect", app),
        Ask::ReadAloud | Ask::AddToAutoCorrect(_) if !form.current(app) => form.message = stale(),
        Ask::ReadAloud => {
            if let Err(e) = app.run("review.readAloud", json!({})) {
                form.message = e;
            }
        }
        Ask::AddToAutoCorrect(to) => {
            let from = form.issue["text"].as_str().unwrap_or("").to_string();
            match app.run("tools.autocorrect", json!({"add": {"from": from, "to": to}})) {
                Ok(_) => form.act(app, Some(("review.applySuggestion", json!({"text": to})))),
                Err(e) => form.message = e,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use doc4me_doc::Document;
    use doc4me_engine::Session;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    use super::*;
    use crate::Services;

    fn harness(text: &str) -> Harness<'static, WordApp> {
        let mut app = WordApp::new(Session::new(Document::from_text(text)), Services::default());
        app.run("review.spelling", json!({})).unwrap();
        let mut h = Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            app,
        );
        h.run_steps(6);
        h
    }

    fn click(h: &mut Harness<'static, WordApp>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(4);
    }

    fn text(h: &Harness<'static, WordApp>) -> String {
        h.state().session.doc.body[0].as_para().unwrap().text.clone()
    }

    #[test]
    fn a_suggestion_changes_the_word_and_the_check_goes_on() {
        let mut h = harness("I recieve a lettre today.");
        let form = h.state().spelling.clone().expect("the pane is open");
        assert_eq!((form.before.as_str(), form.after.as_str()), ("I ", " a lettre today."));
        click(&mut h, "receive");
        assert_eq!(text(&h), "I receive a lettre today.");
        assert_eq!(h.state().spelling.as_ref().unwrap().issue["text"], "lettre", "the next word");
        h.state_mut().run("edit.undo", json!({})).unwrap();
        assert_eq!(text(&h), "I recieve a lettre today.");
    }

    #[test]
    fn ignore_once_reaches_the_end_and_the_check_can_start_again() {
        let mut h = harness("I recieve mail.");
        click(&mut h, "Ignore Once");
        assert!(h.state().spelling.as_ref().unwrap().done());
        assert_eq!(text(&h), "I recieve mail.");
        click(&mut h, "Check Again");
        assert_eq!(h.state().spelling.as_ref().unwrap().issue["text"], "recieve");
        h.get_by_label("Close").click();
        h.run_steps(3);
        assert!(h.state().spelling.is_none());
    }

    #[test]
    fn a_moved_selection_is_refused_and_a_script_opens_no_pane() {
        let mut h = harness("I recieve mail.");
        h.state_mut().run("caret.set", json!({"pos": doc4me_doc::Pos::body(0, 0)})).unwrap();
        h.run_steps(2);
        click(&mut h, "receive");
        assert_eq!(text(&h), "I recieve mail.");
        assert_eq!(h.state().spelling.as_ref().unwrap().message, "The document or selection changed. Check again to continue.");
        let mut app = WordApp::new(Session::new(Document::from_text("I recieve mail.")), Services::default());
        app.execute("review.spelling", json!({})).unwrap();
        assert!(app.spelling.is_none());
    }
}
