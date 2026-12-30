use doc4me_ui_egui::printer_options::DriverOption;
use doc4me_ui_egui::printer_papers::Paper;
use doc4me_ui_egui::printing::{Discover, Duplex, Printer, Settings, Submit};

pub fn discover() -> Discover {
    Box::new(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_sender = sender.clone();
        if let Err(error) = std::thread::Builder::new().name("print-discovery".into()).spawn(move || {
            let printers = craft_print::printers().into_iter().map(|printer| Printer { name: printer.name, default: printer.default }).collect();
            let _ = worker_sender.send(Ok(printers));
        }) {
            let _ = sender.send(Err(error.to_string()));
        }
        receiver
    })
}

/// The papers of a CUPS queue, as its own `lpoptions` lists them. Runs on a thread that may wait.
#[cfg(unix)]
pub fn papers(printer: &str) -> Vec<Paper> {
    let mut ask = std::process::Command::new("lpoptions");
    ask.args(["-p", printer, "-l"]).env("LC_ALL", "C").stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    match ask.output() {
        Ok(answer) => doc4me_ui_egui::printer_papers::from_lpoptions(&String::from_utf8_lossy(&answer.stdout)),
        Err(error) => {
            log::debug!("couldn't ask for the papers of the printer: {error}");
            Vec::new()
        }
    }
}

/// Windows drivers aren't asked: the standard sizes are offered.
#[cfg(not(unix))]
pub fn papers(_: &str) -> Vec<Paper> {
    Vec::new()
}

/// What the driver of a CUPS queue offers for a job beside paper and two-sided printing. Runs on a thread that may wait.
pub fn options(printer: &str) -> Vec<DriverOption> {
    let own = craft_print::printer_options(printer).into_iter();
    own.map(|o| DriverOption { key: o.key, label: o.label, group: o.group, choices: o.choices, default: o.default }).collect()
}

/// The driver's own settings window, on Windows. What is set there is kept as the user's settings for that printer, which
/// every job starts from.
pub fn open_window(printer: &str) -> Result<(), String> {
    craft_print::open_printer_preferences(printer).map_err(|error| error.to_string())
}

static JOBS: std::sync::Mutex<Vec<std::thread::JoinHandle<()>>> = std::sync::Mutex::new(Vec::new());

pub fn finish_pending_jobs() {
    let workers = std::mem::take(&mut *JOBS.lock().unwrap_or_else(|poison| poison.into_inner()));
    for worker in workers {
        if worker.join().is_err() {
            log::error!("the print worker stopped unexpectedly during shutdown");
        }
    }
}

pub fn submit() -> Submit {
    Box::new(|bytes, settings: Settings, collate, options, handover| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker_sender = sender.clone();
        let worker = std::thread::Builder::new().name("print-submit".into()).spawn(move || {
            let job = craft_print::Job {
                printer: Some(settings.printer),
                copies: settings.copies.clamp(1, 999),
                collate,
                duplex: settings.duplex.map(|value| match value {
                    Duplex::LongEdge => craft_print::Duplex::LongEdge,
                    Duplex::ShortEdge => craft_print::Duplex::ShortEdge,
                    Duplex::Off => craft_print::Duplex::Off,
                }),
                grayscale: settings.grayscale,
                scaling: craft_print::Scaling::ShrinkToFit,
                title: "Doc4Me document".into(),
                options,
            };
            // Cancelled meanwhile: nothing is sent, and nobody waits for an answer.
            if !handover.send() {
                return;
            }
            let _ = worker_sender.send(craft_print::submit(&bytes, &job).map_err(|error| error.to_string()));
        });
        match worker {
            Ok(worker) => {
                let mut jobs = JOBS.lock().unwrap_or_else(|poison| poison.into_inner());
                jobs.retain(|job| !job.is_finished());
                jobs.push(worker);
            }
            Err(error) => {
                let _ = sender.send(Err(error.to_string()));
            }
        }
        receiver
    })
}
