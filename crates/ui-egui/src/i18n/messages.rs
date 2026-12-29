//! What the engine's checkers report, in the interface language. The engine's own results stay in
//! English for scripts and MCP; only the panes that show them translate them here, and the numbers
//! and the document's words in a message are kept as they are.

use std::borrow::Cow;

use super::{current, fmt, has, t};

/// Why a command refused, or what it said, as the status bar and the dialogs show it. The engine's
/// words may begin with the kind of refusal and the command's id, which mean nothing to the person
/// reading: they go when the sentence itself has a translation. Anything else is shown as it is.
pub(crate) fn refusal(message: &str) -> Cow<'_, str> {
    let is_id = |s: &str| s.contains('.') && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '.');
    let bare = ["not available: ", "bad parameters: "].iter().find_map(|kind| message.strip_prefix(kind)).unwrap_or(message);
    let sentence = bare.split_once(": ").filter(|(id, _)| is_id(id)).map_or(bare, |(_, rest)| rest);
    for text in [message, bare, sentence] {
        // Not looked up when it has no translation: it may quote the system's own words.
        if has(current(), text) {
            return Cow::Borrowed(t(text));
        }
    }
    const NO_PAGE: &str = "There is no page {n}: the document has {count}";
    if has(current(), NO_PAGE) {
        for end in [" pages", " page"] {
            if let Some(shown) = two(sentence, ["page ", " doesn't exist; the document has ", end], NO_PAGE, ["n", "count"]) {
                return Cow::Owned(shown);
            }
        }
    }
    Cow::Borrowed(message)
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
    /// translation, and everything in English, is shown as the engine wrote it.
    #[test]
    fn refusals_are_translated_without_the_commands_id() {
        let mut s = doc4me_engine::Session::new(Document::from_text("Locked"));
        s.run("review.restrict", &serde_json::json!({"mode": "readOnly"})).unwrap();
        let refused = s.run("text.insert", &serde_json::json!({"text": "x"})).unwrap_err().to_string();
        assert!(refused.contains("text.insert: the document is protected (read only)"), "{refused}");
        assert_eq!(refusal(&refused), refused, "English");
        set_current(thai());
        assert_eq!(refusal(&refused), "เอกสารถูกป้องกันอยู่ (อ่านได้อย่างเดียว)");
        assert_eq!(refusal("no matches"), "ไม่พบข้อความที่ค้นหา");
        let pages = doc4me_engine::print::plan(&serde_json::json!({"range": "custom", "pages": "9"}), 3, (0, 0)).unwrap_err().to_string();
        assert_eq!(refusal(&pages), "ไม่มีหน้า 9 เอกสารมีทั้งหมด 3 หน้า", "{pages}");
        for other in ["not available: Notes.docx: a sentence nobody translated", "", "ข้อความไทย: อยู่แล้ว"] {
            assert_eq!(refusal(other), other);
        }
        set_current(Lang::from_code("en").expect("English is built in"));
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
