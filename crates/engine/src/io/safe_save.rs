//! Sibling temporary files owned by one save. The destination changes only after preparation
//! succeeds; concurrent saves have separate files and the last successful replacement wins.
//!
//! Some network shares refuse to replace a file in one step. The previous version is then moved
//! into a private folder beside it, the new one takes its name, and the previous one is removed;
//! when the new one can't take the name the previous one goes back. The document's bytes are
//! never overwritten in place, so there is a whole version of it at every moment.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let permissions = match fs::metadata(path) {
        Ok(meta) if meta.is_file() => Some(meta.permissions()),
        Ok(_) => None,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    // A new document gets the usual mode (0666 less the umask); a replaced one keeps its own,
    // and its temporary file stays private until that mode is applied.
    let private = permissions.is_some();
    replace_with(path, private, !protected(bytes), |file| {
        file.write_all(bytes)?;
        finish(file, permissions, |f, p| f.set_permissions(p), File::sync_all)
    })
}

/// Folders holding a previous version that couldn't be removed after a save by this process.
static LEFT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
const BACKUP_PREFIX: &str = ".doc4me-previous-";

/// How many previous versions saves had to leave beside their documents.
pub(crate) fn left_backups() -> usize {
    LEFT.lock().map(|l| l.len()).unwrap_or(0)
}

/// Try again to remove them. Returns how many are gone.
pub(crate) fn reclaim_left_backups() -> usize {
    let Ok(mut left) = LEFT.lock() else { return 0 };
    let before = left.len();
    left.retain(|dir| !remove_backup(dir, &Os));
    before - left.len()
}

/// Remove a backup folder this module made and the one file in it. Anything else inside stays.
fn remove_backup(dir: &Path, os: &impl Ops) -> bool {
    if !dir.exists() {
        return true;
    }
    let ours = dir.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(BACKUP_PREFIX));
    let file = fs::read_dir(dir).ok().and_then(|mut d| d.next()).and_then(Result::ok);
    let emptied = file.is_none_or(|f| f.file_type().is_ok_and(|t| t.is_file()) && os.remove_file(&f.path()).is_ok());
    ours && emptied && fs::remove_dir(dir).is_ok()
}

/// The file operations a share can refuse, so tests can refuse them.
trait Ops {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    /// Give `from` the name `to`, which nothing may have.
    fn place(&self, from: &Path, to: &Path) -> io::Result<()> {
        match fs::hard_link(from, to) {
            Ok(()) => {
                // Both names are the same whole file now; one left over does no harm.
                let _ = fs::remove_file(from);
                Ok(())
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => Err(e),
            // No hard links here.
            Err(_) => match fs::symlink_metadata(to) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => fs::rename(from, to),
                Err(e) => Err(e),
                Ok(_) => Err(io::ErrorKind::AlreadyExists.into()),
            },
        }
    }
    fn remove_file(&self, path: &Path) -> io::Result<()> {
        fs::remove_file(path)
    }
}
struct Os;
impl Ops for Os {}

/// Another program can hold a file for a moment on Windows; the same errors stand for a share
/// that never replaces files. `ResourceBusy` is how a Samba share opened from a Linux file manager
/// can refuse to replace a file.
fn refused(e: &io::Error) -> bool {
    matches!(e.kind(), io::ErrorKind::PermissionDenied | io::ErrorKind::AlreadyExists | io::ErrorKind::ResourceBusy)
        || (cfg!(windows) && matches!(e.raw_os_error(), Some(32 | 33)))
}

/// Whether the file at `path` is gone. For a moment the system can go on listing a file that a
/// network share has already deleted, so a listed file is opened too.
fn is_gone(path: &Path) -> bool {
    is_gone_with(path, || {
        let mut options = OpenOptions::new();
        options.read(true);
        // Never wait for a pipe, or follow a link, that took the file's place in between.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NOFOLLOW | libc::O_NONBLOCK);
        options.open(path).map(drop)
    })
}

fn is_gone_with(path: &Path, open: impl FnOnce() -> io::Result<()>) -> bool {
    let missing = |e: io::Error| e.kind() == io::ErrorKind::NotFound;
    match fs::symlink_metadata(path) {
        Ok(meta) => meta.is_file() && open().err().is_some_and(missing),
        Err(e) => missing(e),
    }
}

fn replace(temp: &Path, destination: &Path, may_move_aside: bool, os: &impl Ops) -> Result<(), Failed> {
    let mut result = os.rename(temp, destination);
    for ms in [15, 30, 60] {
        match &result {
            Err(e) if cfg!(windows) && refused(e) => std::thread::sleep(std::time::Duration::from_millis(ms)),
            _ => break,
        }
        result = os.rename(temp, destination);
    }
    let Err(e) = result else { return Ok(()) };
    // The share deleted the old file and then refused the name: there is nothing left to move aside.
    if refused(&e) && is_gone(destination) {
        return os
            .place(temp, destination)
            .map_err(|e| Failed { error: io::Error::new(e.kind(), format!("{e}; the new version is at {}", temp.display())), keep_temp: true });
    }
    let meta = fs::symlink_metadata(destination);
    let plain = meta.is_ok_and(|m| m.is_file() && !(cfg!(windows) && m.permissions().readonly()));
    if !may_move_aside || !plain || !refused(&e) { Err(Failed::unchanged(e)) } else { move_aside(temp, destination, e, os) }
}

/// Why a save failed, and whether the temporary file must stay as the only copy in reach.
struct Failed {
    error: io::Error,
    keep_temp: bool,
}

impl Failed {
    fn unchanged(error: io::Error) -> Self {
        Self { error, keep_temp: false }
    }
}

fn move_aside(temp: &Path, destination: &Path, why: io::Error, os: &impl Ops) -> Result<(), Failed> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let Some(name) = destination.file_name() else { return Err(Failed::unchanged(why)) };
    let mut made = None;
    for _ in 0..128 {
        let dir = destination.with_file_name(format!("{BACKUP_PREFIX}{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        match builder.create(&dir) {
            Ok(()) => {
                made = Some(dir);
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(_) => break,
        }
    }
    let Some(dir) = made else { return Err(Failed::unchanged(why)) };
    let previous = dir.join(name);
    if os.rename(destination, &previous).is_err() {
        let _ = fs::remove_dir(&dir);
        return Err(Failed::unchanged(why));
    }
    if let Err(e) = os.place(temp, destination) {
        return match os.place(&previous, destination) {
            Ok(()) => {
                let _ = fs::remove_dir(&dir);
                Err(Failed::unchanged(e))
            }
            Err(back) => Err(Failed {
                error: io::Error::new(
                    e.kind(),
                    format!(
                        "{e}; the previous version couldn't be put back ({back}). It is at {}, and the new version at {}",
                        previous.display(),
                        temp.display()
                    ),
                ),
                keep_temp: true,
            }),
        };
    }
    if !remove_backup(&dir, os) {
        log::warn!("the previous version stays at {}", previous.display());
        if let Ok(mut left) = LEFT.lock() {
            left.push(dir);
        }
    }
    Ok(())
}

/// A document being protected must not leave its unprotected version behind, so it is never
/// moved aside.
fn protected(bytes: &[u8]) -> bool {
    doc4me_docx::is_encrypted(bytes) || (bytes.starts_with(b"PK") && doc4me_formats::odt::is_encrypted(bytes))
}

/// Some network shares reject chmod or fsync although writing and renaming work. Other errors
/// still prevent replacement of the destination.
fn finish(
    file: &File,
    permissions: Option<fs::Permissions>,
    chmod: impl FnOnce(&File, fs::Permissions) -> io::Result<()>,
    sync: impl FnOnce(&File) -> io::Result<()>,
) -> io::Result<()> {
    if let Some(permissions) = permissions {
        chmod(file, permissions).or_else(skip_unsupported)?;
    }
    sync(file).or_else(skip_unsupported)
}

fn skip_unsupported(e: io::Error) -> io::Result<()> {
    // ENOTTY; ENOTSUP and EOPNOTSUPP, which std doesn't count as `Unsupported`; and on Apple
    // systems EINVAL, how some file systems refuse a full flush.
    const CODES: &[i32] = if cfg!(any(target_os = "linux", target_os = "android")) {
        &[25, 95]
    } else if cfg!(target_vendor = "apple") {
        &[22, 25, 45, 102]
    } else if cfg!(unix) {
        &[25, 45]
    } else {
        &[]
    };
    if e.kind() == io::ErrorKind::Unsupported || e.raw_os_error().is_some_and(|code| CODES.contains(&code)) { Ok(()) } else { Err(e) }
}

fn replace_with(path: &Path, private: bool, may_move_aside: bool, prepare: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    let mut temp = match Temporary::create(path, private) {
        Ok(temp) => temp,
        // macOS lets an app write the file picked in the Save panel inside a protected folder, not
        // a temporary file beside it; a read-only folder refuses it too.
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return create_directly(path, e, prepare),
        Err(e) => return Err(e),
    };
    prepare(temp.file()?)?;
    temp.commit(path, may_move_aside, &Os)
}

/// No temporary file may be created beside `path` (`refused` says why). A file that doesn't exist
/// yet is created directly (there is no previous version to lose) and removed again if the save
/// fails. Anything already at `path` is left untouched, and the error says how to save instead.
fn create_directly(path: &Path, refused: io::Error, prepare: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<()> {
    // `create_new` never opens an existing file or follows a link, so it can't touch one.
    let mut file = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            return Err(guided(
                refused,
                "This folder doesn't let Doc4Me create the temporary file a safe save needs, so the existing file was left unchanged.",
            ));
        }
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(guided(e, "Doc4Me can't create files in this folder.")),
        Err(e) => return Err(e),
    };
    let Err(failed) = prepare(&mut file) else { return Ok(()) };
    drop(file);
    match fs::remove_file(path) {
        Ok(()) => Err(failed),
        Err(e) => Err(io::Error::new(failed.kind(), format!("{failed}; removing the incomplete new file also failed ({e})"))),
    }
}

/// `e`, then `why`, then how to save anyway: Save As to another folder, or access to this one.
fn guided(e: io::Error, why: &str) -> io::Error {
    let access = if cfg!(target_os = "macos") {
        "allow Doc4Me to use this folder in System Settings › Privacy & Security › Files and Folders"
    } else {
        "get write access to this folder"
    };
    io::Error::new(e.kind(), format!("{e}. {why} Use Save As to save the document in another folder, or {access}, then save again."))
}

struct Temporary {
    path: PathBuf,
    file: Option<File>,
    committed: bool,
}

impl Temporary {
    /// `private`: create the file readable by its owner only (0600) rather than with the default
    /// mode (0666 less the umask).
    fn create(destination: &Path, private: bool) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        if destination.file_name().is_none() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "save destination needs a file name"));
        }
        // A short name also works beside a destination already at the filename-length limit.
        for _ in 0..128 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = destination.with_file_name(format!(".doc4me-save-{}-{id}.tmp", std::process::id()));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            if private {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            #[cfg(not(unix))]
            let _ = private;
            match options.open(&path) {
                Ok(file) => return Ok(Self { path, file: Some(file), committed: false }),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(io::ErrorKind::AlreadyExists, "could not create a save temporary file"))
    }

    fn file(&mut self) -> io::Result<&mut File> {
        self.file.as_mut().ok_or_else(|| io::Error::other("save temporary file is closed"))
    }

    fn commit(mut self, destination: &Path, may_move_aside: bool, os: &impl Ops) -> io::Result<()> {
        // Close before replacement, including on Windows.
        drop(self.file.take());
        let result = replace(&self.path, destination, may_move_aside, os);
        self.committed = result.as_ref().map_or_else(|e| e.keep_temp, |()| true);
        result.map_err(|e| e.error)
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        drop(self.file.take());
        if !self.committed {
            // If filesystem permissions change, cleanup can fail too. Never remove a neighbour
            // or the destination to compensate for a failed save.
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!("doc4me-save-owner-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
        fn target(&self) -> PathBuf {
            self.0.join("original.docx")
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn partial_and_complete_preparation_failures_leave_original_and_no_owned_temp() {
        for partial in [true, false] {
            let d = Scratch::new();
            let path = d.target();
            fs::write(&path, b"Original bytes.").unwrap();
            let err = replace_with(&path, true, true, |file| {
                file.write_all(if partial { b"Partial" } else { b"Complete replacement bytes." })?;
                Err(io::Error::other("injected preparation failure"))
            })
            .unwrap_err();
            assert!(err.to_string().contains("injected"));
            assert_eq!(fs::read(&path).unwrap(), b"Original bytes.");
            assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
        }
    }

    #[test]
    fn overlapping_prepared_saves_keep_separate_bytes_and_commit_complete_files() {
        let d = Scratch::new();
        let path = d.target();
        fs::write(&path, b"Original bytes.").unwrap();
        let mut first = Temporary::create(&path, true).unwrap();
        let mut second = Temporary::create(&path, true).unwrap();
        assert_ne!(first.path, second.path);
        first.file().unwrap().write_all(b"First complete save.").unwrap();
        second.file().unwrap().write_all(b"Second complete save.").unwrap();
        first.file().unwrap().sync_all().unwrap();
        second.file().unwrap().sync_all().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Original bytes.");
        first.commit(&path, true, &Os).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"First complete save.");
        second.commit(&path, true, &Os).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Second complete save.");
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 1);
    }

    /// Exports (`write_file`) replace the destination instead of truncating it in place: another
    /// hard link to the old file keeps the old bytes, and no temporary file is left behind.
    #[test]
    fn write_file_replaces_the_destination_instead_of_truncating_it() {
        let d = Scratch::new();
        let path = d.target();
        let alias = d.0.join("alias.docx");
        fs::write(&path, b"Original bytes.").unwrap();
        fs::hard_link(&path, &alias).unwrap();
        crate::io::write_file(&path.to_string_lossy(), b"Exported bytes.").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Exported bytes.");
        assert_eq!(fs::read(&alias).unwrap(), b"Original bytes.");
        assert_eq!(fs::read_dir(&d.0).unwrap().count(), 2);
    }

    #[test]
    fn unsupported_share_operations_do_not_discard_the_save() {
        let folder = Scratch::new();
        let path = folder.target();
        fs::write(&path, b"Original").unwrap();
        let permissions = fs::metadata(&path).unwrap().permissions();
        replace_with(&path, true, true, |file| {
            file.write_all(b"Saved on share")?;
            finish(file, Some(permissions.clone()), |_, _| Err(io::ErrorKind::Unsupported.into()), |_| Err(io::ErrorKind::Unsupported.into()))
        })
        .unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"Saved on share");
        let failure = replace_with(&path, true, true, |file| {
            file.write_all(b"Not saved")?;
            finish(file, Some(permissions), |_, _| Err(io::ErrorKind::PermissionDenied.into()), |_| Ok(()))
        });
        assert_eq!(failure.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(fs::read(&path).unwrap(), b"Saved on share");
    }

    #[cfg(unix)]
    #[test]
    fn new_temporary_files_are_private_until_prepared() {
        use std::os::unix::fs::PermissionsExt;
        let d = Scratch::new();
        let temp = Temporary::create(&d.target(), true).unwrap();
        assert_eq!(fs::metadata(&temp.path).unwrap().permissions().mode() & 0o777, 0o600);
    }

    /// A new document gets the default mode, as `fs::write` would give it — not 0600; a replaced
    /// document keeps its own mode.
    #[cfg(unix)]
    #[test]
    fn new_documents_get_the_default_mode_and_replaced_ones_keep_theirs() {
        use std::os::unix::fs::PermissionsExt;
        let d = Scratch::new();
        let reference = d.0.join("reference.docx");
        fs::write(&reference, b"x").unwrap();
        let default_mode = fs::metadata(&reference).unwrap().permissions().mode() & 0o777;
        let path = d.target();
        write(&path, b"New document.").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, default_mode);
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
        write(&path, b"Saved again.").unwrap();
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o640);
        assert_eq!(fs::read(&path).unwrap(), b"Saved again.");
    }

    /// A share that refuses to replace files, and more on request.
    #[derive(Default)]
    struct Share {
        no_move: bool,
        no_place: std::cell::Cell<u32>,
        no_remove: bool,
    }
    impl Ops for Share {
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            if to.exists() || self.no_move { Err(io::ErrorKind::PermissionDenied.into()) } else { fs::rename(from, to) }
        }
        fn place(&self, from: &Path, to: &Path) -> io::Result<()> {
            if self.no_place.get() > 0 {
                self.no_place.set(self.no_place.get() - 1);
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Os.place(from, to)
        }
        fn remove_file(&self, path: &Path) -> io::Result<()> {
            if self.no_remove { Err(io::ErrorKind::PermissionDenied.into()) } else { fs::remove_file(path) }
        }
    }

    fn save_on(d: &Scratch, aside: bool, share: &Share) -> io::Result<()> {
        fs::write(d.target(), b"old").unwrap();
        let mut t = Temporary::create(&d.target(), true).unwrap();
        t.file().unwrap().write_all(b"new").unwrap();
        t.commit(&d.target(), aside, share)
    }

    fn names(d: &Scratch) -> usize {
        fs::read_dir(&d.0).unwrap().count()
    }

    /// A share deletes the old file and then refuses its name: the new version still takes it.
    #[test]
    fn a_share_that_deletes_the_file_and_refuses_the_name_still_saves() {
        struct Deletes;
        impl Ops for Deletes {
            fn rename(&self, _: &Path, to: &Path) -> io::Result<()> {
                let _ = fs::remove_file(to);
                Err(io::ErrorKind::ResourceBusy.into())
            }
        }
        let d = Scratch::new();
        fs::write(d.target(), b"old").unwrap();
        let mut t = Temporary::create(&d.target(), true).unwrap();
        t.file().unwrap().write_all(b"new").unwrap();
        t.commit(&d.target(), false, &Deletes).unwrap();
        assert_eq!((fs::read(d.target()).unwrap(), names(&d)), (b"new".to_vec(), 1));
        // Listed, but no longer there when opened.
        assert!(is_gone_with(&d.target(), || Err(io::ErrorKind::NotFound.into())));
        assert!(!is_gone_with(&d.target(), || Err(io::ErrorKind::PermissionDenied.into())) && !is_gone(&d.target()));
    }

    #[test]
    fn a_folder_that_refuses_temporary_files_takes_a_new_file_and_never_touches_an_old_one() {
        let d = Scratch::new();
        let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
        create_directly(&d.target(), denied(), |f| f.write_all(b"first")).unwrap();
        let e = create_directly(&d.target(), denied(), |f| f.write_all(b"second")).unwrap_err().to_string();
        assert!(e.contains("left unchanged") && e.contains("Save As"), "{e}");
        assert_eq!(fs::read(d.target()).unwrap(), b"first");
        let other = d.0.join("other.docx");
        assert!(create_directly(&other, denied(), |f| f.write_all(b"half").and(Err(io::Error::other("full")))).is_err());
        assert!(!other.exists(), "an incomplete new file is removed");
    }

    #[test]
    fn a_share_that_never_replaces_files_still_saves() {
        let d = Scratch::new();
        save_on(&d, true, &Share::default()).unwrap();
        assert_eq!((fs::read(d.target()).unwrap(), names(&d)), (b"new".to_vec(), 1), "nothing is left beside it");
    }

    #[test]
    fn a_refused_save_leaves_the_previous_version() {
        for (aside, share) in [
            (false, Share::default()),
            (true, Share { no_move: true, ..Default::default() }),
            (true, Share { no_place: 1.into(), ..Default::default() }),
        ] {
            let d = Scratch::new();
            assert!(save_on(&d, aside, &share).is_err());
            assert_eq!((fs::read(d.target()).unwrap(), names(&d)), (b"old".to_vec(), 1));
        }
    }

    #[test]
    fn both_versions_stay_when_neither_can_take_the_name() {
        let d = Scratch::new();
        let e = save_on(&d, true, &Share { no_place: 2.into(), ..Default::default() }).unwrap_err().to_string();
        assert!(!d.target().exists() && e.contains(BACKUP_PREFIX) && e.contains(".doc4me-save-"), "{e}");
        assert_eq!(names(&d), 2);
    }

    #[test]
    fn a_version_that_could_not_be_removed_is_reclaimed_later() {
        let d = Scratch::new();
        save_on(&d, true, &Share { no_remove: true, ..Default::default() }).unwrap();
        assert_eq!((fs::read(d.target()).unwrap(), names(&d)), (b"new".to_vec(), 2));
        assert!(left_backups() >= 1 && reclaim_left_backups() >= 1);
        assert_eq!(names(&d), 1);
        // Never a folder that isn't ours.
        let other = d.0.join("mine");
        fs::create_dir(&other).unwrap();
        assert!(!remove_backup(&other, &Os) && other.exists());
    }

    #[test]
    fn protected_bytes_are_recognised() {
        let doc = doc4me_doc::Document::from_text("x");
        assert!(!protected(b"plain") && !protected(&doc4me_docx::write(&doc).unwrap()));
        for name in ["a.docx", "a.odt"] {
            assert!(protected(&crate::io::save_bytes_with(name, &doc, Some("pw"), &Default::default()).unwrap()));
        }
    }
}
