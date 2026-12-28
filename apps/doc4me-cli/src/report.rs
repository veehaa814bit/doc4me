//! What the command line shows of text that came from a document, a file name or another program,
//! and the `validate` report.
use std::io::Write;

/// Whether `c` must not reach a terminal as itself: a control character, a line or paragraph
/// separator, a bidi control, or one that shows nothing (soft hyphen, zero-width characters, word
/// joiners, the byte order mark, tag characters), which can hide or reorder what a line says.
pub fn is_unsafe_char(c: char) -> bool {
    c.is_control() || is_invisible_format(c) || matches!(c, '\u{e0000}'..='\u{e007f}')
}

/// Invisible Unicode formatting characters and line/paragraph separators: no glyph, but they can
/// alter how a terminal renders the rest of the line (`char::is_control` covers C0/C1 controls).
pub fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}' | '\u{061c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}'
    )
}

/// [`escape_peer`], with backslashes escaped only when `backslash` (error messages quote Windows
/// paths, and a backslash can't forge or hide anything).
pub fn escape_text(s: &str, backslash: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' if backslash => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if is_unsafe_char(c) => out.extend(c.escape_unicode()),
            c => out.push(c),
        }
    }
    out
}

/// A JSON line safe to print: serde escapes control characters below U+0020 but not the other
/// characters [`is_unsafe_char`] names, which a crafted file could put in a report. They become
/// `\uXXXX` escapes (a surrogate pair above U+FFFF), so the line parses to the same value and
/// can't drive or spoof a terminal.
pub fn json_line_safe(json: &str) -> String {
    let mut out = String::with_capacity(json.len());
    for c in json.chars() {
        if is_unsafe_char(c) {
            for unit in c.encode_utf16(&mut [0u16; 2]) {
                out.push_str(&format!("\\u{unit:04x}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Escape an output path for a `wrote <path>` confirmation line: backslashes are escaped on non-Windows
/// platforms (where `\` is a filename character and could otherwise collide with `\n`, `\r`, `\t`, or
/// `\u{...}`), while Windows keeps `\` as the path separator.
pub fn escape_output_path(path: &str) -> String {
    escape_text(path, !cfg!(windows))
}

/// Write a `validate` report for people: the verdict, then one line per finding
/// (`SEVERITY RULE [part] message`), then the coverage notes.
pub fn write_validate_report(o: &mut dyn Write, report: &doc4me_validate::Report) -> std::io::Result<()> {
    o.write_all(render_validate_report(report).as_bytes())
}

/// Render a `validate` report for people. Document-controlled text — a ZIP entry name flowing into
/// a finding part or coverage note — is escaped so a name cannot end its line or drive the
/// terminal; printable text, including Unicode, is left as written.
///
/// The `--json` form is not escaped by hand; it is the validator's own `serde_json` serialization.
/// `serde_json` escapes `U+0000`–`U+001F`, `"` and `\`; C1 controls such as `U+009B` and the bidi
/// embeddings/overrides (`U+202A`–`U+202E`, `U+2066`–`U+2069`) are emitted raw. So a control or bidi
/// run carried by a ZIP entry name survives into the JSON text; JSON is only safe because a
/// *parser* takes the string value as data. If that text is printed directly to a terminal, the raw
/// C1/bidi run reaches the terminal exactly as it would from any other text, so the JSON form is
/// not a terminal-safe rendering. Only the human report below escapes those characters, and it does
/// so to defend the terminal; keeping the JSON byte-for-byte the validator's own serialization is
/// why its escaping is left to `serde_json`.
pub fn render_validate_report(report: &doc4me_validate::Report) -> String {
    let mut out = format!("{}\n", verdict_label(report.verdict));
    for f in &report.findings {
        let severity = severity_label(f.severity);
        match &f.part {
            Some(part) => out.push_str(&format!("{severity} {} [{}] {}\n", f.rule, escape_report_text(part), escape_report_text(&f.message))),
            None => out.push_str(&format!("{severity} {} {}\n", f.rule, escape_report_text(&f.message))),
        }
    }
    for note in &report.coverage_notes {
        out.push_str(&format!("note: {}\n", escape_report_text(note)));
    }
    out
}

/// Escape the control and invisible-formatting characters that could spoof a report line, in the
/// same escape *form* `escape_debug` uses (`\u{1b}`, `\n`); printable characters (including Unicode)
/// are left untouched. The *selection* is a hand-picked set ([`is_invisible_format`] plus
/// `char::is_control`), not `escape_debug`'s full non-printable set: it omits, for example, the
/// U+E0000 tag block, U+FFF9–U+FFFB and the Hangul fillers. None of those can end a line or drive a
/// terminal, which is the threat this guards against. Backslash is not escaped, so a name that
/// literally contains the text `\u{1b}` prints exactly like an escaped ESC and the output is not
/// injective.
pub fn escape_report_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_control() || is_invisible_format(c) {
            out.extend(c.escape_debug());
        } else {
            out.push(c);
        }
    }
    out
}

/// Map a validation verdict enum to its human-readable uppercase display label.
pub fn verdict_label(v: doc4me_validate::Verdict) -> &'static str {
    match v {
        doc4me_validate::Verdict::Pass => "PASS",
        doc4me_validate::Verdict::Fail => "FAIL",
        doc4me_validate::Verdict::Incomplete => "INCOMPLETE",
    }
}

/// Map a validation severity enum to its human-readable uppercase display label.
pub fn severity_label(s: doc4me_validate::Severity) -> &'static str {
    match s {
        doc4me_validate::Severity::Corrupt => "CORRUPT",
        doc4me_validate::Severity::Error => "ERROR",
        doc4me_validate::Severity::Warning => "WARNING",
    }
}
