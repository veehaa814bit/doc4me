//! A copy offered in several formats at once on the X11 clipboard (XWayland's too).
//!
//! `arboard` puts either HTML with text or a picture there, never both. A copied picture needs both:
//! the pixels for a picture editor or a chat, and the HTML that carries Doc4Me's own copy. This
//! owner answers for every format of one copy until another program copies something, and hands
//! the copy to the clipboard manager when Doc4Me quits. After craft-platform's X11 offer
//! (craft-libs, MIT OR Apache-2.0).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property, PropertyNotifyEvent,
    SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

/// One format: its MIME type (or X11 target name) and its bytes.
pub type Part = (&'static str, Vec<u8>);

/// How long Copy waits for an X server that doesn't answer.
const ANSWER_WAIT: Duration = Duration::from_millis(750);
/// How long quitting waits for the clipboard manager to take the copy.
const SAVE_WAIT: Duration = Duration::from_millis(1500);
/// A reader that has taken no piece for this long has gone away.
const STALLED: Duration = Duration::from_secs(3);
/// Most readers served piece by piece at once.
const MAX_TRANSFERS: usize = 16;

/// The copy on offer.
struct Offer {
    conn: Arc<RustConnection>,
    names: Names,
    /// Told when the clipboard manager has the copy.
    saved: Receiver<()>,
}

static CURRENT: Mutex<Option<Offer>> = Mutex::new(None);

#[derive(Clone, Copy)]
struct Names {
    window: u32,
    clipboard: Atom,
    targets: Atom,
    incr: Atom,
    manager: Atom,
    save_targets: Atom,
}

/// Replaces the clipboard's content with `parts`, all formats of one copy.
pub fn publish(parts: Vec<Part>) -> Result<(), String> {
    let mut current = CURRENT.lock().unwrap_or_else(PoisonError::into_inner);
    let late = Arc::new(AtomicBool::new(false));
    let (answer, answered) = channel();
    let gave_up = Arc::clone(&late);
    std::thread::Builder::new()
        .name("clipboard-offer".into())
        .spawn(move || match own(parts, &gave_up) {
            Ok((offer, data, saved)) => {
                let (conn, names) = (Arc::clone(&offer.conn), offer.names);
                if answer.send(Ok(offer)).is_ok() {
                    serve(&conn, names, &data, &saved);
                }
            }
            Err(e) => {
                let _ = answer.send(Err(e.to_string()));
            }
        })
        .map_err(|e| e.to_string())?;
    match answered.recv_timeout(ANSWER_WAIT) {
        Ok(offer) => {
            *current = Some(offer?);
            Ok(())
        }
        Err(_) => {
            late.store(true, Ordering::Release);
            Err("the X server doesn't answer".into())
        }
    }
}

/// Before the app quits: gives the copy on offer to the clipboard manager, if one runs.
pub fn hand_over() {
    let Some(offer) = CURRENT.lock().unwrap_or_else(PoisonError::into_inner).take() else { return };
    let (conn, n) = (&offer.conn, offer.names);
    let owner = |selection| conn.get_selection_owner(selection).ok().and_then(|c| c.reply().ok()).map(|r| r.owner);
    if owner(n.clipboard) == Some(n.window)
        && owner(n.manager).is_some_and(|w| w != x11rb::NONE)
        && conn.convert_selection(n.window, n.manager, n.save_targets, x11rb::NONE, x11rb::CURRENT_TIME).is_ok()
        && conn.flush().is_ok()
    {
        let _ = offer.saved.recv_timeout(SAVE_WAIT);
    }
}

type Data = Vec<(Atom, Vec<u8>)>;

fn own(parts: Vec<Part>, gave_up: &AtomicBool) -> Result<(Offer, Data, Sender<()>), Box<dyn std::error::Error>> {
    let (conn, screen) = x11rb::connect(None)?;
    let root = conn.setup().roots.get(screen).ok_or("no such screen")?.root;
    let window = conn.generate_id()?;
    let aux = CreateWindowAux::new();
    conn.create_window(x11rb::COPY_DEPTH_FROM_PARENT, window, root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, x11rb::COPY_FROM_PARENT, &aux)?
        .check()?;
    let atom = |name: &str| -> Result<Atom, Box<dyn std::error::Error>> { Ok(conn.intern_atom(false, name.as_bytes())?.reply()?.atom) };
    let data = parts.into_iter().map(|(name, bytes)| Ok((atom(name)?, bytes))).collect::<Result<Data, Box<dyn std::error::Error>>>()?;
    let names = Names {
        window,
        clipboard: atom("CLIPBOARD")?,
        targets: atom("TARGETS")?,
        incr: atom("INCR")?,
        manager: atom("CLIPBOARD_MANAGER")?,
        save_targets: atom("SAVE_TARGETS")?,
    };
    // The caller has put the copy there another way by now.
    if gave_up.load(Ordering::Acquire) {
        return Err("too late".into());
    }
    conn.set_selection_owner(window, names.clipboard, x11rb::CURRENT_TIME)?.check()?;
    if conn.get_selection_owner(names.clipboard)?.reply()?.owner != window {
        return Err("another program holds the clipboard".into());
    }
    let (send, saved) = channel();
    Ok((Offer { conn: Arc::new(conn), names, saved }, data, send))
}

/// A format on its way piece by piece (ICCCM `INCR`): which one, how much is there, since when.
struct Transfer {
    index: usize,
    sent: usize,
    at: Instant,
}

#[derive(Default)]
struct Transfers(HashMap<(u32, Atom), Transfer>);

impl Transfers {
    fn start(&mut self, key: (u32, Atom), index: usize, now: Instant) -> bool {
        self.expire(now);
        if self.0.len() >= MAX_TRANSFERS {
            return false;
        }
        self.0.insert(key, Transfer { index, sent: 0, at: now });
        true
    }

    fn expire(&mut self, now: Instant) {
        self.0.retain(|_, t| now.saturating_duration_since(t.at) < STALLED);
    }

    /// The next piece for a reader that has taken the last one; an empty one ends it.
    fn piece<'a>(&mut self, key: (u32, Atom), data: &'a [(Atom, Vec<u8>)], chunk: usize, now: Instant) -> Option<(Atom, &'a [u8])> {
        let transfer = self.0.get_mut(&key)?;
        let (target, bytes) = data.get(transfer.index)?;
        let end = transfer.sent.saturating_add(chunk).min(bytes.len());
        let piece = bytes.get(transfer.sent..end)?;
        (transfer.sent, transfer.at) = (end, now);
        if piece.is_empty() {
            self.0.remove(&key);
        }
        Some((*target, piece))
    }
}

/// Answers the programs that paste, until another copy replaces this one.
fn serve(conn: &RustConnection, n: Names, data: &[(Atom, Vec<u8>)], saved: &Sender<()>) {
    let chunk = conn.maximum_request_bytes().saturating_sub(64).clamp(1024, 256 * 1024);
    let mut transfers = Transfers::default();
    let mut owns = true;
    while owns || !transfers.0.is_empty() {
        let event = if owns {
            conn.wait_for_event()
        } else {
            // Only the readers still under way are left, and one may have gone.
            transfers.expire(Instant::now());
            match conn.poll_for_event() {
                Ok(Some(event)) => Ok(event),
                Ok(None) => {
                    std::thread::sleep(Duration::from_millis(20));
                    continue;
                }
                Err(e) => Err(e),
            }
        };
        let done = match event {
            Ok(Event::SelectionClear(e)) if e.selection == n.clipboard => {
                owns = false;
                Ok(())
            }
            Ok(Event::SelectionNotify(e)) if e.requestor == n.window && e.selection == n.manager => {
                let _ = saved.send(());
                Ok(())
            }
            Ok(Event::SelectionRequest(e)) if e.selection == n.clipboard && e.owner == n.window => answer(conn, n, data, &mut transfers, chunk, &e),
            Ok(Event::PropertyNotify(e)) if e.state == Property::DELETE => next_piece(conn, data, &mut transfers, chunk, &e),
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        };
        if done.is_err() || conn.flush().is_err() {
            break;
        }
    }
}

type Sent = Result<(), x11rb::errors::ConnectionError>;

fn answer(conn: &RustConnection, n: Names, data: &[(Atom, Vec<u8>)], transfers: &mut Transfers, chunk: usize, e: &SelectionRequestEvent) -> Sent {
    let property = if e.property == x11rb::NONE { e.target } else { e.property };
    let found = data.iter().position(|(target, _)| *target == e.target).and_then(|i| Some((i, &data.get(i)?.1)));
    let sent = if e.target == n.targets {
        let offered: Vec<Atom> = std::iter::once(n.targets).chain(data.iter().map(|(target, _)| *target)).collect();
        conn.change_property32(PropMode::REPLACE, e.requestor, property, AtomEnum::ATOM, &offered)?;
        true
    } else if let Some((_, bytes)) = found
        && bytes.len() <= chunk
    {
        conn.change_property8(PropMode::REPLACE, e.requestor, property, e.target, bytes)?;
        true
    } else if let Some((index, bytes)) = found
        && transfers.start((e.requestor, property), index, Instant::now())
    {
        // Too large for one request: the reader deletes the property to ask for each piece.
        conn.change_window_attributes(e.requestor, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
        let size = u32::try_from(bytes.len()).unwrap_or(u32::MAX);
        conn.change_property32(PropMode::REPLACE, e.requestor, property, n.incr, &[size])?;
        true
    } else {
        false
    };
    let notify = SelectionNotifyEvent {
        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: e.time,
        requestor: e.requestor,
        selection: e.selection,
        target: e.target,
        property: if sent { property } else { x11rb::NONE },
    };
    conn.send_event(false, e.requestor, EventMask::NO_EVENT, notify)?;
    Ok(())
}

fn next_piece(conn: &RustConnection, data: &[(Atom, Vec<u8>)], transfers: &mut Transfers, chunk: usize, e: &PropertyNotifyEvent) -> Sent {
    if let Some((target, piece)) = transfers.piece((e.window, e.atom), data, chunk, Instant::now()) {
        conn.change_property8(PropMode::REPLACE, e.window, e.atom, target, piece)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large format goes in pieces, ends with an empty one, and one whose reader left expires.
    #[test]
    fn a_large_format_goes_piece_by_piece() {
        let data = vec![(7, vec![1u8; 10]), (8, (0..25).collect::<Vec<u8>>())];
        let now = Instant::now();
        let mut t = Transfers::default();
        assert!(t.start((1, 2), 1, now));
        let mut got = Vec::new();
        loop {
            let (target, piece) = t.piece((1, 2), &data, 10, now).unwrap();
            assert_eq!(target, 8);
            if piece.is_empty() {
                break;
            }
            got.extend_from_slice(piece);
        }
        assert_eq!(got, data[1].1);
        assert!(t.piece((1, 2), &data, 10, now).is_none() && t.0.is_empty());
        for i in 0..20 {
            assert_eq!(t.start((i, 2), 0, now), i < 16, "at most {MAX_TRANSFERS} at once");
        }
        t.expire(now + STALLED);
        assert!(t.0.is_empty());
    }

    /// On a real X server (skipped without one): every format of a copy is there for a program that
    /// asks, also one larger than a request, and the next copy replaces them all.
    #[test]
    fn a_copy_is_on_the_clipboard_in_every_format() {
        if std::env::var_os("DISPLAY").is_none() || x11rb::connect(None).is_err() {
            eprintln!("skipped: no X server");
            return;
        }
        let (w, h) = (700u32, 500u32);
        let mut noise = 0x9E37_79B9u32;
        let rgba: Vec<u8> = (0..w * h * 4)
            .map(|i| {
                noise = noise.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if i % 4 == 3 { 255 } else { (noise >> 24) as u8 }
            })
            .collect();
        use eframe::icon_data::IconDataExt as _;
        let png = egui::IconData { rgba: rgba.clone(), width: w, height: h }.to_png_bytes().unwrap();
        assert!(png.len() > 512 * 1024, "more than one piece: {}", png.len());
        let html = "<p>A <b>copy</b></p>";
        publish(vec![("UTF8_STRING", b"A copy".to_vec()), ("text/html", html.as_bytes().to_vec()), ("image/png", png)]).unwrap();
        let mut other = arboard::Clipboard::new().unwrap();
        assert_eq!(other.get_text().unwrap(), "A copy");
        assert_eq!(other.get().html().unwrap(), html);
        let image = other.get_image().unwrap();
        assert_eq!((image.width, image.height), (w as usize, h as usize));
        assert!(image.bytes.as_ref() == rgba.as_slice(), "the picture arrives whole");
        publish(vec![("UTF8_STRING", b"Second".to_vec())]).unwrap();
        assert_eq!(other.get_text().unwrap(), "Second");
        assert!(other.get_image().is_err(), "nothing is left of the first copy");
        other.set_text("Third").unwrap();
        assert_eq!(arboard::Clipboard::new().unwrap().get_text().unwrap(), "Third");
        hand_over();
    }
}
