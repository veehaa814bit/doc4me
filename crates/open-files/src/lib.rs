//! One window per file, across the running copies of an application (from KhianKrub's `krub-open-files`).
//!
//! Opening a document from a file manager can start the program again, and those copies know
//! nothing of each other: one file could be open, and edited, in two of them, and the last one
//! saved replaces the other's work. With File › Options › General › Open each file in one window
//! only, each copy lists the files it has open in `<settings>/open-files`; a copy asked to open a
//! file another one lists asks that copy to come to the front instead. Off, nothing here runs.
//!
//! In the folder:
//! - `lock`: held for the moments the lists are read or changed, by one copy at a time.
//! - `<id>.alive`: locked by a copy as long as it runs. The system lets go of the lock when the
//!   copy ends, crashes included, so a list whose lock is free is left over, and is deleted.
//! - `<id>.list`: the loopback port and key the copy listens on, then the files it has open.
//!
//! Files are told apart by their full path (links resolved), so two files with the same name in
//! different folders both open. When anything here fails (a folder that can't be written, a copy that
//! doesn't answer) the file opens as it always did: this must never keep someone from their file.
// The web app has no other copies to ask, and no sockets or files.
#![cfg(not(target_arch = "wasm32"))]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::fs::{File, OpenOptions, TryLockError};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// First line of a list; a list written by another version of this format is left alone.
const FORMAT: &str = "doc4me-open-files 1";
/// How long to wait for another copy to finish with the lists.
const LOCK_WAIT: Duration = Duration::from_secs(1);
/// How long another copy gets to answer.
const ANSWER_WAIT: Duration = Duration::from_secs(2);
/// A file another copy has open is asked for again this often, in case that copy let go of it.
const RETRY: Duration = Duration::from_secs(5);
/// Longer requests and lists are ignored.
const MAX_REQUEST: u64 = 1 << 17;
const MAX_LIST: u64 = 1 << 22;

type Wake = Box<dyn Fn() + Send>;

/// This copy's open files, and the requests of other copies to show one of them.
pub struct OpenFiles {
    dir: PathBuf,
    id: String,
    port: u16,
    key: String,
    /// The lock on `<id>.alive`.
    _alive: File,
    /// The files last given to [`OpenFiles::set`], as given.
    asked: Vec<PathBuf>,
    /// The files on this copy's list: the full path, and the path as the application knows it.
    mine: Vec<(PathBuf, PathBuf)>,
    /// When to try again for the files another copy has open.
    retry: Option<Instant>,
    requests: Receiver<PathBuf>,
    wake: Arc<Mutex<Option<Wake>>>,
}

impl OpenFiles {
    /// Start listing this copy's files in `<settings>/open-files` and listening for other copies.
    /// `None` when that can't be done; files then open without looking at the other copies.
    pub fn start(settings: &Path) -> Option<OpenFiles> {
        Self::try_start(settings).map_err(|e| log::warn!("open files are not shared with other windows: {e}")).ok()
    }

    fn try_start(settings: &Path) -> std::io::Result<OpenFiles> {
        let dir = settings.join("open-files");
        std::fs::create_dir_all(&dir)?;
        let id = format!("{}-{}", std::process::id(), random_hex(8)?);
        let key = random_hex(32)?;
        // Only this computer can reach the loopback address, and a request needs the key.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        // Under the lock, so that no copy sees the file before it is locked and takes it for a left-over.
        let guard = lock(&dir)?;
        let alive = private().create_new(true).open(dir.join(format!("{id}.alive")))?;
        alive.try_lock()?;
        drop(guard);
        let (tx, requests) = channel();
        let wake: Arc<Mutex<Option<Wake>>> = Arc::default();
        let (thread_wake, thread_key) = (wake.clone(), key.clone());
        std::thread::Builder::new().name("open-files".into()).spawn(move || listen(&listener, &thread_key, &tx, &thread_wake))?;
        Ok(OpenFiles { dir, id, port, key, _alive: alive, asked: Vec::new(), mine: Vec::new(), retry: None, requests, wake })
    }

    /// Call `wake` when another copy asks for a file, so the application looks at [`Self::requested`].
    pub fn on_request(&self, wake: impl Fn() + Send + 'static) {
        let mut slot = self.wake.lock().unwrap_or_else(PoisonError::into_inner);
        // Now too: a request that came before the window existed is waiting.
        slot.insert(Box::new(wake))();
    }

    /// The files other copies asked for since the last call, as this application knows them (see
    /// [`Self::set`]): show each one's window.
    pub fn requested(&self) -> Vec<PathBuf> {
        let known = |full: PathBuf| self.mine.iter().find(|(f, _)| *f == full).map_or_else(|| full.clone(), |(_, path)| path.clone());
        self.requests.try_iter().map(known).collect()
    }

    /// At start-up, before the window opens: take `path` for this copy. `true` when another copy
    /// has it open and has been asked to show it, so there is nothing to open here.
    pub fn claim(&mut self, path: &Path) -> bool {
        let full = full_path(path);
        if self.mine.iter().any(|(f, _)| *f == full) {
            return false;
        }
        match self.take(&[(full.clone(), path.to_path_buf())]) {
            Ok(others) if others.is_empty() => {
                // So that `set` sees a change when the file doesn't open after all.
                self.asked.push(path.to_path_buf());
                false
            }
            Ok(others) => others.iter().any(|(_, owner)| owner.ask_to_show(&full)),
            Err(e) => {
                log::warn!("open files: {e}");
                false
            }
        }
    }

    /// Whether another copy has `path` open, asking it to show its window.
    pub fn show_elsewhere(&self, path: &Path) -> bool {
        let full = full_path(path);
        if self.mine.iter().any(|(f, _)| *f == full) {
            return false;
        }
        let owner = lock(&self.dir).map(|_guard| self.others().into_iter().find(|o| o.files.contains(&full)));
        match owner {
            // Asked with the lists unlocked: the answer may take a moment.
            Ok(owner) => owner.is_some_and(|o| o.ask_to_show(&full)),
            Err(e) => {
                log::warn!("open files: {e}");
                false
            }
        }
    }

    /// The files this copy has open now. Call every frame: nothing happens until they change.
    pub fn set<'a>(&mut self, paths: impl IntoIterator<Item = &'a Path>) {
        let paths: Vec<&Path> = paths.into_iter().collect();
        if self.asked != paths {
            self.asked = paths.into_iter().map(Path::to_path_buf).collect();
        } else if self.retry.is_none_or(|t| Instant::now() < t) {
            return;
        }
        self.retry = None;
        // A path already listed keeps its full path: resolving it again could wait on a slow disk.
        let mut wanted: Vec<(PathBuf, PathBuf)> = Vec::new();
        for path in &self.asked {
            let full = self.mine.iter().find(|(_, p)| p == path).map_or_else(|| full_path(path), |(f, _)| f.clone());
            if !wanted.iter().any(|(f, _)| *f == full) {
                wanted.push((full, path.clone()));
            }
        }
        self.mine.retain(|(f, _)| wanted.iter().any(|(w, _)| w == f));
        match self.take(&wanted) {
            Ok(others) if others.is_empty() => {}
            // Opened there at the same moment, or saved under a name open there.
            Ok(_) => self.retry = Some(Instant::now() + RETRY),
            Err(e) => {
                log::warn!("open files: {e}");
                self.retry = Some(Instant::now() + RETRY);
            }
        }
    }

    /// Put `files` on this copy's list, except those another copy has; returns these with their copy.
    fn take(&mut self, files: &[(PathBuf, PathBuf)]) -> std::io::Result<Vec<(PathBuf, Other)>> {
        let _guard = lock(&self.dir)?;
        let others = self.others();
        let mut elsewhere = Vec::new();
        for (full, path) in files {
            if let Some(mine) = self.mine.iter_mut().find(|(f, _)| f == full) {
                mine.1.clone_from(path);
            } else if let Some(o) = others.iter().find(|o| o.files.contains(full)) {
                elsewhere.push((full.clone(), o.clone()));
            } else {
                self.mine.push((full.clone(), path.clone()));
            }
        }
        self.write_list()?;
        Ok(elsewhere)
    }

    fn write_list(&self) -> std::io::Result<()> {
        let mut text = format!("{FORMAT}\n{} {}\n", self.port, self.key);
        for (full, _) in &self.mine {
            text.push_str(&hex(full.as_os_str().as_encoded_bytes()));
            text.push('\n');
        }
        // Read only under the lock, so it needs no temporary file.
        private().create(true).truncate(true).open(self.dir.join(format!("{}.list", self.id)))?.write_all(text.as_bytes())
    }

    /// The other running copies, deleting what ended ones left. Call with the lists locked.
    fn others(&self) -> Vec<Other> {
        let Ok(entries) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut others = Vec::new();
        for alive in entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "alive")) {
            if alive.file_stem().is_some_and(|s| *s == *self.id) {
                continue;
            }
            let list = alive.with_extension("list");
            let ended = match File::options().write(true).open(&alive) {
                // Closed again before deleting: Windows keeps an open file.
                Ok(f) => f.try_lock().is_ok(),
                Err(_) => false,
            };
            if ended {
                let _ = std::fs::remove_file(&list);
                let _ = std::fs::remove_file(&alive);
            } else if let Some(o) = Other::read(&list) {
                others.push(o);
            }
        }
        others
    }
}

impl Drop for OpenFiles {
    fn drop(&mut self) {
        // The lists only; the next copy to look deletes `<id>.alive`, which is still locked here.
        if let Ok(_guard) = lock(&self.dir) {
            let _ = std::fs::remove_file(self.dir.join(format!("{}.list", self.id)));
        }
    }
}

/// Another running copy.
#[derive(Clone)]
struct Other {
    port: u16,
    key: String,
    files: Vec<PathBuf>,
}

impl Other {
    fn read(list: &Path) -> Option<Other> {
        let mut text = String::new();
        File::open(list).ok()?.take(MAX_LIST).read_to_string(&mut text).ok()?;
        let mut lines = text.lines();
        if lines.next()? != FORMAT {
            return None;
        }
        let (port, key) = lines.next()?.split_once(' ')?;
        // Compared with this computer's own paths, so an odd one only never matches.
        let files = lines.filter_map(unhex).filter_map(|b| String::from_utf8(b).ok()).map(PathBuf::from).collect();
        Some(Other { port: port.parse().ok()?, key: key.to_string(), files })
    }

    /// Ask the copy to show `full`'s window; whether it said it will.
    fn ask_to_show(&self, full: &Path) -> bool {
        let ask = || -> std::io::Result<bool> {
            let mut s = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.port)), ANSWER_WAIT)?;
            s.set_read_timeout(Some(ANSWER_WAIT))?;
            s.set_write_timeout(Some(ANSWER_WAIT))?;
            s.write_all(format!("{} {}\n", self.key, hex(full.as_os_str().as_encoded_bytes())).as_bytes())?;
            let mut answer = String::new();
            s.take(16).read_to_string(&mut answer)?;
            Ok(answer == "ok\n")
        };
        ask().unwrap_or_else(|e| {
            log::warn!("open files: the window that has the file doesn't answer: {e}");
            false
        })
    }
}

/// Take the requests of other copies.
fn listen(listener: &TcpListener, key: &str, requests: &Sender<PathBuf>, wake: &Mutex<Option<Wake>>) {
    for stream in listener.incoming() {
        let Ok(stream) = stream else {
            // Such as too many open files: don't spin.
            std::thread::sleep(Duration::from_millis(100));
            continue;
        };
        let Some(path) = read_request(&stream, key) else { continue };
        if requests.send(path).is_err() {
            return;
        }
        if let Some(wake) = &*wake.lock().unwrap_or_else(PoisonError::into_inner) {
            wake();
        }
        let _ = (&stream).write_all(b"ok\n");
    }
}

fn read_request(stream: &TcpStream, key: &str) -> Option<PathBuf> {
    stream.set_read_timeout(Some(ANSWER_WAIT)).ok()?;
    stream.set_write_timeout(Some(ANSWER_WAIT)).ok()?;
    let mut line = String::new();
    BufReader::new(stream.take(MAX_REQUEST)).read_line(&mut line).ok()?;
    let (given, path) = line.strip_suffix('\n')?.split_once(' ')?;
    if !same_key(given, key) {
        return None;
    }
    Some(PathBuf::from(String::from_utf8(unhex(path)?).ok()?))
}

/// Compares in time that doesn't tell where the keys differ.
fn same_key(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Wait for the lists; unlocked when the file is dropped.
fn lock(dir: &Path) -> std::io::Result<File> {
    let file = private().create(true).truncate(false).open(dir.join("lock"))?;
    let end = Instant::now() + LOCK_WAIT;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
            Err(e) => return Err(e.into()),
        }
    }
}

/// Files only this user can read: the lists hold keys and file names.
fn private() -> OpenOptions {
    let mut o = OpenOptions::new();
    o.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o
}

/// The one name of a file: absolute, links resolved, and on Windows and macOS spelled as on the disk.
fn full_path(path: &Path) -> PathBuf {
    path.canonicalize().or_else(|_| std::path::absolute(path)).unwrap_or_else(|_| path.to_path_buf())
}

fn random_hex(bytes: usize) -> std::io::Result<String> {
    let mut b = vec![0; bytes];
    getrandom::fill(&mut b).map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(hex(&b))
}

/// Paths are written as hexadecimal bytes: a name can hold line breaks and spaces.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| text.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

#[cfg(test)]
mod tests;
