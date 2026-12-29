//! Localized print-page wording around the shared, backend-independent controls.
use crate::widgets::SteadyPick as _;
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printer {
    pub name: String,
    pub default: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duplex {
    Off,
    LongEdge,
    ShortEdge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub printer: String,
    pub copies: u32,
    pub duplex: Option<Duplex>,
    pub grayscale: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self { printer: String::new(), copies: 1, duplex: None, grayscale: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Feedback {
    FindingPrinters,
    NoPrinters,
    DiscoveryFailed,
    Submitting,
    Submitted(String),
    Failed(String),
    WorkerStopped,
    Cancelled,
}

pub type Discover = Box<dyn Fn() -> Receiver<Result<Vec<Printer>, String>>>;
pub type Submit = Box<dyn Fn(Vec<u8>, Settings, bool, Vec<(String, String)>, Handover) -> Receiver<Result<String, String>>>;

/// Who gets a print job first: its worker, handing it to the printer, or the user cancelling it.
/// Whichever is second learns it was too late, so a cancelled job is never sent.
#[derive(Clone, Debug, Default)]
pub struct Handover(std::sync::Arc<std::sync::atomic::AtomicU8>);

impl Handover {
    const SENT: u8 = 1;
    const CANCELLED: u8 = 2;

    fn take(&self, as_: u8) -> bool {
        use std::sync::atomic::Ordering::SeqCst;
        self.0.compare_exchange(0, as_, SeqCst, SeqCst).is_ok()
    }

    /// The worker is about to hand the job to the printer: false when it was cancelled.
    pub fn send(&self) -> bool {
        self.take(Self::SENT)
    }

    /// Cancel the job: false when it is already with the printer.
    pub fn cancel(&self) -> bool {
        self.take(Self::CANCELLED)
    }
}

#[derive(Default)]
pub struct State {
    pub settings: Settings,
    pub printers: Vec<Printer>,
    pub message: Option<Feedback>,
    discovery: Option<Receiver<Result<Vec<Printer>, String>>>,
    submission: Option<Receiver<Result<String, String>>>,
    handover: Handover,
    /// How the last job went has been said, in the status bar or on the Print page.
    pub(crate) told: bool,
    /// The Print page was opened again after it was: it isn't repeated there.
    pub(crate) old_news: bool,
}

impl State {
    /// The Print page has just been opened: a result that was said before isn't news.
    pub(crate) fn opened(&mut self) {
        let result = matches!(self.message, Some(Feedback::Submitted(_) | Feedback::Failed(_) | Feedback::WorkerStopped | Feedback::Cancelled));
        self.old_news = self.told && result;
    }

    pub fn busy(&self) -> bool {
        self.submission.is_some()
    }

    pub fn discovering(&self) -> bool {
        self.discovery.is_some()
    }

    pub fn ready(&self) -> bool {
        !self.busy() && !self.discovering() && self.printers.iter().any(|printer| printer.name == self.settings.printer)
    }

    pub fn refresh(&mut self, discover: &Discover) -> bool {
        if self.busy() || self.discovering() {
            return false;
        }
        self.discovery = Some(discover());
        self.message = Some(Feedback::FindingPrinters);
        true
    }

    pub fn begin(&mut self, receiver: Receiver<Result<String, String>>) -> Result<(), &'static str> {
        if self.busy() {
            return Err("a print job is already being submitted");
        }
        self.submission = Some(receiver);
        self.message = Some(Feedback::Submitting);
        Ok(())
    }

    /// Take back the job being submitted. True when it won't be printed: the panel is free again
    /// at once. False when the printer already has it; it stays in the system's print queue.
    pub fn cancel(&mut self) -> Result<bool, &'static str> {
        if !self.busy() {
            return Err("no print job is being submitted");
        }
        if !self.handover.cancel() {
            return Ok(false);
        }
        self.submission = None;
        self.message = Some(Feedback::Cancelled);
        Ok(true)
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Some(result) = self.discovery.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(Ok(printers)) => {
                    self.discovery = None;
                    self.printers = printers;
                    if !self.printers.iter().any(|printer| printer.name == self.settings.printer) {
                        self.settings.printer = self
                            .printers
                            .iter()
                            .find(|printer| printer.default)
                            .or_else(|| self.printers.first())
                            .map(|printer| printer.name.clone())
                            .unwrap_or_default();
                    }
                    self.message = if self.printers.is_empty() { Some(Feedback::NoPrinters) } else { None };
                    ctx.request_repaint();
                }
                Ok(Err(_)) => {
                    self.discovery = None;
                    self.message = Some(Feedback::DiscoveryFailed);
                    ctx.request_repaint();
                }
                Err(TryRecvError::Disconnected) => {
                    self.discovery = None;
                    self.message = Some(Feedback::DiscoveryFailed);
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        if let Some(result) = self.submission.as_ref().map(Receiver::try_recv) {
            match result {
                Ok(Ok(receipt)) => {
                    self.submission = None;
                    self.message = Some(Feedback::Submitted(receipt));
                    ctx.request_repaint();
                }
                Ok(Err(error)) => {
                    self.submission = None;
                    self.message = Some(Feedback::Failed(error));
                    ctx.request_repaint();
                }
                Err(TryRecvError::Disconnected) => {
                    self.submission = None;
                    self.message = Some(Feedback::WorkerStopped);
                    ctx.request_repaint();
                }
                Err(TryRecvError::Empty) => {}
            }
        }
    }

    fn show(&mut self, ui: &mut egui::Ui, discover: &Discover, labels: &Labels) {
        self.poll(ui.ctx());
        if self.printers.is_empty() && self.message.is_none() {
            self.refresh(discover);
        }
        ui.add_enabled_ui(!self.busy(), |ui| {
            ui.label(&labels.printer);
            egui::ComboBox::from_id_salt("doc4me_print_printer")
                .width(ui.available_width())
                .selected_text(if self.settings.printer.is_empty() { &labels.select_printer } else { &self.settings.printer })
                .show_ui(ui, |ui| {
                    for printer in &self.printers {
                        ui.pick_value(&mut self.settings.printer, printer.name.clone(), &printer.name);
                    }
                });
            if ui.add_enabled(!self.discovering(), egui::Button::new(&labels.refresh)).clicked() {
                self.refresh(discover);
            }
            ui.label(&labels.duplex);
            egui::ComboBox::from_id_salt("doc4me_print_duplex")
                .selected_text(match self.settings.duplex {
                    None => &labels.printer_default,
                    Some(Duplex::Off) => &labels.one_sided,
                    Some(Duplex::LongEdge) => &labels.long_edge,
                    Some(Duplex::ShortEdge) => &labels.short_edge,
                })
                .show_ui(ui, |ui| {
                    ui.pick_value(&mut self.settings.duplex, None, &labels.printer_default);
                    ui.pick_value(&mut self.settings.duplex, Some(Duplex::Off), &labels.one_sided);
                    ui.pick_value(&mut self.settings.duplex, Some(Duplex::LongEdge), &labels.long_edge);
                    ui.pick_value(&mut self.settings.duplex, Some(Duplex::ShortEdge), &labels.short_edge);
                });
            ui.checkbox(&mut self.settings.grayscale, &labels.grayscale);
        });
    }
}

struct Labels {
    printer: String,
    select_printer: String,
    refresh: String,
    duplex: String,
    printer_default: String,
    one_sided: String,
    long_edge: String,
    short_edge: String,
    grayscale: String,
}

/// Metadata for the app-owned commands. Inspecting it never discovers printers or submits.
pub fn commands(app: &crate::WordApp) -> Vec<serde_json::Value> {
    use serde_json::json;
    let enabled = if app.services.print_native.is_some() { app.printing.ready() } else { app.services.print.is_some() };
    let submit_params = "range?: all|current|selection|custom; pages?: string (1-3,5); parity?: all|odd|even; copies?: integer 1..999; collate?: bool; orientation?: auto|portrait|landscape. Native uses the selected printer, duplex and grayscale from ui.printSettings; omitted copies/collation use current settings. Browser printing opens its dialog. Submits only when explicitly executed.";
    vec![
        json!({"id":"ui.printSettings", "label":"Print settings", "location":"File › Print", "shortcut":null,
            "params":"printer?: discovered name; copies?: integer 1..999; duplex?: printerDefault|off|longEdge|shortEdge|null; grayscale?: bool; refresh?: bool. Empty params inspect printer/copies/duplex/grayscale, printers, busy/discovering/ready and status/detail. Updates are atomic; refresh discovers only on native hosts. Never submits or opens a dialog.",
            "enabled":true}),
        json!({"id":"ui.printSubmit", "label":"Submit print job", "location":"File › Print", "shortcut":null, "params":submit_params, "enabled":enabled}),
        json!({"id":"ui.printCancel", "label":"Cancel printing", "location":"File › Print", "shortcut":null,
            "params":"Takes back the job being submitted. → {\"cancelled\": bool} (false: the printer already has it)", "enabled":app.printing.busy()}),
        json!({"id":"ui.print", "label":"Print (alias of ui.printSubmit)", "location":"File › Print", "shortcut":null, "params":submit_params, "enabled":enabled}),
    ]
}

pub fn show(state: &mut State, ui: &mut egui::Ui, discover: &Discover, translate: impl Fn(&str) -> String) {
    let labels = Labels {
        printer: translate("Printer"),
        select_printer: translate("Select a printer"),
        refresh: translate("Refresh printers"),
        duplex: translate("Two-sided printing"),
        printer_default: translate("Printer default"),
        one_sided: translate("One-sided"),
        long_edge: translate("Two-sided: long edge"),
        short_edge: translate("Two-sided: short edge"),
        grayscale: translate("Grayscale"),
    };
    state.show(ui, discover, &labels);
    if let Some(message) = state.message.as_ref().filter(|_| !state.old_news) {
        ui.label(feedback(message, translate));
        state.told = true;
    }
}

/// Read print settings/status, or validate an explicit update before changing anything.
/// `refresh: true` starts discovery only; this command never submits a job or opens a dialog.
pub fn settings(state: &mut State, params: &serde_json::Value, discover: Option<&Discover>) -> Result<serde_json::Value, String> {
    use serde_json::{Value, json};
    let object = params.as_object().ok_or("print settings must be an object")?;
    if object.keys().any(|key| !["printer", "copies", "duplex", "grayscale", "refresh"].contains(&key.as_str())) {
        return Err("unknown print setting; use printer, copies, duplex, grayscale or refresh".into());
    }
    if state.busy() && !object.is_empty() {
        return Err("wait for the active print submission before changing settings".into());
    }
    let mut next = state.settings.clone();
    if let Some(value) = object.get("printer") {
        let printer = value.as_str().ok_or("printer must be a name from the discovered list")?;
        if !state.printers.iter().any(|available| available.name == printer) {
            return Err("printer must be a name from the discovered list".into());
        }
        next.printer = printer.to_owned();
    }
    if let Some(value) = object.get("copies") {
        let copies = value.as_u64().filter(|copies| (1..=999).contains(copies)).ok_or("copies must be an integer from 1 to 999")?;
        next.copies = copies as u32;
    }
    if let Some(value) = object.get("duplex") {
        next.duplex = match value.as_str() {
            Some("printerDefault") => None,
            Some("off") => Some(Duplex::Off),
            Some("longEdge") => Some(Duplex::LongEdge),
            Some("shortEdge") => Some(Duplex::ShortEdge),
            None if value.is_null() => None,
            _ => return Err("duplex must be printerDefault, off, longEdge or shortEdge".into()),
        };
    }
    if let Some(value) = object.get("grayscale") {
        next.grayscale = value.as_bool().ok_or("grayscale must be a boolean")?;
    }
    let refresh = object.get("refresh").map(|value| value.as_bool().ok_or("refresh must be a boolean")).transpose()?.unwrap_or(false);
    if refresh {
        let discover = discover.ok_or("native printer discovery is unavailable here")?;
        if !state.refresh(discover) {
            return Err("printer discovery or submission is already active".into());
        }
    }
    state.settings = next;
    let (status, detail) = match state.message.as_ref() {
        None => ("idle", ""),
        Some(Feedback::FindingPrinters) => ("findingPrinters", ""),
        Some(Feedback::NoPrinters) => ("noPrinters", ""),
        Some(Feedback::DiscoveryFailed) => ("discoveryFailed", ""),
        Some(Feedback::Submitting) => ("submitting", ""),
        Some(Feedback::Submitted(receipt)) => ("submitted", receipt.as_str()),
        Some(Feedback::Failed(error)) => ("failed", error.as_str()),
        Some(Feedback::WorkerStopped) => ("workerStopped", ""),
        Some(Feedback::Cancelled) => ("cancelled", ""),
    };
    Ok(json!({
        "printer": state.settings.printer, "copies": state.settings.copies,
        "duplex": match state.settings.duplex { None => "printerDefault", Some(Duplex::Off) => "off", Some(Duplex::LongEdge) => "longEdge", Some(Duplex::ShortEdge) => "shortEdge" },
        "grayscale": state.settings.grayscale,
        "printers": state.printers.iter().map(|printer| json!({"name": printer.name, "default": printer.default})).collect::<Vec<Value>>(),
        "busy": state.busy(), "discovering": state.discovering(), "ready": state.ready(), "status": status, "detail": detail,
    }))
}

pub fn feedback(message: &Feedback, translate: impl Fn(&str) -> String) -> String {
    match message {
        Feedback::FindingPrinters => translate("Finding printers…"),
        Feedback::NoPrinters => translate("No printers found. Configure a system printer or export a PDF."),
        Feedback::DiscoveryFailed => translate("Printer discovery failed."),
        Feedback::Submitting => translate("Submitting print job…"),
        Feedback::Submitted(receipt) if receipt.trim().is_empty() => translate("Print job submitted."),
        Feedback::Submitted(receipt) => translate("Print job submitted: {receipt}").replace("{receipt}", receipt),
        Feedback::Failed(error) => translate("Print failed: {error}").replace("{error}", error),
        Feedback::Cancelled => translate("Printing cancelled. Nothing was sent to the printer."),
        Feedback::WorkerStopped => translate("Print failed: the printing worker stopped."),
    }
}

/// Build the upstream page-range/markup PDF and hand it to the chosen host print flow.
pub fn submit(app: &mut crate::WordApp, params: &serde_json::Value) -> Result<serde_json::Value, String> {
    use serde_json::json;
    if app.services.print.is_none() && app.services.print_native.is_none() {
        return Err("printing to the system print dialog isn't available here; export a PDF instead".into());
    }
    let native = app.services.print_native.is_some();
    if native && !app.printing.ready() {
        return Err("Select an available printer in File > Print before submitting.".into());
    }
    let mut pdf_params = params.clone();
    let mut settings = app.printing.settings.clone();
    let collate = params.get("collate").map(|value| value.as_bool().ok_or("collate must be a boolean")).transpose()?.unwrap_or(app.ui.print.collate);
    if native {
        let object = pdf_params.as_object_mut().ok_or("print settings must be an object")?;
        if let Some(copies) = object.get("copies") {
            settings.copies = copies.as_u64().filter(|copies| (1..=999).contains(copies)).ok_or("copies must be an integer from 1 to 999")? as u32;
        }
        // Copies/collation belong to the spooler. Baking them into the PDF would multiply
        // the copies twice, and duplex could put the end of one copy behind the next.
        object.insert("copies".into(), json!(1));
    }
    if app.ui.update_fields_before_print
        && let Err(error) = app.session.run("references.updateFields", &json!({}))
    {
        log::warn!("updating fields before printing: {error}");
    }
    let colour = if app.ui.print_backgrounds { None } else { app.session.doc.settings.page_color.take() };
    let picture = if app.ui.print_backgrounds { None } else { app.session.doc.settings.page_picture.take() };
    let pdf =
        if native { app.session.print_pdf_for_printer(&pdf_params) } else { app.session.print_pdf(&pdf_params) }.map_err(|error| error.to_string());
    if colour.is_some() {
        app.session.doc.settings.page_color = colour;
    }
    if picture.is_some() {
        app.session.doc.settings.page_picture = picture;
    }
    let result: Result<usize, String> = pdf.and_then(|(bytes, plan)| {
        if native && plan.chosen.checked_mul(settings.copies as usize).is_none_or(|pages| pages > doc4me_engine::print::MAX_PRINT_PAGES) {
            return Err("the selected pages and copies exceed the print-job page limit".into());
        }
        let len = bytes.len();
        if let Some(submit) = &app.services.print_native {
            let mut print_options = Vec::new();
            let orientation = params.get("orientation").and_then(|v| v.as_str()).unwrap_or(&app.ui.print.orientation);
            let is_landscape = if orientation == "landscape" {
                true
            } else if orientation == "portrait" {
                false
            } else {
                let lay = app.session.export_layout();
                lay.pages.first().is_some_and(|p| p.w > p.h)
            };
            if is_landscape {
                print_options.push(("orientation-requested".into(), "4".into()));
                print_options.push(("landscape".into(), "true".into()));
            } else {
                print_options.push(("orientation-requested".into(), "3".into()));
            }
            if app.printing.busy() {
                return Err("a print job is already being submitted".into());
            }
            app.printing.handover = Handover::default();
            app.printing.begin(submit(bytes, settings, collate, print_options, app.printing.handover.clone())).map_err(str::to_owned)?;
            app.print_feedback_seen = None;
        } else if let Some(print) = &app.services.print {
            print(&bytes)?;
        }
        Ok(len)
    });
    match result {
        Ok(len) => {
            app.status(if native { tl!("Submitting print job…") } else { tl!("Opening print dialog…") });
            Ok(json!({"printing": true, "bytes": len, "pending": native}))
        }
        Err(error) => {
            log::error!("print failed: {error}");
            let msg = crate::i18n::fmt(tl!("Print failed: {error}"), &[("error", &error)]);
            app.status(msg.clone());
            Err(msg)
        }
    }
}
