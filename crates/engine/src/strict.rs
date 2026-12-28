//! The words for a strict export's report: what a PDF or page image would leave out silently
//! (characters no font draws, pictures that are missing or can't be decoded).

use serde_json::Value;

/// The words for a JSON reason code; a code this version does not know is shown as it is.
fn reason_label(code: &str) -> String {
    match code {
        "missing" | "missing_part" => "missing from the file",
        "external_target" | "link_only" => "external target, not stored in the file",
        "undecodable" => "can't be decoded",
        "unsupported_format" => "in a format that can't be drawn",
        other => other,
    }
    .to_string()
}

/// The human text of a report: (code point text, count) and (part, story label, reason words).
fn human_parts(glyphs: &[(String, u64)], pictures: &[(String, String, String)], cut: (bool, bool), totals: (u64, u64)) -> Vec<String> {
    let (glyphs_cut, pictures_cut) = cut;
    let mut out = Vec::new();
    if !glyphs.is_empty() {
        let list: Vec<String> = glyphs.iter().map(|(cp, n)| format!("{cp} (×{n})")).collect();
        let more = if glyphs_cut { ", …" } else { "" };
        let listed = glyphs.len() as u64;
        let n = if glyphs_cut { totals.0.max(listed) } else { listed };
        let first = if n > listed { format!(" (first {listed} listed)") } else { String::new() };
        out.push(format!("{n} character{} cannot be drawn{first}: {}{more}", if n == 1 { "" } else { "s" }, list.join(", ")));
    }
    if !pictures.is_empty() {
        let list: Vec<String> = pictures
            .iter()
            .map(|(part, at, reason)| if at.is_empty() { format!("{part}: {reason}") } else { format!("{part} ({at}): {reason}") })
            .collect();
        let more = if pictures_cut { "; …" } else { "" };
        let listed = pictures.len() as u64;
        let n = if pictures_cut { totals.1.max(listed) } else { listed };
        let first = if n > listed { format!(" (first {listed} listed)") } else { String::new() };
        out.push(format!("{n} picture(s) left out{first}: {}{more}", list.join("; ")));
    }
    out
}

/// A report in its JSON form (what `file.strictReport` returns) in words: one line for the
/// characters, one for the pictures.
/// Anything the JSON lacks is left out.
pub fn lines_from_json(report: &Value) -> Vec<String> {
    let text = |v: &Value, k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
    let glyphs: Vec<(String, u64)> = report
        .get("missing_glyphs")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|g| (text(g, "cp"), g.get("count").and_then(Value::as_u64).unwrap_or(0))).collect())
        .unwrap_or_default();
    let pictures: Vec<(String, String, String)> = report
        .get("missing_pictures")
        .and_then(Value::as_array)
        .map(|a| a.iter().map(|p| (text(p, "part"), story_label(&text(p, "source_part")).to_string(), reason_label(&text(p, "reason")))).collect())
        .unwrap_or_default();
    let flag = |k: &str| report.get(k).and_then(Value::as_bool).unwrap_or(false);
    // A report without the per-list flags (the top-level one alone) marks both lists.
    let (glyphs_cut, pictures_cut) = match (report.get("glyphs_truncated"), report.get("pictures_truncated")) {
        (None, None) => (flag("truncated"), flag("truncated")),
        _ => (flag("glyphs_truncated"), flag("pictures_truncated")),
    };
    let total = |k: &str, listed: usize| report.get(k).and_then(Value::as_u64).unwrap_or(listed as u64);
    let totals = (total("total_missing_glyphs", glyphs.len()), total("total_missing_pictures", pictures.len()));
    let mut out = human_parts(&glyphs, &pictures, (glyphs_cut, pictures_cut), totals);
    if let Some(n) = report.get("unidentified_glyphs").and_then(Value::as_u64).filter(|n| *n > 0) {
        out.push(format!("{n} glyph(s) of unknown characters cannot be drawn"));
    }
    out
}

/// The part a picture is in, as the report names it: `header2.xml` for `word/header2.xml`.
fn story_label(story: &str) -> &str {
    story.strip_prefix("word/").unwrap_or(story)
}
