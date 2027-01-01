//! The caption over a table, said again where the table goes on to another page or column:
//! "Table 1 (continued)", "ตารางที่ 1 (ต่อ)" ([`doc4me_doc::props::TableProps::continued_caption`]).

use std::sync::Arc;

use doc4me_doc::para::OBJ;
use doc4me_doc::{Block, InlineObject, Paragraph};

use crate::{Ctx, ParaLayout};

/// Words for the table at body block `block`, laid out in the caption's own look, and the height
/// they take. `None` when no caption with a number stands above the table (one empty paragraph
/// may be between them).
pub(crate) fn caption(ctx: &mut Ctx, block: usize, words: &str, width: f32) -> Option<(Arc<ParaLayout>, f32)> {
    let para_at = |i: usize| match ctx.doc.body.get(i).map(|b| &**b) {
        Some(Block::Para(p)) => Some(p),
        _ => None,
    };
    let above = block.checked_sub(1)?;
    let cap = match para_at(above)? {
        p if p.text.trim().is_empty() => para_at(above.checked_sub(1)?)?,
        p => p,
    };
    let label = label_and_number(cap)?;
    let words = match words.trim() {
        "" if label.chars().any(|c| ('\u{0E01}'..='\u{0E5B}').contains(&c)) => "(ต่อ)",
        "" => "(continued)",
        w => w,
    };
    let mut again = Paragraph::with_text(&format!("{label} {words}"), cap.runs.first().map(|r| r.props.clone()).unwrap_or_default());
    again.props = cap.props.clone();
    again.props.space_before = Some(0.0);
    // No list number of its own, its style's either.
    again.props.numbering = Some(doc4me_doc::props::NumRef { num: 0, level: 0 });
    let laid = Arc::new(crate::lookahead_para(ctx, &again, width));
    let height = laid.height + laid.rp.space_after.max(0.0);
    (height.is_finite() && !laid.lines.is_empty()).then_some((laid, height))
}

/// "Table 3.1" of "Table 3.1: Results": everything up to the number field, or for a caption typed
/// by hand a known label and the number after it.
pub(crate) fn label_and_number(cap: &Paragraph) -> Option<String> {
    let mut text = String::new();
    let mut objects = cap.objects.iter();
    for c in cap.text.chars() {
        if c != OBJ {
            text.push(c);
            continue;
        }
        if let Some(InlineObject::Field { instr, result, .. }) = objects.next() {
            text.push_str(result);
            if instr.split_whitespace().next().is_some_and(|w| w.eq_ignore_ascii_case("SEQ")) {
                let label = text.trim();
                return (!label.is_empty()).then(|| label.to_string());
            }
        }
    }
    let text = text.trim();
    for label in ["ตารางที่", "ตาราง", "Table", "table", "TABLE"] {
        let Some(rest) = text.strip_prefix(label) else { continue };
        let digit = |c: char| c.is_ascii_digit() || ('\u{0E50}'..='\u{0E59}').contains(&c);
        let rest = rest.trim_start();
        let end = rest.find(|c: char| !digit(c) && !matches!(c, '.' | '-' | '–')).unwrap_or(rest.len());
        let number = rest.get(..end)?.trim_end_matches(['.', '-', '–']);
        return number.starts_with(digit).then(|| format!("{label} {number}"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::props::CharProps;

    #[test]
    fn labels_come_from_the_number_field_or_the_typed_words() {
        let typed = |text: &str| label_and_number(&Paragraph::with_text(text, CharProps::default()));
        assert_eq!(typed("ตารางที่ ๑.๒ ผล").as_deref(), Some("ตารางที่ ๑.๒"));
        assert_eq!(typed("Table 3-1. Results").as_deref(), Some("Table 3-1"));
        assert_eq!(typed("Table of things"), None);
        assert_eq!(typed("Tables 3"), None);
        assert_eq!(typed(""), None);
        let mut p = Paragraph::with_text("รายการ ", CharProps::default());
        let field =
            InlineObject::Field { instr: "SEQ รายการ".into(), result: "4".into(), locked: false, dirty: false, code: false, form: None };
        p.insert_object(p.len(), field, &CharProps::default()).unwrap();
        p.insert_text(p.len(), ": ของ", &CharProps::default()).unwrap();
        assert_eq!(label_and_number(&p).as_deref(), Some("รายการ 4"));
    }
}
