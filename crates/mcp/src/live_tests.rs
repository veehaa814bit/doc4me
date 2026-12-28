use super::*;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const KEY: &str = "0a1b2c";

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().canonicalize().unwrap().join(format!("doc4me-live-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Settings where agents are `allowed`, with `when` for a closed app; the default folder is inside.
fn cfg(d: &Path, allowed: bool, when: &str) -> LiveConfig {
    std::fs::write(d.join("ui.json"), json!({"agentsAllowed": allowed, "agentsWhenClosed": when, "tab": "Home"}).to_string()).unwrap();
    LiveConfig {
        settings: d.to_path_buf(),
        default_folder: Some(d.join("Agents")),
        when_closed: None,
        launch: None,
        launch_wait: Duration::from_secs(5),
    }
}

/// A stand-in for the app's window: answers every method with its name while `open`.
fn window(d: &Path, open: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let open = open.clone();
            std::thread::spawn(move || {
                let mut out = stream.try_clone().unwrap();
                for line in BufReader::new(stream).lines() {
                    let Ok(req) = serde_json::from_str::<Value>(&line.unwrap_or_default()) else { return };
                    if !open.load(Ordering::SeqCst) {
                        return;
                    }
                    let ok = req["key"] == KEY;
                    let result = if req["method"] == "ui.inspect" {
                        json!({"agents": {"readFolder": "/r", "writeFolder": "/w"}})
                    } else {
                        req["method"].clone()
                    };
                    let _ = writeln!(out, "{}", json!({"id": req["id"], "ok": ok, "result": result, "error": "unauthorized"}));
                    if !ok {
                        return;
                    }
                }
            });
        }
    });
    std::fs::write(AgentWindow::path(d), AgentWindow { port, key: KEY.into() }.text()).unwrap();
    port
}

#[test]
fn calls_go_to_the_open_window_and_follow_its_restart() {
    let d = dir("window");
    let mut live = Live::new(cfg(&d, true, "ask"));
    assert!(!live.has_ui());
    let e = live.call("document.inspect", json!({})).unwrap_err();
    assert!(e.contains("open it"), "{e}");
    let first = Arc::new(AtomicBool::new(true));
    let a = window(&d, first.clone());
    assert_eq!(live.call("ui.click", json!({})).unwrap(), "ui.click");
    assert!(live.has_ui() && live.describe().contains(&a.to_string()));
    assert_eq!(live.agent_folders().unwrap(), json!({"read_folder": "/r", "write_folder": "/w"}));
    // Doc4Me starts again on another port.
    first.store(false, Ordering::SeqCst);
    let b = window(&d, Arc::new(AtomicBool::new(true)));
    assert_eq!(live.call("ui.click", json!({})).unwrap(), "ui.click");
    assert!(live.describe().contains(&b.to_string()));
    // Turned off by the person: refused, not answered by another document.
    std::fs::remove_file(AgentWindow::path(&d)).unwrap();
    cfg(&d, false, "headless");
    let e = live.call("document.inspect", json!({})).unwrap_err();
    assert!(e.contains("no longer"), "{e}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_window_file_that_leads_nowhere_counts_as_closed() {
    let d = dir("stale");
    let mut live = Live::new(cfg(&d, true, "ask"));
    let port = TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port();
    std::fs::write(AgentWindow::path(&d), AgentWindow { port, key: KEY.into() }.text()).unwrap();
    assert!(live.call("document.inspect", json!({})).unwrap_err().contains("closed"));
    // A window with another key refuses.
    window(&d, Arc::new(AtomicBool::new(true)));
    let real = AgentWindow::read(&d).unwrap();
    std::fs::write(AgentWindow::path(&d), AgentWindow { key: "ff".into(), ..real }.text()).unwrap();
    assert!(live.call("document.inspect", json!({})).unwrap_err().contains("closed"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_closed_app_is_started_once_and_waited_for() {
    let d = dir("launch");
    let starts = Arc::new(AtomicUsize::new(0));
    let mut c = cfg(&d, true, "open");
    let (n, at) = (starts.clone(), d.clone());
    c.launch = Some(Box::new(move || {
        n.fetch_add(1, Ordering::SeqCst);
        window(&at, Arc::new(AtomicBool::new(true)));
        Ok(())
    }));
    let mut live = Live::new(c);
    assert_eq!(live.call("ui.click", json!({})).unwrap(), "ui.click");
    assert_eq!(live.call("ui.click", json!({})).unwrap(), "ui.click");
    assert_eq!(starts.load(Ordering::SeqCst), 1);
    std::fs::remove_file(AgentWindow::path(&d)).unwrap();
    // Without a way to start it, the agent is told to have it opened.
    let mut none = Live::new(cfg(&d, true, "open"));
    assert!(none.call("ui.click", json!({})).unwrap_err().contains("open it"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_session_without_a_window_keeps_to_the_agent_folders() {
    let d = dir("headless");
    let mut live = Live::new(LiveConfig { when_closed: Some(WhenClosed::Headless), ..cfg(&d, true, "ask") });
    let inside = d.join("Agents");
    assert_eq!(live.agent_folders().unwrap()["write_folder"], json!(inside.to_string_lossy()));
    let save = |live: &mut Live, p: &Path| live.call("engine.execute", json!({"command": "file.saveAs", "params": {"path": p.to_string_lossy()}}));
    save(&mut live, &inside.join("a.docx")).unwrap();
    let e = save(&mut live, &d.join("b.docx")).unwrap_err();
    assert!(e.contains("outside the write root") && !d.join("b.docx").exists(), "{e}");
    // Documents don't move under the agent: it stays without a window when one opens.
    window(&d, Arc::new(AtomicBool::new(true)));
    assert!(live.call("ui.click", json!({})).unwrap_err().contains("desktop app"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn without_consent_it_works_as_it_always_did() {
    let d = dir("off");
    let mut live = Live::new(cfg(&d, false, "open"));
    assert_eq!(live.agent_folders().unwrap(), json!({"read_folder": null, "write_folder": null}));
    let file = d.join("free.docx");
    live.call("engine.execute", json!({"command": "file.saveAs", "params": {"path": file.to_string_lossy()}})).unwrap();
    assert!(file.exists() && !d.join("Agents").exists());
    // Settings that can't be read let nobody in.
    std::fs::write(d.join("ui.json"), "{broken").unwrap();
    assert_eq!(Saved::read(&d), Saved::default());
    let _ = std::fs::remove_dir_all(&d);
}
