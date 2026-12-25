//! Several Doc4Me processes share one `ui.json`. Each saves only what it changed since it last
//! read or wrote the file, so the last one to close doesn't undo the others' settings, and the
//! recent lists keep what every process opened. A document one process cleared from the list
//! doesn't come back from another that still lists it.

use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Map, Value};

/// This process's settings when it last read or wrote the file.
static BASE: Mutex<Option<Value>> = Mutex::new(None);

/// Most-recently-used lists and their most entries.
const RECENT: &[(&str, usize)] = &[("recent", 50), ("recentSymbols", 50), ("recentColors", 50)];
/// Longest wait for another process that is saving.
const LOCK_TRIES: u32 = 40;
/// Largest settings file read.
const MAX_BYTES: u64 = 16 << 20;

/// Remember `ours` as read from the file.
pub fn loaded(ours: Value) {
    *BASE.lock().unwrap_or_else(|e| e.into_inner()) = Some(ours);
}

/// Save `ours`, keeping what other processes saved since.
pub fn save(path: &Path, ours: Value) -> Result<(), String> {
    let mut base = BASE.lock().unwrap_or_else(|e| e.into_inner());
    save_with(path, base.as_ref(), &ours)?;
    *base = Some(ours);
    Ok(())
}

fn save_with(path: &Path, base: Option<&Value>, ours: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    // The lock file stays: deleting it would let two processes lock two different files. Settings
    // are saved without the lock when it can't be had.
    let lock = std::fs::File::create(path.with_extension("json.lock")).ok();
    if let Some(lock) = &lock {
        for _ in 0..LOCK_TRIES {
            if !matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    // Not through `io::write_file`: settings aren't documents, and are saved also when automation
    // is confined to a folder. A linked file stays a link.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let theirs = read(&path);
    let merged = merge(base, ours, theirs.as_ref());
    let bytes = serde_json::to_vec_pretty(&merged).map_err(|e| e.to_string())?;
    // Replaced only once the new file is whole.
    let new = path.with_extension(format!("json.{}.new", std::process::id()));
    std::fs::write(&new, bytes).and_then(|()| std::fs::rename(&new, &path)).map_err(|e| {
        let _ = std::fs::remove_file(&new);
        e.to_string()
    })
}

fn read(path: &Path) -> Option<Value> {
    if std::fs::metadata(path).ok()?.len() > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// `ours` over `theirs` (the file now), given `base`, which `ours` started from.
fn merge(base: Option<&Value>, ours: &Value, theirs: Option<&Value>) -> Value {
    let (Some(Value::Object(base)), Value::Object(mine), Some(Value::Object(theirs))) = (base, ours, theirs) else { return ours.clone() };
    let mut out = Map::new();
    for (key, value) in mine {
        let (was, now) = (base.get(key), theirs.get(key));
        let merged = match (RECENT.iter().find(|r| r.0 == key), was, now) {
            (_, Some(was), Some(now)) if was == value => now.clone(),
            (Some((_, cap)), Some(Value::Array(was)), Some(Value::Array(now))) => match value {
                Value::Array(mine) => Value::Array(merge_recent(was, mine, now, *cap)),
                _ => value.clone(),
            },
            // The editing options are settings of their own.
            (None, Some(was @ Value::Object(_)), Some(now @ Value::Object(_))) if key == "editing" => merge(Some(was), value, Some(now)),
            _ => value.clone(),
        };
        out.insert(key.clone(), merged);
    }
    for (key, value) in theirs {
        // Written by another process (or a newer version), not dropped by this one.
        if !mine.contains_key(key) && base.get(key).is_none() {
            out.insert(key.clone(), value.clone());
        }
    }
    Value::Object(out)
}

/// What this process used since `base` comes first, then the file's list without what this
/// process removed.
fn merge_recent(base: &[Value], ours: &[Value], theirs: &[Value], cap: usize) -> Vec<Value> {
    // The entries at the end that still stand in the order they had weren't used since.
    let mut used = ours.len();
    let mut end = base.len();
    while let Some(at) = used.checked_sub(1).and_then(|i| ours.get(i)).and_then(|v| base.get(..end)?.iter().rposition(|b| b == v)) {
        used -= 1;
        end = at;
    }
    let mut out: Vec<Value> = Vec::new();
    let removed = |v: &Value| base.contains(v) && !ours.contains(v);
    for v in ours.iter().take(used).chain(theirs.iter().filter(|v| !removed(v))) {
        if out.len() < cap && !out.contains(v) {
            out.push(v.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn each_process_saves_only_what_it_changed() {
        let base = json!({"theme": "light", "author": "a", "editing": {"replace": true, "beep": false}, "window": 1});
        let theirs = json!({"theme": "dark", "author": "a", "editing": {"replace": false, "beep": false}, "window": 1, "newer": 5});
        let ours = json!({"theme": "light", "author": "สมชาย", "editing": {"replace": true, "beep": true}});
        let merged = merge(Some(&base), &ours, Some(&theirs));
        assert_eq!(merged, json!({"theme": "dark", "author": "สมชาย", "editing": {"replace": false, "beep": true}, "newer": 5}));
        assert_eq!(merge(None, &ours, Some(&theirs)), ours);
        assert_eq!(merge(Some(&base), &ours, Some(&json!("junk"))), ours);
    }

    #[test]
    fn recent_lists_keep_what_every_process_opened() {
        let m = |base: &[&str], ours: &[&str], theirs: &[&str]| -> Vec<String> {
            let v = |l: &[&str]| l.iter().map(|s| json!(s)).collect::<Vec<_>>();
            merge_recent(&v(base), &v(ours), &v(theirs), 4).iter().map(|x| x.as_str().unwrap().to_string()).collect()
        };
        assert_eq!(m(&["a", "b"], &["mine", "a", "b"], &["theirs", "a", "b"]), ["mine", "theirs", "a", "b"]);
        // Reopening moves to the front.
        assert_eq!(m(&["a", "b", "c"], &["c", "a", "b"], &["a", "b", "c"]), ["c", "a", "b"]);
        // Cleared here: only what the other opened since stays. Cleared there: it stays cleared.
        assert_eq!(m(&["a", "b"], &[], &["theirs", "a", "b"]), ["theirs"]);
        assert_eq!(m(&["a", "b"], &["mine", "a", "b"], &[]), ["mine"]);
        assert_eq!(m(&["a"], &["1", "2", "3", "4", "5"], &["a"]).len(), 4);
    }

    #[test]
    fn two_processes_take_turns_on_one_file() {
        let dir = std::env::temp_dir().join(format!("doc4me-shared-prefs-{}", std::process::id()));
        let path = dir.join("ui.json");
        let start = json!({"recent": ["old"], "theme": "light"});
        save_with(&path, None, &start).unwrap();
        save_with(&path, Some(&start), &json!({"recent": ["one", "old"], "theme": "dark"})).unwrap();
        save_with(&path, Some(&start), &json!({"recent": ["two", "old"], "theme": "light"})).unwrap();
        let read = || serde_json::from_slice::<Value>(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(read(), json!({"recent": ["two", "one", "old"], "theme": "dark"}));
        // A damaged file is replaced.
        std::fs::write(&path, "{").unwrap();
        save_with(&path, Some(&start), &start).unwrap();
        assert_eq!(read(), start);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
