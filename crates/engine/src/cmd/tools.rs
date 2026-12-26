//! Tools and the long tail: Repeat, macros, AutoCorrect, Compare, accessibility checker,
//! document inspector, restrict editing, versions, templates, Quick Parts, and more.

use doc4me_doc::para::InlineObject;
use doc4me_doc::props::{CharProps, NumRef};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::sync::Arc;

use doc4me_doc::{Block, Document, Paragraph, Pos, RevisionKind, StoryRef, para_block};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

/// Smileys replaced even when typed straight after a word ("ok:)"), as Word does.
const SMILEYS: &[&str] = &[":-)", ":-(", ":)", ":(", ":|"];

/// Built-in AutoCorrect replacements (our own list of common typos and symbols).
pub const AUTOCORRECT: &[(&str, &str)] = &[
    ("teh", "the"),
    ("adn", "and"),
    ("recieve", "receive"),
    ("recieved", "received"),
    ("seperate", "separate"),
    ("definately", "definitely"),
    ("occured", "occurred"),
    ("untill", "until"),
    ("wich", "which"),
    ("becuase", "because"),
    ("thier", "their"),
    ("alot", "a lot"),
    ("accomodate", "accommodate"),
    ("acheive", "achieve"),
    ("beleive", "believe"),
    ("calender", "calendar"),
    ("goverment", "government"),
    ("tommorow", "tomorrow"),
    ("wierd", "weird"),
    ("i", "I"),
    ("dont", "don't"),
    ("cant", "can't"),
    ("wont", "won't"),
    ("didnt", "didn't"),
    ("doesnt", "doesn't"),
    ("isnt", "isn't"),
    ("(c)", "©"),
    ("(r)", "®"),
    ("(tm)", "™"),
    ("...", "…"),
    ("->", "→"),
    ("-->", "→"),
    ("<-", "←"),
    ("=>", "⇒"),
    (":)", "☺"),
    (":-)", "☺"),
    (":(", "☹"),
    (":-(", "☹"),
    (":|", "\u{1F610}"),
    ("1/2", "½"),
    ("1/4", "¼"),
    ("3/4", "¾"),
];

/// A built-in entry that is an English word (letters and apostrophes only), not a symbol.
fn is_english_entry(from: &str) -> bool {
    from.chars().any(char::is_alphabetic) && from.chars().all(|c| c.is_alphabetic() || c == '\'')
}

/// Compare and Combine take the same settings.
const COMPARE_PARAMS: &str = r#"{"path"?: string (revised document), "text"?: string (revised text), "original"?: string (original document; default: this one), "author"?: string (label changes with), "caseChanges"?: bool, "whiteSpace"?: bool, "formatting"?: bool (default true: differences count), "level"?: "word|character", "showIn"?: "original|revised|new" (revised/new: an untitled document), "moves"|"comments"|"tables"|"headersFooters"|"footnotes"|"textBoxes"|"fields"?: bool (accepted; not honoured yet except tables, always compared)}"#;

/// AutoCorrect Options (Word keeps them per user; the front end saves them with its preferences).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoCorrectPrefs {
    /// All of AutoCorrect and AutoFormat As You Type.
    pub enabled: bool,
    /// Replace text as you type (the replacement list).
    pub replace_text: bool,
    /// Correct TWo INitial CApitals.
    pub two_initial_caps: bool,
    /// Capitalize the first letter of sentences.
    pub cap_sentences: bool,
    /// Capitalize the first letter of table cells.
    pub cap_cells: bool,
    /// Capitalize names of days.
    pub cap_days: bool,
    /// Correct accidental use of the cAPS LOCK key.
    pub caps_lock: bool,
    /// AutoFormat As You Type: "straight quotes" with “smart quotes”.
    pub smart_quotes: bool,
    /// Fractions (1/2) with fraction characters (½).
    pub fractions: bool,
    /// Ordinals (1st) with superscript.
    pub ordinals: bool,
    /// Hyphens (--) with dashes.
    pub dashes: bool,
    /// Internet addresses with hyperlinks.
    pub links: bool,
    /// Automatic bulleted lists.
    pub bullets: bool,
    /// Automatic numbered lists.
    pub numbering: bool,
    /// Border lines.
    pub border_lines: bool,
    /// *Bold* and _italic_ with real formatting.
    pub bold_italic: bool,
    /// Set left- and first-indent with tabs and backspaces.
    pub tab_indent: bool,
    /// Built-in Heading styles: a short line followed by two Enters becomes a heading.
    pub heading_styles: bool,
    /// Add a period with double-space.
    pub double_space_period: bool,
    /// Undoing an automatic sentence capital adds the abbreviation before it to the exceptions.
    pub auto_add_first_letter: bool,
    /// Undoing a TWo INitial CApitals fix adds the word to its exceptions.
    pub auto_add_initial_caps: bool,
    /// The user's entries: added, or replacing a built-in one.
    pub entries: Vec<(String, String)>,
    /// Built-in entries the user deleted.
    pub removed: Vec<String>,
    /// Abbreviations the user added after which a sentence doesn't end ("approx.").
    pub exceptions: Vec<String>,
    /// Built-in abbreviations the user deleted from the exceptions.
    pub exceptions_removed: Vec<String>,
    /// Words that keep their two initial capitals.
    pub initial_caps_exceptions: Vec<String>,
    /// The AutoFormat tab: what AutoFormat (Ctrl+Alt+K) changes.
    pub autoformat: super::autoformat::AutoFormatPrefs,
}

impl Default for AutoCorrectPrefs {
    fn default() -> Self {
        AutoCorrectPrefs {
            enabled: true,
            replace_text: true,
            two_initial_caps: true,
            cap_sentences: true,
            cap_cells: true,
            cap_days: true,
            caps_lock: true,
            smart_quotes: true,
            fractions: true,
            ordinals: true,
            dashes: true,
            links: true,
            bullets: true,
            numbering: true,
            border_lines: true,
            bold_italic: false,
            tab_indent: false,
            heading_styles: false,
            double_space_period: false,
            auto_add_first_letter: true,
            auto_add_initial_caps: true,
            entries: Vec::new(),
            removed: Vec::new(),
            exceptions: Vec::new(),
            exceptions_removed: Vec::new(),
            initial_caps_exceptions: Vec::new(),
            autoformat: Default::default(),
        }
    }
}

/// Longest AutoCorrect "replace" text, in characters.
const MAX_FROM: usize = 255;
/// Longest "with" text, in characters.
const MAX_TO: usize = 2000;
/// Most entries (and exceptions) kept.
const MAX_ENTRIES: usize = 10_000;

/// Built-in fractions: AutoFormat's (Fractions), not the replacement list's.
const FRACTIONS: [&str; 3] = ["1/2", "1/4", "3/4"];

impl AutoCorrectPrefs {
    /// Drop what a damaged or hostile saved value could hold: empty or overlong entries,
    /// duplicates, too many of them.
    pub fn cleaned(mut self) -> Self {
        let ok = |t: &str, max: usize| !t.trim().is_empty() && t.chars().count() <= max && !t.contains(['\n', '\r']);
        let mut seen = std::collections::HashSet::new();
        self.entries.retain(|(a, b)| ok(a, MAX_FROM) && b.chars().count() <= MAX_TO && !b.contains(['\n', '\r']) && seen.insert(a.clone()));
        self.entries.truncate(MAX_ENTRIES);
        for list in [&mut self.removed, &mut self.exceptions, &mut self.exceptions_removed, &mut self.initial_caps_exceptions] {
            let mut seen = std::collections::HashSet::new();
            list.retain(|a| ok(a, MAX_FROM) && seen.insert(a.clone()));
            list.truncate(MAX_ENTRIES);
        }
        self
    }

    /// The replacement for `word`, if any: the user's entry, else a built-in one not deleted.
    /// Built-in lowercase entries also match a capitalised word ("Teh" → "The").
    pub fn replacement(&self, word: &str) -> Option<String> {
        self.replacement_in(word, true)
    }

    /// The replacement for `word` in text that is (`english`) or isn't English: the built-in
    /// English words ("teh", "i", "dont") apply only to English text, as Word keeps a list per
    /// language (Polish "i" means "and"); symbols, fractions and the user's entries apply
    /// whatever the language.
    pub fn replacement_in(&self, word: &str, english: bool) -> Option<String> {
        if let Some((_, b)) = self.entries.iter().find(|(a, _)| a == word) {
            return Some(b.clone());
        }
        AUTOCORRECT
            .iter()
            .filter(|(a, _)| english || !is_english_entry(a))
            .filter(|(a, _)| !self.removed.iter().any(|r| r == a) && !self.entries.iter().any(|(e, _)| e == a))
            .filter(|(a, _)| self.fractions || !FRACTIONS.contains(a))
            .find(|(a, _)| {
                *a == word || (a.chars().all(char::is_lowercase) && word.to_lowercase() == *a && word.chars().next().is_some_and(char::is_uppercase))
            })
            .map(|(a, b)| {
                if *a != word && b.chars().next().is_some_and(char::is_lowercase) {
                    let mut c = b.chars();
                    c.next().map(|x| x.to_uppercase().chain(c).collect::<String>()).unwrap_or_default()
                } else {
                    b.to_string()
                }
            })
    }

    /// The replacement list as the dialog shows it, sorted: `(from, to, built in)`.
    pub fn list(&self) -> Vec<(String, String, bool)> {
        let mut v: Vec<(String, String, bool)> = AUTOCORRECT
            .iter()
            .filter(|(a, _)| !self.removed.iter().any(|r| r == a) && !self.entries.iter().any(|(e, _)| e == a))
            .map(|(a, b)| (a.to_string(), b.to_string(), true))
            .chain(self.entries.iter().map(|(a, b)| (a.clone(), b.clone(), false)))
            .collect();
        v.sort_by(|x, y| x.0.to_lowercase().cmp(&y.0.to_lowercase()).then(x.0.cmp(&y.0)));
        v
    }

    /// Add a First Letter exception (lowercase; one the built-in list has just stops being deleted).
    pub(super) fn add_exception(&mut self, e: String) {
        if !plain_word(&e) {
            return;
        }
        self.exceptions_removed.retain(|r| *r != e);
        if !NOT_SENTENCE_END.contains(&e.as_str()) && !self.exceptions.contains(&e) && self.exceptions.len() < MAX_ENTRIES {
            self.exceptions.push(e);
        }
    }

    /// Add a word that keeps its two initial capitals.
    fn add_initial_caps_exception(&mut self, w: &str) {
        if !plain_word(w) {
            return;
        }
        if !INITIAL_CAPS_EXCEPTIONS.contains(&w)
            && !self.initial_caps_exceptions.iter().any(|e| e == w)
            && self.initial_caps_exceptions.len() < MAX_ENTRIES
        {
            self.initial_caps_exceptions.push(w.to_string());
        }
    }

    /// Abbreviations after which a sentence doesn't end, lowercase.
    pub fn exception_list(&self) -> Vec<String> {
        let mut v: Vec<String> = NOT_SENTENCE_END
            .iter()
            .filter(|a| !self.exceptions_removed.iter().any(|r| r.eq_ignore_ascii_case(a)))
            .map(|a| a.to_string())
            .chain(self.exceptions.iter().map(|a| a.to_lowercase()))
            .collect();
        v.sort();
        v.dedup();
        v
    }
}

/// Saved AutoCorrect options: anything that doesn't read as them reads as the defaults (a
/// damaged `ui.json` never loses the other preferences).
pub fn lenient_autocorrect<'de, D: serde::Deserializer<'de>>(d: D) -> Result<AutoCorrectPrefs, D::Error> {
    let v = Value::deserialize(d)?;
    Ok(serde_json::from_value::<AutoCorrectPrefs>(v).map(AutoCorrectPrefs::cleaned).unwrap_or_default())
}

/// `tools.autocorrect`: change AutoCorrect Options and report them.
fn autocorrect_options(s: &mut Session, v: &Value) -> CmdResult {
    let ac = &mut s.prefs.autocorrect;
    for (k, f) in [
        ("enabled", &mut ac.enabled as &mut bool),
        ("replaceText", &mut ac.replace_text),
        ("twoInitialCaps", &mut ac.two_initial_caps),
        ("capSentences", &mut ac.cap_sentences),
        ("capCells", &mut ac.cap_cells),
        ("capDays", &mut ac.cap_days),
        ("smartQuotes", &mut ac.smart_quotes),
        ("fractions", &mut ac.fractions),
        ("ordinals", &mut ac.ordinals),
        ("dashes", &mut ac.dashes),
        ("links", &mut ac.links),
        ("bullets", &mut ac.bullets),
        ("numbering", &mut ac.numbering),
        ("borderLines", &mut ac.border_lines),
        ("capsLock", &mut ac.caps_lock),
        ("boldItalic", &mut ac.bold_italic),
        ("tabIndent", &mut ac.tab_indent),
        ("headingStyles", &mut ac.heading_styles),
        ("doubleSpacePeriod", &mut ac.double_space_period),
        ("autoAddFirstLetter", &mut ac.auto_add_first_letter),
        ("autoAddInitialCaps", &mut ac.auto_add_initial_caps),
    ] {
        if let Some(b) = p::bool(v, k) {
            *f = b;
        }
    }
    match v.get("autoFormat") {
        None | Some(Value::Null) => {}
        Some(Value::Object(m)) => {
            for (k, f) in ac.autoformat.switches() {
                if let Some(b) = m.get(k).and_then(Value::as_bool) {
                    *f = b;
                }
            }
        }
        Some(_) => return Err(CmdError::Params("`autoFormat` is an object of true/false switches".into())),
    }
    let bad = |t: &str, max: usize| t.trim().is_empty() || t.chars().count() > max || t.contains(['\n', '\r']);
    if let Some(add) = v.get("add") {
        let (Some(f), Some(t)) = (add.get("from").and_then(Value::as_str), add.get("to").and_then(Value::as_str)) else {
            return Err(CmdError::Params("`add` is {\"from\": string, \"to\": string}".into()));
        };
        if bad(f, MAX_FROM) || t.chars().count() > MAX_TO || t.contains(['\n', '\r']) {
            return Err(CmdError::Params(format!("an entry replaces 1–{MAX_FROM} characters (one line) with at most {MAX_TO}")));
        }
        ac.entries.retain(|(a, _)| a != f);
        if ac.entries.len() >= MAX_ENTRIES {
            return Err(CmdError::Params("too many AutoCorrect entries".into()));
        }
        ac.entries.push((f.to_string(), t.to_string()));
        ac.removed.retain(|r| r != f);
    }
    if let Some(f) = p::str(v, "delete") {
        let n = ac.entries.len();
        ac.entries.retain(|(a, _)| a != f);
        if AUTOCORRECT.iter().any(|(a, _)| *a == f) && !ac.removed.iter().any(|r| r == f) {
            ac.removed.push(f.to_string());
        } else if n == ac.entries.len() {
            return Err(CmdError::Params(format!("no AutoCorrect entry {f:?}")));
        }
    }
    if let Some(e) = p::str(v, "addException") {
        let e = e.trim().to_lowercase();
        if bad(&e, MAX_FROM) || e.contains(char::is_whitespace) {
            return Err(CmdError::Params("an exception is one abbreviation, like \"approx.\"".into()));
        }
        ac.add_exception(e);
    }
    if let Some(e) = p::str(v, "deleteException") {
        let e = e.trim().to_lowercase();
        ac.exceptions.retain(|r| *r != e);
        if NOT_SENTENCE_END.contains(&e.as_str()) && !ac.exceptions_removed.contains(&e) {
            ac.exceptions_removed.push(e);
        }
    }
    if let Some(w) = p::str(v, "addInitialCapsException") {
        let w = w.trim();
        if !plain_word(w) {
            return Err(CmdError::Params("an exception is one word, like \"IDs\"".into()));
        }
        ac.add_initial_caps_exception(w);
    }
    if let Some(w) = p::str(v, "deleteInitialCapsException") {
        let w = w.trim();
        let n = ac.initial_caps_exceptions.len();
        ac.initial_caps_exceptions.retain(|e| e != w);
        if n == ac.initial_caps_exceptions.len() {
            return Err(CmdError::Params("no such exception (the built-in ones stay)".into()));
        }
    }
    let ac = &s.prefs.autocorrect;
    Ok(json!({
        "enabled": ac.enabled,
        "twoInitialCaps": ac.two_initial_caps,
        "capsLock": ac.caps_lock,
        "boldItalic": ac.bold_italic,
        "tabIndent": ac.tab_indent,
        "headingStyles": ac.heading_styles,
        "doubleSpacePeriod": ac.double_space_period,
        "autoAddFirstLetter": ac.auto_add_first_letter,
        "autoAddInitialCaps": ac.auto_add_initial_caps,
        "initialCapsExceptions": INITIAL_CAPS_EXCEPTIONS.iter().map(ToString::to_string).chain(ac.initial_caps_exceptions.iter().cloned()).collect::<Vec<_>>(),
        "replaceText": ac.replace_text,
        "capSentences": ac.cap_sentences,
        "capCells": ac.cap_cells,
        "capDays": ac.cap_days,
        "smartQuotes": ac.smart_quotes,
        "fractions": ac.fractions,
        "ordinals": ac.ordinals,
        "dashes": ac.dashes,
        "links": ac.links,
        "bullets": ac.bullets,
        "numbering": ac.numbering,
        "borderLines": ac.border_lines,
        "autoFormat": ac.autoformat,
        "entries": ac.list().into_iter().map(|(a, b, builtin)| json!({"from": a, "to": b, "builtIn": builtin})).collect::<Vec<_>>(),
        "user": ac.entries,
        "exceptions": ac.exception_list(),
    }))
}

/// `tools.smartTags`: the retired Smart Tags dialog's useful URL recognition switch. Modern
/// Word folded URL recognition into AutoCorrect's "Internet addresses as links" preference, so
/// this focused compatibility command controls that same behavior.
fn smart_tags_options(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(links) = p::bool(v, "links") {
        s.prefs.autocorrect.links = links;
    }
    Ok(json!({"links": s.prefs.autocorrect.links}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("edit.repeat", "Repeat", "Quick Access Toolbar", |s, _| {
            let Some((id, params)) = s.last_command.clone() else { return Err(CmdError::Failed("nothing to repeat".into())) };
            s.run(&id, &params)
        })
        .key("F4")
        .pure(),
        CommandSpec::new("tools.recordMacro", "Record Macro", "View › Macros", |s, v| match s.recording.take() {
            Some((name, steps)) => {
                let n = steps.len();
                s.macros.insert(name.clone(), steps);
                Ok(json!({"recording": false, "saved": name, "steps": n}))
            }
            None => {
                let name = p::str(v, "name").unwrap_or("Macro1").to_string();
                s.recording = Some((name.clone(), Vec::new()));
                Ok(json!({"recording": true, "name": name}))
            }
        })
        .params(r#"{"name"?: string} (call again to stop)"#)
        .pure(),
        // Dictation runs in the front end (the microphone, speech recognition on the computer);
        // the command switches it.
        CommandSpec::new("tools.dictate", "Dictate", "Home › Voice", |s, v| {
            let what = match p::bool(v, "value") {
                Some(true) => "on",
                Some(false) => "off",
                None => "toggle",
            };
            s.push_ui_request(json!({"dictate": what}));
            Ok(json!({"dictate": what}))
        })
        .params(r#"{"value"?: bool (on or off; omit to switch)}"#)
        .pure(),
        CommandSpec::new("tools.macros", "Macros", "View › Macros", macros)
            .key("Alt+F8")
            .params(r#"{"run"?: name, "define"?: {"name": string, "steps": [{"command", "params"}]}, "delete"?: name}"#)
            .pure(),
        // Word's List Commands macro: a new document listing the commands and their keys.
        CommandSpec::new("tools.listCommands", "List Commands", "View › Macros", list_commands)
            .params(r#"{"all"?: bool (every command; default: the commands that have a shortcut, as now assigned)}"#)
            .pure(),
        CommandSpec::new("tools.search", "Search", "Title Bar", search_commands)
            .key(super::non_mac("Alt+Q"))
            .params(r#"{"query"?: string} → {matches: [{id, label, location, shortcut}]} (every word in label, location or id; at most 50); no query opens Search Commands"#)
            .pure(),
        CommandSpec::new("tools.autocorrect", "AutoCorrect Options", "File › Options › Proofing", autocorrect_options)
            .params(
                r#"{"enabled"?: bool (all of AutoCorrect), "replaceText"|"capSentences"|"capCells"|"capDays"|"smartQuotes"|"fractions"|"ordinals"|"dashes"|"links"|"bullets"|"numbering"|"borderLines"?: bool, "autoFormat"?: {"headings"|"lists"|"bullets"|"otherStyles"|"quotes"|"ordinals"|"fractions"|"dashes"|"emphasis"|"links"|"preserveStyles"?: bool} (the AutoFormat tab), "add"?: {"from": string, "to": string} (adds or replaces an entry), "delete"?: string (an entry's "from", built in or added), "twoInitialCaps"|"capsLock"?: bool, "boldItalic"?: bool (*bold* and _italic_ with real formatting; default false), "tabIndent"?: bool (set left- and first-indent with tabs and backspaces; default false), "headingStyles"?: bool (a short line and two Enters make a heading; default false), "doubleSpacePeriod"?: bool (default false), "autoAddFirstLetter"|"autoAddInitialCaps"?: bool (undoing an automatic capital adds an exception; default true), "addException"?: string, "deleteException"?: string, "addInitialCapsException"?: string (keeps TWo INitial CApitals, like "IDs"), "deleteInitialCapsException"?: string} → options, entries and exceptions"#,
            )
            .pure(),
        CommandSpec::new("tools.smartTags", "AutoCorrect Options", "File › Options › Proofing", smart_tags_options)
            .params(r#"{"links"?: bool} → whether typed Internet addresses become hyperlinks (the modern AutoCorrect equivalent of the retired Smart Tags URL option); no params opens the focused options dialog"#)
            .pure(),
        CommandSpec::new("tools.customizeKeyboard", "Customize Keyboard", "File › Options", customize_keyboard)
            .params(
                r#"{"command"?: id (its keys), "key"?: "Mod+Shift+K" (the command it runs), "assign"?: {"command": id, "key": string}, "remove"?: {"command": id, "key": string}, "reset"?: true (built-in keys only)} → {custom: {assigned: {key: id}, removed: [key]}, …}; no params opens the dialog"#,
            )
            .pure(),
        CommandSpec::new("tools.customizeRibbon", "Customize Ribbon", "File › Options", customize_ribbon)
            .params(
                r#"{"hide"?: tab, "show"?: tab, "newTab"?: {"name"?, "after"?: tab}, "newGroup"?: {"tab", "name"?}, "add"?: {"tab", "group", "command", "after"?: id}, "remove"?: {"tab", "group"?, "command"?}, "rename"?: {"tab", "group"?, "to"}, "move"?: {"tab", "group"?, "command"?, "by": int}, "qatAdd"?: id, "qatRemove"?: id, "qatMove"?: {"command", "by": int}, "reset"?: true | "ribbon" | "qat", "layout"?: object} → {tabs: [{name, custom?, hidden?, groups?: [{name, commands}]}], qat: [id]}; only custom tabs and groups can be renamed or removed (built-in tabs can be hidden and moved); no params opens the dialog"#,
            )
            .pure(),
        CommandSpec::new("review.compare", "Compare", "Review › Compare", compare).params(COMPARE_PARAMS),
        CommandSpec::new("review.combine", "Combine", "Review › Compare", compare).params(COMPARE_PARAMS),
        CommandSpec::new("file.accessibility", "Check Accessibility", "Review › Accessibility", accessibility).pure(),
        CommandSpec::new("file.inspect", "Inspect Document", "File › Info", super::inspect_doc::inspect_doc)
            .params(r#"{"remove"?: ["comments", "revisions", "properties", "hidden", "headers"]} → {"found": {"comments": n, "revisions": n, "properties": bool, "hiddenText": bool, "hiddenCount": n, "hidden": [{"story": "body|header|footer|footnote|endnote|comment|textBox", "part"?: id, "text"}] (at most 1000), "truncated": bool, "unsupported": [{"story", "object": "table|opaque", …}] (hidden text it can't reach), "headers": n}, "removed", "residual": [hidden text a removal left], "removedNotes": [{"kind", "part", "text"}] (notes whose hidden reference went)} (hidden text is looked for in every story, whatever hides it; removing hidden text or headers is refused while changes are tracked)"#),
        CommandSpec::new("file.protect", "Protect Document", "File › Info", |s, v| {
            let mode = p::str(v, "mode").unwrap_or("readOnly");
            s.run("review.restrict", &json!({"mode": mode}))
        })
        .params(r#"{"mode": "none|readOnly|comments|trackedChanges"} (starts enforcement; "none" stops it when there is no password; see review.restrict)"#),
        CommandSpec::new("file.versions", "Version History", "File › Info", |s, v| {
            // Everything is checked first: a refused restore saves nothing either.
            let restored = match v.get("restore").filter(|r| !r.is_null()) {
                None => None,
                Some(r) => {
                    let i = r.as_u64().ok_or_else(|| CmdError::Params("bad params: restore (non-negative integer)".into()))?;
                    let version = usize::try_from(i).ok().and_then(|i| s.versions.get(i));
                    let doc = version.map(|(_, _, d)| d.clone()).ok_or_else(|| CmdError::Params("no such version".into()))?;
                    super::protect::check_not_enforced(s, "restoring a version")?;
                    Some(doc)
                }
            };
            if let Some(label) = p::str(v, "save") {
                s.versions.push((label.to_string(), super::now_iso(), s.doc.clone()));
                if s.versions.len() > 50 {
                    s.versions.remove(0);
                }
            }
            if let Some(d) = restored {
                s.checkpoint("Restore Version");
                s.doc = d;
                s.touch();
                s.clamp_selection();
            }
            Ok(Value::Array(s.versions.iter().enumerate().map(|(i, (l, d, _))| json!({"index": i, "label": l, "date": d})).collect()))
        })
        .params(r#"{"save"?: label, "restore"?: index}"#)
        .pure(),
        CommandSpec::new("file.recover", "Recover Unsaved Documents", "File › Info", |s, v| s.recover(v))
            .params(r#"{"restore"?: recoveryId, "discard"?: recoveryId, "refresh"?: true, "reclaimBackups"?: true (also spelled "reclaim")}; desktop only; returns {enabled, busy, documents, retainedBackupCount, reclaimedBackups, error}; restore loads asynchronously, without a file path"#)
            .pure(),
        CommandSpec::new("file.newFromTemplate", "New from Template", "File › New", |s, v| {
            let path = p::req_str(v, "path")?;
            let (password, region) = (p::str(v, "password"), s.region());
            let (mut doc, _) = if let Some(data) = p::str(v, "data") {
                let bytes = super::insert::base64_decode(data).ok_or_else(|| CmdError::Params("bad base64".into()))?;
                crate::io::open_bytes_in(path, &bytes, password, &region)
            } else {
                crate::io::open_path_in(std::path::Path::new(path), password, &region)
            }
            .map_err(CmdError::Failed)?;
            // A new document attached to its template: not created when the template was, and a
            // protected template's password doesn't come along.
            doc.settings.attached_template = Some(path.to_string());
            doc.core.created.clear();
            super::file::add_new(s, doc, v)?;
            s.dirty = true;
            sel_result(s)
        })
        .params(r#"{"path": string, "data"?: base64 (the template's bytes; `path` then only names it), "password"?: string (for a password-protected template), "replaceBlank"?: bool (in place of a blank document nobody has used; the others stay open)} → a new, untitled document from the template, attached to it"#)
        .pure(),
        CommandSpec::new("file.saveTemplate", "Save as Template", "File › Save As", |s, v| {
            let path = p::req_str(v, "path")?;
            let path = if path.ends_with(".dotx") { path.to_string() } else { format!("{path}.dotx") };
            let file = std::path::Path::new(&path);
            let stamp =
                crate::io::save_path_unchanged(file, &s.doc_to_save(), None, &crate::io::ExportOptions::default(), None).map_err(CmdError::Failed)?;
            // Over the document's own file, the template is what AutoSave finds there from now on.
            if s.path.as_deref() == Some(file) {
                s.disk_stamp = stamp;
            }
            Ok(json!({"path": path}))
        })
        .params(r#"{"path": string}"#)
        .pure(),
        CommandSpec::new("file.autosave", "AutoSave", "Quick Access Toolbar", |s, v| {
            s.autosave = p::bool(v, "value").unwrap_or(!s.autosave);
            Ok(json!({"value": s.autosave}))
        })
        .pure(),
        CommandSpec::new("file.autoFormat", "AutoFormat", "Quick Access Toolbar", super::format::auto_format)
            .params(r#"{"value"?: bool} → {"value": bool, "converted": number, "protected": bool}"#),
        CommandSpec::new("file.compatibility", "Check Compatibility", "File › Info", |s, _| {
            let mut issues = Vec::new();
            if s.doc.settings.watermark.is_some() {
                issues.push("Watermarks are kept in Doc4Me documents but not yet written to .docx.");
            }
            if s.doc
                .para_paths(StoryRef::Body)
                .iter()
                .any(|p| s.doc.para(StoryRef::Body, p).is_some_and(|x| x.objects.iter().any(|o| matches!(o, InlineObject::Opaque { .. }))))
            {
                issues.push("Some embedded objects from the original file are shown as text only.");
            }
            Ok(json!({"issues": issues}))
        })
        .pure(),
        CommandSpec::new("file.share", "Share", "File", |s, _| {
            s.push_ui_request(json!({"open": "saveAs"}));
            Ok(json!({"hint": "Save or export a copy (PDF, Word document) to share it."}))
        })
        .pure(),
        CommandSpec::new("insert.quickParts", "Quick Parts", "Insert › Text", |s, v| quick_parts(s, v, false))
            .key(super::non_mac("Alt+F3"))
            .params(r#"{"save"?: name (from the selection), "insert"?: name, "delete"?: name, "in"?: "session|document"} → {"parts": [], "document": []}"#),
        CommandSpec::new("insert.autoText", "AutoText", "Insert › Text › Quick Parts", |s, v| quick_parts(s, v, true))
            .params(r#"{"save"?: name, "insert"?: name, "delete"?: name, "in"?: "session|document"} → {"parts": [], "document": []}"#),
        CommandSpec::new("insert.autoTextComplete", "AutoComplete", "Insert › Text › Quick Parts", autotext_complete)
            .params(r#"{"apply"?: true} → {"name"} of the AutoText entry the word before the caret begins (four letters or more), or null; with apply, that entry replaces the letters typed"#),
        CommandSpec::new("insert.docProperty", "Document Property", "Insert › Text › Quick Parts", |s, v| {
            let name = p::str(v, "name").unwrap_or("Title").to_string();
            let c = &s.doc.core;
            let val = match name.to_lowercase().as_str() {
                "title" => c.title.clone(),
                "author" | "creator" => c.creator.clone(),
                "subject" => c.subject.clone(),
                "keywords" => c.keywords.clone(),
                "comments" | "description" => c.description.clone(),
                "category" => c.category.clone(),
                _ => return Err(CmdError::Params("unknown property".into())),
            };
            let instr = match name.to_lowercase().as_str() {
                "author" | "creator" => "AUTHOR".to_string(),
                "title" => "TITLE".to_string(),
                other => format!("DOCPROPERTY {other}"),
            };
            let props = s.typing_props();
            let at = delete_selection(s)?;
            let end = s.doc.insert_object(&at, InlineObject::Field { instr, result: val, locked: false, dirty: false, code: false, form: None }, &props)?;
            s.sel = Selection::caret(end);
            sel_result(s)
        })
        .params(r#"{"name": "Title|Author|Subject|Keywords|Comments|Category"}"#),
        CommandSpec::new("insert.signatureLine", "Signature Line", "Insert › Text", |s, v| {
            let signer = p::str(v, "signer").unwrap_or("").to_string();
            let title = p::str(v, "title").unwrap_or("").to_string();
            let at = delete_selection(s)?;
            let mut lines = vec!["X ______________________________".to_string()];
            if !signer.is_empty() {
                lines.push(signer);
            }
            if !title.is_empty() {
                lines.push(title);
            }
            let frag = doc4me_doc::edit::Fragment {
                blocks: lines.iter().map(|l| Block::Para(Paragraph::with_text(l, CharProps::default()).styled("NoSpacing"))).collect(),
                ..Default::default()
            };
            let end = s.doc.insert_fragment(&at, &frag)?;
            s.sel = Selection::caret(end);
            sel_result(s)
        })
        .params(r#"{"signer"?: string, "title"?: string}"#),
        CommandSpec::new("insert.object", "Object", "Insert › Text", |s, v| {
            let path = p::req_str(v, "path")?;
            s.run("insert.textFromFile", &json!({"path": path}))
        })
        .params(r#"{"path": string}"#),
        CommandSpec::new("insert.spreadsheet", "Spreadsheet Table", "Insert › Tables", |s, v| {
            let rows = match v.get("values") {
                Some(values) => cell_values(values)?,
                None => super::mailings::parse_csv(p::str(v, "csv").unwrap_or("A,B,C\n1,2,3\n4,5,6")),
            };
            let cols = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
            if rows.len() > MAX_SHEET_ROWS || cols > doc4me_doc::table::MAX_COLS {
                return Err(CmdError::Params(format!("a table holds at most {MAX_SHEET_ROWS} rows and {} columns", doc4me_doc::table::MAX_COLS)));
            }
            let style = p::str(v, "style").unwrap_or("GridTable1Light");
            s.run("insert.table", &json!({"rows": rows.len().max(1), "cols": cols, "style": style}))?;
            let Some((tp, _, _)) = s.sel.focus.path.cell() else { return sel_result(s) };
            let t = s.doc.table_mut(s.sel.focus.story, &tp)?;
            if p::bool(v, "header") == Some(true)
                && let Some(first) = t.rows.first_mut()
            {
                first.props.header = true;
            }
            for (r, row) in rows.iter().enumerate() {
                for (c, val) in row.iter().enumerate() {
                    if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                        cell.blocks = vec![para_block(Paragraph::with_text(val, CharProps::default()))];
                    }
                }
            }
            sel_result(s)
        })
        .params(r#"{"csv"?: string, "values"?: [[cell, …], …] (rows of equal length, at most 1000 rows × 63 columns; wins over csv), "header"?: bool (first row repeats on each page), "style"?: table style name}"#),
        CommandSpec::new("layout.linkToPrevious", "Link to Previous", "Header & Footer › Navigation", super::hf::link_to_previous)
            .key(super::non_mac("Alt+Shift+R"))
            .params(
                r#"{"value"?: bool (true: use the previous section's; false: give this section its own copy; default: toggle), "footer"?: bool (default: what the caret is in, else the header), "section"?: n (0-based; default: the section being edited, else the caret's)} → {linked, section, story}"#,
            ),
        CommandSpec::new("hf.next", "Next Section", "Header & Footer › Navigation", |s, _| super::hf::nav(s, 1)),
        CommandSpec::new("hf.previous", "Previous Section", "Header & Footer › Navigation", |s, _| super::hf::nav(s, -1)),
        CommandSpec::new("hf.position", "Header/Footer Position", "Header & Footer › Position", |s, v| {
            let (h, f) = (p::f32(v, "header"), p::f32(v, "footer"));
            let block = super::hf::section_end_of_focus(s);
            let sect = s.doc.section_mut(block);
            if let Some(h) = h {
                sect.header = h.clamp(0.0, 300.0);
            }
            if let Some(f) = f {
                sect.footer = f.clamp(0.0, 300.0);
            }
            Ok(json!({"header": sect.header, "footer": sect.footer}))
        })
        .params(r#"{"header"?: pt, "footer"?: pt}"#),
        CommandSpec::new("table.cellMargins", "Cell Margins", "Table Layout › Alignment", |s, v| {
            let Some((tp, _, _)) = s.sel.focus.path.cell() else { return Err(CmdError::Disabled("not in a table".into())) };
            let story = s.sel.focus.story;
            // A side that isn't given keeps its margin.
            let mut m = s.doc.table(story, &tp).map_or([0.0, 5.4, 0.0, 5.4], |t| super::table::table_margins(s, t));
            for (side, k) in m.iter_mut().zip(["top", "left", "bottom", "right"]) {
                if let Some(x) = p::f32(v, k) {
                    *side = x.clamp(0.0, 144.0);
                }
            }
            s.doc.table_mut(story, &tp)?.props.cell_margins = Some(m);
            for path in s.doc.para_paths(story).into_iter().filter(|p| p.0.starts_with(&tp.0) && p.0.len() > tp.0.len()) {
                s.doc.para_mut(story, &path)?.touch();
            }
            sel_result(s)
        })
        .params(r#"{"top"?, "left"?, "bottom"?, "right"? (pt; a side left out keeps its margin)}"#),
        CommandSpec::new("table.borderPainter", "Border Painter", "Table Design › Borders", super::table::paint_border)
            .params(r#"{"page"?: n, "x0"?, "y0"?, "x1"?, "y1"?: pt, "style"?, "width"?, "color"?, "kind"?, "scope"?} (coordinates paint a nearby edge or straight stroke; without coordinates applies table.borders)"#),
        CommandSpec::new("table.paintBorder", "Border Painter", "Table Design › Borders", super::table::paint_border)
            .params(r#"Doc4Me-compatible ID for table.borderPainter"#),
        CommandSpec::new("para.setNumberingValue", "Set Numbering Value", "Home › Paragraph › Numbering", |s, v| {
            let value = p::u64(v, "value").unwrap_or(1).clamp(0, 100_000) as u32;
            let f = s.sel.focus.clone();
            let n = s
                .doc
                .para_at(&f)
                .and_then(|x| x.props.numbering)
                .filter(|n| n.num != 0)
                .ok_or_else(|| CmdError::Failed("not in a numbered list".into()))?;
            let new = std::sync::Arc::make_mut(&mut s.doc.numbering).restart(n.num).ok_or_else(|| CmdError::Failed("bad list".into()))?;
            if let Some(num) = std::sync::Arc::make_mut(&mut s.doc.numbering).nums.iter_mut().find(|x| x.id == new) {
                num.start_overrides = vec![(n.level, value)];
            }
            let paths: Vec<_> = s.doc.para_paths(f.story).into_iter().filter(|q| *q >= f.path).collect();
            for path in paths {
                let para = s.doc.para_mut(f.story, &path)?;
                match para.props.numbering {
                    Some(x) if x.num == n.num => para.props.numbering = Some(NumRef { num: new, level: x.level }),
                    _ => break,
                }
                para.touch();
            }
            sel_result(s)
        })
        .params(r#"{"value": n}"#),
        CommandSpec::new("para.defineBullet", "Define New Bullet", "Home › Paragraph › Bullets", |s, v| {
            // Always a definition: defining the bullet a list already has keeps it (Bullets toggles).
            super::lists::define_bullet(s, v)
        })
        .params(r#"{"char"?: one character (default ★), "font"?: family (empty = paragraph font), "size"?: pt, "bold"?: bool, "italic"?: bool, "color"?: "RRGGBB" | "auto", "align"?: "left|center|right"} — the selection gets a list of its own with this bullet"#),
        CommandSpec::new("para.defineNumber", "Define New Number Format", "Home › Paragraph › Numbering", |s, v| {
            // With AutoFormat on (`file.autoFormat`), decimal numbers are Thai digits.
            let fmt = super::format::auto_num_format(s, doc4me_doc::section::NumFormat::from_ooxml(p::str(v, "format").unwrap_or("decimal")));
            let text = p::str(v, "text").unwrap_or("%1.").to_string();
            let start = p::u64(v, "start").unwrap_or(1).min(100_000) as u32;
            let id = super::format::new_list(s, doc4me_doc::ListKind::Numbered);
            if let Some(a) = s.doc.numbering.abstract_of(id).map(|a| a.id)
                && let Some(abs) = std::sync::Arc::make_mut(&mut s.doc.numbering).abstracts.iter_mut().find(|x| x.id == a)
                && let Some(l) = abs.levels.first_mut()
            {
                l.format = fmt;
                l.text = text;
                l.start = start;
            }
            super::para::fmt(s, &|pp| {
                pp.numbering = Some(NumRef { num: id, level: 0 });
                pp.style = Some("ListParagraph".into());
            })
        })
        .params(r#"{"format": "decimal|upperRoman|lowerLetter…", "text"?: "%1.", "start"?: n}"#),
        CommandSpec::new("review.language", "Language", "Review › Language", language).params(
            r#"{"lang"?: "en-US|en-GB|pl-PL|fr-FR|…" (BCP 47; default en-US), "noProof"?: bool, "detect"?: bool (detect language automatically, a preference), "default"?: bool (also the document's default and the saved language for new blank documents), "scope"?: "selection" (default) | "document" (all text and paragraph marks of every story: body, headers, footers, notes, comments, text boxes and tables; one undo step, the selection stays)}"#,
        ),
        CommandSpec::new("review.language.preferred", "Set as Default Language", "File › Options › Language", preferred_language)
            .params(r#"{"lang": BCP 47 language tag} — saved for new blank documents without changing the open document. Returns {"preferred": tag}"#)
            .pure(),
        CommandSpec::new("review.showMarkup", "Show Markup", "Review › Tracking", |s, v| {
            s.view.show_markup = p::bool(v, "value").unwrap_or(!s.view.show_markup);
            s.relayout();
            Ok(json!({"value": s.view.show_markup}))
        })
        .pure(),
        CommandSpec::new("review.editor", "Editor", "Home › Editor", |s, v| s.run("review.spelling", v)).pure(),
        CommandSpec::new("select.similar", "Select Text with Similar Formatting", "Home › Editing › Select", select_similar)
            .params(r#"{} → {"runs": n, "ranges": [{"anchor": Pos, "focus": Pos}, …] (at most 500, in document order), "truncated": bool (more runs matched than ranges returned)}; selects the first matching run in the current story and returns the others: to change them all, edit the ranges in reverse document order"#)
            .pure(),
        CommandSpec::new("select.extend", "Extend Selection", "Editing › Selection", |s, _| {
            // F8 turns on Extend mode (the arrow keys and clicks then extend the selection, until
            // Esc); pressed again it grows the selection: word → sentence → paragraph → document.
            if !s.extend_mode {
                s.extend_mode = true;
                return sel_result(s);
            }
            let (a, b) = s.sel.ordered();
            let para_len = s.doc.para_at(&a).map(|x| x.len()).unwrap_or(0);
            let id = if a == b {
                "select.word"
            } else if a.path == b.path && (a.off > 0 || b.off < para_len) {
                if s.doc.para_at(&a).map(|x| x.sentence_at(a.off)) == Some((a.off, b.off)) { "select.paragraph" } else { "select.sentence" }
            } else {
                "select.all"
            };
            s.run(id, &json!({}))
        })
        .key("F8")
        .pure(),
        CommandSpec::new("select.shrink", "Shrink Selection", "Editing › Selection", |s, _| {
            // Shift+F8 steps back down: document → paragraph → sentence → word → the caret, each
            // time the largest of those units at the selection's start that is inside it.
            let current = s.sel.ordered();
            if current.0 == current.1 {
                return sel_result(s);
            }
            for id in ["select.paragraph", "select.sentence", "select.word"] {
                s.sel = Selection::caret(current.0.clone());
                s.run(id, &json!({}))?;
                let unit = s.sel.ordered();
                if unit.0 >= current.0 && unit.1 <= current.1 && unit != current {
                    return sel_result(s);
                }
            }
            s.sel = Selection::caret(current.0);
            sel_result(s)
        })
        .key("Shift+F8")
        .pure(),
        CommandSpec::new("design.effects", "Effects", "Design › Document Formatting", |s, v| {
            s.doc.settings.theme_name =
                format!("{} ({})", s.doc.settings.theme_name.split(" (").next().unwrap_or("Craft"), p::str(v, "name").unwrap_or("Subtle"));
            sel_result(s)
        }),
        CommandSpec::new("view.immersive", "Immersive Reader", "View › Immersive", |s, _| {
            s.view.read_mode = !s.view.read_mode;
            Ok(json!({"value": s.view.read_mode}))
        })
        .pure(),
        CommandSpec::new("view.vertical", "Vertical", "View › Page Movement", |s, _| {
            s.view.multi_page = false;
            s.view.single_column = true;
            s.view.fit.clear();
            Ok(json!({"pageMovement": "vertical"}))
        })
        .pure(),
        CommandSpec::new("view.sideToSide", "Side to Side", "View › Page Movement", |s, _| {
            s.view.multi_page = true;
            s.view.single_column = false;
            s.view.fit = "multiplePages".into();
            Ok(json!({"pageMovement": "sideToSide"}))
        })
        .pure(),
    ]
}

/// Set Proofing Language: the selection's language and "do not check spelling or grammar",
/// or (`default`) the document's default language; `detect` is the per-user preference.
/// Nothing at all sets US English, as before.
fn language(s: &mut Session, v: &Value) -> CmdResult {
    let whole = match v.get("scope") {
        None | Some(Value::Null) => false,
        Some(Value::String(x)) if x == "selection" => false,
        Some(Value::String(x)) if x == "document" => true,
        Some(_) => return Err(CmdError::Params("`scope` must be \"selection\" or \"document\"".into())),
    };
    // Protection leaves only its exceptions editable, so the whole document can't be one.
    if whole && s.doc.settings.protection.is_some() {
        return Err(CmdError::Disabled("review.language: stop protection before changing the whole document's language".into()));
    }
    let lang = match p::str(v, "lang") {
        Some(t) => Some(
            doc4me_proof::lang::normalize_tag(t)
                .ok_or_else(|| CmdError::Params(format!("`lang` must be a language tag such as pl-PL or en-US, not {t:?}")))?,
        ),
        None => None,
    };
    let no_proof = p::bool(v, "noProof");
    let detect = p::bool(v, "detect");
    if let Some(d) = detect {
        s.prefs.detect_language = d;
    }
    if p::bool(v, "default") == Some(true) {
        let l = lang.clone().ok_or_else(|| CmdError::Params("`default` needs `lang`".into()))?;
        std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.lang = Some(l.clone());
        // A Normal style that names its own language follows the new default.
        if let Some(n) = std::sync::Arc::make_mut(&mut s.doc.styles).styles.iter_mut().find(|x| x.id == "Normal")
            && n.chr.lang.is_some()
        {
            n.chr.lang = Some(l.clone());
        }
        s.prefs.default_language = Some(l);
    }
    let lang = match (lang, no_proof, detect) {
        (None, None, None) => Some("en-US".to_string()),
        (l, ..) => l,
    };
    if lang.is_none() && no_proof.is_none() {
        return Ok(json!({"detect": s.prefs.detect_language}));
    }
    let change = |c: &mut CharProps| {
        if let Some(l) = &lang {
            c.lang = Some(l.clone());
        }
        if let Some(np) = no_proof {
            c.no_proof = Some(np);
        }
    };
    if !whole {
        return super::format::apply(s, &change);
    }
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let para = s.doc.para_mut(story, &path)?;
            let len = para.len();
            para.format(0, len, &change)?;
            change(&mut para.mark);
            para.touch();
        }
    }
    if let Some(pending) = s.pending.as_mut() {
        change(pending);
    }
    let mut r = sel_result(s)?;
    r["scope"] = json!("document");
    Ok(r)
}

/// Save the proofing language for new blank documents without changing the open document.
fn preferred_language(s: &mut Session, v: &Value) -> CmdResult {
    let raw = p::req_str(v, "lang")?;
    let lang = doc4me_proof::lang::normalize_tag(raw)
        .ok_or_else(|| CmdError::Params(format!("`lang` must be a language tag such as pl-PL or en-US, not {raw:?}")))?;
    s.prefs.default_language = Some(lang.clone());
    Ok(json!({"preferred": lang}))
}

/// `tools.search`: command discovery for the title-bar search box and automation clients.
fn search_commands(s: &mut Session, v: &Value) -> CmdResult {
    let Some(query) = p::str(v, "query") else {
        s.push_ui_request(json!({"open": "commands"}));
        return Ok(json!({"matches": []}));
    };
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let matches: Vec<Value> = if words.is_empty() {
        Vec::new()
    } else {
        s.registry
            .all()
            .iter()
            .filter(|command| {
                let haystack = format!("{} {} {}", command.label, command.location, command.id).to_lowercase();
                words.iter().all(|word| haystack.contains(word))
            })
            .take(50)
            .map(|command| json!({"id": command.id, "label": command.label, "location": command.location, "shortcut": command.shortcut}))
            .collect()
    };
    Ok(json!({"matches": matches}))
}

/// `tools.listCommands`: replaces the document (the window shows one) with a table of commands,
/// sorted by name: Command, Shortcut (as now assigned, Ctrl or Cmd for Mod), Location.
fn list_commands(s: &mut Session, v: &Value) -> CmdResult {
    let all = p::bool(v, "all").unwrap_or(false);
    let reg = s.registry.clone();
    let modifier = if cfg!(target_os = "macos") { "Cmd" } else { "Ctrl" };
    let mut rows: Vec<[String; 3]> = reg
        .all()
        .iter()
        .filter_map(|c| {
            let keys = s.keymap.keys_for(&reg, c.id);
            (all || !keys.is_empty()).then(|| {
                let keys: Vec<String> = keys.iter().map(|k| k.replace("Mod+", &format!("{modifier}+"))).collect();
                [c.label.to_string(), keys.join(", "), c.location.to_string()]
            })
        })
        .collect();
    rows.sort_by(|a, b| a[0].to_lowercase().cmp(&b[0].to_lowercase()).then_with(|| a[2].cmp(&b[2])));
    let mut d = Document::new();
    if let Some(lang) = &s.editing_lang {
        std::sync::Arc::make_mut(&mut d.styles).default_chr.lang = Some(lang.clone());
    }
    let mut t = doc4me_doc::Table::new(rows.len() + 1, 3, d.last_section.text_width());
    t.props.style = Some("TableGrid".into());
    for (r, row) in std::iter::once(["Command".to_string(), "Shortcut".to_string(), "Location".to_string()]).chain(rows.iter().cloned()).enumerate() {
        for (c, text) in row.iter().enumerate() {
            if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                let bold = CharProps { bold: Some(r == 0), ..Default::default() };
                cell.blocks = vec![para_block(Paragraph::with_text(text, if r == 0 { bold } else { CharProps::default() }))];
            }
        }
    }
    if let Some(r) = t.rows.first_mut() {
        r.props.header = true;
    }
    d.insert_block(StoryRef::Body, &doc4me_doc::Path::top(0), Block::Table(t)).map_err(|e| CmdError::Failed(e.to_string()))?;
    s.add_document(d)?;
    s.dirty = true;
    Ok(json!({"commands": rows.len()}))
}

fn macros(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(d) = v.get("define") {
        let name = d.get("name").and_then(Value::as_str).unwrap_or("Macro").to_string();
        let steps: Vec<(String, Value)> = d
            .get("steps")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter().filter_map(|st| Some((st.get("command")?.as_str()?.to_string(), st.get("params").cloned().unwrap_or(json!({}))))).collect()
            })
            .unwrap_or_default();
        s.macros.insert(name, steps);
    }
    if let Some(n) = p::str(v, "delete") {
        s.macros.remove(n);
    }
    if let Some(n) = p::str(v, "run") {
        let steps = s.macros.get(n).cloned().ok_or_else(|| CmdError::Params(format!("no macro `{n}`")))?;
        for (id, params) in steps.iter().take(10_000) {
            if id == "tools.macros" {
                continue;
            }
            s.run(id, params)?;
        }
        return Ok(json!({"ran": n, "steps": steps.len()}));
    }
    Ok(Value::Object(
        s.macros.iter().map(|(k, v)| (k.clone(), json!(v.iter().map(|(c, p)| json!({"command": c, "params": p})).collect::<Vec<_>>()))).collect(),
    ))
}

/// Apply AutoCorrect to the word just before the caret (called after typing a space/punctuation):
/// replacements, then ordinal superscripts, web addresses as links and sentence capitals.
pub fn autocorrect(s: &mut Session) -> Result<(), CmdError> {
    autocorrect_word(s, false)
}

/// AutoCorrect the word ending at the caret; `on_enter` means Enter finished it (no trigger
/// character was typed).
pub fn autocorrect_word(s: &mut Session, on_enter: bool) -> Result<(), CmdError> {
    if !s.prefs.autocorrect.enabled {
        return Ok(());
    }
    // The word without its marks goes on through the steps below ("*teh* " → "The ").
    let outside = emphasis_autoformat(s, on_enter)?;
    let ac = s.prefs.autocorrect.clone();
    let mut f = s.sel.focus.clone();
    let Some(text) = s.doc.para_at(&f).map(|p| p.text.clone()) else { return Ok(()) };
    let Some(before) = text.get(..f.off) else { return Ok(()) };
    let Some(last) = before.chars().next_back() else { return Ok(()) };
    if !(on_enter || last == ' ' || ",.;:!?".contains(last)) {
        return Ok(());
    }
    let trigger = if on_enter { 0 } else { last.len_utf8() };
    let Some(body) = before.get(..before.len() - trigger) else { return Ok(()) };
    // The word starts after the last white-space character, whatever its width (a no-break
    // space is two bytes and an ideographic space is three).
    let mut start = body.char_indices().rev().find(|(_, c)| c.is_whitespace()).map(|(i, c)| i + c.len_utf8()).unwrap_or(0);
    let Some(mut word) = body.get(start..).map(str::to_string) else { return Ok(()) };
    if word.is_empty() {
        return Ok(());
    }
    // The opening mark of a `*bold*` or `_italic_` span is not part of the word, so the first
    // word of a span of several words is corrected as it is typed ("*teh end*" → "*the end*").
    let mark = word.chars().next().filter(|c| ac.bold_italic && (*c == '*' || *c == '_'));
    let mut opened = false;
    if let Some(rest) = mark.and_then(|m| word.get(1..).filter(|r| !r.is_empty() && !r.contains(m))) {
        start += 1;
        word = rest.to_string();
        opened = true;
    }
    // The word's language (run, paragraph style, document default) picks the replacement list
    // and the case mapping. Text with no language at all is in the editing
    // language (a Polish interface writes Polish), else English.
    let lang: Option<String> = s.doc.para_at(&f).and_then(|p| {
        let rc = s.doc.styles.resolve_char(p.props.style.as_deref(), p.props_of_char(start));
        rc.lang.clone()
    });
    let lang = lang.or_else(|| s.editing_lang.clone());
    let turkic = is_turkic(lang.as_deref());
    // TWo INitial CApitals and cAPS LOCK come first, so "TEh" is still a replacement's typo.
    if let Some((at, reps)) = case_fix(&ac, &word, turkic) {
        let para = s.doc.para_mut(f.story, &f.path)?;
        let letters = word.get(at..).unwrap_or("").chars().take(reps.len()).collect::<String>();
        let mut end = start + at + letters.len();
        for (c, rep) in letters.chars().rev().zip(reps.iter().rev()) {
            let from = end.saturating_sub(c.len_utf8());
            if rep.chars().ne(std::iter::once(c)) {
                let props = para.props_of_char(from).clone().without_symbol();
                para.delete(from, end)?;
                para.insert_text(from, rep, &props)?;
            }
            end = from;
        }
        s.autocap = Some(AutoCap {
            depth: u64::MAX,
            story: f.story,
            path: f.path.clone(),
            start,
            prev: String::new(),
            two_caps: (ac.two_initial_caps
                && letters.chars().nth(1).is_some_and(char::is_uppercase)
                && letters.chars().next().is_some_and(char::is_uppercase))
            .then(|| letters.clone()),
            pronoun: None,
            backspaced: false,
        });
        let fixed: String = reps.concat();
        f.off = (f.off + fixed.len()).saturating_sub(letters.len());
        s.sel = Selection::caret(f.clone());
        word = format!("{}{fixed}{}", word.get(..at).unwrap_or(""), word.get(at + letters.len()..).unwrap_or(""));
    }
    // A whole-word replacement, else "wait..." → "wait…". Proofing decides what is English the
    // same way; every English (en-GB, en-CA…) counts.
    let english = s.doc.para_at(&f).is_none_or(|_| doc4me_proof::ProofLang::from_tag(lang.as_deref()) == doc4me_proof::ProofLang::En);
    // A rejected pronoun is kept at this occurrence only, including at the start of a sentence.
    let keep_i = AutoCap::take_backspaced_pronoun(&mut s.autocap, english, &word, &f, start);
    let found = if ac.replace_text && !keep_i { ac.replacement_in(&word, english) } else { None };
    let (from, rep) = match found {
        Some(r) => (start, Some(r)),
        None if ac.replace_text && word.len() > 3 && word.ends_with("...") => (start + word.len() - 3, Some("…".to_string())),
        None if ac.replace_text => match SMILEYS.iter().find(|m| word.len() > m.len() && word.ends_with(**m)) {
            // "ok:)" → "ok☺": only the smiley at the end of the word is replaced.
            Some(m) => (start + word.len() - m.len(), AUTOCORRECT.iter().find(|(a, _)| a == m).map(|(_, b)| b.to_string())),
            None => (start, None),
        },
        None => (start, None),
    };
    let replaced = rep.is_some();
    let mut caret = f.off;
    if let Some(rep) = rep {
        let end = start + word.len();
        let para = s.doc.para_mut(f.story, &f.path)?;
        // The replacement is text: a symbol it replaces doesn't give it its symbol font.
        let props = para.props_of_char(from).clone().without_symbol();
        para.delete(from, end)?;
        para.insert_text(from, &rep, &props)?;
        caret = (f.off + rep.len()).saturating_sub(end - from);
        s.sel = Selection::caret(Pos { off: caret, ..f.clone() });
        if english && word == "i" && rep == "I" {
            AutoCap::record_pronoun(&mut s.autocap, f.story, f.path.clone(), start, caret);
        }
    }
    let end = caret.saturating_sub(trigger);
    let Some(word) = s.doc.para_at(&f).and_then(|p| p.text.get(start..end)).map(str::to_string) else { return Ok(()) };
    let at = |off: usize| Pos { off, ..f.clone() };
    // 1st, 22nd, 103rd → superscript suffix.
    if let Some(n) = ordinal_suffix(&word).filter(|_| ac.ordinals) {
        s.doc.format_range(&at(end - n), &at(end), &|c| c.vert_align = Some(doc4me_doc::props::VertAlign::Superscript))?;
        return Ok(());
    }
    // Web addresses become links (trailing punctuation stays outside).
    let lower = word.to_ascii_lowercase();
    if ac.links && (lower.starts_with("http://") || lower.starts_with("https://") || lower.starts_with("www.")) && word.len() > 8 {
        let url = word.trim_end_matches(|c: char| ".,;:!?)]\"'”’".contains(c));
        let href = if lower.starts_with("www.") { format!("http://{url}") } else { url.to_string() };
        let url_end = start + url.len();
        s.doc.format_range(&at(start), &at(url_end), &|c| {
            c.link = Some(href.clone());
            c.style = Some("Hyperlink".into());
        })?;
        // Typing after the link isn't part of it (but keeps the text's other formatting, or
        // the formatting outside a `*bold*` or `_italic_` span).
        let mut after = outside.unwrap_or_else(|| s.doc.para_at(&f).map(|p| p.props_of_char(start).clone()).unwrap_or_default());
        after.link = None;
        after.style = None;
        s.pending = Some(after);
        return Ok(());
    }
    // A sentence starts before the opening mark, as for the word without it.
    let before_word = text.get(..start - usize::from(opened)).unwrap_or("");
    // The first word in a table cell follows its own option; other sentences the sentence one.
    let sentence_on = if before_word.trim().is_empty() && f.path.cell().is_some() { ac.cap_cells } else { ac.cap_sentences };
    let exceptions = ac.exception_list();
    // A replacement of several words ("brb" → "be right back") is capitalised by its first.
    let first = word.split_whitespace().next().unwrap_or("");
    let next = if first.len() < word.len() {
        ' '
    } else if on_enter {
        '\n'
    } else {
        last
    };
    let mut sentence = !keep_i && sentence_on && starts_sentence(before_word, &exceptions) && should_capitalize(first, next);
    let prev = if sentence { prev_token(before_word) } else { String::new() };
    // Typing the word again after backspacing an automatic capital: the user doesn't want it
    // (Word's "Automatically add words to list"); an exception, so no capital this time either.
    if sentence
        && !prev.is_empty()
        && s.autocap.take_if(|c| c.backspaced && c.story == f.story && c.path == f.path && c.start == start && c.prev == prev).is_some()
        && ac.auto_add_first_letter
    {
        s.prefs.autocorrect.add_exception(prev.clone());
        sentence = false;
    }
    let day = ac.cap_days && DAYS.contains(&first);
    if sentence || day {
        let para = s.doc.para_mut(f.story, &f.path)?;
        if let Some(c) = word.chars().next() {
            let up = upper_char(c, turkic);
            let props = para.props_of_char(start).clone().without_symbol();
            para.delete(start, start + c.len_utf8())?;
            para.insert_text(start, &up, &props)?;
            let off = (caret + up.len()).saturating_sub(c.len_utf8());
            s.sel = Selection::caret(Pos { off, ..f.clone() });
            if sentence && !prev.is_empty() && !replaced {
                match s.autocap.as_mut().filter(|c| c.depth == u64::MAX) {
                    Some(c) => c.prev = prev,
                    None => {
                        s.autocap = Some(AutoCap {
                            depth: u64::MAX,
                            story: f.story,
                            path: f.path,
                            start,
                            prev,
                            two_caps: None,
                            pronoun: None,
                            backspaced: false,
                        });
                    }
                }
            }
        }
    }
    Ok(())
}

/// The lowercase token before a word that starts a sentence ("there." in "there. world"), as
/// [`starts_sentence`] reads it; empty at the start of a paragraph.
fn prev_token(before: &str) -> String {
    let t = before.trim_end().trim_end_matches(|c: char| "\"'”’)]".contains(c));
    // Only full stops: Word's exception was observed with "there." (`there?` isn't added).
    if !t.ends_with('.') {
        return String::new();
    }
    t.rsplit(char::is_whitespace).next().unwrap_or("").trim_start_matches(|c: char| "\"'“‘([".contains(c)).to_lowercase()
}

/// Turkish, Azerbaijani (and Crimean Tatar) map `i`/`İ` and `ı`/`I` as pairs.
pub(crate) fn is_turkic(lang: Option<&str>) -> bool {
    if doc4me_proof::ProofLang::from_tag(lang) == doc4me_proof::ProofLang::Tr {
        return true; // tr, tur, any region, same normalisation as proofing
    }
    let Some(tag) = lang.map(str::trim) else { return false };
    let primary = tag.split(['-', '_']).next().unwrap_or("");
    ["az", "aze", "crh"].iter().any(|c| primary.eq_ignore_ascii_case(c))
}

/// A letter in capitals: `i` → `İ` in Turkic languages, otherwise the Unicode default.
pub(crate) fn upper_char(c: char, turkic: bool) -> String {
    if turkic && c == 'i' {
        return "\u{130}".to_string();
    }
    c.to_uppercase().collect()
}

/// A letter in lowercase: `I` → `ı` in Turkic languages. `İ` is always the single letter `i`,
/// never `i` plus a combining dot.
pub(crate) fn lower_char(c: char, turkic: bool) -> String {
    match c {
        'I' if turkic => "\u{131}".to_string(),
        '\u{130}' => "i".to_string(),
        _ => c.to_lowercase().collect(),
    }
}

/// Built-in words that keep their two initial capitals (plurals of two-letter abbreviations).
const INITIAL_CAPS_EXCEPTIONS: &[&str] = &["CDs", "IDs", "PCs", "TVs", "DJs", "GBs", "KBs", "MBs", "TBs", "VMs"];

/// Words with a lowercase first letter and the rest in capitals that aren't cAPS LOCK slips.
const CAPS_LOCK_EXCEPTIONS: &[&str] = &["iOS", "mRNA", "tRNA", "rRNA", "cDNA", "eSIM", "eSATA", "iSCSI", "vCPU"];

/// The capitalisation fix for a finished word: TWo INitial CApitals ("WOrd" → "Word") or cAPS
/// LOCK ("wORD" → "Word"). Returns the byte offset of the word's letters and each letter's
/// replacement. Only words of three or more letters, optionally in quotes or brackets.
fn case_fix(caps: &AutoCorrectPrefs, word: &str, turkic: bool) -> Option<(usize, Vec<String>)> {
    if !caps.two_initial_caps && !caps.caps_lock {
        return None;
    }
    let at = word.find(char::is_alphabetic)?;
    let rest = word.get(at..)?;
    let letters = rest.get(..rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len()))?;
    let tail = rest.get(letters.len()..)?;
    if !word.get(..at)?.chars().all(|c| "\"'“‘([".contains(c)) || !tail.chars().all(|c| "\"'”’)]".contains(c)) {
        return None;
    }
    let cs: Vec<char> = letters.chars().collect();
    let (&a, &b, more) = match cs.as_slice() {
        [a, b, more @ ..] if !more.is_empty() => (a, b, more),
        _ => return None,
    };
    let one = |c: char| c.to_string();
    let lower = |c: char| lower_char(c, turkic);
    if caps.two_initial_caps
        && a.is_uppercase()
        && b.is_uppercase()
        && more.iter().all(|c| c.is_lowercase())
        && !INITIAL_CAPS_EXCEPTIONS.contains(&letters)
        && !caps.initial_caps_exceptions.iter().any(|e| e == letters)
    {
        return Some((at, std::iter::once(one(a)).chain(std::iter::once(lower(b))).chain(more.iter().map(|&c| one(c))).collect()));
    }
    if caps.caps_lock && a.is_lowercase() && b.is_uppercase() && more.iter().all(|c| c.is_uppercase()) && !CAPS_LOCK_EXCEPTIONS.contains(&letters) {
        let up = upper_char(a, turkic);
        return Some((at, std::iter::once(up).chain(std::iter::once(lower(b))).chain(more.iter().map(|&c| lower(c))).collect()));
    }
    None
}

/// *Bold* and _italic_ with real formatting, for the word ending at the caret (`on_enter` as for
/// [`autocorrect_word`]): the two marks are removed and the text between them is made bold or
/// italic, for plain and complex-script text. Returns the closing mark's formatting, which is
/// the formatting outside the span, when anything changed.
pub fn emphasis_autoformat(s: &mut Session, on_enter: bool) -> Result<Option<doc4me_doc::props::CharProps>, CmdError> {
    let Some((open, close, bold)) = emphasis_at_caret(s, on_enter) else { return Ok(None) };
    let f = s.sel.focus.clone();
    let para = s.doc.para_mut(f.story, &f.path)?;
    let outside = para.props_of_char(close).clone();
    para.delete(close, close + 1)?;
    para.delete(open, open + 1)?;
    para.format(open, close - 1, &|c| {
        if bold {
            c.bold = Some(true);
            c.bold_cs = Some(true);
        } else {
            c.italic = Some(true);
            c.italic_cs = Some(true);
        }
    })?;
    s.sel = Selection::caret(Pos { off: f.off.saturating_sub(2), ..f });
    Ok(Some(outside))
}

/// Would [`emphasis_autoformat`] change the word ending at the caret?
pub fn has_emphasis(s: &Session, on_enter: bool) -> bool {
    emphasis_at_caret(s, on_enter).is_some()
}

/// The `*bold*` or `_italic_` span ending at the caret (see [`emphasis_span`]) when the option is
/// on. With Track Changes on, only the current author's tracked insertions are converted, since
/// removing the marks from other text would not be tracked. Nothing is converted while the
/// document limits formatting to its styles.
fn emphasis_at_caret(s: &Session, on_enter: bool) -> Option<(usize, usize, bool)> {
    // Formatting limited to the document's styles allows no direct bold or italic.
    let styles_only = super::protect::enforced(&s.doc) && s.doc.settings.protect_formatting;
    if !(s.prefs.autocorrect.enabled && s.prefs.autocorrect.bold_italic) || styles_only {
        return None;
    }
    let f = &s.sel.focus;
    let para = s.doc.para_at(f)?;
    let before = para.text.get(..f.off)?;
    let trigger = match before.chars().next_back() {
        _ if on_enter => 0,
        Some(c) if c == ' ' || ",.;:!?".contains(c) => c.len_utf8(),
        _ => return None,
    };
    let span = before.get(..before.len() - trigger).and_then(emphasis_span)?;
    let tracked = |(open, close, _): &(usize, usize, bool)| {
        !s.doc.settings.track_changes
            || para
                .run_ranges()
                .filter(|(r, _)| r.start <= *close && r.end > *open)
                .all(|(_, p)| p.del.is_none() && p.ins.and_then(|i| s.doc.revisions.get(i as usize)).is_some_and(|rv| rv.author == s.author))
    };
    Some(span).filter(tracked)
}

/// The marks of a `*bold*` or `_italic_` span that `text` ends with: the byte offsets of the
/// opening and closing mark, and whether it is bold. The opening mark starts a word (it follows
/// the paragraph start, white space or an opening bracket or quote), the text between the marks
/// holds a letter or digit and neither starts nor ends with white space, so `2*3*`, `file_name_`
/// and `*?!*` stay as typed. Text holding an object (a picture, field or content control) is left
/// alone.
fn emphasis_span(text: &str) -> Option<(usize, usize, bool)> {
    let mark = text.chars().next_back().filter(|c| *c == '*' || *c == '_')?;
    let close = text.len() - 1;
    let open = text.get(..close)?.rfind(mark)?;
    let inner = text.get(open + 1..close)?;
    let edge_ok = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
    if !edge_ok(inner.chars().next())
        || !edge_ok(inner.chars().next_back())
        || !inner.chars().any(char::is_alphanumeric)
        || inner.contains(doc4me_doc::para::OBJ)
    {
        return None;
    }
    let starts_word = text.get(..open)?.chars().next_back().is_none_or(|c| c.is_whitespace() || "([{\"'“‘".contains(c));
    starts_word.then_some((open, close, mark == '*'))
}

#[derive(Clone, Debug)]
pub struct PronounCap {
    depth: u64,
    story: doc4me_doc::StoryRef,
    path: doc4me_doc::Path,
    start: usize,
    caret: usize,
    backspaced: bool,
}

/// The newest automatic capitalisation (a sentence capital, a TWo INitial CApitals fix), kept so
/// that undoing it, or backspacing it and typing the word again, makes an exception.
#[derive(Clone, Debug)]
pub struct AutoCap {
    /// Undo steps pushed (ever) right after the change (`u64::MAX` until the caller has pushed its step).
    pub(crate) depth: u64,
    story: doc4me_doc::StoryRef,
    path: doc4me_doc::Path,
    /// Byte offset of the word in its paragraph.
    start: usize,
    /// The token before a sentence capital's word, lowercase ("there."); empty when none or when
    /// the capital wasn't a sentence one.
    prev: String,
    /// The TWo INitial CApitals word as typed ("TWo").
    two_caps: Option<String>,
    /// The English replacement of lowercase i with uppercase I, kept alongside an earlier sentence
    /// capital so an automatic `I` does not wipe the pending first-letter exception.
    pronoun: Option<PronounCap>,
    /// The user backspaced into the word after the change.
    backspaced: bool,
}

impl AutoCap {
    pub(crate) fn commit_depth(&mut self, depth: u64) {
        if self.depth == u64::MAX {
            self.depth = depth;
        }
        if let Some(p) = self.pronoun.as_mut().filter(|p| p.depth == u64::MAX) {
            p.depth = depth;
        }
    }

    pub(crate) fn clear_uncommitted(slot: &mut Option<Self>) {
        if let Some(c) = slot.as_mut() {
            if c.pronoun.as_ref().is_some_and(|p| p.depth == u64::MAX) {
                c.pronoun = None;
            }
            if c.depth == u64::MAX {
                *slot = None;
            }
        }
    }

    fn record_pronoun(slot: &mut Option<Self>, story: doc4me_doc::StoryRef, path: doc4me_doc::Path, start: usize, caret: usize) {
        let pronoun = PronounCap { depth: u64::MAX, story, path: path.clone(), start, caret, backspaced: false };
        if let Some(c) = slot.as_mut().filter(|c| !c.prev.is_empty() || c.two_caps.is_some()) {
            c.pronoun = Some(pronoun);
        } else {
            *slot =
                Some(Self { depth: u64::MAX, story, path, start, prev: String::new(), two_caps: None, pronoun: Some(pronoun), backspaced: false });
        }
    }

    fn take_backspaced_pronoun(slot: &mut Option<Self>, english: bool, word: &str, f: &Pos, start: usize) -> bool {
        let Some(c) = slot.as_mut() else { return false };
        let Some(p) = c.pronoun.take() else { return false };
        if c.prev.is_empty() && c.two_caps.is_none() {
            *slot = None;
        }
        english && word == "i" && p.backspaced && p.story == f.story && p.path == f.path && p.start == start
    }

    /// The start of a just-corrected I when Backspace removes the separator after it.
    pub(crate) fn pronoun_before_separator(&self, a: &Pos, f: &Pos, undo_steps: u64) -> Option<Pos> {
        let p = self.pronoun.as_ref()?;
        (!p.backspaced
            && p.story == f.story
            && p.path == f.path
            && p.start.checked_add(1) == Some(a.off)
            && p.depth.checked_add(1) == Some(undo_steps))
        .then(|| Pos { off: p.start, ..f.clone() })
    }

    /// Drop the pending pronoun restore once the caret moves away or a selection is made.
    pub(crate) fn drop_stale_pronoun(&mut self, sel: &crate::Selection) {
        if let Some(p) = &self.pronoun
            && !p.backspaced
            && (!sel.is_collapsed() || sel.focus.story != p.story || sel.focus.path != p.path || sel.focus.off != p.caret)
        {
            self.pronoun = None;
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.prev.is_empty() && self.two_caps.is_none() && self.pronoun.is_none()
    }

    pub(crate) fn add_exceptions(self, ac: &mut AutoCorrectPrefs) {
        if ac.auto_add_first_letter && !self.prev.is_empty() {
            ac.add_exception(self.prev);
        }
        if ac.auto_add_initial_caps
            && let Some(w) = self.two_caps
        {
            ac.add_initial_caps_exception(&w);
        }
    }

    /// A Backspace deleted `a..f`; it reached back over the capitalised word's first letter.
    pub(crate) fn note_backspace(&mut self, a: &Pos, f: &Pos) {
        if f.story == self.story && f.path == self.path && a.off <= self.start && f.off > self.start {
            self.backspaced = true;
        }
        if let Some(p) = &mut self.pronoun
            && f.story == p.story
            && f.path == p.path
            && a.off <= p.start
            && f.off > p.start
        {
            p.backspaced = true;
        }
    }
}

/// Is `w` a word an exception list may hold: one short line, no spaces or object characters?
fn plain_word(w: &str) -> bool {
    !w.trim().is_empty() && w.chars().count() <= MAX_FROM && !w.contains(|c: char| c.is_whitespace() || c == doc4me_doc::para::OBJ)
}

/// Byte length of an ordinal suffix to superscript ("1st" → 2), if `word` is a correct ordinal.
pub(crate) fn ordinal_suffix(word: &str) -> Option<usize> {
    let digits = word.find(|c: char| !c.is_ascii_digit())?;
    let (num, suffix) = word.split_at(digits);
    if num.is_empty() || num.len() > 9 {
        return None;
    }
    let n: u64 = num.parse().ok()?;
    let want = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    (suffix == want).then_some(2)
}

/// Abbreviations whose full stop doesn't end a sentence.
const NOT_SENTENCE_END: &[&str] = &[
    "e.g.", "i.e.", "etc.", "vs.", "cf.", "mr.", "mrs.", "ms.", "dr.", "st.", "no.", "approx.", "fig.", "p.", "pp.", "jr.", "sr.", "ca.", "inc.",
    "ltd.", "co.", "vol.", "a.m.", "p.m.",
];

/// Names of days, capitalised as you type (Capitalize names of days).
const DAYS: [&str; 7] = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"];

/// Does a word typed after `before` (the paragraph text up to the word) begin a sentence?
/// `exceptions` are the lowercase abbreviations whose full stop doesn't end one.
fn starts_sentence(before: &str, exceptions: &[String]) -> bool {
    let t = before.trim_end();
    if t.is_empty() {
        return true;
    }
    if t.len() == before.len() {
        return false; // no space between the previous text and the word
    }
    let t = t.trim_end_matches(|c: char| "\"'”’)]".contains(c));
    if !t.ends_with(['.', '!', '?']) || t.ends_with("..") || t.ends_with('…') {
        return false;
    }
    let prev = t.rsplit(char::is_whitespace).next().unwrap_or(t).trim_start_matches(|c: char| "\"'“‘([".contains(c));
    let lower = prev.to_lowercase();
    // "J." (an initial) or a known abbreviation.
    let initial = prev.chars().count() == 2 && prev.chars().next().is_some_and(char::is_uppercase);
    !initial && !exceptions.contains(&lower)
}

/// Only plain lowercase words are capitalised (not "iPhone", "x2", file names or addresses).
fn should_capitalize(word: &str, next: char) -> bool {
    // A single letter before a full stop is a list label or an initial ("a.", "j.").
    if (next == '.' || word.ends_with('.')) && word.trim_end_matches('.').chars().count() < 2 {
        return false;
    }
    if word == "e.g." || word == "i.e." {
        return true;
    }
    word.chars().next().is_some_and(char::is_lowercase)
        && word.chars().all(|c| c.is_alphabetic() || "'’-.".contains(c))
        && !word.chars().any(char::is_uppercase)
        && !word.trim_end_matches('.').contains('.')
}

/// What Compare / Combine compares (the More >> settings of Word's dialog).
struct CompareOptions {
    /// Differences only in letter case count as changes.
    case: bool,
    /// Differences only in white space count as changes.
    white_space: bool,
    /// Formatting differences become tracked formatting changes.
    formatting: bool,
    /// Changed paragraphs are compared character by character (else word by word).
    characters: bool,
}

impl CompareOptions {
    /// The text a comparison sees: case folded and white space collapsed as the options say.
    fn key(&self, t: &str) -> String {
        let t = if self.white_space { t.to_string() } else { t.split_whitespace().collect::<Vec<_>>().join(" ") };
        if self.case { t } else { t.to_lowercase() }
    }
}

/// Changed paragraphs longer than this (in characters) are compared word by word even at
/// character level, so the comparison table stays small.
const MAX_CHAR_DIFF: usize = 2000;

/// Compare the current document (original, or `original` from a file) with a revised one: the
/// result shows the differences as tracked insertions, deletions and formatting changes, labelled
/// with `author`. Options Word offers that the comparison can't honour yet (moves, comments,
/// headers and footers, footnotes, text boxes, fields) are accepted and listed in the result.
fn compare(s: &mut Session, v: &Value) -> CmdResult {
    let revised = if let Some(t) = p::str(v, "text") {
        Document::from_text(t)
    } else if let Some(path) = p::str(v, "path") {
        crate::io::open_path(std::path::Path::new(path)).map_err(CmdError::Failed)?
    } else {
        return Err(CmdError::Params("`path` or `text` of the revised document is required".into()));
    };
    let show_in = p::str(v, "showIn").unwrap_or("original");
    if !matches!(show_in, "original" | "revised" | "new") {
        return Err(CmdError::Params("`showIn` is \"original\", \"revised\" or \"new\"".into()));
    }
    if let Some(path) = p::str(v, "original") {
        let doc = crate::io::open_path(std::path::Path::new(path)).map_err(CmdError::Failed)?;
        s.doc = doc;
        s.doc.ensure_nonempty();
    }
    let level = p::str(v, "level").unwrap_or("word");
    let opts = CompareOptions {
        case: p::bool(v, "caseChanges").unwrap_or(true),
        white_space: p::bool(v, "whiteSpace").unwrap_or(true),
        formatting: p::bool(v, "formatting").unwrap_or(true),
        characters: matches!(level, "character" | "char"),
    };
    let not_honoured: Vec<&str> =
        ["moves", "comments", "headersFooters", "footnotes", "textBoxes", "fields"].into_iter().filter(|k| v.get(*k).is_some()).collect();
    let author = p::str(v, "author").map(str::trim).filter(|a| !a.is_empty()).map(str::to_string).unwrap_or_else(|| s.author.clone());
    let date = super::now_word_date();
    let date_utc = super::now_iso();
    let old: Vec<Arc<Block>> = s.doc.body.clone();
    // Its own tracked changes keep their authors.
    let mut new: Vec<Arc<Block>> = revised.body.clone();
    s.doc.adopt_block_revisions(&mut new, &revised.revisions);
    s.doc.revisions.push(doc4me_doc::Revision {
        kind: RevisionKind::Insert,
        author: author.clone(),
        date: date.clone(),
        date_utc: date_utc.clone(),
        move_name: None,
    });
    let ins = (s.doc.revisions.len() - 1) as u32;
    s.doc.revisions.push(doc4me_doc::Revision {
        kind: RevisionKind::Delete,
        author: author.clone(),
        date: date.clone(),
        date_utc: date_utc.clone(),
        move_name: None,
    });
    let del = (s.doc.revisions.len() - 1) as u32;
    let key = |b: &Arc<Block>| match &**b {
        Block::Para(p) => opts.key(&p.plain_text()),
        // Tables match as a whole, by their text.
        Block::Table(_) => format!("\u{0}table\u{0}{}", opts.key(&block_text(b, 0))),
    };
    let mut budget = MAX_COMPARE_CELLS;
    let ops = lcs_ops(&old.iter().map(key).collect::<Vec<_>>(), &new.iter().map(key).collect::<Vec<_>>(), &mut budget);
    let mut out: Vec<Arc<Block>> = Vec::new();
    let (mut i, mut j) = (0usize, 0usize);
    let mut changes = 0usize;
    let mut k = 0;
    while k < ops.len() {
        match ops.get(k) {
            Some(Op::Same) => {
                let (a, b) = (old.get(i), new.get(j));
                // The revised block, with its formatting changes tracked.
                if let (Some(Block::Para(pa)), Some(Block::Para(pb))) = (a.map(|x| &**x), b.map(|x| &**x)) {
                    let mut p = pb.clone();
                    if opts.formatting && pa.text == pb.text {
                        let before = s.doc.revisions.len();
                        super::fmt_revisions::compare_formatting(pa, &mut p, &mut s.doc.revisions, &author, &date);
                        if s.doc.revisions.len() > before || p != *pb {
                            changes += 1;
                        }
                    }
                    out.push(para_block(p));
                } else if let Some(x) = b.or(a) {
                    out.push(x.clone());
                }
                i += 1;
                j += 1;
                k += 1;
            }
            Some(_) => {
                // A run of deletions and insertions: changed paragraphs pair up and are diffed
                // word by word (or by character); the rest are deleted or inserted whole.
                let run = ops.get(k..).unwrap_or_default().iter().take_while(|o| **o != Op::Same).count();
                let dels = ops.get(k..k + run).unwrap_or_default().iter().filter(|o| **o == Op::Del).count();
                let inss = run - dels;
                for x in 0..dels.max(inss) {
                    let (a, b) = (if x < dels { old.get(i + x) } else { None }, if x < inss { new.get(j + x) } else { None });
                    match (a.map(|x| &**x), b.map(|x| &**x)) {
                        (Some(Block::Para(pa)), Some(Block::Para(pb))) => out.push(para_block(word_diff(pa, pb, ins, del, &opts, &mut budget))),
                        _ => {
                            if let Some(x) = a {
                                out.push(Arc::new(mark_block(x, &|c| c.del = Some(del), 0)));
                            }
                            if let Some(x) = b {
                                out.push(Arc::new(mark_block(x, &|c| c.ins = Some(ins), 0)));
                            }
                        }
                    }
                    changes += 1;
                }
                i += dels;
                j += inss;
                k += run.max(1);
            }
            None => break,
        }
    }
    s.doc.body = out;
    s.doc.ensure_nonempty();
    if show_in != "original" || p::str(v, "original").is_some() {
        // The result is a new, untitled document: saving it never overwrites either file, and the
        // versions kept of the document that was here aren't its own.
        s.path = None;
        s.versions.clear();
    }
    s.sel = Selection::caret(s.doc.start_of(StoryRef::Body));
    Ok(json!({"changes": changes, "author": author, "notHonoured": not_honoured}))
}

/// A block's text (a table's cells in order), for matching blocks.
fn block_text(b: &Block, depth: usize) -> String {
    match b {
        Block::Para(p) => p.plain_text(),
        Block::Table(t) if depth < 16 => {
            t.rows.iter().flat_map(|r| r.cells.iter()).flat_map(|c| c.blocks.iter()).map(|x| block_text(x, depth + 1)).collect::<Vec<_>>().join("\t")
        }
        Block::Table(_) => String::new(),
    }
}

/// A copy of the block with every run (in tables, every cell's) changed by `f`.
fn mark_block(b: &Block, f: &dyn Fn(&mut CharProps), depth: usize) -> Block {
    match b {
        Block::Para(p) => {
            let mut p = p.clone();
            let len = p.len();
            let _ = p.format(0, len, f);
            Block::Para(p)
        }
        Block::Table(t) => {
            let mut t = t.clone();
            if depth < 16 {
                for c in t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
                    c.blocks = c.blocks.iter().map(|x| Arc::new(mark_block(x, f, depth + 1))).collect();
                }
            }
            Block::Table(t)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Same,
    Del,
    Ins,
}

/// Longest sequence the comparison table is built for; the rest of a longer sequence is
/// compared as deleted and inserted, never dropped.
const MAX_LCS: usize = 4000;

/// Comparison table cells one compare may fill over all its tables (blocks and every changed
/// paragraph pair); once spent, the remaining middles are compared as deleted and inserted.
const MAX_COMPARE_CELLS: u64 = 50_000_000;

/// LCS edit script between two sequences: the common start and end are matched first, then the
/// middle (bounded size). The middle's table is charged to `budget`; when it doesn't fit, the
/// middle is deleted and inserted whole.
fn lcs_ops<T: PartialEq>(a: &[T], b: &[T], budget: &mut u64) -> Vec<Op> {
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (ra, rb) = (a.get(pre..).unwrap_or_default(), b.get(pre..).unwrap_or_default());
    let suf = ra.iter().rev().zip(rb.iter().rev()).take_while(|(x, y)| x == y).count();
    let (a, b) = (ra.get(..ra.len() - suf).unwrap_or_default(), rb.get(..rb.len() - suf).unwrap_or_default());
    let mut ops = vec![Op::Same; pre];
    let (mut n, mut m) = (a.len().min(MAX_LCS), b.len().min(MAX_LCS));
    let cells = (n as u64).saturating_mul(m as u64);
    if cells > *budget {
        (n, m) = (0, 0);
    } else {
        *budget -= cells;
    }
    let mut t = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            let v = if a.get(i) == b.get(j) {
                t.get(i + 1).and_then(|r| r.get(j + 1)).copied().unwrap_or(0) + 1
            } else {
                t.get(i + 1).and_then(|r| r.get(j)).copied().unwrap_or(0).max(t.get(i).and_then(|r| r.get(j + 1)).copied().unwrap_or(0))
            };
            if let Some(c) = t.get_mut(i).and_then(|r| r.get_mut(j)) {
                *c = v;
            }
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < n && j < m {
        if a.get(i) == b.get(j) {
            ops.push(Op::Same);
            i += 1;
            j += 1;
        } else if t.get(i + 1).and_then(|r| r.get(j)) >= t.get(i).and_then(|r| r.get(j + 1)) {
            ops.push(Op::Del);
            i += 1;
        } else {
            ops.push(Op::Ins);
            j += 1;
        }
    }
    ops.extend(std::iter::repeat_n(Op::Del, a.len() - i));
    ops.extend(std::iter::repeat_n(Op::Ins, b.len() - j));
    ops.extend(std::iter::repeat_n(Op::Same, suf));
    ops
}

/// How short an interior match can be, inside a run of edits, before it's folded into the
/// surrounding delete/insert instead of staying its own little island of "same" text. Two short
/// strings that happen to share a character in a different order (common with digits in dates,
/// IDs, phone numbers) otherwise come out of `lcs_ops` as a true shortest edit script, but render
/// as a "ransom note" of alternating single-character deletions and insertions where a reader
/// (and Word) would expect one clean replacement.
const NOISE_MATCH_LEN: usize = 1;

/// Folds single-token matches that sit strictly inside a run of edits into the surrounding
/// delete/insert, so a character-level diff doesn't fragment a replaced run. A matched run that
/// opens or closes the whole sequence is the genuine common prefix/suffix `lcs_ops` already
/// stripped before running its table, so it's left untouched regardless of length; only a short
/// match produced by the table's own backtracking, which can only ever be interior, is a
/// candidate.
fn collapse_noise_matches(ops: &[Op]) -> Vec<Op> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Keep,
        Fold,
    }
    let mut runs: Vec<(Op, usize, Kind)> = Vec::new();
    let mut k = 0;
    while k < ops.len() {
        let op = ops[k];
        let len = ops[k..].iter().take_while(|o| **o == op).count();
        let kind = if op == Op::Same && k != 0 && k + len != ops.len() && len <= NOISE_MATCH_LEN { Kind::Fold } else { Kind::Keep };
        runs.push((op, len, kind));
        k += len;
    }
    if !runs.iter().any(|(_, _, kind)| *kind == Kind::Fold) {
        return ops.to_vec();
    }
    let mut out = Vec::with_capacity(ops.len());
    let mut i = 0;
    while i < runs.len() {
        if runs[i].0 == Op::Same && runs[i].2 == Kind::Keep {
            out.extend(std::iter::repeat_n(Op::Same, runs[i].1));
            i += 1;
            continue;
        }
        let start = i;
        while i < runs.len() && !(runs[i].0 == Op::Same && runs[i].2 == Kind::Keep) {
            i += 1;
        }
        let region = &runs[start..i];
        if region.iter().any(|(_, _, kind)| *kind == Kind::Fold) {
            // Flatten the region: every original character first (in its own order), then every
            // revised character (in its own order) — one clean delete, one clean insert.
            let dels: usize = region.iter().map(|(op, len, kind)| if *kind == Kind::Fold || *op == Op::Del { *len } else { 0 }).sum();
            let inss: usize = region.iter().map(|(op, len, kind)| if *kind == Kind::Fold || *op == Op::Ins { *len } else { 0 }).sum();
            out.extend(std::iter::repeat_n(Op::Del, dels));
            out.extend(std::iter::repeat_n(Op::Ins, inss));
        } else {
            for (op, len, _) in region {
                out.extend(std::iter::repeat_n(*op, *len));
            }
        }
    }
    out
}

/// Words with the spaces after them ("The ", "cat "), or single characters.
fn tokens(s: &str, characters: bool) -> Vec<String> {
    if characters {
        return s.chars().map(String::from).collect();
    }
    let mut v = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        cur.push(c);
        if c == ' ' {
            v.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        v.push(cur);
    }
    v
}

/// One unit of a paragraph comparison: some text, or one object standing whole.
struct Token {
    key: String,
    text: String,
    object: Option<doc4me_doc::InlineObject>,
}

/// A paragraph's text and objects in order.
enum Piece<'a> {
    Text(&'a str),
    Object(&'a doc4me_doc::InlineObject),
}

fn pieces(p: &Paragraph) -> Vec<Piece<'_>> {
    let mut out = Vec::new();
    let mut from = 0;
    for (at, object) in p.objects_with_offsets() {
        out.extend(p.text.get(from..at).filter(|t| !t.is_empty()).map(Piece::Text));
        out.push(Piece::Object(object));
        from = at + '\u{fffc}'.len_utf8();
    }
    out.extend(p.text.get(from..).filter(|t| !t.is_empty()).map(Piece::Text));
    out
}

fn is_field(p: &Piece<'_>) -> bool {
    matches!(p, Piece::Object(doc4me_doc::InlineObject::Field { .. }))
}

/// The revised side as plain text shows only what a field says: where that text is unchanged, the
/// field of the original stands in it.
fn adopt_fields<'a>(original: &[Piece<'a>], revised: Vec<Piece<'a>>) -> Vec<Piece<'a>> {
    if revised.iter().any(is_field) {
        return revised;
    }
    let mut out = revised;
    let mut from = 0;
    for piece in original.iter().filter(|p| is_field(p)) {
        let Piece::Object(field) = piece else { continue };
        let shown = field.plain_text();
        let found = out.iter().enumerate().skip(from).find_map(|(i, p)| match p {
            Piece::Text(t) if !shown.is_empty() => {
                let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                t.match_indices(shown)
                    .find(|(at, _)| {
                        !word(t.get(..*at).and_then(|b| b.chars().next_back())) && !word(t.get(at + shown.len()..).and_then(|b| b.chars().next()))
                    })
                    .and_then(|(at, _)| Some((i, t.get(..at)?, t.get(at + shown.len()..)?)))
            }
            _ => None,
        });
        if let Some((i, before, after)) = found {
            let parts = [Piece::Text(before), Piece::Object(field), Piece::Text(after)];
            out.splice(i..=i, parts.into_iter().filter(|p| !matches!(p, Piece::Text(""))));
            from = i + usize::from(!before.is_empty()) + 1;
        }
    }
    out
}

/// What two objects are matched by: a field by what it shows (its code may differ), an object
/// that is all in the paragraph by its text, any other by its kind.
fn object_key(o: &doc4me_doc::InlineObject, opts: &CompareOptions) -> String {
    use doc4me_doc::InlineObject as O;
    match o {
        O::Field { .. } => format!("\u{0}field\u{0}{}", opts.key(o.plain_text())),
        O::Equation { .. } | O::Ruby { .. } => format!("\u{0}text\u{0}{}", opts.key(o.plain_text())),
        _ => format!("\u{0}{:?}", std::mem::discriminant(o)),
    }
}

fn piece_tokens(pieces: &[Piece<'_>], chars: bool, opts: &CompareOptions) -> Vec<Token> {
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            Piece::Text(t) => out.extend(tokens(t, chars).into_iter().map(|text| Token { key: opts.key(&text), text, object: None })),
            Piece::Object(o) => out.push(Token { key: object_key(o, opts), text: String::new(), object: Some((*o).clone()) }),
        }
    }
    out
}

fn word_diff(a: &Paragraph, b: &Paragraph, ins: u32, del: u32, opts: &CompareOptions, budget: &mut u64) -> Paragraph {
    use doc4me_doc::InlineObject as O;
    let chars = opts.characters && a.plain_text().chars().count().max(b.plain_text().chars().count()) <= MAX_CHAR_DIFF;
    let pa = pieces(a);
    let pb = adopt_fields(&pa, pieces(b));
    let (ta, tb) = (piece_tokens(&pa, chars, opts), piece_tokens(&pb, chars, opts));
    let ops = lcs_ops(&ta.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), &tb.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), budget);
    // Only at character granularity: a matched whole word almost never happens by coincidence,
    // but a matched single character very often does (digits, punctuation), so only there does
    // a short interior match need folding back into its surrounding edit.
    let ops = if chars { collapse_noise_matches(&ops) } else { ops };
    let mut p = Paragraph::new();
    p.props = b.props.clone();
    let base = a.runs.first().map(|r| r.props.clone()).unwrap_or_default();
    let mut put = |t: Option<&Token>, props: &CharProps| {
        let at = p.len();
        match t {
            Some(Token { object: Some(o), .. }) => drop(p.insert_object(at, o.clone(), props)),
            Some(t) => drop(p.insert_text(at, &t.text, props)),
            None => {}
        }
    };
    let whole =
        |t: Option<&Token>| t.and_then(|t| t.object.as_ref()).is_none_or(|o| matches!(o, O::Field { .. } | O::Equation { .. } | O::Ruby { .. }));
    let (mut i, mut j) = (0, 0);
    for op in ops {
        match op {
            Op::Same => {
                // Equal as compared (perhaps up to case, spacing or a field's code): the revised
                // side. An object whose content is elsewhere (a picture, a note) stays the
                // original's, whose document holds that content.
                let revised = tb.get(j);
                put(if whole(revised) { revised } else { ta.get(i) }, &base);
                i += 1;
                j += 1;
            }
            Op::Del => {
                put(ta.get(i), &CharProps { del: Some(del), ..base.clone() });
                i += 1;
            }
            Op::Ins => {
                put(tb.get(j).filter(|t| whole(Some(t))), &CharProps { ins: Some(ins), ..base.clone() });
                j += 1;
            }
        }
    }
    p
}

fn accessibility(s: &mut Session, _: &Value) -> CmdResult {
    let issues = super::accessibility::check(&s.doc);
    Ok(json!({"ok": issues.is_empty(), "issues": issues}))
}

const DOCUMENT_PARTS: &str = "Doc4Me.QuickParts.v1";
const AUTOTEXT_PARTS: &str = "Doc4Me.AutoText.v1";
const STORED_PARTS_LIMIT: usize = 8 << 20;

#[derive(serde::Serialize, serde::Deserialize)]
struct StoredPart {
    blocks: usize,
    docx: String,
}

type DocumentParts = std::collections::BTreeMap<String, StoredPart>;

fn document_parts(doc: &doc4me_doc::Document, property: &str) -> DocumentParts {
    doc.custom_prop(property).filter(|v| v.len() <= STORED_PARTS_LIMIT).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default()
}

/// The names of the document's own building blocks: its glossary's, and those Doc4Me kept in a
/// custom property before it wrote a glossary.
fn document_names(doc: &doc4me_doc::Document, autotext: bool) -> std::collections::BTreeSet<String> {
    let stored = document_parts(doc, if autotext { AUTOTEXT_PARTS } else { DOCUMENT_PARTS });
    let listed = doc4me_docx::glossary::entries(doc).into_iter().filter(|e| e.autotext == autotext).map(|e| e.name);
    stored.into_keys().chain(listed).collect()
}

/// Names in the Quick Parts gallery; session entries keep precedence over duplicates.
pub fn quick_part_names(s: &Session) -> Vec<String> {
    let mut names: Vec<_> = s.building_blocks.keys().cloned().collect();
    names.extend(document_names(&s.doc, false).into_iter().filter(|name| !s.building_blocks.contains_key(name)));
    names
}

fn quick_parts(s: &mut Session, v: &Value, autotext: bool) -> CmdResult {
    let scope = v.get("in").map(|_| p::req_str(v, "in")).transpose()?;
    if !matches!(scope, None | Some("session" | "document")) {
        return Err(CmdError::Params("in must be session or document".into()));
    }
    let in_document = scope == Some("document");
    let property = if autotext { AUTOTEXT_PARTS } else { DOCUMENT_PARTS };
    let alternate = if autotext { DOCUMENT_PARTS } else { AUTOTEXT_PARTS };
    let mut own = document_parts(&s.doc, property);
    let mut other = document_parts(&s.doc, alternate);
    let mut own_changed = false;
    let mut other_changed = false;
    if let Some(name) = p::str(v, "save") {
        let (a, b) = s.sel.ordered();
        if a == b {
            return Err(CmdError::Params("select the content to save".into()));
        }
        let mut frag = s.doc.copy_range(&a, &b);
        if in_document {
            if name.trim().is_empty() || name.len() > 1024 {
                return Err(CmdError::Params("a building block needs a name of at most 1024 bytes".into()));
            }
            let bytes = crate::io::save_bytes("quick-part.docx", &crate::clip_transfer::fragment_document(&frag)).map_err(CmdError::Failed)?;
            if bytes.len() > STORED_PARTS_LIMIT / 2 {
                return Err(CmdError::Failed("this building block is too large to save in the document".into()));
            }
            let entry = doc4me_docx::glossary::GlossaryEntry { name: name.to_string(), autotext };
            doc4me_docx::glossary::put(&mut s.doc, &entry, &frag).map_err(|e| CmdError::Failed(e.to_string()))?;
            own_changed = own.remove(name).is_some();
        } else {
            frag.radio_source = Some(s.document_id());
            s.building_blocks.insert(name.to_string(), frag);
        }
    }
    if let Some(name) = p::str(v, "delete") {
        let session_deleted = !in_document && s.building_blocks.remove(name).is_some();
        if scope != Some("session") && !session_deleted {
            let mut drop = |autotext| {
                let entry = doc4me_docx::glossary::GlossaryEntry { name: name.to_string(), autotext };
                doc4me_docx::glossary::remove(&mut s.doc, &entry).map_err(|e| CmdError::Failed(e.to_string()))
            };
            own_changed = own.remove(name).is_some();
            if !drop(autotext)? && !own_changed {
                other_changed = other.remove(name).is_some();
                drop(!autotext)?;
            }
        }
    }
    if let Some(name) = p::str(v, "insert") {
        let frag = if let Some(fragment) = s.building_blocks.get(name).filter(|_| !in_document) {
            fragment.clone()
        } else if let Some(fragment) = glossary_fragment(s, name, autotext, scope)? {
            fragment
        } else {
            let entry = own.get(name).or_else(|| other.get(name)).filter(|_| scope != Some("session"));
            let entry = entry.ok_or_else(|| CmdError::Params(format!("no Quick Part `{name}`")))?;
            let docx = super::insert::base64_decode(&entry.docx).ok_or_else(|| CmdError::Failed("the stored building block is damaged".into()))?;
            crate::clip_transfer::fragment_from_payload(&crate::clip_transfer::Payload { token: String::new(), blocks: entry.blocks, docx })
                .map_err(CmdError::Failed)?
        };
        let mut frag = frag;
        let at = delete_selection(s)?;
        s.separate_radio_forms(&mut frag)?;
        s.doc.adopt_revisions(&mut frag);
        let end = s.doc.insert_fragment(&at, &frag)?;
        s.sel = Selection::caret(end);
    }
    if !["save", "delete", "insert"].iter().any(|k| p::str(v, k).is_some()) {
        s.only_read();
    }
    for (changed, key, entries) in [(own_changed, property, &own), (other_changed, alternate, &other)] {
        if changed {
            let value = serde_json::to_string(entries).map_err(|e| CmdError::Failed(e.to_string()))?;
            if value.len() > STORED_PARTS_LIMIT {
                return Err(CmdError::Failed("the document's building block storage is full".into()));
            }
            s.doc.set_custom_prop(key, &value);
        }
    }
    let mut parts: Vec<_> = s.building_blocks.keys().collect();
    let own = document_names(&s.doc, autotext);
    parts.extend(own.iter().filter(|name| !s.building_blocks.contains_key(*name)));
    Ok(json!({"parts": parts, "document": own}))
}

/// The document's glossary entry `name`, from this command's gallery first.
fn glossary_fragment(s: &Session, name: &str, autotext: bool, scope: Option<&str>) -> Result<Option<doc4me_doc::edit::Fragment>, CmdError> {
    if scope == Some("session") {
        return Ok(None);
    }
    for gallery in [autotext, !autotext] {
        if let Some(f) = doc4me_docx::glossary::fragment(&s.doc, name, gallery).map_err(|e| CmdError::Failed(e.to_string()))? {
            return Ok(Some(f));
        }
    }
    Ok(None)
}

/// Word's AutoComplete for AutoText: the entry whose name the word before the caret begins, once
/// four letters or more are typed (the first in name order when several do), and where that word
/// starts.
fn autotext_prefix(s: &Session) -> Option<(String, Pos)> {
    if !s.sel.is_collapsed() {
        return None;
    }
    let caret = &s.sel.focus;
    let before = s.doc.para_at(caret)?.text.get(..caret.off)?;
    let start = before.char_indices().rev().take_while(|(_, c)| c.is_alphanumeric()).last()?.0;
    let word = &before[start..];
    let typed = word.chars().count();
    if typed < 4 {
        return None;
    }
    let lower = word.to_lowercase();
    let entries = document_names(&s.doc, true);
    let name = s.building_blocks.keys().chain(entries.iter()).filter(|n| n.chars().count() > typed && n.to_lowercase().starts_with(&lower)).min()?;
    Some((name.clone(), Pos { off: start, ..caret.clone() }))
}

fn autotext_complete(s: &mut Session, v: &Value) -> CmdResult {
    let found = autotext_prefix(s);
    if p::bool(v, "apply") != Some(true) {
        s.only_read();
        return Ok(found.map_or(Value::Null, |(name, _)| json!({"name": name})));
    }
    let (name, start) = found.ok_or_else(|| CmdError::Disabled("no AutoText entry begins with the word before the caret".into()))?;
    s.sel = Selection { anchor: start, focus: s.sel.focus.clone() };
    quick_parts(s, &json!({"insert": name}), true)?;
    Ok(json!({"name": name}))
}

/// Most ranges `select.similar` lists.
const MAX_SIMILAR_RANGES: usize = 500;

fn select_similar(s: &mut Session, _: &Value) -> CmdResult {
    let f = s.sel.ordered().0;
    let target = s.doc.para_at(&f).map(|p| p.props_of_char(f.off).clone()).unwrap_or_default();
    let mut ranges = Vec::new();
    for path in s.doc.para_paths(f.story) {
        let Some(p) = s.doc.para(f.story, &path) else { continue };
        for (r, c) in p.run_ranges() {
            if *c == target {
                ranges.push(Selection {
                    anchor: Pos { story: f.story, path: path.clone(), off: r.start },
                    focus: Pos { story: f.story, path: path.clone(), off: r.end },
                });
            }
        }
    }
    let runs = ranges.len();
    if let Some(first) = ranges.first() {
        s.sel = first.clone();
        // The same corners can belong to an old column or table-cell selection.
        s.column = None;
        s.column_mode = false;
        s.pending = None;
    }
    if runs > 1 {
        s.status = format!("Selected the first of {runs} runs with similar formatting; the others are not selected.");
    }
    let truncated = runs > MAX_SIMILAR_RANGES;
    ranges.truncate(MAX_SIMILAR_RANGES);
    let ranges: Vec<Value> = ranges.iter().map(|r| json!({"anchor": super::pos_json(&r.anchor), "focus": super::pos_json(&r.focus)})).collect();
    Ok(json!({"runs": runs, "ranges": ranges, "truncated": truncated}))
}

/// Tools › Customize Keyboard: read and change the custom keyboard shortcuts ([`crate::KeyMap`]).
/// Without params it opens the dialog; with any, it only does what they ask (no dialog).
fn customize_keyboard(s: &mut Session, v: &Value) -> CmdResult {
    let reg = s.registry.clone();
    let pair = |x: &Value| -> Result<(String, String), CmdError> { Ok((p::req_str(x, "command")?.to_string(), p::req_str(x, "key")?.to_string())) };
    let mut out = serde_json::Map::new();
    let mut asked = false;
    if p::bool(v, "reset") == Some(true) {
        asked = true;
        s.keymap.reset();
    }
    if let Some(a) = v.get("assign") {
        asked = true;
        let (id, key) = pair(a)?;
        let previous = s.keymap.assign(&reg, &id, &key).map_err(CmdError::Params)?;
        out.insert("replaced".into(), json!(previous));
    }
    if let Some(r) = v.get("remove") {
        asked = true;
        let (id, key) = pair(r)?;
        out.insert("removed".into(), json!(s.keymap.remove(&reg, &id, &key).map_err(CmdError::Params)?));
    }
    if let Some(id) = p::str(v, "command") {
        asked = true;
        if reg.get(id).is_none() {
            return Err(CmdError::Params(format!("unknown command `{id}`")));
        }
        out.insert("keys".into(), json!(s.keymap.keys_for(&reg, id)));
    }
    if let Some(key) = p::str(v, "key") {
        asked = true;
        let key = crate::keymap::normalize(key).ok_or_else(|| CmdError::Params(format!("`{key}` isn't a key (e.g. Mod+Shift+K, Alt+F7, F2)")))?;
        out.insert("assignedTo".into(), json!(s.keymap.resolve(&reg, &key).map(|c| c.id)));
        out.insert("key".into(), json!(key));
    }
    out.insert("custom".into(), serde_json::to_value(&s.keymap).unwrap_or(Value::Null));
    if !asked {
        s.push_ui_request(json!({"open": "customizeKeyboard"}));
    }
    Ok(Value::Object(out))
}

/// Tools › Customize Ribbon: read and change the ribbon's tabs, custom groups and the Quick Access
/// Toolbar ([`crate::RibbonLayout`]). Without params it opens the dialog; with any, it only does
/// what they ask (no dialog).
fn customize_ribbon(s: &mut Session, v: &Value) -> CmdResult {
    let reg = s.registry.clone();
    let l = &mut s.ribbon;
    let e = CmdError::Params;
    let str_of = |x: &Value, k: &str| x.get(k).and_then(Value::as_str).map(str::to_string);
    let req = |x: &Value, k: &str| p::req_str(x, k).map(str::to_string);
    let by = |x: &Value| x.get("by").and_then(Value::as_i64).ok_or_else(|| e("`by` (integer, e.g. -1 or 1) is required".into()));
    let mut out = serde_json::Map::new();
    let mut asked = false;
    if let Some(x) = v.get("layout") {
        asked = true;
        *l = crate::RibbonLayout::from_value(x);
        l.retain_known(&reg);
    }
    if let Some(r) = v.get("reset") {
        asked = true;
        match (r.as_bool(), r.as_str()) {
            (Some(true), _) => *l = crate::RibbonLayout::default(),
            (_, Some("ribbon")) => l.reset_ribbon(),
            (_, Some("qat")) => l.reset_qat(),
            _ => return Err(e("`reset` is true, \"ribbon\" or \"qat\"".into())),
        }
    }
    for (key, hidden) in [("hide", true), ("show", false)] {
        if let Some(tab) = p::str(v, key) {
            asked = true;
            l.set_hidden(tab, hidden).map_err(e)?;
        }
    }
    if let Some(x) = v.get("newTab") {
        asked = true;
        let name = l.new_tab(str_of(x, "name").as_deref(), str_of(x, "after").as_deref()).map_err(e)?;
        out.insert("tab".into(), json!(name));
    }
    if let Some(x) = v.get("newGroup") {
        asked = true;
        let name = l.new_group(&req(x, "tab")?, str_of(x, "name").as_deref()).map_err(e)?;
        out.insert("group".into(), json!(name));
    }
    if let Some(x) = v.get("add") {
        asked = true;
        let added = l.add(&reg, &req(x, "tab")?, &req(x, "group")?, &req(x, "command")?, str_of(x, "after").as_deref()).map_err(e)?;
        out.insert("added".into(), json!(added));
    }
    if let Some(x) = v.get("remove") {
        asked = true;
        l.remove(&req(x, "tab")?, str_of(x, "group").as_deref(), str_of(x, "command").as_deref()).map_err(e)?;
    }
    if let Some(x) = v.get("rename") {
        asked = true;
        let name = l.rename(&req(x, "tab")?, str_of(x, "group").as_deref(), &req(x, "to")?).map_err(e)?;
        out.insert("name".into(), json!(name));
    }
    if let Some(x) = v.get("move") {
        asked = true;
        l.move_by(&req(x, "tab")?, str_of(x, "group").as_deref(), str_of(x, "command").as_deref(), by(x)?).map_err(e)?;
    }
    if let Some(id) = p::str(v, "qatAdd") {
        asked = true;
        out.insert("added".into(), json!(l.qat_add(&reg, id, None).map_err(e)?));
    }
    if let Some(id) = p::str(v, "qatRemove") {
        asked = true;
        out.insert("removed".into(), json!(l.qat_remove(id)));
    }
    if let Some(x) = v.get("qatMove") {
        asked = true;
        l.qat_move(&req(x, "command")?, by(x)?).map_err(e)?;
    }
    out.insert("tabs".into(), serde_json::to_value(l.tabs().as_ref()).unwrap_or(Value::Null));
    out.insert("qat".into(), json!(l.qat()));
    if !asked {
        s.push_ui_request(json!({"open": "customizeRibbon"}));
    }
    Ok(Value::Object(out))
}

/// Most rows `insert.spreadsheet` makes.
const MAX_SHEET_ROWS: usize = 1000;

/// `insert.spreadsheet`'s `values`: rows of equal length of text, numbers, booleans or null.
fn cell_values(v: &Value) -> Result<Vec<Vec<String>>, CmdError> {
    let bad = |m: String| CmdError::Params(m);
    let rows = v
        .as_array()
        .filter(|r| !r.is_empty() && r.len() <= MAX_SHEET_ROWS)
        .ok_or_else(|| bad(format!("`values` is 1–{MAX_SHEET_ROWS} rows of cells")))?;
    let mut out: Vec<Vec<String>> = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let n = i.saturating_add(1);
        let cells = row.as_array().filter(|c| !c.is_empty()).ok_or_else(|| bad(format!("`values` row {n} is not a list of cells")))?;
        if out.first().is_some_and(|first| first.len() != cells.len()) {
            return Err(bad(format!("`values` row {n} is not as long as the first")));
        }
        let mut texts = Vec::with_capacity(cells.len());
        for cell in cells {
            texts.push(match cell {
                Value::String(t) => t.clone(),
                Value::Number(x) => x.to_string(),
                Value::Bool(b) => b.to_string(),
                Value::Null => String::new(),
                _ => return Err(bad(format!("`values` row {n} holds a cell that is not text, a number, a boolean or null"))),
            });
        }
        out.push(texts);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compare_marks_changes() {
        let mut s = Session::new(Document::from_text("The cat sat.\nKeep this.\nOld line."));
        let r = s.run("review.compare", &json!({"text": "The dog sat.\nKeep this.\nNew line here."})).unwrap();
        assert!(r["changes"].as_u64().unwrap() >= 2);
        s.run("review.acceptAll", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "The dog sat.\nKeep this.\nNew line here.");
    }

    #[test]
    fn compare_options_ignore_case_and_white_space() {
        let original = "The Cat sat.\nTwo  spaces here.";
        let revised = "The cat sat.\nTwo spaces here.";
        // By default both differences are changes.
        let mut s = Session::new(Document::from_text(original));
        let r = s.run("review.compare", &json!({"text": revised, "author": "Reviewer"})).unwrap();
        assert_eq!(r["changes"], 2);
        assert!(s.doc.revisions.iter().any(|x| x.author == "Reviewer"));
        // Ignoring case and white space: no changes, and the result reads as the revised text.
        let mut s = Session::new(Document::from_text(original));
        let r = s.run("review.compare", &json!({"text": revised, "caseChanges": false, "whiteSpace": false})).unwrap();
        assert_eq!(r["changes"], 0);
        assert_eq!(s.doc.plain_text(StoryRef::Body), revised);
        // Character level marks only the changed letters.
        let mut s = Session::new(Document::from_text("colour"));
        s.run("review.compare", &json!({"text": "color", "level": "character"})).unwrap();
        let p = s.doc.body[0].as_para().unwrap();
        let deleted: String = p.run_ranges().filter(|(_, c)| c.del.is_some()).map(|(r, _)| p.text[r].to_string()).collect();
        assert_eq!(deleted, "u");
        // Two dates that happen to share digits in a different order ("01.09.2026" vs
        // "19.10.2026") must come out as one clean replacement, not a scrambled chain of
        // single-character deletions and insertions wherever a digit coincidentally recurs.
        let mut s = Session::new(Document::from_text("zawarta w dniu 01.09.2026 pomiędzy:"));
        s.run("review.compare", &json!({"text": "zawarta w dniu 19.10.2026 pomiędzy:", "level": "character"})).unwrap();
        let p = s.doc.body[0].as_para().unwrap();
        let deleted: String = p.run_ranges().filter(|(_, c)| c.del.is_some()).map(|(r, _)| p.text[r].to_string()).collect();
        let inserted: String = p.run_ranges().filter(|(_, c)| c.ins.is_some()).map(|(r, _)| p.text[r].to_string()).collect();
        assert_eq!(deleted, "01.09");
        assert_eq!(inserted, "19.10");
        assert_eq!(p.run_ranges().filter(|(_, c)| c.del.is_some()).count(), 1, "one clean deleted run, not several scattered ones");
        assert_eq!(p.run_ranges().filter(|(_, c)| c.ins.is_some()).count(), 1, "one clean inserted run, not several scattered ones");
        // Formatting differences become formatting changes.
        let mut s = Session::new(Document::from_text("Same words."));
        let mut rev = Document::from_text("Same words.");
        rev.format_range(&rev.start_of(StoryRef::Body), &rev.end_of(StoryRef::Body), &|c| c.bold = Some(true)).unwrap();
        let path = std::env::temp_dir().join(format!("wc-compare-{}.docx", std::process::id()));
        crate::io::save_path(&path, &rev).unwrap();
        let r = s.run("review.compare", &json!({"path": path.to_string_lossy()})).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(r["changes"], 1);
        assert!(s.doc.revisions.iter().any(|x| x.kind == RevisionKind::Format));
    }

    #[test]
    fn collapse_noise_matches_merges_short_interior_runs_but_keeps_prefix_suffix() {
        // "01.09" vs "19.10": a pure LCS finds a scrambled chain of single-character matches
        // ('1', '.', '0') threaded through what a reader expects to be one clean replacement.
        let ops = lcs_ops(&['0', '1', '.', '0', '9'], &['1', '9', '.', '1', '0'], &mut { u64::MAX });
        assert!(ops.contains(&Op::Same), "the raw LCS does find spurious matches here, or this test proves nothing");
        assert_eq!(collapse_noise_matches(&ops), vec![Op::Del, Op::Del, Op::Del, Op::Del, Op::Del, Op::Ins, Op::Ins, Op::Ins, Op::Ins, Op::Ins]);
        // A plain single-character replacement flanked by a real common prefix and suffix has no
        // interior match to begin with (the DP's middle is pure delete/insert), so it's untouched.
        let ops = lcs_ops(&['a', 'b', 'c', 'x', 'd', 'e', 'f'], &['a', 'b', 'c', 'y', 'd', 'e', 'f'], &mut { u64::MAX });
        assert_eq!(collapse_noise_matches(&ops), ops);
    }

    #[test]
    fn compare_at_word_level_still_matches_a_whole_unchanged_word() {
        // `collapse_noise_matches` only runs for character-level compares (wired up in
        // `word_diff`): a single matched *word* between two edits is a real, meaningful match
        // (unlike a single matched character), and must never be folded into a replacement.
        let mut s = Session::new(Document::from_text("the cat sat"));
        s.run("review.compare", &json!({"text": "a cat ran"})).unwrap();
        let p = s.doc.body[0].as_para().unwrap();
        assert!(
            p.run_ranges().any(|(r, c)| c.del.is_none() && c.ins.is_none() && p.text[r].trim() == "cat"),
            "the unchanged word must survive as plain text"
        );
    }

    #[test]
    fn compare_bounds_total_diff_work() {
        // Many long, slightly different paragraphs: each pair alone fits one comparison table,
        // but the work over all pairs must stay bounded. Pairs past the budget are compared
        // whole (deleted and inserted), and every pair still counts as a change.
        let words = 3000;
        let paras = 12;
        let doc = |rev: bool| -> String {
            (0..paras)
                .map(|p| (0..words).map(|w| if w % 10 == 0 && rev { format!("x{p}w{w}") } else { format!("p{p}w{w}") }).collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let (original, revised) = (doc(false), doc(true));
        let mut s = Session::new(Document::from_text(&original));
        let r = s.run("review.compare", &json!({"text": revised})).unwrap();
        assert_eq!(r["changes"], paras);
        // A pair diffed word by word keeps most of its text unmarked; one replaced whole keeps
        // only its common start and end.
        let word_diffed = |b: &Arc<Block>| {
            let p = b.as_para().unwrap();
            let same: usize = p.run_ranges().filter(|(_, c)| c.ins.is_none() && c.del.is_none()).map(|(r, _)| r.len()).sum();
            same * 2 > p.text.len()
        };
        assert!(word_diffed(&s.doc.body[0]));
        let diffed = s.doc.body.iter().filter(|b| word_diffed(b)).count() as u64;
        let cells = (words as u64) * (words as u64);
        assert!(diffed * cells <= 50_000_000 + cells, "{diffed} pairs diffed word by word");
        assert!(!word_diffed(s.doc.body.last().unwrap()));
        s.run("review.acceptAll", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), revised);
    }

    #[test]
    fn macros_record_and_run() {
        let mut s = Session::new(Document::new());
        s.run("tools.recordMacro", &json!({"name": "hi"})).unwrap();
        s.run("text.insert", &json!({"text": "Hi "})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        s.run("tools.recordMacro", &json!({})).unwrap();
        s.run("tools.macros", &json!({"run": "hi"})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Hi Hi ");
        s.run("edit.repeat", &json!({})).unwrap();
    }

    #[test]
    fn autocorrect_on_space() {
        let mut s = Session::new(Document::new());
        for t in ["teh", " ", "Teh", " ", "(c)", " "] {
            s.run("text.insert", &json!({"text": t})).unwrap();
        }
        // The first word of a sentence is capitalised too.
        assert_eq!(s.doc.plain_text(StoryRef::Body), "The The © ");
    }

    #[test]
    fn smart_tags_option_controls_typed_url_links() {
        let mut disabled = Session::new(Document::new());
        assert_eq!(disabled.run("tools.smartTags", &json!({"links": false})).unwrap()["links"], false);
        disabled.run("text.insert", &json!({"text": "https://example.org"})).unwrap();
        disabled.run("text.insert", &json!({"text": " "})).unwrap();
        assert!(disabled.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).link.is_none());

        let mut enabled = Session::new(Document::new());
        assert_eq!(enabled.run("tools.smartTags", &json!({"links": true})).unwrap()["links"], true);
        enabled.run("text.insert", &json!({"text": "https://example.org"})).unwrap();
        enabled.run("text.insert", &json!({"text": " "})).unwrap();
        assert_eq!(enabled.doc.para_at(&Pos::body(0, 0)).unwrap().props_of_char(0).link.as_deref(), Some("https://example.org"));
    }

    #[test]
    fn protection_blocks_edits() {
        let mut s = Session::new(Document::from_text("locked"));
        s.run("review.restrict", &json!({"mode": "readOnly"})).unwrap();
        assert!(s.run("text.insert", &json!({"text": "x"})).is_err());
        s.run("review.restrict", &json!({"mode": "none"})).unwrap();
        assert!(s.run("text.insert", &json!({"text": "x"})).is_ok());
    }

    #[test]
    fn accessibility_and_quick_parts() {
        let mut s = Session::new(crate::sample::sample_document());
        let r = s.run("file.accessibility", &json!({})).unwrap();
        assert!(r["issues"].is_array());
        s.run("select.text", &json!({"text": "Membership"})).unwrap();
        s.run("insert.quickParts", &json!({"save": "m"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.quickParts", &json!({"insert": "m"})).unwrap();
        assert!(s.doc.plain_text(StoryRef::Body).ends_with("Membership"));
    }

    /// #407 Language: the selection's language and "do not check", the default language and
    /// the detect preference; a bad tag is refused.
    #[test]
    fn proofing_language_options() {
        let mut s = Session::new(Document::from_text("Bonjour"));
        s.run("select.all", &json!({})).unwrap();
        s.run("review.language", &json!({"lang": "fr-FR", "noProof": true, "detect": false})).unwrap();
        let rc = s.doc.para_at(&Pos::body(0, 1)).map(|p| p.props_at(1).clone()).unwrap();
        assert_eq!((rc.lang.as_deref(), rc.no_proof), (Some("fr-FR"), Some(true)));
        assert!(!s.prefs.detect_language);
        s.run("review.language", &json!({"lang": "de-DE", "default": true})).unwrap();
        assert_eq!(s.doc.styles.default_chr.lang.as_deref(), Some("de-DE"));
        assert!(s.run("review.language", &json!({"lang": "<script>"})).is_err());
    }

    /// ks-109: the first letters of an AutoText entry's name, then Enter, insert the entry.
    #[test]
    fn document_quick_parts_reopen_and_keep_session_scope_distinct() {
        let mut s = Session::new(doc4me_doc::Document::from_text("First\tSecond"));
        s.run("select.all", &json!({})).unwrap();
        s.run("table.fromText", &json!({})).unwrap();
        s.run("select.all", &json!({})).unwrap();
        let result = s.run("insert.quickParts", &json!({"save": "Sample", "in": "document"})).unwrap();
        assert_eq!(result["document"], json!(["Sample"]));
        let bytes = doc4me_docx::write(&s.doc).unwrap();
        let mut reopened = Session::new(doc4me_docx::read(&bytes).unwrap());
        assert_eq!(quick_part_names(&reopened), vec!["Sample"]);
        reopened.building_blocks.insert("Sample".into(), doc4me_doc::edit::Fragment::from_text("Session scope"));
        reopened.run("caret.docEnd", &json!({})).unwrap();
        reopened.run("insert.quickParts", &json!({"insert": "Sample"})).unwrap();
        assert!(reopened.doc.plain_text(StoryRef::Body).ends_with("Session scope"));
        reopened.run("caret.docEnd", &json!({})).unwrap();
        reopened.run("insert.quickParts", &json!({"insert": "Sample", "in": "document"})).unwrap();
        assert_eq!(reopened.doc.body.iter().filter(|b| b.as_table().is_some()).count(), 2);
        reopened.run("insert.quickParts", &json!({"delete": "Sample", "in": "document"})).unwrap();
        assert_eq!(reopened.run("insert.quickParts", &json!({})).unwrap()["document"], json!([]));
        assert_eq!(quick_part_names(&reopened), vec!["Sample"]);
        assert!(quick_part_names(&Session::new_blank()).is_empty());
    }

    #[test]
    fn autotext_autocomplete_after_four_letters() {
        let mut s = Session::new(Document::from_text("Kind regards"));
        s.run("select.all", &json!({})).unwrap();
        s.run("insert.autoText", &json!({"save": "Closing"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("text.newParagraph", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "Clo"})).unwrap();
        assert_eq!(s.run("insert.autoTextComplete", &json!({})).unwrap(), Value::Null, "three letters: no tip yet");
        s.run("text.insert", &json!({"text": "s"})).unwrap();
        let undo_before = s.can_undo();
        assert_eq!(s.run("insert.autoTextComplete", &json!({})).unwrap(), json!({"name": "Closing"}));
        assert_eq!(s.can_undo(), undo_before);
        s.run("insert.autoTextComplete", &json!({"apply": true})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Kind regards\nKind regards");
        s.run("edit.undo", &json!({})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body), "Kind regards\nClos");
        // The whole name typed, or another word: nothing to complete.
        s.run("text.insert", &json!({"text": "ing"})).unwrap();
        assert_eq!(s.run("insert.autoTextComplete", &json!({})).unwrap(), Value::Null);
        assert!(s.run("insert.autoTextComplete", &json!({"apply": true})).is_err());
    }
}
