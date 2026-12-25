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
