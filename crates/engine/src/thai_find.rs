//! Finding Thai words: exception words (a match inside one is skipped, so replacing ข้า leaves
//! ข้าพเจ้า and ข้าว whole) and whole words by the dictionary word breaker, since Thai has no
//! spaces between words. Both are off until asked for. Ported from KhianKrub's `krub-thai-find`
//! (Chanon Sarasuk, MIT OR Apache-2.0).

use std::ops::Range;
use std::sync::OnceLock;

use icu_segmenter::WordSegmenter;
use icu_segmenter::options::WordBreakInvariantOptions;

/// At most this many exception words are used (input is hostile; each one is a scan of the text).
pub const MAX_EXCEPT: usize = 200;
/// Exception words longer than this many characters are ignored.
pub const MAX_EXCEPT_CHARS: usize = 200;

/// A Thai letter, vowel, tone mark or digit (U+0E01–U+0E5B).
pub fn is_thai(c: char) -> bool {
    matches!(u32::from(c), 0x0E01..=0x0E5B)
}

/// Whether `text` has any Thai in it.
pub fn has_thai(text: &str) -> bool {
    text.chars().any(is_thai)
}

/// What decides whether a match is kept.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rules {
    /// Words whose matches inside them are skipped.
    pub except: Vec<String>,
    /// Exception words match case as the search does.
    pub match_case: bool,
    /// Keep only matches that start and end on a dictionary word boundary.
    pub thai_whole_word: bool,
}

impl Rules {
    /// Whether these rules can skip anything (a [`Checker`] is not needed otherwise).
    pub fn active(&self) -> bool {
        self.thai_whole_word || self.except.iter().any(|e| !e.trim().is_empty())
    }
}

/// The exception words of a typed list: split at commas, semicolons, new lines and white space,
/// trimmed, empty ones and repeats dropped, capped at [`MAX_EXCEPT`].
pub fn parse_list(text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in text.split(|c: char| c == ',' || c == ';' || c == '\n' || c == '\r' || c.is_whitespace()) {
        let w = w.trim();
        if w.is_empty() || w.chars().count() > MAX_EXCEPT_CHARS || out.iter().any(|x| x == w) {
            continue;
        }
        out.push(w.to_string());
        if out.len() >= MAX_EXCEPT {
            break;
        }
    }
    out
}

/// Why a match is kept or skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Keep,
    /// Inside an exception word.
    Except,
    /// Not a whole word for the Thai word breaker.
    NotWord,
}

/// The facts about one searched text that the rules need: where the exception words are and
/// where its word boundaries are.
#[derive(Clone, Debug, Default)]
pub struct Checker {
    protected: Vec<Range<usize>>,
    bounds: Option<Vec<usize>>,
}

impl Checker {
    /// Reads `hay` for `rules`.
    pub fn new(hay: &str, rules: &Rules) -> Self {
        let mut protected = Vec::new();
        for e in rules.except.iter().take(MAX_EXCEPT) {
            let e = e.trim();
            if e.is_empty() || e.chars().count() > MAX_EXCEPT_CHARS {
                continue;
            }
            occurrences(hay, e, rules.match_case, &mut protected);
        }
        protected.sort_by_key(|r| (r.start, r.end));
        let bounds = rules.thai_whole_word.then(|| word_bounds(hay));
        Checker { protected, bounds }
    }

    /// Whether the match at bytes `range` of the text is kept.
    pub fn verdict(&self, range: Range<usize>) -> Verdict {
        // Exceptions first, so the skipped count says how many the exception words saved.
        let inside = self.protected.iter().take_while(|p| p.start <= range.start).any(|p| range.end <= p.end && range.start < p.end);
        if inside {
            return Verdict::Except;
        }
        if let Some(b) = &self.bounds
            && !(b.binary_search(&range.start).is_ok() && b.binary_search(&range.end).is_ok())
        {
            return Verdict::NotWord;
        }
        Verdict::Keep
    }
}

/// Every occurrence of `word` in `hay` (overlapping ones too), as byte ranges.
fn occurrences(hay: &str, word: &str, match_case: bool, out: &mut Vec<Range<usize>>) {
    let cased = word.chars().any(|c| c.is_lowercase() || c.is_uppercase());
    if match_case || !cased {
        let mut from = 0;
        while let Some(at) = hay.get(from..).and_then(|t| t.find(word)) {
            let start = from + at;
            out.push(start..start + word.len());
            // Step one character on, so overlapping occurrences are found too.
            from = start + hay.get(start..).and_then(|t| t.chars().next()).map_or(1, char::len_utf8);
            if out.len() > 1_000_000 {
                return;
            }
        }
        return;
    }
    // Case-insensitive: compare character by character from each character start.
    let want: Vec<char> = word.chars().flat_map(char::to_lowercase).collect();
    for (start, _) in hay.char_indices() {
        let mut it = hay.get(start..).unwrap_or("").char_indices();
        let mut k = 0usize;
        let mut end = None;
        'outer: for (off, c) in it.by_ref() {
            for lc in c.to_lowercase() {
                if want.get(k) != Some(&lc) {
                    break 'outer;
                }
                k += 1;
            }
            if k == want.len() {
                end = Some(start + off + c.len_utf8());
                break;
            }
        }
        if let Some(end) = end {
            out.push(start..end);
            if out.len() > 1_000_000 {
                return;
            }
        }
    }
}

fn segmenter() -> &'static icu_segmenter::WordSegmenterBorrowed<'static> {
    static SEGMENTER: OnceLock<icu_segmenter::WordSegmenterBorrowed<'static>> = OnceLock::new();
    SEGMENTER.get_or_init(|| WordSegmenter::new_dictionary(WordBreakInvariantOptions::default()))
}

/// The word boundaries of `text` (byte offsets, ascending, 0 and `text.len()` included), from
/// the dictionary word breaker, so Thai words inside a run without spaces have them too.
pub fn word_bounds(text: &str) -> Vec<usize> {
    let mut out: Vec<usize> = segmenter().segment_str(text).collect();
    if out.first() != Some(&0) {
        out.insert(0, 0);
    }
    if out.last() != Some(&text.len()) {
        out.push(text.len());
    }
    out
}

/// The words of `text` (word-like segments with a letter or digit) as byte ranges.
pub fn words(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0usize;
    for (end, kind) in segmenter().segment_str(text).iter_with_word_type() {
        let piece = text.get(start..end).unwrap_or("");
        if kind.is_word_like() && piece.chars().any(char::is_alphanumeric) {
            out.push(start..end);
        }
        start = end;
    }
    out
}

/// One word of the document that contains the Find what text, and how often it appears.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Containing {
    pub word: String,
    pub count: usize,
}

/// The words of `texts` (paragraphs, cells, text boxes) that contain `query` but are not
/// `query` itself, most frequent first, at most `limit`. With `match_case` off, case is ignored
/// (Thai has none). These are the words a Replace All of `query` would change inside.
pub fn containing_words<'a>(texts: impl IntoIterator<Item = &'a str>, query: &str, match_case: bool, limit: usize) -> Vec<Containing> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let fold = |s: &str| if match_case { s.to_string() } else { s.to_lowercase() };
    let q = fold(query);
    let mut found: Vec<Containing> = Vec::new();
    let mut scanned = 0usize;
    for text in texts {
        // Bound the work on huge documents.
        scanned = scanned.saturating_add(text.len());
        if scanned > 20_000_000 {
            break;
        }
        if !fold(text).contains(&q) {
            continue;
        }
        for r in words(text) {
            let Some(w) = text.get(r) else { continue };
            let fw = fold(w);
            if fw == q || !fw.contains(&q) {
                continue;
            }
            if let Some(c) = found.iter_mut().find(|c| c.word == w) {
                c.count = c.count.saturating_add(1);
            } else if found.len() < 10_000 {
                found.push(Containing { word: w.to_string(), count: 1 });
            }
        }
    }
    found.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.word.cmp(&b.word)));
    found.truncate(limit);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(hay: &str, q: &str) -> Vec<Range<usize>> {
        hay.match_indices(q).map(|(i, m)| i..i + m.len()).collect()
    }

    fn kept(hay: &str, q: &str, rules: &Rules) -> (Vec<String>, usize) {
        let c = Checker::new(hay, rules);
        let mut out = Vec::new();
        let mut skipped = 0;
        for r in matches(hay, q) {
            match c.verdict(r.clone()) {
                Verdict::Keep => out.push(hay[..r.end].to_string()),
                Verdict::Except => skipped += 1,
                Verdict::NotWord => {}
            }
        }
        (out, skipped)
    }

    const DOC: &str = "ข้าพเจ้าขอรับรองว่า ข้า กินข้าวแล้ว ข้าจะไปตลาด";

    #[test]
    fn exceptions_keep_longer_words_whole() {
        let rules = Rules { except: vec!["ข้าพเจ้า".into(), "ข้าว".into()], ..Rules::default() };
        let (kept, skipped) = kept(DOC, "ข้า", &rules);
        assert_eq!(kept.len(), 2, "ข้า alone and ข้าจะ");
        assert_eq!(skipped, 2);
    }

    #[test]
    fn thai_whole_words_use_the_dictionary() {
        let rules = Rules { thai_whole_word: true, ..Rules::default() };
        let (kept, _) = kept(DOC, "ข้า", &rules);
        // ข้า (between spaces) and ข้า|จะ; not ข้าพเจ้า, not ข้าว.
        assert_eq!(kept.len(), 2);
        assert!(kept[1].ends_with(" ข้า"), "{kept:?}");
    }

    #[test]
    fn exceptions_ignore_case_unless_asked() {
        let rules = Rules { except: vec!["Cathedral".into()], ..Rules::default() };
        let (k, s) = kept("cathedral cat", "cat", &rules);
        assert_eq!((k.len(), s), (1, 1));
        let rules = Rules { except: vec!["Cathedral".into()], match_case: true, ..Rules::default() };
        let (k, s) = kept("cathedral cat", "cat", &rules);
        assert_eq!((k.len(), s), (2, 0));
    }

    #[test]
    fn overlapping_exceptions() {
        let rules = Rules { except: vec!["aa".into()], ..Rules::default() };
        let c = Checker::new("aaa", &rules);
        assert_eq!(c.verdict(1..2), Verdict::Except);
        assert_eq!(c.verdict(2..3), Verdict::Except);
        assert_eq!(c.verdict(0..3), Verdict::Keep);
    }

    #[test]
    fn parse_list_splits_and_dedups() {
        assert_eq!(parse_list("ข้าพเจ้า, ข้าว ข้าว;\nข้าง"), vec!["ข้าพเจ้า", "ข้าว", "ข้าง"]);
        assert!(parse_list(" , ").is_empty());
    }

    #[test]
    fn containing_words_lists_the_longer_words() {
        let c = containing_words([DOC, "ข้าวมันไก่ ข้าวผัด"], "ข้า", false, 10);
        let names: Vec<&str> = c.iter().map(|c| c.word.as_str()).collect();
        assert!(names.contains(&"ข้าพเจ้า"), "{names:?}");
        assert!(names.iter().any(|w| w.starts_with("ข้าว")), "{names:?}");
        assert!(!names.contains(&"ข้า"));
        assert!(containing_words(["abc"], "", false, 10).is_empty());
    }

    #[test]
    fn hostile_input_never_panics() {
        let rules = Rules { except: vec!["".into(), "\u{0E31}".into(), "ß".into()], match_case: false, thai_whole_word: true };
        let c = Checker::new("Straße ั ข้", &rules);
        for a in 0..20 {
            for b in a..20 {
                let _ = c.verdict(a..b);
            }
        }
        let _ = word_bounds("");
        let _ = containing_words([""], "ß", false, 0);
    }
}
