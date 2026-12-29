//! The papers the chosen printer has, offered under File › Print › Scale to paper size: envelopes, photo papers,
//! borderless sheets and whatever else its queue lists beside the standard sizes.

use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Most papers taken from one printer.
const MAX_PAPERS: usize = 400;

/// A paper as the printer's queue lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Paper {
    /// What the queue calls it, to show.
    pub name: String,
    /// Its short and long side, in points.
    pub size: (f32, f32),
    /// The queue's own word for it, for the spooler's `media` option.
    pub media: String,
}

/// The papers of a printer by its name. May take a while: it is asked on a thread of its own.
pub type Ask = fn(&str) -> Vec<Paper>;

/// A list the chosen printer answered with, or is still being asked for.
pub(crate) struct Asked<T> {
    printer: String,
    list: Vec<T>,
    pending: Option<Receiver<Vec<T>>>,
}

impl<T> Default for Asked<T> {
    fn default() -> Self {
        Asked { printer: String::new(), list: Vec::new(), pending: None }
    }
}

impl<T: Send + 'static> Asked<T> {
    pub(crate) fn list(&self) -> &[T] {
        &self.list
    }

    /// Whether the printer asked last is this one.
    pub(crate) fn is_of(&self, printer: &str) -> bool {
        self.printer == printer
    }

    /// Whether the printer hasn't answered yet.
    pub(crate) fn asking(&self) -> bool {
        self.pending.is_some()
    }

    /// Ask `printer` when it isn't the one asked last, or `again`, and take an answer that has come. True when it was
    /// asked anew: what was known is of another printer or out of date.
    pub(crate) fn update(&mut self, printer: &str, again: bool, ask: Option<fn(&str) -> Vec<T>>, ctx: Option<&egui::Context>) -> bool {
        let anew = again || self.printer != printer;
        if anew {
            *self = Asked { printer: printer.to_owned(), ..Default::default() };
            if let Some(ask) = ask.filter(|_| !printer.is_empty()) {
                let (send, receive) = channel();
                let (printer, ctx) = (printer.to_owned(), ctx.cloned());
                let asked = std::thread::Builder::new().name("printer-question".into()).spawn(move || {
                    let _ = send.send(ask(&printer));
                    if let Some(ctx) = ctx {
                        ctx.request_repaint();
                    }
                });
                match asked {
                    Ok(_) => self.pending = Some(receive),
                    Err(error) => log::warn!("couldn't ask the printer: {error}"),
                }
            }
        }
        match self.pending.as_ref().map(Receiver::try_recv) {
            Some(Ok(list)) => (self.list, self.pending) = (list, None),
            Some(Err(TryRecvError::Disconnected)) => self.pending = None,
            Some(Err(TryRecvError::Empty)) | None => {}
        }
        anew
    }
}

/// The papers of the chosen printer.
#[derive(Default)]
pub struct Papers(Asked<Paper>);

impl Papers {
    /// The papers of the printer asked last, when it has answered.
    pub fn list(&self) -> &[Paper] {
        self.0.list()
    }

    /// Ask `printer` when it isn't the one asked last, or `again`, and take an answer that has come.
    pub(crate) fn update(&mut self, printer: &str, again: bool, ask: Option<Ask>, ctx: Option<&egui::Context>) {
        let asking = self.0.asking();
        let anew = self.0.update(printer, again, ask, ctx);
        if (asking || anew) && !self.0.asking() {
            let fits = |side: f32| (1.0..=14_400.0).contains(&side);
            let papers = &mut self.0.list;
            papers.retain(|p| fits(p.size.0) && fits(p.size.1) && !p.name.trim().is_empty());
            papers.truncate(MAX_PAPERS);
        }
    }

    /// Whether the printer hasn't answered yet.
    pub(crate) fn asking(&self) -> bool {
        self.0.asking()
    }

    /// The first paper of this size, either way up, to within a millimetre.
    pub(crate) fn sized(&self, w: f32, h: f32) -> Option<&Paper> {
        let near = |a: f32, b: f32| (a - b).abs() < POINTS_PER_MM;
        self.0.list.iter().find(|p| near(p.size.0, w.min(h)) && near(p.size.1, w.max(h)))
    }

    /// The paper of this name, or whose own word is this, in any case.
    pub(crate) fn named(&self, name: &str) -> Option<&Paper> {
        let same = |text: &str| text.eq_ignore_ascii_case(name.trim());
        self.0.list.iter().find(|p| same(&p.media)).or_else(|| self.0.list.iter().find(|p| same(&p.name)))
    }
}

/// The papers in what CUPS's `lpoptions -p <queue> -l` writes: its `PageSize` line has the queue's words for them, the
/// usual one with a star. One whose size its word doesn't tell is left out.
pub fn from_lpoptions(text: &str) -> Vec<Paper> {
    let mut papers: Vec<Paper> = Vec::new();
    let line = ["PageSize", "media"].iter().find_map(|key| {
        text.lines().find_map(|line| line.split_once(':').filter(|(name, _)| name.split('/').next().is_some_and(|n| n.trim() == *key)))
    });
    for word in line.map(|(_, words)| words).unwrap_or_default().split_whitespace() {
        let word = word.trim_start_matches('*');
        let plain = word.len() <= 64 && word.bytes().all(|b| b.is_ascii_graphic() && !matches!(b, b'/' | b':' | b'=' | b'"' | b',' | b'\\' | b'\''));
        let Some((w, h)) = size_of(word).filter(|_| plain && papers.len() < MAX_PAPERS) else { continue };
        if papers.iter().all(|p| !p.media.eq_ignore_ascii_case(word)) {
            papers.push(Paper { name: shown(word), size: (w.min(h), w.max(h)), media: word.to_owned() });
        }
    }
    papers
}

/// What to show for a word: `A4.Borderless` as "A4 Borderless", and only the name in `iso_a6_105x148mm`.
fn shown(word: &str) -> String {
    if let Some((name, _)) = pwg_size(word) {
        let mut letters = name.chars();
        return letters.next().map(|first| first.to_ascii_uppercase()).into_iter().chain(letters).collect();
    }
    // A dot before a word stands for a space; one in `3.5x5` is part of the measure.
    word.split_inclusive('.').fold(String::new(), |shown, part| {
        let space = part.starts_with(|c: char| c.is_ascii_alphabetic()) && shown.ends_with('.');
        if space { format!("{} {part}", shown.trim_end_matches('.')) } else { shown + part }
    })
}

const POINTS_PER_MM: f32 = 72.0 / 25.4;

/// Two measures with a unit, or without one in inches: `210x297mm`, `4x6`, `10x15cm`.
fn measures(text: &str) -> Option<(f32, f32)> {
    let text = text.to_ascii_lowercase();
    let (sides, unit) = [("mm", POINTS_PER_MM), ("cm", 10.0 * POINTS_PER_MM), ("in", 72.0)]
        .iter()
        .find_map(|(unit, points)| text.strip_suffix(unit).map(|sides| (sides, *points)))
        .unwrap_or((&text, 72.0));
    let (w, h) = sides.split_once('x')?;
    let side =
        |s: &str| s.parse::<f32>().ok().map(|n| n * unit).filter(|n| n.is_finite() && *n > 0.0 && s.bytes().all(|b| b.is_ascii_digit() || b == b'.'));
    Some((side(w)?, side(h)?))
}

/// A self-describing name of PWG 5101.1, `class_name_WxH<unit>`: the name in it and the size.
fn pwg_size(word: &str) -> Option<(&str, (f32, f32))> {
    let (rest, sides) = word.rsplit_once('_')?;
    let (class, name) = rest.split_once('_')?;
    let known = ["iso", "na", "jis", "jpn", "prc", "roc", "om", "oe", "asme", "custom"].contains(&class);
    measures(sides).filter(|_| known && (sides.ends_with("mm") || sides.ends_with("in"))).map(|size| (name, size))
}

/// The size a queue's word for a paper tells, in points.
fn size_of(word: &str) -> Option<(f32, f32)> {
    if let Some((_, size)) = pwg_size(word) {
        return Some(size);
    }
    // `A4.Borderless` and `Letter.Fullbleed` are the paper before the dot; a decimal point is in a measure.
    if let Some(size) = measures(word) {
        return Some(size);
    }
    let base = word.split('.').next().unwrap_or(word);
    if let Some(size) = measures(base) {
        return Some(size);
    }
    // PostScript printers: `w288h432`, in points.
    if let Some((w, rest)) = base.strip_prefix('w').and_then(|rest| rest.split_once('h')) {
        let digits: &str = rest.split(|c: char| !c.is_ascii_digit()).next().unwrap_or_default();
        return Some((w.parse().ok()?, digits.parse().ok()?)).filter(|(w, h): &(f32, f32)| *w > 0.0 && *h > 0.0);
    }
    let mm = |w: f32, h: f32| (w * POINTS_PER_MM, h * POINTS_PER_MM);
    // The names of Adobe's PPD specification; its B sizes are the Japanese ones, ISOB the others.
    Some(match base.to_ascii_lowercase().as_str() {
        "letter" | "lettersmall" => (612.0, 792.0),
        "legal" => (612.0, 1008.0),
        "executive" => (522.0, 756.0),
        "tabloid" | "ledger" | "11x17" => (792.0, 1224.0),
        "statement" => (396.0, 612.0),
        "folio" => (595.0, 935.0),
        "a2" => mm(420.0, 594.0),
        "a3" => mm(297.0, 420.0),
        "a4" | "a4small" => mm(210.0, 297.0),
        "a5" => mm(148.0, 210.0),
        "a6" => mm(105.0, 148.0),
        "b4" => mm(257.0, 364.0),
        "b5" => mm(182.0, 257.0),
        "b6" => mm(128.0, 182.0),
        "isob4" | "envb4" => mm(250.0, 353.0),
        "isob5" | "envb5" => mm(176.0, 250.0),
        "env9" => (279.0, 639.0),
        "env10" | "comm10" => (297.0, 684.0),
        "envmonarch" | "monarch" => (279.0, 540.0),
        "envdl" => mm(110.0, 220.0),
        "envc4" => mm(229.0, 324.0),
        "envc5" => mm(162.0, 229.0),
        "envc6" => mm(114.0, 162.0),
        "postcard" => mm(100.0, 148.0),
        "doublepostcard" => mm(148.0, 200.0),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queues_papers_come_with_their_sizes() {
        let text = "ColorModel/Output Mode: *RGB Gray\n\
            PageSize/Media Size: 4x6 *A4 A4.Borderless Letter.Fullbleed EnvDL B5 ISOB5 w288h432 w288h432J 3.5x5 10x15cm iso_a6_105x148mm \
            na_number-10_4.125x9.5in Custom.WIDTHxHEIGHT Mystery a4 bad\"x1\n\
            Duplex/2-Sided Printing: *None DuplexNoTumble\n";
        let papers = from_lpoptions(text);
        let found: Vec<(&str, i32, i32)> = papers.iter().map(|p| (p.name.as_str(), p.size.0.round() as i32, p.size.1.round() as i32)).collect();
        assert_eq!(
            found,
            [
                ("4x6", 288, 432),
                ("A4", 595, 842),
                ("A4 Borderless", 595, 842),
                ("Letter Fullbleed", 612, 792),
                ("EnvDL", 312, 624),
                ("B5", 516, 729),
                ("ISOB5", 499, 709),
                ("w288h432", 288, 432),
                ("w288h432J", 288, 432),
                ("3.5x5", 252, 360),
                ("10x15cm", 283, 425),
                ("A6", 298, 420),
                ("Number-10", 297, 684),
            ]
        );
        assert_eq!(papers[2].media, "A4.Borderless");
        assert!(from_lpoptions("").is_empty() && from_lpoptions("lpoptions: Unable to get PPD file").is_empty());
        assert_eq!(from_lpoptions("PageSize/Media Size: 0x0 -1x5 infxnan w0h0 w9h 99999999999999999999999999999999999999999x1").len(), 0);
        assert_eq!(from_lpoptions(&format!("PageSize: {}", (1..999).map(|n| format!("w{n}h9 ")).collect::<String>())).len(), MAX_PAPERS);
    }

    /// Another printer's papers replace the last one's, which can still answer late.
    #[test]
    fn papers_are_the_chosen_printers() {
        fn ask(printer: &str) -> Vec<Paper> {
            let paper = |name: &str, side: f32| Paper { name: name.into(), size: (side, 400.0), media: format!("{name}_media") };
            match printer {
                "Label printer" => vec![paper("Label", 200.0), paper("Too big", 99_999.0), paper("Not a size", f32::NAN)],
                _ => vec![paper("Card", 250.0)],
            }
        }
        let mut papers = Papers::default();
        let wait = |papers: &mut Papers, printer: &str| {
            papers.update(printer, false, Some(ask), None);
            for _ in 0..500 {
                if !papers.asking() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
                papers.update(printer, false, Some(ask), None);
            }
            papers.list().iter().map(|p| p.name.clone()).collect::<Vec<_>>()
        };
        assert_eq!(wait(&mut papers, "Label printer"), ["Label"]);
        assert_eq!(papers.named("LABEL").or(papers.named("label_MEDIA")).map(|p| p.size.0), Some(200.0));
        assert_eq!(wait(&mut papers, "Other"), ["Card"]);
        assert!(papers.named("Label").is_none());
        papers.update("", false, Some(ask), None);
        assert!(papers.list().is_empty() && !papers.asking());
    }
}
