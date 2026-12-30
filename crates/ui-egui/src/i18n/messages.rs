//! What the engine's checkers report, in the interface language. The engine's own results stay in
//! English for scripts and MCP; only the panes that show them translate them here, and the numbers
//! and the document's words in a message are kept as they are.

use std::borrow::Cow;

use super::{current, fmt, has, t};

/// Refusals with a number, a name or the system's own words in them, as the catalogs have them.
/// Placeholders called after an amount (see [`AMOUNTS`]) stand for numbers only.
const TEMPLATES: &[&str] = &[
    r#"macro "{name}" uses "{command}", which this version of Doc4Me doesn't have"#,
    r#"macro "{name}" uses "{command}", which add-ins may not use"#,
    r#"macro "{name}" passes "{command}" a file, data or an address, which add-ins may not do"#,
    "the pen gallery holds at most {n} pens",
    "page {page} already has {n} ink strokes",
    "Replace All exceeded {n} replacements per story. No text was changed.",
    r#""{text}" isn't a destination (p3, s2, l10, s2p3, +2, -1, %50)"#,
    "a function name is 1–{n} letters A–Z",
    "at most {n} function names",
    "the Find what text is longer than {n} characters",
    "counts go up to {n}",
    "[{from}-{to}] is not in ascending order",
    "the font file is larger than {n} MB",
    "the default text is longer than the maximum length ({n})",
    r#"there's already a bookmark called "{name}""#,
    r#""{text}" isn't a valid number"#,
    r#""{text}" isn't a valid date"#,
    "this form field takes at most {n} characters",
    "select at most {n} syllables",
    "give one Hanja for each of the {n} selected characters",
    "not a readable picture: {e}",
    "couldn't convert the picture: {e}",
    "can't decode the picture: {e}",
    "a recipient list has at most {n} fields",
    r#"a field name has 1–{n} characters on one line: "{name}""#,
    r#"the field "{name}" is listed twice"#,
    "couldn't save the header source: {e}",
    "at most {n} filter rules",
    "at most {n} sort fields",
    "a table has at most {n} columns; choose fewer fields",
    "no records from {from} to {to} (the list has {n})",
    "too many objects to group (at most {n})",
    "no folder at {path}",
    r#"the text ({width} pt) is too narrow for these columns: each must be at least 0.25" wide"#,
    "the columns ({columns} pt) are wider than the text ({width} pt)",
    "at most {n} tab stops",
    "select at most {n} paragraphs to process them in one command",
    "convert at most {n} line breaks at once",
    "insert at most {n} blank paragraphs at once",
    "a phonetic guide covers at most {n} characters",
    r#"the style "{name}" is locked in this document"#,
    "a comment can have at most {n} paragraphs",
    "a SmartArt graphic holds at most {n} items",
    "a stamp can be at most {n} KB (pictures included)",
    "you can keep up to {n} stamps: delete some first",
    "the stamps file is larger than {n} MB",
    "The number must be between 1 and {n}.",
    "The number must be a divisor of {n}.",
    "a table can't have more than {n} columns",
    "syntax error: {e}",
    "{name} doesn't hold a number",
    "{name} takes one argument",
    "{name} takes no arguments",
    "{name} has no numbers to test",
    "a style name has 1 to {n} characters",
    r#""{code}" isn't a character code"#,
    "an entry replaces 1–{n} characters (one line) with at most {max}",
    r#"no AutoCorrect entry "{name}""#,
    "a table holds at most {rows} rows and {columns} columns",
    "{name}: can't open web pages",
    "{name}: can't open web archives",
    "{name}: not a document or text file Doc4Me can open",
    "{name}: file is larger than 2 GB",
    "{name}: not a file",
    "{name} is open: close that document first, or save under another name",
    "custom property names are 1–{n} characters",
    "the model has more than {n} triangles",
    "{n} documents are open: close one first",
    "couldn't start Read Aloud: {e}",
    "recovery copy is in use or cannot be locked: {e}",
    "{pages} pages × {copies} copies is more than the {n} pages one print job can hold",
    r#"no content control is called "{name}""#,
    r#"no form field is called "{name}""#,
    "not a valid zip package: {e}",
    "missing part: {name}",
    "malformed XML: {e}",
    "limit exceeded: {e}",
    "not a Word document: {e}",
    "encrypted document: {e}",
    "passwords are at most {n} characters",
    "page {n} does not exist",
    "PDF writing failed: {e}",
    "the web font couldn't be read: {e}",
    "the font couldn't be read: {e}",
    "the font file is too large ({n} MB; at most {max} MB)",
    "too many added fonts (at most {n}); remove some first",
    r#""{name}" isn't a font you added"#,
    "already available: {name}",
    "tables can't nest more than {n} deep",
    "Could not rename document: {e}",
    "no matching Hunspell pair for {name}",
    "Zotero isn't running (start Zotero and try again): {e}",
    "connection to Zotero failed: {e}",
    "unexpected data from Zotero: {e}",
    "{path} is read-only",
    "{path} is not a file",
    "{path} is a symbolic link: choose the file itself",
];

const AMOUNTS: [&str; 8] = ["n", "max", "page", "pages", "copies", "rows", "columns", "width"];

/// Why a command refused, or what it said, as the status bar and the dialogs show it. The engine's
/// words may begin with the kind of refusal and the command's id, which mean nothing to the person
/// reading: they go. What has no translation is shown in the engine's words, as a sentence.
pub(crate) fn refusal(message: &str) -> Cow<'_, str> {
    match reason(message) {
        Cow::Borrowed(said) => capitalized(said),
        Cow::Owned(said) => Cow::Owned(capitalized(&said).into_owned()),
    }
}

/// [`refusal`] as the end of a longer sentence: "Couldn't open x.docx: …".
pub(crate) fn reason(message: &str) -> Cow<'_, str> {
    let is_id = |s: &str| s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    let bare = ["not available: ", "bad parameters: "].iter().find_map(|kind| message.strip_prefix(kind)).unwrap_or(message);
    let after_id = bare.split_once(": ").filter(|(id, _)| is_id(id));
    let sentence = after_id.map_or(bare, |(_, rest)| rest);
    for text in [message, bare, sentence] {
        if let Some(shown) = known(text) {
            return shown;
        }
    }
    // A file's name, or what was tried, in front of what went wrong with it.
    for (at, mark) in sentence.match_indices(": ").take(4) {
        if let (Some(before), Some(shown)) = (sentence.get(..at), sentence.get(at + mark.len()..).and_then(known)) {
            return Cow::Owned(format!("{before}: {shown}"));
        }
    }
    if let Some((_, e)) = bare.split_once(" panicked: ").filter(|(id, _)| is_command(id)) {
        return Cow::Owned(fmt(tl!("The command stopped because of an error in Doc4Me: {e}"), &[("e", e)]));
    }
    for end in [" pages", " page"] {
        let from = ["page ", " doesn't exist; the document has ", end];
        if let Some(shown) = two(sentence, from, "There is no page {n}: the document has {count}", ["n", "count"]) {
            return Cow::Owned(shown);
        }
    }
    Cow::Borrowed(if after_id.is_some_and(|(id, _)| is_command(id)) { sentence } else { bare })
}

/// The translation of a refusal the catalogs have, as it is or with something filled in.
fn known(text: &str) -> Option<Cow<'_, str>> {
    // Not looked up when it has no translation: it may quote the system's own words.
    if has(current(), text) {
        return Some(Cow::Borrowed(t(text)));
    }
    TEMPLATES.iter().filter(|template| has(current(), template)).find_map(|template| filled(template, text)).map(Cow::Owned)
}

/// Whether `id` names a command of the engine or the interface; `notes.docx` doesn't.
fn is_command(id: &str) -> bool {
    static AREAS: std::sync::OnceLock<std::collections::HashSet<&'static str>> = std::sync::OnceLock::new();
    let areas = AREAS.get_or_init(|| doc4me_engine::cmd::registry().all().iter().filter_map(|c| c.id.split('.').next()).chain(["ui"]).collect());
    id.split_once('.').is_some_and(|(area, name)| areas.contains(area) && name.chars().all(|c| c.is_ascii_alphanumeric()))
}

/// The engine begins its sentences with a small letter; on the screen they are sentences of their
/// own. A name, a file or a code in front stays as it is.
fn capitalized(text: &str) -> Cow<'_, str> {
    let first = text.split(' ').next().unwrap_or_default();
    let word = first.trim_end_matches([',', ':']).chars().all(|c| c.is_ascii_lowercase() || c == '\'' || c == '-');
    match text.chars().next().filter(|c| word && c.is_ascii_lowercase()) {
        Some(c) => Cow::Owned(format!("{}{}", c.to_ascii_uppercase(), text.get(1..).unwrap_or_default())),
        None => Cow::Borrowed(text),
    }
}

/// `template` in the interface language with what stands in `message` for its placeholders, when
/// the message was made from it.
fn filled(template: &str, message: &str) -> Option<String> {
    let (head, mut rest) = template.split_once('{')?;
    let mut left = message.strip_prefix(head)?;
    let mut values: Vec<(&str, &str)> = Vec::new();
    loop {
        let (name, after) = rest.split_once('}')?;
        let (value, next) = match after.split_once('{') {
            Some((between, more)) => {
                let (value, l) = left.split_once(between)?;
                left = l;
                (value, Some(more))
            }
            None => (left.strip_suffix(after)?, None),
        };
        if value.is_empty() || AMOUNTS.contains(&name) && !is_number(value) {
            return None;
        }
        values.push((name, value));
        match next {
            Some(more) => rest = more,
            None => return Some(fmt(t(template), &values)),
        }
    }
}

/// A proofing message; the repeated word quoted in one is the document's own.
pub(crate) fn proof_message(message: &str) -> String {
    match message.strip_prefix("Repeated word: \"").and_then(|s| s.strip_suffix('"')) {
        Some(word) => fmt(t("Repeated word: \"{word}\""), &[("word", word)]),
        None => t(message).to_string(),
    }
}

/// A finding of the accessibility checker. Only the forms it writes today are recognised: any other
/// message is shown as it is.
pub(crate) fn accessibility_issue(rule: &str, message: &str) -> String {
    let shown = match rule {
        "headingOrder" => two(
            message,
            ["Heading level skipped (Heading ", " after Heading ", ")"],
            "Heading level skipped (Heading {level} after Heading {previous})",
            ["level", "previous"],
        ),
        "contrast" => two(
            message,
            ["Text is hard to read: contrast ", ":1, ", ":1 needed"],
            "Text is hard to read: contrast {ratio}:1, {needed}:1 needed",
            ["ratio", "needed"],
        ),
        "blankParagraphs" => one(message, "", " empty paragraphs in a row", "{n} empty paragraphs in a row", "n"),
        "blankRow" => {
            one(message, "Row ", " of a table is empty: it looks like spacing", "Row {row} of a table is empty: it looks like spacing", "row")
        }
        "blankColumn" => one(
            message,
            "Column ",
            " of a table is empty: it looks like spacing",
            "Column {column} of a table is empty: it looks like spacing",
            "column",
        ),
        _ => None,
    };
    shown.unwrap_or_else(|| t(message).to_string())
}

fn is_number(s: &str) -> bool {
    s.parse::<f64>().is_ok_and(|n| n.is_finite() && n >= 0.0)
}

fn one(message: &str, before: &str, after: &str, template: &str, name: &str) -> Option<String> {
    let n = message.strip_prefix(before)?.strip_suffix(after)?;
    is_number(n).then(|| fmt(t(template), &[(name, n)]))
}

fn two(message: &str, [before, between, after]: [&str; 3], template: &str, names: [&str; 2]) -> Option<String> {
    let (a, b) = message.strip_prefix(before)?.strip_suffix(after)?.split_once(between)?;
    (is_number(a) && is_number(b)).then(|| fmt(t(template), &[(names[0], a), (names[1], b)]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Lang, set_current};
    use doc4me_doc::props::{CharProps, Rgb, TextColor};
    use doc4me_doc::{Block, Document, Paragraph, para_block};

    fn thai() -> Lang {
        Lang::from_code("th").expect("Thai is built in")
    }

    /// A refusal is shown in the interface language without the command's id; one with no
    /// translation, and everything in English, is a sentence in the engine's words.
    #[test]
    fn refusals_are_translated_without_the_commands_id() {
        let mut s = doc4me_engine::Session::new(Document::from_text("Locked"));
        s.run("review.restrict", &serde_json::json!({"mode": "readOnly"})).unwrap();
        let refused = s.run("text.insert", &serde_json::json!({"text": "x"})).unwrap_err().to_string();
        assert!(refused.contains("text.insert: the document is protected (read only)"), "{refused}");
        assert_eq!(refusal(&refused), "The document is protected (read only)", "English");
        set_current(thai());
        assert_eq!(refusal(&refused), "เอกสารถูกป้องกันอยู่ (อ่านได้อย่างเดียว)");
        assert_eq!(refusal("no matches"), "ไม่พบข้อความที่ค้นหา");
        let pages = doc4me_engine::print::plan(&serde_json::json!({"range": "custom", "pages": "9"}), 3, (0, 0)).unwrap_err().to_string();
        assert_eq!(refusal(&pages), "ไม่มีหน้า 9 เอกสารมีทั้งหมด 3 หน้า", "{pages}");
        for (said, shown) in [
            ("not available: Notes.docx: a sentence nobody translated", "Notes.docx: a sentence nobody translated"),
            ("notes.docx: a sentence nobody translated", "notes.docx: a sentence nobody translated"),
            ("bad parameters: table.insert: a sentence nobody translated", "A sentence nobody translated"),
            ("bad parameters: `rows` is a number nobody translated", "`rows` is a number nobody translated"),
            ("", ""),
            ("ข้อความไทย: อยู่แล้ว", "ข้อความไทย: อยู่แล้ว"),
        ] {
            assert_eq!(refusal(said), shown);
        }
        set_current(Lang::from_code("en").expect("English is built in"));
    }

    /// A refusal with a name or a number in it keeps them, and a Thai name is shown as it is written,
    /// not as codes.
    #[test]
    fn refusals_keep_their_names_and_numbers() {
        let mut s = doc4me_engine::Session::new(Document::from_text("Text"));
        let mut refused = |id: &str, params: serde_json::Value| s.run(id, &params).unwrap_err().to_string();
        let entry = refused("tools.autocorrect", serde_json::json!({"delete": "ที่นี่"}));
        let place = refused("edit.goto", serde_json::json!({"to": "หน้าที่ 3"}));
        let long = refused("tools.autocorrect", serde_json::json!({"add": {"from": "", "to": "x"}}));
        assert_eq!(refusal(&entry), "No AutoCorrect entry \"ที่นี่\"");
        set_current(thai());
        assert_eq!(refusal(&entry), "ไม่มีรายการแก้ไขอัตโนมัติ \"ที่นี่\"");
        assert!(refusal(&place).starts_with("\"หน้าที่ 3\" ไม่ใช่ปลายทาง"), "{place}");
        assert!(refusal(&long).starts_with("รายการหนึ่งแทนที่ 1–"), "{long}");
        // A name that looks like a placeholder, or a word where a number goes.
        assert_eq!(refusal("no AutoCorrect entry \"{n}\""), "ไม่มีรายการแก้ไขอัตโนมัติ \"{n}\"");
        assert_eq!(refusal("at most many tab stops"), "At most many tab stops");
        assert_eq!(refusal("format.bold panicked: index 3"), "คำสั่งหยุดเพราะเกิดข้อผิดพลาดใน Doc4Me: index 3");
        assert_eq!(refusal("the page panicked: index 3"), "The page panicked: index 3");
        set_current(Lang::EN);
        assert_eq!(refusal("format.bold panicked: index 3"), "The command stopped because of an error in Doc4Me: index 3");
    }

    /// A file that doesn't open says why in the interface language, after its name if that is there.
    #[test]
    fn a_failure_with_a_file_is_translated_after_its_name() {
        let dir = std::env::temp_dir().join(format!("doc4me-refusals-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let damaged = dir.join("รายงาน.docx").display().to_string();
        std::fs::write(&damaged, "not a zip").unwrap();
        let missing = dir.join("ไม่มี.docx").display().to_string();
        let mut s = doc4me_engine::Session::new(Document::new());
        let mut open = |path: &str| s.run("file.open", &serde_json::json!({"path": path})).unwrap_err().to_string();
        let (bad, none) = (open(&damaged), open(&missing));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(refusal(&bad).starts_with("Not a valid zip package: ") && reason(&bad).starts_with("not a valid zip package: "), "{bad}");
        set_current(thai());
        assert!(refusal(&bad).starts_with("ไฟล์เสียหายหรือไม่ใช่ไฟล์ Word: "), "{bad}");
        if cfg!(target_os = "linux") {
            assert_eq!(refusal(&none), format!("{missing}: ไม่พบไฟล์หรือโฟลเดอร์นี้"), "{none}");
        }
        set_current(Lang::EN);
    }

    /// Each template is still a message of the engine, has a translation, and finds the names and
    /// numbers of its own messages only.
    #[test]
    fn refusal_templates_are_the_engines_messages() {
        fn sources(dir: &std::path::Path, out: &mut String) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push_str(&std::fs::read_to_string(&path).unwrap());
                }
            }
        }
        let mut engine = String::new();
        for of in ["engine", "docx", "doc", "fonts", "pdf", "zotero"] {
            sources(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(of).join("src"), &mut engine);
        }
        let engine = engine.replace("\\\"", "\"");
        for template in TEMPLATES {
            let names = crate::i18n::catalog::placeholders(template);
            assert!(!names.is_empty(), "{template}");
            let values: Vec<(&str, &str)> = names.iter().map(|n| (*n, if AMOUNTS.contains(n) { "7" } else { "ชื่อ{n}" })).collect();
            let message = fmt(template, &values);
            for part in message.split(['7']).flat_map(|p| p.split("ชื่อ{n}")).map(str::trim).filter(|p| p.len() > 3) {
                assert!(engine.contains(part), "the engine no longer says {part:?} ({template})");
            }
            set_current(thai());
            assert_ne!(t(template), *template, "translated");
            assert_eq!(TEMPLATES.iter().find(|other| filled(other, &message).is_some()), Some(template), "{message}");
            assert_eq!(refusal(&message), fmt(t(template), &values));
            set_current(Lang::EN);
            assert_eq!(refusal(&message), capitalized(&message));
        }
    }

    /// Every finding with numbers in it is shown in the interface language with its own numbers, and
    /// English shows the checker's words.
    #[test]
    fn checker_findings_are_translated_with_their_numbers() {
        let mut doc = Document::new();
        let mut table = doc4me_doc::table::Table::new(2, 2, 240.0);
        table.rows[0].cells[0].blocks = vec![para_block(Paragraph::with_text("Data", CharProps::default()))];
        doc.body = vec![
            para_block(Paragraph::with_text("First", CharProps::default()).styled("Heading1")),
            para_block(Paragraph::with_text("Third", CharProps::default()).styled("Heading3")),
            para_block(Paragraph::new()),
            para_block(Paragraph::new()),
            para_block(Paragraph::new()),
            para_block(Paragraph::with_text("Light text", CharProps { color: Some(TextColor::Rgb(Rgb(230, 230, 230))), ..Default::default() })),
            std::sync::Arc::new(Block::Table(table)),
        ];
        let report = doc4me_engine::cmd::accessibility::check(&doc);
        let before = crate::i18n::current();
        for (rule, numbers) in [
            ("headingOrder", vec!["1", "3"]),
            ("contrast", vec!["4.5:1"]),
            ("blankParagraphs", vec!["3"]),
            ("blankRow", vec!["2"]),
            ("blankColumn", vec!["2"]),
        ] {
            let issue = report.iter().find(|i| i["rule"] == rule).unwrap_or_else(|| panic!("{rule} found"));
            let message = issue["issue"].as_str().unwrap();
            set_current(Lang::EN);
            assert_eq!(accessibility_issue(rule, message), message);
            set_current(thai());
            let shown = accessibility_issue(rule, message);
            assert_ne!(shown, message, "{rule}");
            assert!(numbers.iter().all(|n| shown.contains(n)), "{shown}");
        }
        set_current(before);
    }

    #[test]
    fn unknown_messages_and_the_documents_words_stay_as_they_are() {
        let before = crate::i18n::current();
        set_current(thai());
        for (rule, message) in [
            ("headingOrder", "Heading level skipped (Heading {level} after Heading 1)"),
            ("blankRow", "Row x of a table is empty: it looks like spacing"),
            ("contrast", "Text is hard to read: contrast NaN:1, 4.5:1 needed"),
            ("futureRule", "Something {n}"),
        ] {
            assert_eq!(accessibility_issue(rule, message), message);
        }
        let shown = proof_message("Repeated word: \"a {word} b\"");
        assert!(shown.contains("\"a {word} b\"") && !shown.starts_with("Repeated"), "{shown}");
        assert_eq!(proof_message("Repeated word: \"unfinished"), "Repeated word: \"unfinished");
        set_current(before);
    }
}
