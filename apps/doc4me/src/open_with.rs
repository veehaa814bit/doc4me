//! Open With… for a file taken from a document: a private copy in the temporary folder is handed
//! to the system's own app chooser, so the user picks what opens it and nothing the document names
//! runs. Linux: the desktop portal's `OpenURI.OpenFile` with `ask`. Windows: `OpenWith.exe`.
//! The copy stays: Doc4Me can't tell when the other app is done with it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::channel;

use doc4me_ui_egui::ui_commands::OpenWith;

/// The hook, where the system has a chooser Doc4Me can use.
pub fn hook(ctx: &egui::Context) -> Option<OpenWith> {
    if cfg!(target_os = "macos") {
        return None;
    }
    let ctx = ctx.clone();
    Some(Box::new(move |name, bytes| {
        let (tx, rx) = channel();
        let (worker, ctx) = (tx.clone(), ctx.clone());
        // Off the UI thread: the portal answers when the user has chosen.
        let spawned = std::thread::Builder::new().name("open-with".into()).spawn(move || {
            let result = copy(&std::env::temp_dir(), &name, &bytes).map_err(|e| e.to_string()).and_then(|path| chooser(&path));
            let _ = worker.send(result);
            ctx.request_repaint();
        });
        if let Err(e) = spawned {
            let _ = tx.send(Err(e.to_string()));
        }
        rx
    }))
}

/// Write `bytes` as `name` in a new folder under `root` that only this user can read.
fn copy(root: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or_default();
    let dir = root.join(format!("doc4me-embedded-{}-{stamp}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    // Not `create_all`: the folder must be new, not one someone else made first.
    builder.create(&dir)?;
    // The name was checked to be a plain one; only its last part is used all the same.
    let name = Path::new(name).file_name().ok_or_else(|| std::io::Error::other("no file name"))?;
    let path = dir.join(name);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(&path)?;
    if cfg!(windows) {
        // The mark of a file from the internet: apps open it in their protected mode. Where it
        // can't be written the copy isn't handed on.
        let mut stream = path.as_os_str().to_owned();
        stream.push(":Zone.Identifier");
        std::fs::write(stream, "[ZoneTransfer]\r\nZoneId=3\r\n")?;
    }
    file.write_all(bytes)?;
    Ok(path)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn chooser(path: &Path) -> Result<(), String> {
    use std::collections::HashMap;
    use zbus::MatchRule;
    use zbus::message::Type;
    use zbus::zvariant::{Fd, OwnedObjectPath, OwnedValue, Value};
    const PORTAL: &str = "org.freedesktop.portal.Desktop";
    let error = |e: zbus::Error| e.to_string();
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let connection = zbus::blocking::Connection::session().map_err(error)?;
    let sender = connection.unique_name().map(|n| n.as_str().trim_start_matches(':').replace('.', "_")).ok_or("no name on the session bus")?;
    // Listening starts before anything is asked, so the answer can't be missed.
    let incoming = zbus::blocking::MessageIterator::from(&connection);
    let bus = zbus::blocking::fdo::DBusProxy::new(&connection).map_err(error)?;
    let response = MatchRule::builder()
        .msg_type(Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|b| b.member("Response"))
        .and_then(|b| b.path_namespace(format!("/org/freedesktop/portal/desktop/request/{sender}")))
        .map_err(error)?
        .build();
    // The bus says when the portal itself is gone, so the wait never outlives it.
    let left = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender("org.freedesktop.DBus")
        .and_then(|b| b.interface("org.freedesktop.DBus"))
        .and_then(|b| b.member("NameOwnerChanged"))
        .and_then(|b| b.arg(0, PORTAL))
        .map_err(error)?
        .build();
    bus.add_match_rule(response).map_err(|e| e.to_string())?;
    bus.add_match_rule(left).map_err(|e| e.to_string())?;
    let options: HashMap<&str, Value> = HashMap::from([("ask", Value::from(true))]);
    let reply = connection
        .call_method(
            Some(PORTAL),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.OpenURI"),
            "OpenFile",
            &("", Fd::from(&file), options),
        )
        .map_err(error)?;
    let request: OwnedObjectPath = reply.body().deserialize().map_err(error)?;
    for message in incoming {
        let message = message.map_err(error)?;
        let header = message.header();
        if header.message_type() != Type::Signal {
            continue;
        }
        match header.member().map(|m| m.as_str()) {
            Some("Response") if header.path().is_some_and(|p| p.as_str() == request.as_str()) => {
                let (code, _): (u32, HashMap<String, OwnedValue>) = message.body().deserialize().map_err(error)?;
                // 0: an app was picked; 1: the user closed the chooser.
                return if code <= 1 { Ok(()) } else { Err("the app chooser reported an error".into()) };
            }
            Some("NameOwnerChanged") => {
                let (name, _, owner): (String, String, String) = message.body().deserialize().map_err(error)?;
                if name == PORTAL && owner.is_empty() {
                    return Err("the app chooser's service stopped".into());
                }
            }
            _ => {}
        }
    }
    Err("the app chooser closed without answering".into())
}

#[cfg(windows)]
fn chooser(path: &Path) -> Result<(), String> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let program = Path::new(&root).join("System32").join("OpenWith.exe");
    std::process::Command::new(program).arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(not(any(windows, all(unix, not(target_os = "macos")))))]
fn chooser(_: &Path) -> Result<(), String> {
    Err("this system has no app chooser Doc4Me can use".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_private_and_never_reuse_a_folder() {
        let root = std::env::temp_dir().join(format!("doc4me-open-with-test-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let a = copy(&root, "a.csv", b"1,2").unwrap();
        let b = copy(&root, "../a.csv", b"3,4").unwrap();
        assert_ne!(a.parent(), b.parent());
        assert!(b.starts_with(&root) && b.parent().unwrap().parent() == Some(root.as_path()));
        assert_eq!(std::fs::read(&a).unwrap(), b"1,2");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(a.parent().unwrap()).unwrap().permissions().mode() & 0o077, 0);
        }
        assert!(copy(&root, "..", b"").is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
