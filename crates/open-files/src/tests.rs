use super::*;

/// A scratch folder, removed at the end.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("doc4me-open-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("settings")).unwrap();
        Scratch(dir)
    }
    fn copy(&self) -> OpenFiles {
        OpenFiles::try_start(&self.0.join("settings")).unwrap()
    }
    fn file(&self, name: &str) -> PathBuf {
        let path = self.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "x").unwrap();
        path
    }
    fn listed(&self) -> usize {
        std::fs::read_dir(self.0.join("settings/open-files")).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|e| e == "list")).count()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_file_open_in_one_copy_is_shown_there_instead_of_opening_again() {
    let s = Scratch::new("twice");
    let file = s.file("รายงาน ฉบับที่ 1.docx");
    let (mut first, mut second) = (s.copy(), s.copy());
    assert!(!first.claim(&file), "nothing has it open yet");
    let woken = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = woken.clone();
    first.on_request(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let before = woken.load(std::sync::atomic::Ordering::SeqCst);
    assert!(second.claim(&file));
    assert_eq!(first.requested(), std::slice::from_ref(&file), "the first copy is asked to show it");
    assert!(woken.load(std::sync::atomic::Ordering::SeqCst) > before, "and is woken for it");
    assert!(second.show_elsewhere(&file));
    assert_eq!(first.requested(), std::slice::from_ref(&file));
    assert!(first.requested().is_empty());
    // Its own file is not elsewhere.
    assert!(!first.show_elsewhere(&file));
    assert!(!first.claim(&file));
}

#[test]
fn the_same_name_in_another_folder_is_another_file() {
    let s = Scratch::new("names");
    let (a, b) = (s.file("a/report.docx"), s.file("b/report.docx"));
    let (mut first, mut second) = (s.copy(), s.copy());
    assert!(!first.claim(&a));
    assert!(!second.show_elsewhere(&b));
    assert!(!second.claim(&b));
    assert!(first.requested().is_empty());
}

#[test]
fn another_spelling_of_the_path_is_the_same_file_and_comes_back_as_the_owner_knows_it() {
    let s = Scratch::new("spelling");
    let file = s.file("a/report.docx");
    let other = s.0.join("a/../a/./report.docx");
    let (mut first, second) = (s.copy(), s.copy());
    first.set([other.as_path()]);
    assert!(second.show_elsewhere(&file));
    assert_eq!(first.requested(), [other]);
}

#[test]
fn a_closed_or_renamed_document_lets_its_file_go() {
    let s = Scratch::new("closed");
    let (a, b) = (s.file("a.docx"), s.file("b.docx"));
    let (mut first, second) = (s.copy(), s.copy());
    first.set([a.as_path()]);
    assert!(second.show_elsewhere(&a));
    // Saved under another name.
    first.set([b.as_path()]);
    assert!(!second.show_elsewhere(&a));
    assert!(second.show_elsewhere(&b));
    first.set([]);
    assert!(!second.show_elsewhere(&b));
}

#[test]
fn a_claimed_file_that_did_not_open_is_let_go() {
    let s = Scratch::new("failed");
    let file = s.file("a.docx");
    let (mut first, second) = (s.copy(), s.copy());
    assert!(!first.claim(&file));
    // The first frame: no document has it.
    first.set([]);
    assert!(!second.show_elsewhere(&file));
}

#[test]
fn a_copy_that_ended_no_longer_has_its_files() {
    let s = Scratch::new("ended");
    let file = s.file("a.docx");
    let mut first = s.copy();
    let second = s.copy();
    assert!(!first.claim(&file));
    drop(first);
    assert!(!second.show_elsewhere(&file));
    // One that crashed leaves its files, but no lock.
    let dir = s.0.join("settings/open-files");
    std::fs::write(dir.join("1-dead.alive"), "").unwrap();
    std::fs::write(dir.join("1-dead.list"), format!("{FORMAT}\n1 key\n{}\n", hex(full_path(&file).as_os_str().as_encoded_bytes()))).unwrap();
    assert!(!second.show_elsewhere(&file));
    assert!(!dir.join("1-dead.alive").exists() && !dir.join("1-dead.list").exists(), "and they are cleaned up");
}

#[test]
fn a_copy_that_does_not_answer_never_keeps_the_file_from_opening() {
    let s = Scratch::new("silent");
    let file = s.file("a.docx");
    let mut second = s.copy();
    // A running copy (its lock is held) that listens on no port.
    let dir = s.0.join("settings/open-files");
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    let alive = File::create(dir.join("1-busy.alive")).unwrap();
    alive.try_lock().unwrap();
    std::fs::write(dir.join("1-busy.list"), format!("{FORMAT}\n{port} key\n{}\n", hex(full_path(&file).as_os_str().as_encoded_bytes()))).unwrap();
    assert!(!second.claim(&file));
    assert!(!second.show_elsewhere(&file));
}

#[test]
fn a_request_without_the_key_or_with_junk_is_refused() {
    let s = Scratch::new("key");
    let file = s.file("a.docx");
    let mut first = s.copy();
    assert!(!first.claim(&file));
    let path = hex(full_path(&file).as_os_str().as_encoded_bytes());
    for junk in [format!("{} {path}\n", "0".repeat(64)), format!("{} zz\n", first.key), "\n".into(), format!("{} {path}", first.key), "é é\n".into()]
    {
        let mut c = TcpStream::connect((Ipv4Addr::LOCALHOST, first.port)).unwrap();
        c.write_all(junk.as_bytes()).unwrap();
        c.shutdown(std::net::Shutdown::Write).unwrap();
        let mut answer = String::new();
        let _ = c.read_to_string(&mut answer);
        assert_eq!(answer, "", "{junk:?}");
    }
    assert!(first.requested().is_empty());
}

#[test]
fn copies_started_together_agree_on_one_owner() {
    let s = Scratch::new("race");
    let file = s.file("a.docx");
    let copies: Vec<_> = (0..8).map(|_| s.copy()).collect();
    let start = Arc::new(std::sync::Barrier::new(copies.len()));
    let threads: Vec<_> = copies
        .into_iter()
        .map(|mut c| {
            let (start, file) = (start.clone(), file.clone());
            std::thread::spawn(move || {
                start.wait();
                let shown = c.claim(&file);
                (c, shown)
            })
        })
        .collect();
    let done: Vec<_> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(done.iter().filter(|(_, shown)| !shown).count(), 1, "one opens it");
    assert_eq!(done.iter().map(|(c, _)| c.requested().len()).sum::<usize>(), 7, "and is asked by the others");
    assert_eq!(s.listed(), 8);
}
