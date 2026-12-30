//! What the chosen printer's driver offers for a job beside paper, copies and two-sided printing: the tray, the kind of
//! paper, the quality. A CUPS queue lists its options, shown on the Print page for the next job; on Windows the button
//! opens the driver's own window.

use crate::WordApp;
use crate::printer_papers::Asked;
use crate::theme::Tokens;
use crate::widgets::SteadyPick as _;
use egui::Ui;
use serde_json::{Value, json};
use std::collections::BTreeMap;

/// One option of a printer's driver and its choices.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DriverOption {
    /// The driver's word for it (`InputSlot`).
    pub key: String,
    /// Its name, to show ("Paper tray").
    pub label: String,
    /// The driver's group it is in; may be empty.
    pub group: String,
    /// The driver's word and the name of each choice.
    pub choices: Vec<(String, String)>,
    /// The choice the printer uses by itself.
    pub default: String,
}

/// The options of a printer by its name. May take a while: it is asked on a thread of its own.
pub type Ask = fn(&str) -> Vec<DriverOption>;

/// Opens the driver's own settings window for a printer by its name.
pub type OpenWindow = fn(&str) -> Result<(), String>;

/// The chosen printer's options and what the next job asks for.
#[derive(Default)]
pub struct Properties {
    asked: Asked<DriverOption>,
    /// Only choices that differ from the printer's own; a job is sent with these.
    chosen: BTreeMap<String, String>,
    /// Why the driver's window didn't open.
    failed: Option<String>,
}

impl Properties {
    /// Start over: the choices were for one job, or for a visit to the Print page.
    pub(crate) fn forget(&mut self) {
        self.chosen.clear();
        self.failed = None;
    }

    fn update(&mut self, printer: &str, again: bool, ask: Option<Ask>, ctx: Option<&egui::Context>) {
        if self.asked.update(printer, again, ask, ctx) {
            self.forget();
        }
        let list = self.asked.list();
        self.chosen.retain(|key, value| list.iter().any(|o| o.key == *key && o.default != *value && o.choices.iter().any(|(word, _)| word == value)));
    }

    /// What the next job on `printer` asks for, in the driver's order.
    pub(crate) fn for_job(&self, printer: &str) -> Vec<(String, String)> {
        if !self.asked.is_of(printer) {
            return Vec::new();
        }
        self.asked.list().iter().filter_map(|o| Some((o.key.clone(), self.chosen.get(&o.key)?.clone()))).collect()
    }

    fn value<'a>(&'a self, option: &'a DriverOption) -> &'a str {
        self.chosen.get(&option.key).unwrap_or(&option.default)
    }

    fn choose(&mut self, option: &DriverOption, value: &str) {
        if option.default == value {
            self.chosen.remove(&option.key);
        } else {
            self.chosen.insert(option.key.clone(), value.to_owned());
        }
    }
}

fn update(app: &mut WordApp, ctx: Option<&egui::Context>) {
    let ask = app.services.printer_options;
    app.printing.properties.update(&app.printing.settings.printer, false, ask, ctx);
}

/// `ui.printProperties`: the options of the chosen printer, and `choices` for the next job. Never opens a window.
pub(crate) fn command(app: &mut WordApp, params: &Value) -> Result<Value, String> {
    if app.services.print_native.is_none() {
        return Err("printer properties are unavailable here".into());
    }
    let object = params.as_object().ok_or("printer properties must be an object")?;
    if object.keys().any(|key| key != "choices") {
        return Err("unknown printer property; use choices".into());
    }
    let printer = app.printing.settings.printer.clone();
    if printer.is_empty() {
        return Err("choose a printer with ui.printSettings first".into());
    }
    update(app, None);
    if let Some(choices) = object.get("choices") {
        let choices = choices.as_object().ok_or("choices must be an object of option and choice")?;
        if app.printing.busy() {
            return Err("wait for the active print submission before changing settings".into());
        }
        // All or nothing: a wrong one changes none.
        let list = app.printing.properties.asked.list().to_vec();
        let mut wanted = Vec::new();
        for (key, value) in choices {
            let option = list.iter().find(|o| o.key.eq_ignore_ascii_case(key)).ok_or_else(|| format!("the printer has no option {key}"))?;
            let word = match value {
                Value::Null => option.default.clone(),
                Value::String(name) => {
                    let known = option.choices.iter().find(|(word, label)| word.eq_ignore_ascii_case(name) || label.eq_ignore_ascii_case(name));
                    known.ok_or_else(|| format!("{} has no choice {name}", option.key))?.0.clone()
                }
                _ => return Err(format!("{key} must be one of the printer's choices, or null for its own")),
            };
            wanted.push((option.clone(), word));
        }
        for (option, word) in &wanted {
            app.printing.properties.choose(option, word);
        }
    }
    let properties = &app.printing.properties;
    let options: Vec<Value> = properties
        .asked
        .list()
        .iter()
        .map(|o| {
            let choices: Vec<Value> = o.choices.iter().map(|(word, label)| json!({"value": word, "label": label})).collect();
            json!({"key": o.key, "label": o.label, "group": o.group, "value": properties.value(o), "default": o.default, "choices": choices})
        })
        .collect();
    Ok(json!({"printer": printer, "finding": properties.asked.asking(), "options": options, "driverWindow": app.services.printer_window.is_some()}))
}

/// On the Print page, under the printer's settings.
pub(crate) fn show(app: &mut WordApp, ui: &mut Ui) {
    let ready = app.printing.ready();
    if let Some(open) = app.services.printer_window {
        let button = ui.add_enabled(ready, egui::Button::new(tl!("Printer Properties…")));
        let tip = tl!("Opens the printer's own settings. What you set there is kept for this printer and used by other programs too.");
        if button.on_hover_text(tip).clicked() {
            app.printing.properties.failed = open(&app.printing.settings.printer).err();
        }
        if let Some(error) = &app.printing.properties.failed {
            let text = crate::i18n::fmt(tl!("Couldn't open the printer's properties: {error}"), &[("error", &crate::i18n::reason(error))]);
            ui.colored_label(Tokens::get(ui.ctx()).red, text);
        }
        return;
    }
    if app.services.printer_options.is_none() || app.printing.settings.printer.is_empty() {
        return;
    }
    update(app, Some(ui.ctx()));
    let t = Tokens::get(ui.ctx());
    let busy = app.printing.busy();
    let properties = &mut app.printing.properties;
    let section = egui::CollapsingHeader::new(tl!("Printer Properties")).id_salt("printer-properties").show(ui, |ui| {
        if properties.asked.asking() {
            ui.label(egui::RichText::new(tl!("Asking the printer…")).color(t.text_dim));
            return;
        }
        let list = properties.asked.list().to_vec();
        if list.is_empty() {
            ui.label(egui::RichText::new(tl!("This printer lists no settings of its own.")).color(t.text_dim));
            return;
        }
        ui.label(egui::RichText::new(tl!("For the next print job only.")).color(t.text_dim));
        ui.add_enabled_ui(!busy, |ui| {
            let mut group = "";
            for option in &list {
                if option.group != group {
                    group = &option.group;
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(group).font(crate::theme::medium(12.0)));
                }
                let name = ui.label(&option.label);
                let value = properties.value(option).to_owned();
                let shown = option.choices.iter().find(|(word, _)| *word == value).map_or(value.as_str(), |(_, label)| label.as_str());
                let mut picked = None;
                let choice =
                    egui::ComboBox::from_id_salt(("printer-property", &option.key)).width(ui.available_width().min(260.0)).selected_text(shown);
                let choice = choice.show_ui(
                    ui,
                    crate::rtl::inside(|ui| {
                        for (word, label) in &option.choices {
                            if ui.pick_label(*word == value, label).clicked() {
                                picked = Some(word.clone());
                            }
                        }
                    }),
                );
                choice.response.labelled_by(name.id);
                if let Some(word) = picked {
                    properties.choose(option, &word);
                }
            }
        });
        if ui.add_enabled(!busy && !properties.chosen.is_empty(), egui::Button::new(tl!("Use the printer's own settings"))).clicked() {
            properties.forget();
        }
    });
    // Closed, it still says what the job asks for.
    if section.fully_closed() && !properties.chosen.is_empty() {
        let line = |o: &DriverOption| {
            let word = properties.chosen.get(&o.key)?;
            Some(format!("{}: {}", o.label, o.choices.iter().find(|(w, _)| w == word).map_or(word, |(_, label)| label)))
        };
        let lines: Vec<String> = properties.asked.list().iter().filter_map(line).collect();
        ui.label(egui::RichText::new(lines.join("\n")).color(t.text_dim));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::window_app::harness;
    use egui_kittest::kittest::Queryable as _;

    fn options(printer: &str) -> Vec<DriverOption> {
        let option = |key: &str, label: &str, choices: &[(&str, &str)]| DriverOption {
            key: key.into(),
            label: label.into(),
            group: "Paper Handling".into(),
            choices: choices.iter().map(|(word, label)| ((*word).into(), (*label).into())).collect(),
            default: choices[0].0.into(),
        };
        match printer {
            "Queue" => vec![
                option("InputSlot", "Paper tray", &[("Auto", "Automatic"), ("Tray2", "Tray 2")]),
                option("MediaType", "Paper type", &[("Plain", "Plain paper"), ("Glossy", "Glossy")]),
            ],
            _ => Vec::new(),
        }
    }

    type Sent = std::rc::Rc<std::cell::RefCell<Vec<Vec<(String, String)>>>>;

    fn printing(answers: &'static [Result<&'static str, &'static str>]) -> (WordApp, Sent) {
        let mut app = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::from_text("Print me")), crate::Services::default());
        let sent = Sent::default();
        let log = sent.clone();
        app.services.print_native = Some(Box::new(move |_, _, _, options, _| {
            let (sender, receiver) = std::sync::mpsc::channel();
            let answer = answers.get(log.borrow().len()).copied().unwrap_or(Ok("queued"));
            log.borrow_mut().push(options.into_iter().filter(|(key, _)| key.starts_with(['I', 'M'])).collect());
            let _ = sender.send(answer.map(str::to_owned).map_err(str::to_owned));
            receiver
        }));
        app.services.printer_options = Some(options);
        for name in ["Queue", "Other"] {
            app.printing.printers.push(crate::printing::Printer { name: name.into(), default: name == "Queue" });
        }
        app.printing.settings.printer = "Queue".into();
        (app, sent)
    }

    fn found(app: &mut WordApp) -> Value {
        for _ in 0..500 {
            let now = app.run("ui.printProperties", json!({})).unwrap();
            if now["finding"] == json!(false) {
                return now;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the printer never answered");
    }

    fn submit(app: &mut WordApp) {
        app.run("ui.printSubmit", json!({})).unwrap();
        app.poll_printing(&egui::Context::default());
    }

    fn pair(key: &str, value: &str) -> (String, String) {
        (key.into(), value.into())
    }

    /// The driver's options go with one job. A job that failed keeps them for the next try; another printer never gets them.
    #[test]
    fn the_drivers_options_go_with_one_job() {
        let (mut app, sent) = printing(&[Ok("queued"), Ok("queued"), Err("out of paper"), Ok("queued")]);
        let now = found(&mut app);
        assert_eq!(
            (&now["options"][0]["label"], &now["options"][0]["value"], &now["driverWindow"]),
            (&json!("Paper tray"), &json!("Auto"), &json!(false))
        );
        let now = app.run("ui.printProperties", json!({"choices": {"inputslot": "tray 2", "MediaType": "Plain"}})).unwrap();
        assert_eq!((&now["options"][0]["value"], &now["options"][1]["value"]), (&json!("Tray2"), &json!("Plain")));
        submit(&mut app);
        submit(&mut app);
        app.run("ui.printProperties", json!({"choices": {"MediaType": "Glossy"}})).unwrap();
        submit(&mut app);
        submit(&mut app);
        let glossy = vec![pair("MediaType", "Glossy")];
        assert_eq!(*sent.borrow(), [vec![pair("InputSlot", "Tray2")], vec![], glossy.clone(), glossy]);

        app.run("ui.printProperties", json!({"choices": {"InputSlot": "Tray2"}})).unwrap();
        app.run("ui.printSettings", json!({"printer": "Other"})).unwrap();
        submit(&mut app);
        assert_eq!(found(&mut app)["options"], json!([]));
        app.run("ui.printSettings", json!({"printer": "Queue"})).unwrap();
        assert_eq!(found(&mut app)["options"][0]["value"], "Auto", "switching back doesn't bring them back");
        submit(&mut app);
        assert_eq!(sent.borrow()[4..], [vec![], vec![]]);
    }

    #[test]
    fn a_wrong_choice_changes_none() {
        let (mut app, _) = printing(&[]);
        found(&mut app);
        for wrong in
            [json!({"InputSlot": "Tray2", "MediaType": "Silk"}), json!({"InputSlot": "Tray2", "Stapler": "On"}), json!({"InputSlot": 2}), json!([])]
        {
            assert!(app.run("ui.printProperties", json!({"choices": wrong})).is_err());
        }
        assert!(app.run("ui.printProperties", json!({"tray": 2})).is_err());
        assert_eq!(app.printing.properties.for_job("Queue"), []);
        app.run("ui.printProperties", json!({"choices": {"InputSlot": "Tray2"}})).unwrap();
        app.run("ui.printProperties", json!({"choices": {"InputSlot": null}})).unwrap();
        assert_eq!(app.printing.properties.for_job("Queue"), []);
        app.services.print_native = None;
        assert!(app.run("ui.printProperties", json!({})).is_err());
    }

    /// On the Print page: open the section, choose the tray, and the closed section still says it. Coming back to the page
    /// starts from the printer's own.
    #[test]
    fn the_print_page_offers_the_drivers_options() {
        let (mut app, _) = printing(&[]);
        app.run("file.print", json!({})).unwrap();
        found(&mut app);
        let mut h = harness(app);
        h.run_steps(4);
        h.get_by_label("Printer Properties").click_accesskit();
        h.run_steps(12);
        let tray = |h: &egui_kittest::Harness<'static, WordApp>| {
            let mut boxes = h.query_all_by_role(egui::accesskit::Role::ComboBox);
            boxes.find(|n| egui_kittest::kittest::NodeT::accesskit_node(n).value().is_some_and(|v| v == "Automatic")).map(|n| n.rect().center())
        };
        let at = tray(&h).expect("the paper tray");
        crate::canvas::window_canvas_markup::click_at(&mut h, at);
        h.run_steps(4);
        h.get_by_label("Tray 2").click_accesskit();
        h.run_steps(4);
        assert_eq!(h.state().printing.properties.for_job("Queue"), [pair("InputSlot", "Tray2")]);
        h.get_by_label("Printer Properties").click_accesskit();
        h.run_steps(20);
        assert!(h.query_by_label("Paper tray: Tray 2").is_some());
        h.state_mut().ui.backstage = false;
        h.run_steps(3);
        h.state_mut().run("file.print", json!({})).unwrap();
        h.run_steps(3);
        assert_eq!(h.state().printing.properties.for_job("Queue"), []);
    }

    /// Where the driver has a window of its own, the button opens it for the chosen printer and says why it couldn't.
    #[test]
    fn the_button_opens_the_drivers_own_window() {
        fn open(printer: &str) -> Result<(), String> {
            Err(format!("no window for {printer}"))
        }
        let (mut app, _) = printing(&[]);
        app.services.printer_window = Some(open);
        app.run("file.print", json!({})).unwrap();
        let mut h = harness(app);
        h.run_steps(4);
        assert!(h.query_by_label("Printer Properties").is_none());
        h.get_by_label("Printer Properties…").click_accesskit();
        h.run_steps(4);
        assert!(h.query_by_label("Couldn't open the printer's properties: no window for Queue").is_some());
    }
}
