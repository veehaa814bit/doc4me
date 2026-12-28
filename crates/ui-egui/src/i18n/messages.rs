//! What the engine's checkers report, in the interface language. The engine's own results stay in
//! English for scripts and MCP; only the panes that show them translate them here, and the numbers
//! and the document's words in a message are kept as they are.

use super::{fmt, t};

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
