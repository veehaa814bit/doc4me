//! Doc4Me proofing, per language. A run's language (its BCP 47 tag) picks the tools through
//! [`ProofLang`]; the `*_in` functions take it, the older English-only ones remain.
//!
//! - **English** ([`ProofLang::En`]; also text with no language): spelling against the
//!   public-domain Moby word list (~160k words, the same list that drives hyphenation) plus our
//!   supplement of modern words it lacks (`assets/spelling/en-extra.txt`: `desktop`, `email`,
//!   `download`…), with inflections (`-s`, `-es`, `-ed`, `-ing`, `-ly`, `'s`…), a user dictionary and ignore lists;
//!   suggestions by edit distance. Grammar checks include repeated words, `a`/`an`, capital
//!   letters after sentence ends, spaces before punctuation and doubled spaces.
//! - **Polish** ([`ProofLang::Pl`], module [`pl`]): spelling against the Hunspell `pl_PL`
//!   dictionary installed on the system ([`hunspell`]; not bundled, so without it Polish has no
//!   spelling marks), read by the affix engine ([`affix`]), suggestions tuned for Polish
//!   (diacritics, `ż`/`rz`, `u`/`ó`, missing spaces), and Polish grammar rules with Polish
//!   messages.
//! - **Thai** (module [`th`]): precision-first, whatever the run's language: common
//!   misspellings with the Royal Society of Thailand's spelling, and characters typed in an
//!   order no Thai word has (`เเ` for `แ`, a tone mark before its vowel), each with its
//!   correction; unknown words are never marked. Messages in Thai. No Thai grammar rules.
//! - **Portuguese, Italian, Croatian, Turkish, Russian and Czech**: spelling and suggestions use
//!   the matching system Hunspell dictionary when installed. These languages also have built-in
//!   grammar checks. No dictionary files are bundled; without one, words are left unmarked.
//!   Turkish also uses its syllable rules.
//! - **Bulgarian**: language-specific syllable hyphenation, without spelling marks.
//! - **French, Spanish, Indonesian, Hindi and Gujarati**: grammar and typography checks with
//!   messages in the language ([`fr`], [`es`], [`id`], [`hi`], [`gu`]); spelling from their Language
//!   pack when installed.
//! - **Other languages** ([`ProofLang::Other`]): no spelling or grammar marks, like Word without
//!   the language's proofing tools.
//! - **Hyphenation** ([`hyphen`]): dictionary and Liang patterns (English, Polish, Portuguese,
//!   Italian), plus Bulgarian, Turkish and Russian syllable rules, the scripts of India between
//!   aksharas ([`indic`]) and a general fallback.
//!
//! [`check_text`] checks a paragraph whose runs are in different languages.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod affix;
pub mod bg;
pub mod cs;
pub mod dict;
mod en_variants;
pub mod es;
pub mod fr;
pub mod gu;
pub mod hi;
pub mod hr;
pub mod hunspell;
pub mod hyphen;
pub mod id;
pub mod indic;
pub mod it;
pub mod lang;
pub mod packs;
pub mod patterns;
pub mod pl;
pub mod pt;
pub mod ru;
mod script_checks;
pub mod th;
pub mod tr;
mod vi;
pub mod voseo;
mod vowel_letters;

use std::collections::HashSet;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

/// What the spelling check skips (File › Options › Proofing). Word's defaults: all on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Options {
    /// Words in capitals (`NASA`, `DOC4ME`) are taken as correct.
    pub ignore_uppercase: bool,
    /// Words containing digits (`B2B`, `mp3`) are taken as correct.
    pub ignore_numbers: bool,
    /// Web and email addresses and file paths (`https://…`, `a@b.org`, `www.…`) are skipped.
    pub ignore_internet: bool,
    /// Writing Style › Settings: the grammar rules checked.
    pub grammar: GrammarRules,
}

impl Default for Options {
    fn default() -> Self {
        Options { ignore_uppercase: true, ignore_numbers: true, ignore_internet: true, grammar: GrammarRules::default() }
    }
}

/// Grammar Settings: which kinds of grammar rule are checked in languages with grammar rules.
/// Word's defaults: all on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GrammarRules {
    /// The first word of a sentence starts with a capital.
    pub capitalization: bool,
    /// The same word twice ("the the").
    pub repeated: bool,
    /// Word forms that depend on the next word, such as English "a"/"an" and Italian forms.
    pub word_forms: bool,
    /// Punctuation: spaces before marks, doubled marks, and language-specific comma rules.
    pub punctuation: bool,
    /// Extra spaces between words.
    pub spacing: bool,
}

impl Default for GrammarRules {
    fn default() -> Self {
        GrammarRules { capitalization: true, repeated: true, word_forms: true, punctuation: true, spacing: true }
    }
}

pub use lang::ProofLang;

/// A problem found in text: byte range, kind, message and suggestions.
#[derive(Clone, Debug, PartialEq)]
pub struct Issue {
    pub start: usize,
    pub end: usize,
    pub kind: IssueKind,
    /// In the language of the text it was found in (Polish rules explain in Polish).
    pub message: String,
    pub suggestions: Vec<String>,
    /// The language the text was checked in: spelling suggestions come from its dictionary
    /// ([`suggest_in`]).
    pub lang: ProofLang,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IssueKind {
    Spelling,
    Grammar,
}

fn user_words() -> &'static RwLock<HashSet<String>> {
    static U: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    U.get_or_init(|| RwLock::new(HashSet::new()))
}

/// The words Ignore All accepts until the app closes; never part of the user dictionary.
fn ignored_words() -> &'static RwLock<HashSet<String>> {
    static I: OnceLock<RwLock<HashSet<String>>> = OnceLock::new();
    I.get_or_init(|| RwLock::new(HashSet::new()))
}

/// Bumped whenever the user dictionary changes, so cached proofing results can be dropped.
static DICTIONARY_GENERATION: AtomicU64 = AtomicU64::new(0);

/// Add a word to the user dictionary ("Add to Dictionary"). It applies to every language.
pub fn add_word(w: &str) {
    if user_words().write().unwrap_or_else(|e| e.into_inner()).insert(w.to_lowercase()) {
        DICTIONARY_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Accept a word in every language until the app closes ("Ignore All"), without adding it to the
/// user dictionary, which is saved.
pub fn ignore_word(w: &str) {
    if ignored_words().write().unwrap_or_else(|e| e.into_inner()).insert(w.to_lowercase()) {
        DICTIONARY_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
}

/// Take a word out of the user dictionary (File › Options › Proofing). Returns whether it was there.
pub fn remove_word(w: &str) -> bool {
    let removed = user_words().write().unwrap_or_else(|e| e.into_inner()).remove(&w.to_lowercase());
    if removed {
        DICTIONARY_GENERATION.fetch_add(1, Ordering::Relaxed);
    }
    removed
}

/// A number that changes whenever a word is added to or removed from the user dictionary.
pub fn dictionary_generation() -> u64 {
    DICTIONARY_GENERATION.load(Ordering::Relaxed)
}

/// Search `dir` for Hunspell dictionaries before the system locations and reload their language
/// caches. The generation change invalidates proofing results that used the old folder.
pub fn set_dictionaries_folder(dir: Option<std::path::PathBuf>) {
    hunspell::set_dictionary_dir(dir);
    reload_dictionaries();
}

fn reload_dictionaries() {
    packs::clear_dictionaries();
    pl::reload_dictionary();
    pt::reload_dictionary();
    it::reload_dictionary();
    hr::reload_dictionary();
    tr::reload_dictionary();
    ru::reload_dictionary();
    cs::reload_dictionary();
    DICTIONARY_GENERATION.fetch_add(1, Ordering::Relaxed);
}

pub fn pack_files(locale: &str, folder: &std::path::Path) -> Option<(std::path::PathBuf, std::path::PathBuf)> {
    let locale = packs::install_locale(locale)?;
    let names = match locale {
        "cs" => cs::NAMES,
        "hr" => hr::NAMES,
        "it" => it::NAMES,
        "pl" => pl::NAMES,
        "pt-br" => pt::NAMES,
        "ru" => ru::NAMES,
        "tr" => tr::NAMES,
        _ => &[],
    };
    let tag = locale.replace('-', "_");
    let (base, region) = tag.split_once('_').unwrap_or((&tag, ""));
    let regional = format!("{base}_{}", region.to_ascii_uppercase());
    hunspell::find_in(folder, &["spelling", locale, &tag, &regional]).or_else(|| hunspell::find_in(folder, names))
}

pub fn set_local_packs(packs: std::collections::BTreeMap<String, String>) {
    hyphen::load_pack_patterns(&packs);
    *hunspell::PACK_DIRS.write().unwrap_or_else(|e| e.into_inner()) = packs;
    reload_dictionaries();
}

/// Each language that uses an installed Hunspell dictionary, with the `.dic` file found now, then
/// the languages of the optional packs that have one on this computer.
pub fn installed_dictionaries() -> Vec<(ProofLang, Option<std::path::PathBuf>)> {
    let mut all = vec![
        (ProofLang::Pl, pl::installed_path()),
        (ProofLang::Pt, pt::installed_path()),
        (ProofLang::It, it::installed_path()),
        (ProofLang::Hr, hr::installed_path()),
        (ProofLang::Tr, tr::installed_path()),
        (ProofLang::Ru, ru::installed_path()),
        (ProofLang::Cs, cs::installed_path()),
    ];
    all.extend(packs::on_disk().iter().map(|(locale, (_, dic))| (ProofLang::from_tag(Some(locale)), Some(dic.clone()))));
    all
}

/// Is spelling for this BCP 47 tag unchecked only because its dictionary isn't on this computer?
/// False for a language no dictionary is offered for. Asked every frame, so the last answer is kept
/// until the dictionaries are reloaded.
pub fn missing_dictionary(tag: Option<&str>) -> bool {
    static LAST: RwLock<Option<(u64, String, bool)>> = RwLock::new(None);
    let tag = tag.unwrap_or_default();
    let generation = dictionary_generation();
    if let Some((at, t, missing)) = &*LAST.read().unwrap_or_else(|e| e.into_inner())
        && *at == generation
        && t == tag
    {
        return *missing;
    }
    let lang = ProofLang::from_tag(Some(tag));
    let missing = !lang.is_english() && lang != ProofLang::Th && {
        let installed = installed_dictionaries();
        let has = |l: ProofLang| installed.iter().any(|(at, path)| *at == l && path.is_some());
        let lower = tag.to_ascii_lowercase();
        let offered = [lower.as_str(), lower.split('-').next().unwrap_or_default()].into_iter().filter_map(packs::find).any(|p| p.spelling);
        (offered || ProofLang::PROOFED.contains(&lang)) && !has(lang) && !lang.fallback().is_some_and(has)
    };
    *LAST.write().unwrap_or_else(|e| e.into_inner()) = Some((generation, tag.to_string(), missing));
    missing
}

/// Is `lower` (a lower-case word) in the user dictionary, or ignored until the app closes?
pub(crate) fn in_user_dictionary(lower: &str) -> bool {
    let has = |words: &RwLock<HashSet<String>>| words.read().unwrap_or_else(|e| e.into_inner()).contains(lower);
    has(user_words()) || has(ignored_words())
}

/// Words in the user dictionary.
pub fn user_dictionary() -> Vec<String> {
    let mut v: Vec<String> = user_words().read().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
    v.sort();
    v
}

/// Common words the source list lacks (modern vocabulary, contractions).
const COMMON: &str = "a an the and or but if of to in on at by for with from as is am are was were be been being it its we us our you your he him his she her they them their i me my mine this that these those there here what which who whom whose when where why how all any both each few more most other some such no nor not only own same so than too very can will just should now do does did done has have had having may might must shall would could up down out over under again further then once off into onto upon about above below between through during before after until while because per via vs etc ok yes yeah oh ah hi hey bye one two three four five six seven eight nine ten first last next new old get got go goes went gone see saw seen say said make made take took come came give gave know knew think thought look want need use used find found tell told ask asked feel felt try left keep let put mean set run show turn move live play pay hear hold bring begin seem help talk start might";

/// Our supplement of common words the Moby list lacks (`desktop`, `email`, `download`…): one
/// lowercase base form per line, `#` comments. Inflections come from [`known_core`].
const EXTRA_EN: &str = include_str!("../../../assets/spelling/en-extra.txt");

fn extra_words() -> &'static HashSet<&'static str> {
    static E: OnceLock<HashSet<&'static str>> = OnceLock::new();
    E.get_or_init(|| EXTRA_EN.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect())
}

/// A base form in the dictionary or the supplement.
fn base_known(d: &dict::Dictionary, w: &str) -> bool {
    d.get(w).is_some() || extra_words().contains(w)
}

fn known_core(w: &str) -> bool {
    let d = dict::Dictionary::en_us();
    if base_known(d, w) || COMMON.split(' ').any(|c| c == w) {
        return true;
    }
    if in_user_dictionary(w) {
        return true;
    }
    // Inflections.
    let stems: [(&str, &[&str]); 13] = [
        ("'s", &[""]),
        ("s", &[""]),
        ("es", &["", "e"]),
        ("ies", &["y"]),
        ("ed", &["", "e"]),
        ("ied", &["y"]),
        ("ing", &["", "e"]),
        ("ly", &["", "le"]),
        ("ily", &["y"]),
        // specifically → specific (#1694): only -ic adjectives, so "desktopally" stays wrong.
        ("ically", &["ic"]),
        ("er", &["", "e"]),
        ("est", &["", "e"]),
        ("ness", &[""]),
    ];
    for (suf, adds) in stems {
        if let Some(stem) = w.strip_suffix(suf)
            && stem.len() >= 2
        {
            for a in adds {
                let s = format!("{stem}{a}");
                if base_known(d, &s) {
                    return true;
                }
            }
            // Doubled consonant: running → run, stopped → stop.
            let b = stem.as_bytes();
            if (suf == "ing" || suf == "ed" || suf == "er" || suf == "est")
                && b.len() >= 3
                && b.last() == b.get(b.len() - 2)
                && let Some(s) = stem.get(..stem.len() - 1)
                && base_known(d, s)
            {
                return true;
            }
        }
    }
    // Prefixes.
    for pre in ["un", "re", "non", "pre", "over", "under", "co", "mis"] {
        if let Some(rest) = w.strip_prefix(pre)
            && rest.len() >= 3
            && base_known(d, rest)
        {
            return true;
        }
    }
    false
}

/// Does Doc4Me support spelling proofing for this BCP 47 language tag? `None` (and empty tags)
/// mean the document default, which is en-US. This reports code support; languages using Hunspell
/// still need a matching `.aff`/`.dic` pair installed. Unsupported languages are skipped instead
/// of checked against another language's dictionary; see [`ProofLang::from_tag`].
pub fn has_dictionary(lang: Option<&str>) -> bool {
    ProofLang::from_tag(lang).is_proofed()
}

/// Is `word` spelled correctly in the run's proofing language? A language without a dictionary
/// can't be checked, so every word counts as correct (no red underlines for it).
pub fn is_correct_for(word: &str, lang: Option<&str>) -> bool {
    is_correct_in(word, ProofLang::from_tag(lang))
}

/// Is `word` spelled correctly? Numbers, single letters, ALL-CAPS acronyms, URLs and words with
/// digits are accepted.
pub fn is_correct(word: &str) -> bool {
    is_correct_with(word, &Options::default())
}

/// The words every language's check accepts under `opts`: single letters, words without
/// letters, words with digits (Ignore words that contain numbers) and words in capitals
/// (Ignore words in UPPERCASE).
fn accepted_by_options(word: &str, opts: &Options) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').trim_matches('\'');
    w.chars().count() <= 1
        || !w.chars().any(char::is_alphabetic)
        || (opts.ignore_numbers && w.chars().any(|c| c.is_ascii_digit()))
        || (opts.ignore_uppercase && w.chars().all(|c| !c.is_lowercase()))
}

/// [`is_correct`] with the File › Options › Proofing choices.
pub fn is_correct_with(word: &str, opts: &Options) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
    let w = w.trim_matches('\'');
    if accepted_by_options(w, opts) {
        return true;
    }
    if !w.is_ascii() && !w.chars().any(|c| c.is_ascii_alphabetic()) {
        return true; // other scripts: no dictionary
    }
    let lower = w.to_lowercase().replace('’', "'");
    if known_core(&lower) {
        return true;
    }
    // Hyphenated compounds: each part.
    if lower.contains('-') {
        return lower.split('-').all(|p| p.is_empty() || known_core(p));
    }
    false
}

/// Spelling suggestions for a misspelled word (best first, at most `max`).
pub fn suggest(word: &str, max: usize) -> Vec<String> {
    let lower = word.to_lowercase();
    let n = lower.chars().count();
    if n == 0 || n > 40 {
        return Vec::new();
    }
    let d = dict::Dictionary::en_us();
    let mut scored: Vec<(usize, i64, String)> = Vec::new();
    let target: Vec<char> = lower.chars().collect();
    for w in d.iter().map(|(w, _)| w).chain(extra_words().iter().copied()) {
        let wn = w.chars().count();
        if wn + 2 < n || wn > n + 2 {
            continue;
        }
        let dist = damerau(&target, w);
        if dist <= 2 {
            let same_first = w.chars().next() == target.first().copied();
            scored.push((dist, if same_first { 0 } else { 1 }, w.to_string()));
        }
    }
    scored.sort_by(|a, b| (a.0, a.1, a.2.len().abs_diff(n)).cmp(&(b.0, b.1, b.2.len().abs_diff(n))).then(a.2.cmp(&b.2)));
    scored.into_iter().take(max).map(|(_, _, w)| match_case(word, w)).collect()
}

/// `lower` in the spelling `lang` (an English) wants, when it or a part of a hyphenated compound
/// is the other dialect's spelling (`colour-blind` → `color-blind` in American English).
fn english_preferred(lower: &str, lang: ProofLang) -> Option<String> {
    let mut changed = false;
    let parts: Vec<String> = lower
        .split('-')
        .map(|p| match en_variants::preferred(p, lang) {
            Some(native) => {
                changed = true;
                native
            }
            None => p.to_string(),
        })
        .collect();
    changed.then(|| parts.join("-"))
}

/// Is `word` spelled right in the English `lang`? The shared list's words, less the other
/// dialect's spellings (`colour` in American English, `color` in British), plus this dialect's
/// spellings of the list's words ([`en_variants`]). The user dictionary overrules both.
fn is_correct_english(word: &str, lang: ProofLang, opts: &Options) -> bool {
    let w = word.trim_matches(|c: char| !c.is_alphanumeric() && c != '\'').trim_matches('\'');
    if accepted_by_options(w, opts) {
        return true;
    }
    let lower = w.to_lowercase().replace('’', "'");
    if in_user_dictionary(&lower) {
        return true;
    }
    let parts = || lower.split('-').filter(|p| !p.is_empty());
    if parts().any(|p| en_variants::is_foreign(p, lang) && !in_user_dictionary(p)) {
        return false;
    }
    is_correct_with(w, opts) || (parts().next().is_some() && parts().all(|p| known_core(p) || en_variants::known_variant(p, lang, known_core)))
}

/// Spelling suggestions in the English `lang`: this dialect's spelling first when `word` is the
/// other dialect's, then the shared suggestions in this dialect's spelling.
fn suggest_english(word: &str, max: usize, lang: ProofLang) -> Vec<String> {
    let native = |w: &str| english_preferred(&w.to_lowercase().replace('’', "'"), lang).map(|p| match_case(word, p));
    let mut out: Vec<String> = native(word).into_iter().collect();
    for s in suggest(word, max.saturating_add(2)) {
        let s = native(&s).unwrap_or(s);
        if !out.contains(&s) {
            out.push(s);
        }
    }
    out.truncate(max);
    out
}

/// `w` in the letter case of `word`: in capitals, with a first capital, or as it is.
fn match_case(word: &str, w: String) -> String {
    if word.chars().nth(1).is_some() && word.chars().all(|c| !c.is_lowercase()) {
        w.to_uppercase()
    } else if word.chars().next().is_some_and(char::is_uppercase) {
        affix::capitalize(&w)
    } else {
        w
    }
}

/// Optimal string alignment distance, early-exit at 3.
fn damerau(a: &[char], b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    let mut prev2 = vec![0usize; m + 1];
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0usize; m + 1];
    for i in 1..=n {
        if let Some(c) = cur.get_mut(0) {
            *c = i;
        }
        let mut row_min = i;
        for j in 1..=m {
            let (ai, bj) = (a.get(i - 1), b.get(j - 1));
            let cost = usize::from(ai != bj);
            let mut v = (prev.get(j).copied().unwrap_or(9) + 1)
                .min(cur.get(j - 1).copied().unwrap_or(9) + 1)
                .min(prev.get(j - 1).copied().unwrap_or(9) + cost);
            if i > 1 && j > 1 && a.get(i - 1) == b.get(j - 2) && a.get(i - 2) == b.get(j - 1) {
                v = v.min(prev2.get(j - 2).copied().unwrap_or(9) + 1);
            }
            if let Some(c) = cur.get_mut(j) {
                *c = v;
            }
            row_min = row_min.min(v);
        }
        if row_min > 2 {
            return 3;
        }
        std::mem::swap(&mut prev2, &mut prev);
        std::mem::swap(&mut prev, &mut cur);
    }
    prev.get(m).copied().unwrap_or(9)
}

/// Words in `text`: (byte start, byte end).
/// Is `c` a combining mark (an accent, a vowel sign, a virama)?
pub(crate) fn is_mark(c: char) -> bool {
    use unicode_general_category::{GeneralCategory, get_general_category};
    matches!(get_general_category(c), GeneralCategory::NonspacingMark | GeneralCategory::SpacingMark | GeneralCategory::EnclosingMark)
}

/// Each run of two or more spaces in `text`, once, over the whole run (a fix replaces it with one
/// space).
pub(crate) fn space_runs(text: &str) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = None;
    // A final letter ends the last run.
    for (i, b) in text.bytes().chain(std::iter::once(b'.')).enumerate() {
        if b == b' ' {
            start = start.or(Some(i));
        } else if let Some(s) = start.take()
            && i - s >= 2
        {
            runs.push(s..i);
        }
    }
    runs
}

/// Does a whitespace-delimited token look like a web or e-mail address?
pub(crate) fn is_address(token: &str) -> bool {
    token.contains("://") || token.contains('@') || token.starts_with("www.")
}

/// The words of `text`, as byte ranges. A zero-width joiner or non-joiner between two letters or
/// marks is inside the word, as in Unicode's word boundaries (UAX #29): the scripts of India use it to
/// choose how a conjunct is drawn, and Persian between a word's parts. Thai has no use for one, so
/// there it still separates.
pub fn words(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    let is_w = |c: char| c.is_alphanumeric() || c == '\'' || c == '’' || c == '-';
    let mut prev: Option<char> = None;
    let in_word = |c: char| (c.is_alphanumeric() || is_mark(c)) && !th::is_thai(c);
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if start.is_some() && indic::is_joiner(c) && prev.is_some_and(in_word) && chars.peek().is_some_and(|&(_, n)| in_word(n)) {
            // `prev` stays the letter before, whose script the next one is compared with.
            continue;
        }
        let mark = start.is_some() && is_mark(c);
        match (start, is_w(c) || mark) {
            (None, true) => start = Some(i),
            (Some(s), false) => {
                out.push((s, i));
                start = None;
            }
            // Thai written against Latin with no space (ส่งemailหาครู): two words, so the Latin
            // one is spelled by itself and the Thai one is left to `th::check`.
            (Some(s), true) if !mark && prev.is_some_and(|p| th::is_thai(p) != th::is_thai(c)) => {
                out.push((s, i));
                start = Some(i);
            }
            _ => {}
        }
        prev = Some(c);
    }
    if let Some(s) = start {
        out.push((s, text.len()));
    }
    // Trim surrounding apostrophes/hyphens.
    out.into_iter()
        .filter_map(|(a, b)| {
            let w = text.get(a..b)?;
            let lead = w.len() - w.trim_start_matches(['\'', '’', '-']).len();
            let trail = w.len() - w.trim_end_matches(['\'', '’', '-']).len();
            (a + lead < b - trail).then_some((a + lead, b - trail))
        })
        .collect()
}

/// Spelling issues in a paragraph of English text (no suggestions; ask [`suggest`] on demand).
pub fn check_spelling(text: &str) -> Vec<Issue> {
    check_spelling_with(text, &Options::default())
}

/// [`check_spelling`] with the File › Options › Proofing choices.
pub fn check_spelling_with(text: &str, opts: &Options) -> Vec<Issue> {
    words(text).into_iter().filter_map(|(a, b)| spelling_issue(text, a, b, ProofLang::En, opts)).collect()
}

/// Spelling issues in a paragraph of text in `lang` (none for a language without a dictionary;
/// no suggestions: ask [`suggest_in`] on demand).
pub fn check_spelling_in(text: &str, lang: ProofLang) -> Vec<Issue> {
    if !lang.is_proofed() {
        return Vec::new();
    }
    let mut v: Vec<Issue> = words(text).into_iter().filter_map(|(a, b)| spelling_issue(text, a, b, lang, &Options::default())).collect();
    if lang == ProofLang::Th {
        v.extend(th::check(text));
        v.sort_by_key(|i| (i.start, i.end));
    }
    v
}

/// The spelling issue of the word at `a..b` of `text`, if it is misspelled in `lang`. Words in
/// web and e-mail addresses are skipped (unless `opts` says otherwise).
fn spelling_issue(text: &str, a: usize, b: usize, lang: ProofLang, opts: &Options) -> Option<Issue> {
    let w = text.get(a..b)?;
    let ts = text.get(..a).and_then(|t| t.rfind(char::is_whitespace)).map(|i| i + 1).unwrap_or(0);
    let te = text.get(b..).and_then(|t| t.find(char::is_whitespace)).map(|i| b + i).unwrap_or(text.len());
    let token = text.get(ts..te).unwrap_or("");
    let internet = is_address(token);
    if (opts.ignore_internet && internet) || (lang.is_english() && vi::is_vietnamese_word(w)) || is_correct_in_with(w, lang, opts) {
        return None;
    }
    let message = match lang {
        ProofLang::Pl => "Możliwy błąd pisowni",
        ProofLang::Hr => "Moguća pravopisna pogreška",
        ProofLang::Pt => "Possível erro de ortografia",
        ProofLang::It => "Possibile errore di ortografia",
        ProofLang::Tr => "Olası yazım hatası",
        ProofLang::Ru => "Возможна орфографическая ошибка",
        ProofLang::Cs => "Možná pravopisná chyba",
        ProofLang::Pack(_) => pack_spelling_message(lang.primary()),
        _ => "Possible spelling mistake",
    };
    Some(Issue { start: a, end: b, kind: IssueKind::Spelling, message: message.into(), suggestions: Vec::new(), lang })
}

/// The spelling mark's message in a pack language, when we have it in that language.
fn pack_spelling_message(primary: &str) -> &'static str {
    match primary {
        "pt" => "Possível erro de ortografia",
        "de" => "Möglicher Rechtschreibfehler",
        "nl" => "Mogelijke spelfout",
        "fr" => "Faute d’orthographe possible",
        "es" => "Posible error de ortografía",
        "id" => "Kemungkinan salah ejaan",
        "hi" => "संभावित वर्तनी त्रुटि",
        "sv" => "Möjligt stavfel",
        "da" => "Mulig stavefejl",
        "nb" | "nn" => "Mulig stavefeil",
        "fi" => "Mahdollinen kirjoitusvirhe",
        "uk" => "Можлива орфографічна помилка",
        "el" => "Πιθανό ορθογραφικό λάθος",
        "ca" => "Possible error ortogràfic",
        "ro" => "Posibilă greșeală de ortografie",
        "hu" => "Lehetséges helyesírási hiba",
        "sk" => "Možná pravopisná chyba",
        "sl" => "Možna pravopisna napaka",
        _ => "Possible spelling mistake",
    }
}

/// Is `word` one a pack dictionary may lack or spell another way, though it is right in `lang`?
fn known_to_pack(word: &str, lang: ProofLang, dict: &spellbook::Dictionary) -> bool {
    // A joiner chooses how a conjunct is drawn, not how the word is spelled.
    if indic::Script::of(lang).is_some() && word.contains(indic::is_joiner) {
        let plain = word.replace(indic::is_joiner, "");
        return dict.check(&plain) || hi::other_nukta_spelling(&plain).is_some_and(|w| dict.check(&w));
    }
    match lang.primary() {
        "hi" => hi::other_nukta_spelling(word).is_some_and(|w| dict.check(&w)),
        "fr" => fr::elided_word(word).is_some_and(|tail| in_user_dictionary(&tail.to_lowercase())),
        "es" if lang == ProofLang::Pack("es-uy") => voseo::is_vos_form(word, |infinitive| dict.check(infinitive)),
        _ => false,
    }
}

/// Is `word` spelled correctly in `lang`? Always true in a language without a dictionary.
pub fn is_correct_in(word: &str, lang: ProofLang) -> bool {
    is_correct_in_with(word, lang, &Options::default())
}

/// [`is_correct_in`] with the File › Options › Proofing choices.
pub fn is_correct_in_with(word: &str, lang: ProofLang, opts: &Options) -> bool {
    if let Some(dict) = packs::dictionary(lang) {
        return word.chars().count() <= 1
            || accepted_by_options(word, opts)
            || in_user_dictionary(&word.to_lowercase())
            || dict.check(word)
            || known_to_pack(word, lang, &dict);
    }
    match lang {
        ProofLang::En | ProofLang::EnGb | ProofLang::EnCa => is_correct_english(word, lang, opts),
        ProofLang::Pl => accepted_by_options(word, opts) || pl::is_correct(word),
        ProofLang::Hr => accepted_by_options(word, opts) || hr::is_correct(word),
        ProofLang::Pt => accepted_by_options(word, opts) || pt::is_correct(word),
        ProofLang::It => accepted_by_options(word, opts) || it::is_correct(word),
        ProofLang::Tr => accepted_by_options(word, opts) || tr::is_correct(word),
        ProofLang::Ru => accepted_by_options(word, opts) || ru::is_correct(word),
        ProofLang::Cs => accepted_by_options(word, opts) || cs::is_correct(word),
        // Thai words are checked by `th::check` over the paragraph; Latin ones as English.
        ProofLang::Th => is_correct_with(word, opts),
        ProofLang::Bg => true,
        ProofLang::Other => true,
        ProofLang::Pack(_) => lang.fallback().is_none_or(|fallback| is_correct_in_with(word, fallback, opts)),
    }
}

/// Spelling suggestions for a word misspelled in `lang` (best first, at most `max`).
pub fn suggest_in(word: &str, max: usize, lang: ProofLang) -> Vec<String> {
    if let Some(dict) = packs::dictionary(lang) {
        let mut suggestions = Vec::new();
        if max > 0 && word.len() <= affix::MAX_WORD_BYTES {
            dict.suggest(word, &mut suggestions);
            // A `vos` form typed without its accent comes first (`veni` → `vení`).
            if lang == ProofLang::Pack("es-uy")
                && let Some(form) = voseo::accented(&word.to_lowercase(), |infinitive| dict.check(infinitive))
            {
                let form = if word.chars().next().is_some_and(char::is_uppercase) { affix::capitalize(&form) } else { form };
                suggestions.retain(|s| *s != form);
                suggestions.insert(0, form);
            }
            suggestions.truncate(max);
        }
        return suggestions;
    }
    match lang {
        ProofLang::En | ProofLang::EnGb | ProofLang::EnCa => suggest_english(word, max, lang),
        ProofLang::Pl => pl::suggest(word, max),
        ProofLang::Hr => hr::suggest(word, max),
        ProofLang::Pt => pt::suggest(word, max),
        ProofLang::It => it::suggest(word, max),
        ProofLang::Tr => tr::suggest(word, max),
        ProofLang::Ru => ru::suggest(word, max),
        ProofLang::Cs => cs::suggest(word, max),
        ProofLang::Bg => Vec::new(),
        ProofLang::Th if word.chars().any(th::is_thai) => th::suggest(word).into_iter().take(max).collect(),
        ProofLang::Th => suggest(word, max),
        ProofLang::Other => Vec::new(),
        ProofLang::Pack(_) => lang.fallback().map_or_else(Vec::new, |fallback| suggest_in(word, max, fallback)),
    }
}

/// Grammar issues in a paragraph of text in `lang`: built-in rules for English, Polish,
/// Portuguese, Italian, Croatian, Turkish, Russian and Czech. Bulgarian and Thai have no grammar
/// checks yet.
pub fn check_grammar_in(text: &str, lang: ProofLang) -> Vec<Issue> {
    check_grammar_in_with(text, lang, &GrammarRules::default())
}

/// [`check_grammar_in`] with only the rules Grammar Settings keeps on.
pub fn check_grammar_in_with(text: &str, lang: ProofLang, rules: &GrammarRules) -> Vec<Issue> {
    let issues = match lang {
        ProofLang::En => check_grammar_with(text, rules),
        ProofLang::EnGb | ProofLang::EnCa => {
            return check_grammar_with(text, rules).into_iter().map(|issue| Issue { lang, ..issue }).collect();
        }
        ProofLang::Pl => pl::grammar::check_with(text, rules),
        ProofLang::Pt => pt::grammar::check(text),
        ProofLang::It => it::grammar::check(text),
        ProofLang::Hr => hr::grammar::check(text),
        ProofLang::Tr => tr::grammar::check(text),
        ProofLang::Ru => ru::grammar::check(text),
        ProofLang::Cs => cs::grammar::check(text),
        ProofLang::Th | ProofLang::Bg | ProofLang::Other => Vec::new(),
        ProofLang::Pack(_) if lang.primary() == "fr" => fr::check_in(text, lang),
        ProofLang::Pack(_) if lang.primary() == "es" => es::check(text, lang),
        ProofLang::Pack("id") => id::check(text),
        ProofLang::Pack("gu") => gu::check(text),
        ProofLang::Pack("hi") => hi::check(text),
        ProofLang::Pack(_) => {
            return lang.fallback().map_or_else(Vec::new, |fallback| {
                check_grammar_in_with(text, fallback, rules).into_iter().map(|issue| Issue { lang, ..issue }).collect()
            });
        }
    };
    issues.into_iter().filter(|issue| grammar_rule_enabled(issue, rules)).collect()
}

/// The imported language checkers return localized messages rather than rule identifiers.
/// Classify their stable message prefixes here so Writing Style settings still apply.
fn grammar_rule_enabled(issue: &Issue, rules: &GrammarRules) -> bool {
    let m = issue.message.as_str();
    match issue.lang {
        ProofLang::Hr if m.starts_with("Ponovljena riječ") => rules.repeated,
        ProofLang::Hr if m.starts_with("Dvostruki razmak") => rules.spacing,
        ProofLang::Hr if m.starts_with("Rečenica treba") => rules.capitalization,
        ProofLang::Hr => rules.punctuation,
        ProofLang::Pt if m.starts_with("Palavra repetida") => rules.repeated,
        ProofLang::Pt if m.starts_with("Espaço duplo") => rules.spacing,
        ProofLang::Pt if m.starts_with("Letra maiúscula") => rules.capitalization,
        ProofLang::Pt => rules.punctuation,
        ProofLang::It if m.starts_with("Parola ripetuta") => rules.repeated,
        ProofLang::It if m.starts_with("Spazio doppio") => rules.spacing,
        ProofLang::It if m.starts_with("Maiuscola") => rules.capitalization,
        ProofLang::It if m.starts_with("Si scrive") || m.starts_with("«Qual è»") || m.starts_with("«È»") || m.starts_with("Davanti") => {
            rules.word_forms
        }
        ProofLang::It => rules.punctuation,
        ProofLang::Ru if m.starts_with("Повтор слова") => rules.repeated,
        ProofLang::Ru if m.starts_with("Двойной пробел") => rules.spacing,
        ProofLang::Ru if m.starts_with("Предложение начинается") => rules.capitalization,
        ProofLang::Ru => rules.punctuation,
        ProofLang::Tr if m.starts_with("Yinelenen sözcük") => rules.repeated,
        ProofLang::Tr if m.starts_with("Fazladan boşluk") => rules.spacing,
        ProofLang::Tr if m.starts_with("Cümle büyük harfle") => rules.capitalization,
        ProofLang::Tr => rules.punctuation,
        ProofLang::Cs if m.starts_with("Opakované slovo") => rules.repeated,
        ProofLang::Cs if m.starts_with("Dvojitá mezera") => rules.spacing,
        ProofLang::Cs => rules.punctuation,
        ProofLang::Pack(_) => match lang_rule(issue.lang.primary(), m) {
            Rule::Repeated => rules.repeated,
            Rule::Spacing => rules.spacing,
            Rule::Capitalization => rules.capitalization,
            Rule::WordForms => rules.word_forms,
            Rule::Punctuation => rules.punctuation,
        },
        _ => true,
    }
}

/// Does Doc4Me have grammar rules for `lang`?
pub fn has_grammar(lang: ProofLang) -> bool {
    match lang {
        ProofLang::Pack(_) => matches!(lang.primary(), "fr" | "es" | "id" | "gu" | "hi") || lang.fallback().is_some_and(has_grammar),
        ProofLang::Th | ProofLang::Bg | ProofLang::Other => false,
        _ => true,
    }
}

/// The kinds of rule Grammar Settings turns on and off.
enum Rule {
    Repeated,
    Spacing,
    Capitalization,
    WordForms,
    Punctuation,
}

/// Which kind of rule gave `message` in a pack language with rules (French, Spanish, Indonesian,
/// Gujarati and Hindi).
fn lang_rule(primary: &str, message: &str) -> Rule {
    let is = |prefix: &str| message.starts_with(prefix);
    match primary {
        "fr" if is("Mot répété") => Rule::Repeated,
        "fr" if is("Majuscule") => Rule::Capitalization,
        "fr" if is("Élision") => Rule::WordForms,
        "es" if is("Palabra repetida") => Rule::Repeated,
        "es" if is("Espacio doble") => Rule::Spacing,
        "id" if is("Kata berulang") => Rule::Repeated,
        "id" if is("Spasi ganda") => Rule::Spacing,
        "gu" if is("પુનરાવર્તિત") => Rule::Repeated,
        "gu" if is("બેવડી જગ્યા") => Rule::Spacing,
        "gu" if is("સ્વર") => Rule::WordForms,
        "hi" if is("दोहराया") => Rule::Repeated,
        "hi" if is("दोहरा रिक्त") => Rule::Spacing,
        _ => Rule::Punctuation,
    }
}

/// Spelling and grammar issues in a paragraph whose text is in several languages, in order.
/// `spans` gives the language of byte ranges of `text` (in order, not overlapping); text outside
/// them is English. Each word is spelled in the language of its first letter. Each language's
/// grammar rules read the whole paragraph (so sentence boundaries are seen) but report only
/// inside that language's spans: an English quotation in a Polish paragraph gets English
/// spelling and is never told a Polish rule.
pub fn check_text(text: &str, spans: &[(Range<usize>, ProofLang)]) -> Vec<Issue> {
    check_text_with(text, spans, &Options::default(), true)
}

/// [`check_text`] with the File › Options › Proofing choices: what spelling skips, and whether
/// grammar is checked at all.
pub fn check_text_with(text: &str, spans: &[(Range<usize>, ProofLang)], opts: &Options, grammar: bool) -> Vec<Issue> {
    // Sorted, empty ones dropped, neighbours of one language merged.
    let mut sorted: Vec<&(Range<usize>, ProofLang)> = spans.iter().filter(|(r, _)| r.start < r.end).collect();
    sorted.sort_by_key(|s| s.0.start);
    let mut merged: Vec<(Range<usize>, ProofLang)> = Vec::new();
    for (r, l) in sorted {
        match merged.last_mut() {
            Some((m, ml)) if *ml == *l && m.end == r.start => m.end = r.end,
            _ => merged.push((r.clone(), *l)),
        }
    }
    let lang_at = |i: usize| -> ProofLang {
        let k = merged.partition_point(|(r, _)| r.end <= i);
        merged.get(k).filter(|(r, _)| r.start <= i).map_or(ProofLang::En, |s| s.1)
    };
    let mut v: Vec<Issue> = words(text).into_iter().filter_map(|(a, b)| spelling_issue(text, a, b, lang_at(a), opts)).collect();
    // Thai text, whatever its run's language (no other language is written in Thai script).
    v.extend(th::check(text));
    if !grammar {
        v.sort_by_key(|i| (i.start, i.end));
        return v;
    }
    let mut langs: Vec<ProofLang> = merged.iter().map(|s| s.1).collect();
    let mut covered = 0;
    for (r, _) in &merged {
        if r.start > covered {
            break;
        }
        covered = covered.max(r.end);
    }
    if covered < text.len() || merged.is_empty() {
        langs.push(ProofLang::En);
    }
    langs.sort();
    langs.dedup();
    for lang in langs {
        v.extend(check_grammar_in_with(text, lang, &opts.grammar).into_iter().filter(|i| lang_at(i.start) == lang));
    }
    v.sort_by_key(|i| (i.start, i.end));
    v
}

/// Grammar issues in a paragraph of English text.
pub fn check_grammar(text: &str) -> Vec<Issue> {
    check_grammar_with(text, &GrammarRules::default())
}

/// [`check_grammar`] with only the rules Grammar Settings keeps on.
pub fn check_grammar_with(text: &str, rules: &GrammarRules) -> Vec<Issue> {
    let mut v = Vec::new();
    let ws = words(text);
    for pair in ws.windows(2) {
        let [(a0, b0), (a1, b1)] = pair else { continue };
        let (Some(w0), Some(w1), Some(gap)) = (text.get(*a0..*b0), text.get(*a1..*b1), text.get(*b0..*a1)) else { continue };
        if rules.repeated
            && gap.trim().is_empty()
            && w0.eq_ignore_ascii_case(w1)
            && w0.chars().all(char::is_alphabetic)
            && !matches!(w0.to_lowercase().as_str(), "had" | "that" | "bye" | "so")
        {
            v.push(Issue {
                start: *a0,
                end: *b1,
                kind: IssueKind::Grammar,
                message: format!("Repeated word: \"{w1}\""),
                suggestions: vec![w0.to_string()],
                lang: ProofLang::En,
            });
        }
        if rules.word_forms
            && gap == " "
            && (w0 == "a" || w0 == "A")
            && w1.chars().next().is_some_and(|c| "aeiouAEIOU".contains(c))
            && !starts_consonant_sound(w1)
        {
            v.push(Issue {
                start: *a0,
                end: *b0,
                kind: IssueKind::Grammar,
                message: "Use \"an\" before a vowel sound".into(),
                suggestions: vec![if w0 == "A" { "An" } else { "an" }.into()],
                lang: ProofLang::En,
            });
        }
        if rules.word_forms
            && gap == " "
            && (w0 == "an" || w0 == "An")
            && w1.chars().next().is_some_and(|c| c.is_alphabetic() && !"aeiouAEIOUhH".contains(c))
            && !w1.chars().all(|c| c.is_uppercase())
        {
            v.push(Issue {
                start: *a0,
                end: *b0,
                kind: IssueKind::Grammar,
                message: "Use \"a\" before a consonant sound".into(),
                suggestions: vec![if w0 == "An" { "A" } else { "a" }.into()],
                lang: ProofLang::En,
            });
        }
    }
    // Space before punctuation; doubled spaces.
    for (i, _) in text.match_indices(" ,").chain(text.match_indices(" .")).chain(text.match_indices(" ;")).filter(|_| rules.punctuation) {
        if text.get(i + 2..).is_some_and(|r| r.starts_with('.') || r.starts_with(',')) {
            continue; // "..." or numbers like " .5"
        }
        v.push(Issue {
            start: i,
            end: i + 2,
            kind: IssueKind::Grammar,
            message: "Remove the space before the punctuation".into(),
            suggestions: vec![text.get(i + 1..i + 2).unwrap_or("").to_string()],
            lang: ProofLang::En,
        });
    }
    for (i, _) in text.match_indices("  ").filter(|_| rules.spacing) {
        if i > 0 && text.get(..i).is_some_and(|t| t.ends_with(' ')) {
            continue;
        }
        v.push(Issue {
            start: i,
            end: i + 2,
            kind: IssueKind::Grammar,
            message: "Extra space".into(),
            suggestions: vec![" ".into()],
            lang: ProofLang::En,
        });
    }
    // Sentence start capital.
    let mut after_end = true;
    for (a, b) in &ws {
        let Some(w) = text.get(*a..*b) else { continue };
        if rules.capitalization && after_end && w.chars().next().is_some_and(char::is_lowercase) && w.chars().all(char::is_alphabetic) {
            let fixed: String = w.chars().next().map(|f| f.to_uppercase().chain(w.chars().skip(1)).collect()).unwrap_or_default();
            v.push(Issue {
                start: *a,
                end: *b,
                kind: IssueKind::Grammar,
                message: "Capitalize the first word of a sentence".into(),
                suggestions: vec![fixed],
                lang: ProofLang::En,
            });
        }
        let tail = text.get(*b..).unwrap_or("");
        let punctuation = tail.trim_start_matches(['"', '”', ')', '\'']);
        // Two or more dots are an ellipsis, not a full stop ending a sentence.
        // A Unicode ellipsis (U+2026) does not match sentence-ending punctuation either.
        after_end = matches!(punctuation.chars().next(), Some('.' | '!' | '?'))
            && !punctuation.starts_with("..")
            && punctuation.trim_start_matches(['.', '!', '?', '"', '”', ')']).starts_with(' ');
    }
    v.sort_by_key(|i| i.start);
    v
}

fn starts_consonant_sound(w: &str) -> bool {
    let l = w.to_lowercase();
    ["uni", "use", "usu", "eu", "one", "once", "ubiq", "uti", "ure", "uro"].iter().any(|p| l.starts_with(p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Thai typed against Latin with no space: the Latin word is spelled by itself, the Thai left
    /// to the Thai check.
    #[test]
    fn only_languages_with_a_dictionary_to_add_are_reported_missing() {
        for tag in [None, Some(""), Some("en-US"), Some("en-GB"), Some("th-TH"), Some("tlh"), Some("x"), Some("é")] {
            assert!(!missing_dictionary(tag), "{tag:?}");
        }
        // Whether these are installed depends on the computer.
        let installed = |l| installed_dictionaries().iter().any(|(at, path)| *at == l && path.is_some());
        for tag in ["pl-PL", "it-IT", "fr-FR", "de-DE"] {
            let lang = ProofLang::from_tag(Some(tag));
            assert_eq!(missing_dictionary(Some(tag)), !installed(lang), "{tag}");
            assert_eq!(missing_dictionary(Some(tag)), !installed(lang), "{tag}: kept");
        }
    }

    #[test]
    fn thai_glued_to_latin_is_two_words() {
        let spelling = |t: &str| -> Vec<String> {
            check_text(t, &[(0..t.len(), ProofLang::Th)])
                .into_iter()
                .filter(|i| i.kind == IssueKind::Spelling)
                .map(|i| t.get(i.start..i.end).unwrap_or("").to_string())
                .collect()
        };
        assert!(spelling("ส่งemailหาครู").is_empty(), "{:?}", spelling("ส่งemailหาครู"));
        assert!(spelling("ใช้Wordพิมพ์งาน").is_empty(), "{:?}", spelling("ใช้Wordพิมพ์งาน"));
        assert_eq!(spelling("ส่งemialหาครู"), ["emial"]);
    }

    /// The pack languages with rules of their own: messages in the language, the issue's own tag,
    /// and Grammar Settings turning each kind off.
    #[test]
    fn pack_languages_have_grammar_and_its_switches() {
        let off = GrammarRules { capitalization: false, repeated: false, word_forms: false, punctuation: false, spacing: false };
        for (tag, text, message, on) in [
            ("fr-FR", "Bonjour!", "Espace fine insécable", GrammarRules { punctuation: true, ..off }),
            ("fr-CA", "Je mange le le pain.", "Mot répété", GrammarRules { repeated: true, ..off }),
            ("fr-BE", "Il vient. elle part.", "Majuscule", GrammarRules { capitalization: true, ..off }),
            ("fr-FR", "Il sort de avoir faim.", "Élision", GrammarRules { word_forms: true, ..off }),
            ("es-MX", "Vienes mañana?", "Falta el signo", GrammarRules { punctuation: true, ..off }),
            ("es-ES", "La la casa.", "Palabra repetida", GrammarRules { repeated: true, ..off }),
            ("es-AR", "Una  casa.", "Espacio doble", GrammarRules { spacing: true, ..off }),
            ("id-ID", "anak anak pergi", "Kata berulang", GrammarRules { repeated: true, ..off }),
            ("id", "Dia  pergi", "Spasi ganda", GrammarRules { spacing: true, ..off }),
            ("gu-IN", "આ ઘર છે છે", "પુનરાવર્તિત", GrammarRules { repeated: true, ..off }),
            ("gu-IN", "અાકાશ", "સ્વર", GrammarRules { word_forms: true, ..off }),
            ("hi-IN", "यह सच है है।", "दोहराया", GrammarRules { repeated: true, ..off }),
            ("hi-IN", "यह  सच", "दोहरा रिक्त", GrammarRules { spacing: true, ..off }),
        ] {
            let lang = ProofLang::from_tag(Some(tag));
            assert!(has_grammar(lang), "{tag}");
            let issues = check_grammar_in_with(text, lang, &on);
            assert_eq!(issues.len(), 1, "{tag} {text}: {issues:?}");
            assert!(issues[0].message.starts_with(message) && issues[0].lang == lang, "{tag}: {issues:?}");
            let others = GrammarRules {
                capitalization: !on.capitalization,
                repeated: !on.repeated,
                word_forms: !on.word_forms,
                punctuation: !on.punctuation,
                spacing: !on.spacing,
            };
            assert!(check_grammar_in_with(text, lang, &others).is_empty(), "{tag} {text}");
        }
        assert!(check_grammar_in("Bonjour!", ProofLang::from_tag(Some("fr-CA"))).is_empty(), "Quebec writes no space there");
        assert!(check_grammar_in("घर घर", ProofLang::from_tag(Some("mr"))).is_empty() && !has_grammar(ProofLang::from_tag(Some("de"))));
    }

    /// What a pack's dictionary may lack: a user's word after an elision, `vos` forms in Uruguay, the
    /// other spelling of a nukta letter, and a joiner inside a word.
    #[test]
    fn pack_words_the_dictionary_spells_another_way() {
        let dict = |words: &str| spellbook::Dictionary::new("SET UTF-8\n", &format!("9\n{words}\n")).unwrap();
        let (uy, mx, hi) = (ProofLang::Pack("es-uy"), ProofLang::Pack("es-mx"), ProofLang::Pack("hi"));
        let es = dict("tener\nvenir");
        assert!(known_to_pack("tenés", uy, &es) && known_to_pack("Vení", uy, &es));
        assert!(!known_to_pack("tenés", mx, &es) && !known_to_pack("cantás", uy, &es));
        let devanagari = dict("\u{095B}मीन\nपरीक्षण");
        assert!(known_to_pack("ज\u{093C}मीन", hi, &devanagari));
        assert!(known_to_pack("परीक्\u{200D}षण", hi, &devanagari) && !known_to_pack("परीक्\u{200D}षणण", hi, &devanagari));
        let fr = dict("arbre");
        add_word("zxqmotfr");
        assert!(known_to_pack("l’zxqmotfr", ProofLang::Pack("fr-ca"), &fr) && !known_to_pack("chat'zxqmotfr", ProofLang::Pack("fr"), &fr));
        remove_word("zxqmotfr");
    }

    /// A joiner stays inside a word of any script but Thai, and never at its edge.
    #[test]
    fn joiners_are_inside_words() {
        let split = |t: &str| words(t).into_iter().map(|(a, b)| t.get(a..b).unwrap_or("").to_string()).collect::<Vec<_>>();
        assert_eq!(split("घर परीक्\u{200D}षण पानी।"), ["घर", "परीक्\u{200D}षण", "पानी"]);
        assert_eq!(split("می\u{200C}روم"), ["می\u{200C}روم"]);
        assert_eq!(split("\u{200D}ab\u{200C} c"), ["ab", "c"]);
        assert_eq!(split("ไทย\u{200D}ไทย"), ["ไทย", "ไทย"]);
        assert_eq!(split("ab\u{200D}ไทย"), ["ab", "ไทย"]);
    }

    #[test]
    fn dictionary_loads() {
        assert!(dict::Dictionary::en_us().len() > 100_000);
    }

    #[test]
    fn spelling() {
        for w in [
            "if",
            "we",
            "hello",
            "world",
            "running",
            "studios",
            "don't",
            "Thursday",
            "NASA",
            "2026",
            "co-operate",
            "unhappy",
            "colour",
            "it's",
            "stopped",
        ] {
            assert!(is_correct(w), "{w}");
        }
        for w in ["helo", "wrold", "sentense", "recieve"] {
            assert!(!is_correct(w), "{w}");
        }
        let s = suggest("recieve", 5);
        assert!(s.contains(&"receive".to_string()), "{s:?}");
        assert!(suggest("Wrold", 3).contains(&"World".to_string()));
    }

    /// Each English accepts its own spellings and flags the other dialect's, suggesting its own
    /// first, as Word does (WordCraft's test).
    #[test]
    fn english_dialects_flag_each_others_spellings() {
        let (us, gb, ca) = (ProofLang::En, ProofLang::EnGb, ProofLang::EnCa);
        // (word, right in en-US, right in en-CA, right in en-GB)
        let cases = [
            ("color", true, false, false),
            ("colour", false, true, true),
            ("colours", false, true, true),
            ("coloured", false, true, true),
            ("Colourful", false, true, true),
            ("colour's", false, true, true),
            ("honorable", true, false, false),
            ("neighbourhood", false, true, true),
            ("center", true, false, false),
            ("centre", false, true, true),
            ("centred", false, true, true),
            ("centring", false, true, true),
            ("centering", true, false, false),
            ("theater", true, false, false),
            ("theatre", true, true, true),
            ("organize", true, true, true),
            ("organise", false, false, true),
            ("organisation", false, false, true),
            ("organisations", false, false, true),
            ("realised", false, false, true),
            ("recognising", false, false, true),
            ("analyze", true, true, false),
            ("analyse", false, true, true),
            ("paralysed", false, true, true),
            ("defense", true, false, false),
            ("defence", false, true, true),
            ("licence", false, true, true),
            ("license", true, true, true),
            ("practise", false, true, true),
            ("traveled", true, false, false),
            ("travelled", true, true, true),
            ("catalog", true, false, false),
            ("catalogue", true, true, true),
            ("anaemia", false, true, true),
            ("anemia", true, true, false),
            ("tire", true, true, true),
            ("tyre", false, false, true),
            ("programme", false, true, true),
            ("program", true, true, true),
            ("meter", true, true, true),
            ("metre", false, true, true),
            ("plough", false, true, true),
            ("colour-blind", false, true, true),
            // Words spelled alike everywhere, and real misspellings, are unaffected.
            ("humorous", true, true, true),
            ("honorary", true, true, true),
            ("tour", true, true, true),
            ("four", true, true, true),
            ("programmed", true, true, true),
            ("colourr", false, false, false),
            ("colorr", false, false, false),
            ("organisationz", false, false, false),
        ];
        for (w, in_us, in_ca, in_gb) in cases {
            assert_eq!(is_correct_in(w, us), in_us, "en-US: {w}");
            assert_eq!(is_correct_in(w, ca), in_ca, "en-CA: {w}");
            assert_eq!(is_correct_in(w, gb), in_gb, "en-GB: {w}");
            assert_eq!(is_correct_for(w, Some("en-AU")), in_gb, "en-AU follows British spelling: {w}");
        }
        // The dialect's own spelling comes first, in the word's case.
        assert_eq!(suggest_in("colour", 5, us).first().map(String::as_str), Some("color"));
        assert_eq!(suggest_in("Colours", 5, us).first().map(String::as_str), Some("Colors"));
        assert_eq!(suggest_in("color", 5, gb).first().map(String::as_str), Some("colour"));
        assert_eq!(suggest_in("organisation", 5, us).first().map(String::as_str), Some("organization"));
        assert_eq!(suggest_in("organisation", 5, ca).first().map(String::as_str), Some("organization"));
        assert_eq!(suggest_in("analyze", 5, gb).first().map(String::as_str), Some("analyse"));
        assert_eq!(suggest_in("CENTER", 5, gb).first().map(String::as_str), Some("CENTRE"));
        assert_eq!(suggest_in("colour's", 5, us).first().map(String::as_str), Some("color's"));
        assert_eq!(suggest_in("colour-blind", 5, us).first().map(String::as_str), Some("color-blind"));
        // Shared suggestions come in the dialect's spelling, never the other one's.
        let gb_sugg = suggest_in("colouur", 8, gb);
        assert!(gb_sugg.contains(&"colour".to_string()) && !gb_sugg.contains(&"color".to_string()), "{gb_sugg:?}");
        let us_sugg = suggest_in("colouur", 8, us);
        assert!(us_sugg.contains(&"color".to_string()) && !us_sugg.contains(&"colour".to_string()), "{us_sugg:?}");
        // A word in the user dictionary is right in every English.
        add_word("zzcolourzz");
        assert!(is_correct_in("zzcolourzz", us));
        // Issues carry the dialect, so suggestions on demand come from the same one.
        let issues = check_text("The color is nice.", &[(0..18, gb)]);
        assert_eq!(issues.len(), 1, "{issues:?}");
        assert_eq!((issues[0].lang, &"The color is nice."[issues[0].start..issues[0].end]), (gb, "color"));
        let grammar = check_text("the colour is nice.", &[(0..19, gb)]);
        assert!(grammar.iter().any(|i| i.kind == IssueKind::Grammar && i.lang == gb), "{grammar:?}");
        assert_eq!(suggest_in("COLOUR", 5, us).first().map(String::as_str), Some("COLOR"));
        // Latin words in Thai text have no English of their own: both spellings are right.
        assert!(is_correct_in("colour", ProofLang::Th) && is_correct_in("color", ProofLang::Th));
        // Grammar issues keep the text's English.
        assert!(check_grammar_in("This is is fine.", gb).iter().any(|i| i.lang == gb));
    }

    /// #1694: `-ically` adverbs come from their `-ic` adjective (specific → specifically).
    #[test]
    fn ically_adverbs_are_known() {
        for w in ["specifically", "scientifically", "automatically", "dramatically", "Specifically"] {
            assert!(is_correct(w), "{w}");
        }
        for w in ["specificaly", "specifcally", "zzzically"] {
            assert!(!is_correct(w), "{w}");
        }
    }

    /// #1694 review: only `-ic` adjectives take `-ally`; other known words (dictionary or
    /// supplement) don't.
    #[test]
    fn non_ic_words_do_not_take_ally() {
        for (base, wrong) in [("desktop", "desktopally"), ("house", "houseally"), ("final", "finalally"), ("green", "greenally")] {
            assert!(is_correct(base), "{base}");
            assert!(!is_correct(wrong), "{wrong}");
        }
    }

    /// #520: common modern words (and their inflections) are known; misspellings still flagged.
    #[test]
    fn common_modern_words() {
        for w in [
            "desktop",
            "Desktops",
            "laptop",
            "download",
            "downloaded",
            "uploading",
            "email",
            "emailing",
            "website",
            "online",
            "offline",
            "smartphones",
            "login",
            "username",
            "spreadsheet",
            "database",
            "screenshots",
            "blogging",
            "inbox",
            "workplace",
            "uploader",
        ] {
            assert!(is_correct(w), "{w}");
        }
        for w in ["dekstop", "laptp", "dowload", "spreadshet"] {
            assert!(!is_correct(w), "{w}");
        }
        assert!(suggest("dekstop", 5).contains(&"desktop".to_string()), "{:?}", suggest("dekstop", 5));
        assert!(check_spelling("My desktop and laptop download email online.").is_empty());
    }

    /// The supplement stays a sorted list of lowercase base forms.
    #[test]
    fn supplement_is_sorted_lowercase() {
        let words: Vec<&str> = EXTRA_EN.lines().filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        assert!(words.len() > 100);
        assert!(words.windows(2).all(|p| p[0] < p[1]), "not sorted / duplicate");
        assert!(words.iter().all(|w| w.chars().all(|c| c.is_lowercase() || c == '\'' || c == '-')), "not lowercase");
    }

    #[test]
    fn spelling_issues_in_text() {
        let t = "This sentense has a mispelled word, see https://example.com/xyzq.";
        let v = check_spelling(t);
        let bad: Vec<&str> = v.iter().map(|i| &t[i.start..i.end]).collect();
        assert_eq!(bad, vec!["sentense", "mispelled"]);
    }

    #[test]
    fn grammar_issues() {
        let t = "this is is a apple , and an car.  Done";
        let v = check_grammar(t);
        let msgs: Vec<&str> = v.iter().map(|i| i.message.as_str()).collect();
        assert!(msgs.iter().any(|m| m.contains("Repeated")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("\"an\"")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("\"a\" before")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("space before")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("Capitalize")), "{msgs:?}");
        assert!(msgs.iter().any(|m| m.contains("Extra space")), "{msgs:?}");
        assert!(check_grammar("A university is an hour away.").is_empty(), "{:?}", check_grammar("A university is an hour away."));
    }

    #[test]
    fn ellipses_do_not_start_sentences() {
        for text in [
            "I saw... a figure right outside.",
            "I saw… a figure right outside.",
            "I saw.... a figure right outside.",
            "I saw... \"a figure\" right outside.",
            "I saw… “a figure” right outside.",
        ] {
            let capitals: Vec<_> =
                check_grammar(text).into_iter().filter(|issue| issue.message == "Capitalize the first word of a sentence").collect();
            assert!(capitals.is_empty(), "{text}: {capitals:?}");
        }

        for text in ["I saw. a figure.", "I saw! a figure.", "I saw? a figure.", "I saw.\" a figure."] {
            let capitals: Vec<_> =
                check_grammar(text).into_iter().filter(|issue| issue.message == "Capitalize the first word of a sentence").collect();
            assert_eq!(capitals.len(), 1, "{text}: {capitals:?}");
            assert_eq!(capitals[0].suggestions, ["A"], "{text}");
        }
    }

    #[test]
    fn user_dictionary_works() {
        assert!(!is_correct("zxqdocfourmey"));
        add_word("zxqdocfourmey");
        assert!(is_correct("zxqdocfourmey"));
    }

    /// Ignore All accepts a word in every language, and the user dictionary, which is saved, stays
    /// as it was.
    #[test]
    fn an_ignored_word_is_accepted_and_not_in_the_dictionary() {
        assert!(!is_correct("zxqignoredonly"));
        let generation = dictionary_generation();
        ignore_word("Zxqignoredonly");
        assert!(is_correct("zxqignoredonly") && is_correct("Zxqignoredonly"));
        assert!(dictionary_generation() > generation, "what was marked is checked again");
        assert!(!user_dictionary().contains(&"zxqignoredonly".to_string()));
        assert!(!remove_word("zxqignoredonly"), "it is no word of the dictionary");
    }

    /// #100: runs are proofed when their language has a dictionary (the default language too)
    /// and skipped otherwise.
    #[test]
    fn dictionary_lang_tags() {
        for l in [None, Some(""), Some("  "), Some("en"), Some("en-US"), Some("en-GB"), Some("EN-us"), Some("en_US")] {
            assert!(has_dictionary(l), "{l:?}");
        }
        for l in [Some("lt-LT"), Some("fr-FR"), Some("de"), Some("uk"), Some("es"), Some("-US"), Some("e")] {
            assert!(!has_dictionary(l), "{l:?}");
        }
        // The gate follows the dictionaries, not English: every proofed language is proofed.
        for d in ProofLang::PROOFED.map(ProofLang::code) {
            assert!(has_dictionary(Some(d)), "{d}");
            assert!(has_dictionary(Some(&format!("{}-XX", d.to_ascii_uppercase()))), "{d}");
        }
    }

    /// #100: runs in a language without a dictionary are never flagged; English still is.
    #[test]
    fn non_english_words_are_not_flagged() {
        for w in ["ąžuolas", "élève", "über", "labas", "bonjour"] {
            assert!(is_correct_for(w, Some("lt-LT")), "{w}");
            assert!(is_correct_for(w, Some("fr-FR")), "{w}");
        }
        assert!(!is_correct_for("helo", Some("en-US")), "English typos still flagged");
        assert!(!is_correct_for("helo", None), "default language still proofed");
        assert!(is_correct_for("hello", Some("en-US")));
    }

    /// File › Options › Proofing (#485): each "Ignore" choice turned off makes those words count.
    #[test]
    fn ignore_options_decide_what_is_checked() {
        let t = "SENTENSE helo2 www.exampel.org";
        let bad = |o: Options| check_spelling_with(t, &o).iter().map(|i| t[i.start..i.end].to_string()).collect::<Vec<_>>();
        assert!(bad(Options::default()).is_empty(), "Word's defaults skip all three");
        let all = Options { ignore_uppercase: false, ignore_numbers: false, ignore_internet: false, ..Options::default() };
        assert_eq!(bad(all), ["SENTENSE", "helo2", "www", "exampel"]);
        assert_eq!(bad(Options { ignore_uppercase: false, ..Options::default() }), ["SENTENSE"]);
        assert!(is_correct_with("NASA", &all), "capitals that are a word stay correct");
    }

    #[test]
    fn hyphenation() {
        let l = hyphen::Limits::default();
        assert!(hyphen::hyphenate_word("hyphenation", &l).matches('-').count() >= 2);
    }

    fn flagged(t: &str, v: &[Issue]) -> Vec<String> {
        v.iter().filter(|i| i.kind == IssueKind::Spelling).map(|i| t[i.start..i.end].to_string()).collect()
    }

    #[test]
    fn each_language_uses_its_own_tools() {
        pl::test_dict::install();
        let pl = "Zażółć gęślą jaźń, chrząszcz brzmi w trzcinie.";
        assert!(check_spelling_in(pl, ProofLang::Pl).is_empty(), "{:?}", check_spelling_in(pl, ProofLang::Pl));
        assert!(check_spelling_in(pl, ProofLang::En).len() >= 3, "Polish words are English misspellings");
        assert!(check_spelling_in("Nous écrivons en français.", ProofLang::Other).is_empty());
        assert!(check_grammar_in("this is is wrong", ProofLang::Other).is_empty());
        assert!(is_correct_in("anything", ProofLang::Other) && suggest_in("xyzzy", 5, ProofLang::Other).is_empty());
        let v = check_spelling_in("Płynie żeka.", ProofLang::Pl);
        assert_eq!(flagged("Płynie żeka.", &v), ["żeka"]);
        assert_eq!((v[0].lang, v[0].message.as_str()), (ProofLang::Pl, "Możliwy błąd pisowni"));
        assert!(suggest_in("żeka", 5, ProofLang::Pl).contains(&"rzeka".to_string()));
        assert!(suggest_in("recieve", 5, ProofLang::En).contains(&"receive".to_string()));
        // Polish grammar speaks Polish and has no English a/an rule.
        let g = check_grammar_in("Wiem że to jest a apple.", ProofLang::Pl);
        assert!(g.iter().any(|i| i.message == "Brak przecinka przed „że”"), "{g:?}");
        assert!(!g.iter().any(|i| i.message.contains("\"an\"")), "{g:?}");
    }

    #[test]
    fn mixed_language_paragraphs_check_each_run_in_its_language() {
        pl::test_dict::install();
        // A Polish paragraph quoting English: English spelling and rules inside the quote only.
        let t = "Napisał „the quick brown fox is is here” i poszedł spać, bo żeka wylała.";
        let (a, b) = (t.find("the").unwrap(), t.find('”').unwrap());
        let spans = [(0..a, ProofLang::Pl), (a..b, ProofLang::En), (b..t.len(), ProofLang::Pl)];
        let v = check_text(t, &spans);
        assert_eq!(flagged(t, &v), ["żeka"], "{v:?}");
        let rep = v.iter().find(|i| i.kind == IssueKind::Grammar).unwrap();
        assert_eq!((rep.lang, rep.message.as_str()), (ProofLang::En, "Repeated word: \"is\""), "{v:?}");
        // The English rules don't run over the Polish text (no "Capitalize" for the lower-case
        // Polish words), and the Polish rules don't run over the English quote.
        assert!(v.iter().all(|i| i.lang == ProofLang::Pl || (a..b).contains(&i.start)), "{v:?}");
        // Text outside every span is English; no spans at all is English.
        assert_eq!(flagged("helo świat", &check_text("helo świat", &[])), ["helo", "świat"]);
        assert_eq!(flagged("helo świat", &check_text("helo świat", &[(5..12, ProofLang::Pl)])), ["helo"]);
        // A language without tools: nothing flagged there.
        assert!(check_text("Bonjour mes amis", &[(0..16, ProofLang::Other)]).is_empty());
    }

    proptest::proptest! {
        #[test]
        fn never_panics(s in "\\PC{0,80}") {
            let _ = check_spelling(&s);
            let _ = check_grammar(&s);
            let _ = suggest(&s, 3);
            let _ = has_dictionary(Some(&s));
            let _ = is_correct_for(&s, Some(&s));
            let _ = hyphen::hyphen_points(&s, &hyphen::Limits::default());
            for lang in [ProofLang::En, ProofLang::Pl, ProofLang::Other] {
                let _ = check_spelling_in(&s, lang);
                let _ = check_grammar_in(&s, lang);
                let _ = is_correct_in(&s, lang);
                let _ = hyphen::hyphen_points_in(&s, &hyphen::Limits::default(), lang);
            }
            let _ = lang::normalize_tag(&s);
            let _ = ProofLang::from_tag(Some(&s));
        }

        #[test]
        fn polish_suggestions_never_panic(s in "[a-ząćęłńóśźżA-ZĄĆĘŁŃÓŚŹŻ'’ -]{0,14}") {
            let _ = suggest_in(&s, 4, ProofLang::Pl);
        }

        #[test]
        fn mixed_spans_never_panic(s in "\\PC{0,60}", cuts in proptest::collection::vec((0usize..80, 0usize..80, 0u8..3), 0..6)) {
            let langs = [ProofLang::En, ProofLang::Pl, ProofLang::Other];
            let spans: Vec<(Range<usize>, ProofLang)> = cuts.iter().map(|&(a, b, l)| (a.min(b)..a.max(b), langs[l as usize % 3])).collect();
            for i in check_text(&s, &spans) {
                proptest::prop_assert!(i.start <= i.end && i.end <= s.len());
            }
        }
    }
}
