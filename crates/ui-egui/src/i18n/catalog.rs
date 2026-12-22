//! Parser and lookup table for translation catalogs (`*.tsv`, format documented in `zh-hans.tsv`).
//! The format is PdfCraft's. Most entries are plain (empty context); a few use one of
//! [`CONTEXTS`] where the same English needs different wording in one place.
//!
//! Validation is strict (unknown escapes, unknown `@` contexts, placeholder, ellipsis, file-filter
//! pattern mismatches, duplicates), but a bad line is only skipped and reported: the rest of the
//! catalog still loads and the skipped string shows in English. The tests insist the bundled
//! catalogs have no errors at all.

use std::collections::{HashMap, HashSet};

/// A catalog entry as read from the file.
#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub context: String,
    pub source: String,
    pub translation: String,
}

/// The contexts a catalog entry may name, and where each applies.
/// - `preview`: sample text inside a rendered preview (the Design tab's style-set tiles), which
///   has to fit a small tile; it falls back to the plain entry.
pub const CONTEXTS: &[&str] = &["preview", "bibliography", "equation", "numeral", "spacing", "titlebar"];

/// A parsed catalog. Values are owned for the life of the process (catalogs are built once).
#[derive(Debug, Default)]
pub struct Catalog {
    /// English source → translation (the hot path, looked up every frame).
    plain: HashMap<String, String>,
    /// (context, English source) → translation, for the few entries that need one.
    contextual: HashMap<(String, String), String>,
}

fn unescape(text: &str) -> Result<String, String> {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => return Err(format!("unknown escape \\{other}; use \\n, \\t or \\\\")),
            None => return Err("trailing backslash; use \\\\ for a literal backslash".into()),
        }
    }
    Ok(out)
}

/// `{name}` placeholders of a template, sorted (translators may reorder them).
pub fn placeholders(text: &str) -> Vec<&str> {
    let mut names = Vec::new();
    let mut rest = text;
    while let Some((_, after_open)) = rest.split_once('{') {
        let Some((name, after_close)) = after_open.split_once('}') else { break };
        names.push(name);
        rest = after_close;
    }
    names.sort_unstable();
    names
}

/// Check one entry against its English source.
fn validate(entry: &Entry) -> Result<(), String> {
    let Entry { context, source, translation } = entry;
    if !context.is_empty() && !CONTEXTS.contains(&context.as_str()) {
        return Err(format!("unknown context {context:?}; use one of {CONTEXTS:?} or leave the first column empty"));
    }
    if placeholders(source) != placeholders(translation) {
        return Err("placeholders differ from the English source".into());
    }
    if source.ends_with('…') != translation.ends_with('…') {
        return Err("trailing ellipsis differs from the English source".into());
    }
    if file_globs(source) != file_globs(translation) {
        return Err("file-filter patterns differ from the English source".into());
    }
    Ok(())
}

/// File extensions in filter labels are syntax, even when the surrounding description is translated.
/// Sorting permits a translator to reorder a filter's alternatives without changing its meaning.
fn file_globs(text: &str) -> Vec<&str> {
    let mut patterns: Vec<_> = text
        .match_indices("*.")
        .filter_map(|(start, _)| {
            let tail = text.get(start..)?;
            let extension = tail.strip_prefix("*.")?;
            let extension_bytes = extension
                .chars()
                .take_while(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '?' | '*'))
                .fold(0usize, |bytes, c| bytes.saturating_add(c.len_utf8()));
            let end = 2usize.saturating_add(extension_bytes);
            if end > 2 { tail.get(..end) } else { None }
        })
        .collect();
    patterns.sort_unstable();
    patterns
}

fn parse_line(line: &str) -> Result<Entry, String> {
    let mut columns = line.split('\t');
    let (Some(context), Some(source), Some(translation), None) = (columns.next(), columns.next(), columns.next(), columns.next()) else {
        return Err("expected `context<TAB>source<TAB>translation`".into());
    };
    let entry = Entry { context: unescape(context)?, source: unescape(source)?, translation: unescape(translation)? };
    if entry.source.is_empty() || entry.translation.is_empty() {
        return Err("source and translation must be nonempty".into());
    }
    validate(&entry)?;
    Ok(entry)
}

/// Read the entries of a catalog file. Malformed lines and duplicates (the first entry wins) are
/// returned as errors and skipped, so a bad translation never breaks the UI.
pub fn parse_entries(text: &str) -> (Vec<Entry>, Vec<String>) {
    let mut entries = Vec::new();
    let mut errors = Vec::new();
    let mut seen = HashSet::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let line_no = index.saturating_add(1);
        match parse_line(line) {
            Ok(entry) if !seen.insert((entry.context.clone(), entry.source.clone())) => {
                errors.push(format!("line {line_no}: duplicate key {:?} / {:?}", entry.context, entry.source));
            }
            Ok(entry) => entries.push(entry),
            Err(error) => errors.push(format!("line {line_no}: {error}")),
        }
    }
    (entries, errors)
}

impl Catalog {
    /// Build a catalog from its valid entries; the errors of the skipped lines come back too.
    pub fn parse(text: &str) -> (Catalog, Vec<String>) {
        let (entries, errors) = parse_entries(text);
        let mut catalog = Catalog::default();
        for e in entries {
            if e.context.is_empty() {
                catalog.plain.insert(e.source, e.translation);
            } else {
                catalog.contextual.insert((e.context, e.source), e.translation);
            }
        }
        (catalog, errors)
    }

    /// Use existing localized terms for a compact caption when the catalog has no dedicated
    /// translation. Each component must be available in this language.
    pub(super) fn add_compound_labels(&mut self, rows: &str) {
        for row in rows.lines().filter(|row| !row.starts_with('#')) {
            let Some((label, components)) = row.split_once('\t') else { continue };
            if self.plain.contains_key(label) {
                continue;
            }
            let parts: Option<Vec<_>> = components.split('\t').map(|part| self.plain(part)).collect();
            if let Some(parts) = parts {
                self.plain.insert(label.to_owned(), parts.join(" · "));
            }
        }
    }

    pub fn plain(&self, s: &str) -> Option<&str> {
        self.plain.get(s).map(String::as_str)
    }

    /// The entry for `s` in `context`, else the plain one.
    pub fn in_context(&self, context: &str, s: &str) -> Option<&str> {
        self.contextual.get(&(context.to_string(), s.to_string())).map(String::as_str).or_else(|| self.plain(s))
    }
}
