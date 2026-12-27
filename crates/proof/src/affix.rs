//! Hunspell-style affix dictionaries — the subset the SJP.PL Polish dictionary (`pl_PL`) uses.
//!
//! A word is correct when it is a stem, a stem with one suffix, a stem with one prefix, or a stem
//! with a prefix and a suffix that both allow cross products; each rule applies only to stems
//! carrying its flag and ending (suffixes) or starting (prefixes) as its condition says. Highly
//! inflected languages store millions of forms this way in a few hundred thousand stems: the
//! Polish dictionary's ~350k stems and ~7,500 rules accept ~4.5 million forms.
//!
//! The rules and stems come from a Hunspell `.aff`/`.dic` pair ([`AffixDict::from_hunspell`]),
//! read at runtime from the dictionaries installed on the system ([`crate::hunspell`]). They can
//! also be stored in Doc4Me's compact format ([`AffixDict::to_bytes`]): the rules as text
//! lines and the stems front-coded, raw-deflated together (the Polish dictionary is under 1 MB).
//!
//! Supported: flags of every `FLAG` type (one character, `UTF-8`, `long`, `num`; at most 128
//! distinct), `AF` flag aliases, `PFX`/`SFX` with strip, append and condition (`.`, letters,
//! `[abc]`, `[^abc]`), cross products, one continuation class (a suffix on a suffix, or a prefix
//! a suffix allows), `FORBIDDENWORD`, `NEEDAFFIX`, and the suggestion tables `TRY`, `MAP` and
//! `REP`. Rejected: compounding and the other directives that change which words are correct.
//!
//! Lookups never panic and never allocate per probe: stems sit in one string, found through an
//! open-addressing hash table.

use std::collections::HashMap;
use std::hash::Hasher;

use crate::patterns::{FxHasher, FxMap};

const MAGIC: &str = "WCAFF1";
/// Longest word (in bytes) looked up; longer input is never a dictionary word.
pub const MAX_WORD_BYTES: usize = 120;
/// Empty slot in the stem hash table.
const EMPTY: u32 = u32::MAX;

/// Directives that change which words are correct in ways this engine doesn't implement.
const UNSUPPORTED: &[&str] = &[
    "CHECKSHARPS",
    "CIRCUMFIX",
    "COMPLEXPREFIXES",
    "COMPOUNDBEGIN",
    "COMPOUNDEND",
    "COMPOUNDFLAG",
    "COMPOUNDMIDDLE",
    "COMPOUNDMIN",
    "COMPOUNDPERMITFLAG",
    "COMPOUNDRULE",
    "FULLSTRIP",
    "ICONV",
    "IGNORE",
    "KEEPCASE",
    "LEMMA_PRESENT",
    "OCONV",
    "ONLYINCOMPOUND",
    "SUBSTANDARD",
];

/// One character class of a rule's condition.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Cond {
    Any,
    Char(char),
    Set { negated: bool, chars: Box<[char]> },
}

impl Cond {
    fn matches(&self, c: char) -> bool {
        match self {
            Cond::Any => true,
            Cond::Char(x) => *x == c,
            Cond::Set { negated, chars } => chars.contains(&c) != *negated,
        }
    }
}

/// Parse a Hunspell condition (`.`, `[^i]e`, `[km]anie`…).
fn parse_cond(text: &str) -> Result<Box<[Cond]>, String> {
    if text == "." {
        return Ok(Box::new([]));
    }
    let mut out = Vec::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '.' => out.push(Cond::Any),
            '[' => {
                let mut set = Vec::new();
                let mut negated = false;
                let mut closed = false;
                let mut first = true;
                for d in chars.by_ref() {
                    if d == ']' {
                        closed = true;
                        break;
                    }
                    if first && d == '^' {
                        negated = true;
                    } else {
                        set.push(d);
                    }
                    first = false;
                }
                if !closed {
                    return Err(format!("unclosed `[` in condition `{text}`"));
                }
                out.push(Cond::Set { negated, chars: set.into_boxed_slice() });
            }
            ']' => return Err(format!("stray `]` in condition `{text}`")),
            c => out.push(Cond::Char(c)),
        }
    }
    Ok(out.into_boxed_slice())
}

/// One prefix or suffix rule.
#[derive(Clone, Debug)]
struct Rule {
    /// Bit of the rule's flag in the stems' flag masks.
    bit: u128,
    /// Flags of the form this rule makes (its continuation class): the affixes it takes in turn.
    cont: u128,
    flag: char,
    cross: bool,
    strip: Box<str>,
    add: Box<str>,
    cond: Box<[Cond]>,
    cond_text: Box<str>,
}

impl Rule {
    /// Does `root` end (suffix rule) or start (prefix rule) as the condition says?
    fn cond_matches(&self, root: &str, suffix: bool) -> bool {
        if self.cond.is_empty() {
            return true;
        }
        if suffix {
            let mut it = root.chars().rev();
            self.cond.iter().rev().all(|c| it.next().is_some_and(|x| c.matches(x)))
        } else {
            let mut it = root.chars();
            self.cond.iter().all(|c| it.next().is_some_and(|x| c.matches(x)))
        }
    }
}

/// Suffix rules sharing an appended string and a stripped one: one stem lookup serves them all.
#[derive(Clone, Debug, Default)]
struct SfxGroup {
    strip: Box<str>,
    rules: Vec<u32>,
}

/// A stem list with affix rules (see the module docs).
#[derive(Clone, Debug, Default)]
pub struct AffixDict {
    /// All stems, concatenated, sorted by bytes.
    words: String,
    offs: Vec<u32>,
    /// Per stem: index into `sets`.
    flags: Vec<u16>,
    /// Distinct flag masks.
    sets: Vec<u128>,
    /// Open-addressing hash table of stem indices (`EMPTY` = free).
    table: Vec<u32>,
    /// Flag char of each bit.
    flag_chars: Vec<char>,
    prefixes: Vec<Rule>,
    suffixes: Vec<Rule>,
    /// Appended string → groups of suffix rules by stripped string.
    sfx_index: FxMap<Box<str>, Vec<SfxGroup>>,
    /// Longest appended suffix, in chars.
    max_sfx_chars: usize,
    try_chars: String,
    key: String,
    map: Vec<Vec<char>>,
    rep: Vec<(String, String)>,
    /// Provenance and licence lines, kept through [`AffixDict::to_bytes`].
    comments: Vec<String>,
    /// Bits of the `FORBIDDENWORD` and `NEEDAFFIX` flags (0: none).
    forbidden: u128,
    need_affix: u128,
    /// Every flag a suffix rule's continuation class names (0: no suffix takes another affix).
    any_cont: u128,
}

/// Most distinct flags (each is a bit of a mask).
const MAX_FLAGS: usize = 128;
/// Most inner suffixes looked for under one word's outer ones.
const MAX_TWOFOLD: usize = 256;
/// Most forms listed of one stem.
const MAX_FORMS: usize = 20_000;
/// Most `AF` flag aliases kept.
const MAX_ALIASES: usize = 100_000;

/// How a dictionary writes its flags (`FLAG`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum FlagKind {
    /// One character each.
    #[default]
    Char,
    /// Two characters each.
    Long,
    /// Numbers separated by commas.
    Num,
}

/// Reads flag fields, each flag as one character: its own where a flag is a character, else one
/// given out as flags are met.
#[derive(Default)]
struct Flags {
    kind: FlagKind,
    /// The characters standing for `long` and `num` flags, by the flag's text.
    names: HashMap<String, char>,
    /// `AF`: a flag field that is a number names one of these fields.
    aliases: Vec<String>,
}

impl Flags {
    fn named(&mut self, name: &str) -> Option<char> {
        if let Some(c) = self.names.get(name) {
            return Some(*c);
        }
        // The private use area: more characters than flags are ever accepted.
        let c = u32::try_from(self.names.len()).ok().and_then(|n| char::from_u32(0xE000u32.checked_add(n)?)).filter(|c| *c <= '\u{F8FF}')?;
        self.names.insert(name.to_string(), c);
        Some(c)
    }

    /// The flags of a field. An unreadable part of it, and one past the most flags, is left out.
    fn read(&mut self, field: &str) -> String {
        match self.kind {
            FlagKind::Char => field.to_string(),
            FlagKind::Long => {
                let chars: Vec<char> = field.chars().collect();
                chars.chunks(2).filter_map(|c| self.named(&c.iter().collect::<String>())).collect()
            }
            FlagKind::Num => field.split(',').filter_map(|n| n.trim().parse::<u32>().ok()).filter_map(|n| self.named(&n.to_string())).collect(),
        }
    }

    /// [`Self::read`] for a word's or an affix's flags, which may be the number of an alias.
    fn read_class(&mut self, field: &str) -> String {
        if self.aliases.is_empty() {
            return self.read(field);
        }
        let alias = field.parse::<usize>().ok().and_then(|n| self.aliases.get(n.checked_sub(1)?)).cloned();
        alias.unwrap_or_default()
    }
}

fn hash_str(s: &str) -> u64 {
    let mut h = FxHasher::default();
    h.write(s.as_bytes());
    h.finish()
}

/// Letter case of a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Casing {
    /// No capitals (`kot`).
    Lower,
    /// First letter capital, no other (`Kot`).
    Initial,
    /// Every cased letter a capital, at least two (`KOT`).
    Upper,
    /// Anything else (`McDonald`, `kOT`).
    Mixed,
}

/// The casing of `w`.
pub fn casing(w: &str) -> Casing {
    let (mut upper, mut lower, mut first_upper) = (0usize, 0usize, false);
    for (i, c) in w.chars().enumerate() {
        if c.is_uppercase() {
            upper += 1;
            if i == 0 {
                first_upper = true;
            }
        } else if c.is_lowercase() {
            lower += 1;
        }
    }
    if upper == 0 {
        Casing::Lower
    } else if upper == 1 && first_upper {
        Casing::Initial
    } else if lower == 0 {
        Casing::Upper
    } else {
        Casing::Mixed
    }
}

/// `w` with its first letter a capital.
pub fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A rule as read: flag, cross products, strip, append, condition, continuation class.
type RawRule = (char, bool, String, String, String, String);

/// `forbidden/AB` as written in an affix's append field: the text and its flags.
fn split_class(add: &str) -> (&str, &str) {
    add.split_once('/').unwrap_or((add, ""))
}

/// Parsed rules and tables, shared by the Hunspell reader and the compact format.
#[derive(Default)]
struct Rules {
    prefixes: Vec<RawRule>,
    suffixes: Vec<RawRule>,
    flags: Flags,
    /// Flags of `FORBIDDENWORD` and `NEEDAFFIX`.
    forbidden: String,
    need_affix: String,
    try_chars: String,
    key: String,
    map: Vec<Vec<char>>,
    rep: Vec<(String, String)>,
}

/// `0` means empty in Hunspell's strip and append fields.
fn zero_empty(s: &str) -> String {
    if s == "0" { String::new() } else { s.to_string() }
}

/// Read Hunspell `.aff` text (already decoded to UTF-8).
/// Most distinct `TRY` characters kept; a hostile `.aff` could otherwise make every suggestion
/// round cost time and memory proportional to the file size (WordCraft #3981).
const MAX_TRY_CHARS: usize = 128;

/// Keeps the first [`MAX_TRY_CHARS`] distinct characters of a `TRY` value, in order.
fn cap_try(s: &str) -> String {
    let mut out = String::new();
    let mut n = 0;
    for c in s.chars() {
        if n >= MAX_TRY_CHARS {
            break;
        }
        if !out.contains(c) {
            out.push(c);
            n += 1;
        }
    }
    out
}

fn parse_aff(aff: &str) -> Result<Rules, String> {
    let mut r = Rules::default();
    let mut cross: HashMap<(bool, char), bool> = HashMap::new();
    let mut map_header = false;
    let mut rep_header = false;
    let mut alias_header = false;
    for (n, line) in aff.lines().enumerate() {
        let f: Vec<&str> = line.split_whitespace().collect();
        let Some(&dir) = f.first() else { continue };
        if dir.starts_with('#') {
            continue;
        }
        let at = |k: usize| f.get(k).copied().unwrap_or("");
        match dir {
            "KEY" => r.key = at(1).to_string(),
            "SET" | "LANG" | "NAME" | "VERSION" | "HOME" | "WORDCHARS" | "MAXNGRAMSUGS" | "MAXDIFF" | "ONLYMAXDIFF" | "NOSPLITSUGS"
            | "SUGSWITHDOTS" | "NOSUGGEST" | "WARN" | "FORBIDWARN" | "MAXCPDSUGS" => {}
            // `UTF-8` is the default written out: the text is decoded already.
            "FLAG" => {
                r.flags.kind = match at(1).to_ascii_lowercase().as_str() {
                    "utf-8" | "utf8" => FlagKind::Char,
                    "long" => FlagKind::Long,
                    "num" => FlagKind::Num,
                    other => return Err(format!("line {}: FLAG {other} is not supported", n + 1)),
                }
            }
            "FORBIDDENWORD" => r.forbidden = r.flags.read(at(1)),
            "NEEDAFFIX" | "PSEUDOROOT" => r.need_affix = r.flags.read(at(1)),
            "AF" => {
                if !alias_header && at(1).parse::<usize>().is_ok() {
                    alias_header = true;
                } else if r.flags.aliases.len() < MAX_ALIASES {
                    let flags = r.flags.read(at(1));
                    r.flags.aliases.push(flags);
                }
            }
            "TRY" => r.try_chars = cap_try(at(1)),
            "MAP" => {
                if !map_header && at(1).parse::<usize>().is_ok() {
                    map_header = true;
                } else if !at(1).contains('(') {
                    r.map.push(at(1).chars().collect());
                }
            }
            "REP" => {
                if !rep_header && f.len() == 2 && at(1).parse::<usize>().is_ok() {
                    rep_header = true;
                } else if f.len() >= 3 {
                    r.rep.push((at(1).replace('_', " "), at(2).replace('_', " ")));
                }
            }
            "PFX" | "SFX" => {
                let suffix = dir == "SFX";
                let flag_field = r.flags.read(at(1));
                let mut flag_chars = flag_field.chars();
                let (Some(flag), None) = (flag_chars.next(), flag_chars.next()) else {
                    return Err(format!("line {}: `{}` is not one flag", n + 1, at(1)));
                };
                let is_header = f.len() == 4 && matches!(at(2), "Y" | "N") && at(3).parse::<usize>().is_ok() && !cross.contains_key(&(suffix, flag));
                if is_header {
                    cross.insert((suffix, flag), at(2) == "Y");
                    continue;
                }
                if f.len() < 4 {
                    return Err(format!("line {}: short affix rule", n + 1));
                }
                let (add, class) = split_class(at(3));
                let class = if class.is_empty() { String::new() } else { r.flags.read_class(class) };
                let cond = if f.len() >= 5 { at(4) } else { "." };
                parse_cond(cond).map_err(|e| format!("line {}: {e}", n + 1))?;
                let c = cross.get(&(suffix, flag)).copied().unwrap_or(false);
                let rule = (flag, c, zero_empty(at(2)), zero_empty(add), cond.to_string(), class);
                if suffix {
                    r.suffixes.push(rule);
                } else {
                    r.prefixes.push(rule);
                }
            }
            d if UNSUPPORTED.contains(&d) => return Err(format!("line {}: {d} is not supported", n + 1)),
            _ => {}
        }
    }
    Ok(r)
}

impl AffixDict {
    /// Build from Hunspell `.aff` and `.dic` text (decoded to UTF-8; the `.dic` count line and
    /// morphological fields are ignored). `comments` (provenance, licence) are kept with the data.
    pub fn from_hunspell(aff: &str, dic: &str, comments: &[&str]) -> Result<AffixDict, String> {
        let mut rules = parse_aff(aff)?;
        let mut stems: Vec<(String, String)> = Vec::new();
        for (n, line) in dic.lines().enumerate() {
            let Some(tok) = line.split_whitespace().next() else { continue };
            if n == 0 && tok.parse::<usize>().is_ok() {
                continue;
            }
            // `\/` is a literal slash in a word; the first plain `/` starts the flags.
            let mut word = String::new();
            let mut flags = String::new();
            let mut chars = tok.chars().peekable();
            let mut in_flags = false;
            while let Some(c) = chars.next() {
                if in_flags {
                    flags.push(c);
                } else if c == '\\' && chars.peek() == Some(&'/') {
                    word.push('/');
                    chars.next();
                } else if c == '/' {
                    in_flags = true;
                } else {
                    word.push(c);
                }
            }
            if word.is_empty() || word.len() > MAX_WORD_BYTES || word.contains(['\n', '/']) {
                continue;
            }
            let flags = if flags.is_empty() { flags } else { rules.flags.read_class(&flags) };
            stems.push((word, flags));
        }
        AffixDict::build(rules, stems, comments.iter().map(|s| s.to_string()).collect())
    }

    fn build(rules: Rules, mut stems: Vec<(String, String)>, comments: Vec<String>) -> Result<AffixDict, String> {
        // Flags: every one a rule or a stem uses gets a bit.
        let mut flag_chars: Vec<char> = rules.prefixes.iter().chain(&rules.suffixes).map(|r| r.0).collect();
        flag_chars.extend(rules.prefixes.iter().chain(&rules.suffixes).flat_map(|r| r.5.chars()));
        flag_chars.extend(rules.forbidden.chars().chain(rules.need_affix.chars()));
        // Sorted and deduplicated as they come: a hostile file could name one flag a million times.
        flag_chars.sort_unstable();
        flag_chars.dedup();
        let used: std::collections::BTreeSet<char> = stems.iter().flat_map(|s| s.1.chars()).collect();
        flag_chars.extend(used);
        flag_chars.sort_unstable();
        flag_chars.dedup();
        if flag_chars.len() > MAX_FLAGS {
            return Err(format!("{} distinct flags; at most {MAX_FLAGS} are supported", flag_chars.len()));
        }
        let bit_of = |c: char| flag_chars.binary_search(&c).map_or(0, |i| 1u128 << i);
        let mask_of = |s: &str| s.chars().map(bit_of).fold(0u128, |a, b| a | b);
        // Stems sorted by bytes; homonyms (the same word twice) are merged.
        stems.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        let mut d = AffixDict {
            words: String::with_capacity(stems.iter().map(|s| s.0.len()).sum()),
            offs: Vec::with_capacity(stems.len() + 1),
            flag_chars: flag_chars.clone(),
            try_chars: rules.try_chars,
            key: rules.key,
            map: rules.map,
            rep: rules.rep,
            comments,
            forbidden: mask_of(&rules.forbidden),
            need_affix: mask_of(&rules.need_affix),
            ..AffixDict::default()
        };
        d.offs.push(0);
        let mut set_ids: HashMap<u128, u16> = HashMap::new();
        let mut i = 0;
        while i < stems.len() {
            let Some((word, _)) = stems.get(i) else { break };
            let mut mask = 0u128;
            let mut j = i;
            while let Some((w, f)) = stems.get(j)
                && w == word
            {
                mask |= mask_of(f);
                j += 1;
            }
            let next_id = u16::try_from(d.sets.len()).map_err(|_| "too many distinct flag sets".to_string())?;
            let id = *set_ids.entry(mask).or_insert(next_id);
            if usize::from(id) == d.sets.len() {
                d.sets.push(mask);
            }
            d.words.push_str(word);
            d.offs.push(u32::try_from(d.words.len()).map_err(|_| "stems too large".to_string())?);
            d.flags.push(id);
            i = j;
        }
        let mk = |(flag, cross, strip, add, cond, class): RawRule| -> Result<Rule, String> {
            Ok(Rule {
                bit: bit_of(flag),
                cont: mask_of(&class),
                flag,
                cross,
                strip: strip.into(),
                add: add.into(),
                cond: parse_cond(&cond)?,
                cond_text: cond.into(),
            })
        };
        d.prefixes = rules.prefixes.into_iter().map(mk).collect::<Result<_, _>>()?;
        d.suffixes = rules.suffixes.into_iter().map(mk).collect::<Result<_, _>>()?;
        d.index();
        Ok(d)
    }

    /// Build the suffix index and the stem hash table.
    fn index(&mut self) {
        let mut idx: FxMap<Box<str>, Vec<SfxGroup>> = FxMap::default();
        // Each (append, strip) group found by hash, not by scanning the append's groups: many
        // strips for one append made building quadratic (WordCraft #3613, finding 6).
        let mut at: FxMap<(Box<str>, Box<str>), usize> = FxMap::default();
        for (i, r) in self.suffixes.iter().enumerate() {
            let groups = idx.entry(r.add.clone()).or_default();
            let Ok(i) = u32::try_from(i) else { break };
            match at.get(&(r.add.clone(), r.strip.clone())).and_then(|&k| groups.get_mut(k)) {
                Some(g) => g.rules.push(i),
                None => {
                    at.insert((r.add.clone(), r.strip.clone()), groups.len());
                    groups.push(SfxGroup { strip: r.strip.clone(), rules: vec![i] });
                }
            }
        }
        self.max_sfx_chars = self.suffixes.iter().map(|r| r.add.chars().count()).max().unwrap_or(0);
        self.sfx_index = idx;
        self.any_cont = self.suffixes.iter().fold(0, |a, r| a | r.cont);
        let n = self.len();
        let size = (n.max(1) * 2).next_power_of_two();
        let mut table = vec![EMPTY; size];
        let mask = size - 1;
        for i in 0..n {
            let Some(w) = self.word(i) else { continue };
            let mut slot = hash_str(w) as usize & mask;
            while table.get(slot).is_some_and(|&t| t != EMPTY) {
                slot = (slot + 1) & mask;
            }
            if let (Some(t), Ok(i)) = (table.get_mut(slot), u32::try_from(i)) {
                *t = i;
            }
        }
        self.table = table;
    }

    /// Number of stems.
    pub fn len(&self) -> usize {
        self.flags.len()
    }

    pub fn is_empty(&self) -> bool {
        self.flags.is_empty()
    }

    /// Number of prefix and suffix rules.
    pub fn rule_count(&self) -> usize {
        self.prefixes.len() + self.suffixes.len()
    }

    fn word(&self, i: usize) -> Option<&str> {
        let a = *self.offs.get(i)? as usize;
        let b = *self.offs.get(i + 1)? as usize;
        self.words.get(a..b)
    }

    /// The stems, in byte order.
    pub fn stems(&self) -> impl Iterator<Item = &str> + '_ {
        (0..self.len()).filter_map(|i| self.word(i))
    }

    /// The stems starting with `prefix`, in byte order (a binary search, then a scan).
    pub fn stems_with_prefix<'a>(&'a self, prefix: &str) -> impl Iterator<Item = &'a str> + use<'a> {
        let prefix = prefix.to_string();
        let first = {
            let (mut lo, mut hi) = (0usize, self.len());
            while lo < hi {
                let mid = lo + (hi - lo) / 2;
                if self.word(mid).is_some_and(|w| w.as_bytes() < prefix.as_bytes()) {
                    lo = mid + 1;
                } else {
                    hi = mid;
                }
            }
            lo
        };
        (first..self.len()).map_while(move |i| self.word(i).filter(|w| w.starts_with(prefix.as_str())))
    }

    /// Flag mask of a stem, if `w` is one.
    fn stem_flags(&self, w: &str) -> Option<u128> {
        if self.table.is_empty() {
            return None;
        }
        let mask = self.table.len() - 1;
        let mut slot = hash_str(w) as usize & mask;
        for _ in 0..self.table.len() {
            let t = *self.table.get(slot)?;
            if t == EMPTY {
                return None;
            }
            if self.word(t as usize) == Some(w) {
                let id = *self.flags.get(t as usize)?;
                return self.sets.get(usize::from(id)).copied();
            }
            slot = (slot + 1) & mask;
        }
        None
    }

    /// Is `w` exactly (case and all) a stem or an affixed form of one?
    pub fn contains(&self, w: &str) -> bool {
        if w.is_empty() || w.len() > MAX_WORD_BYTES {
            return false;
        }
        let own = self.stem_flags(w);
        if own.is_some_and(|f| f & self.forbidden != 0) {
            return false;
        }
        if own.is_some_and(|f| f & self.need_affix == 0) || self.suffixed(w, 0) {
            return true;
        }
        let mut root = String::with_capacity(w.len() + 8);
        for r in &self.prefixes {
            let Some(rest) = w.strip_prefix(&*r.add) else { continue };
            if rest.is_empty() {
                continue;
            }
            root.clear();
            root.push_str(&r.strip);
            root.push_str(rest);
            if !r.cond_matches(&root, false) {
                continue;
            }
            if self.stem_flags(&root).is_some_and(|f| f & r.bit != 0 && f & self.forbidden == 0) {
                return true;
            }
            if r.cross && self.suffixed(&root, r.bit) {
                return true;
            }
        }
        false
    }

    /// Is `w` a stem with one suffix, or with two where the first one's continuation class allows
    /// the second? With `need` set (a prefix was taken off), the stem or a suffix must carry those
    /// flags too and the suffixes must allow cross products.
    fn suffixed(&self, w: &str, need: u128) -> bool {
        // A real word ends in a few suffixes; a hostile rule set could offer thousands.
        let mut tries = 0usize;
        self.any_suffix(w, |root, r| {
            if need != 0 && !r.cross {
                return false;
            }
            let ends = r.cont & self.need_affix == 0;
            let direct = |f: u128| ends && f & self.forbidden == 0 && f & r.bit != 0 && (f | r.cont) & need == need;
            if self.stem_flags(root).is_some_and(direct) {
                return true;
            }
            // `root` is itself a suffixed stem whose suffix allows this one.
            if !ends || self.any_cont & r.bit == 0 || tries >= MAX_TWOFOLD {
                return false;
            }
            tries += 1;
            self.any_suffix(root, |stem, inner| {
                inner.cont & r.bit != 0
                    && (need == 0 || inner.cross)
                    && self
                        .stem_flags(stem)
                        .is_some_and(|f| f & self.forbidden == 0 && f & inner.bit != 0 && (f | inner.cont | r.cont) & need == need)
            })
        })
    }

    /// Does `test` accept any (root, suffix rule) that makes `w`, the rule's condition met?
    fn any_suffix(&self, w: &str, mut test: impl FnMut(&str, &Rule) -> bool) -> bool {
        let mut root = String::with_capacity(w.len() + 8);
        // Each split point from the end: the appended string is `w[b..]`, at most the longest
        // suffix, and something must stay before it.
        let cuts = std::iter::once(w.len()).chain(w.char_indices().rev().map(|(i, _)| i).filter(|&i| i > 0));
        for b in cuts.take(self.max_sfx_chars + 1) {
            let (Some(base), Some(add)) = (w.get(..b), w.get(b..)) else { continue };
            let Some(groups) = self.sfx_index.get(add) else { continue };
            for g in groups {
                root.clear();
                root.push_str(base);
                root.push_str(&g.strip);
                // A root that is no stem matters only where a suffix may follow another.
                if self.any_cont == 0 && self.stem_flags(&root).is_none() {
                    continue;
                }
                if g.rules.iter().filter_map(|&i| self.suffixes.get(i as usize)).any(|r| r.cond_matches(&root, true) && test(&root, r)) {
                    return true;
                }
            }
        }
        false
    }

    /// Is `w` correct, Hunspell style: as written, or — for a capitalized word or one in capitals
    /// — in lower case (and capitalized), since a sentence may start with any word and headings
    /// may be in capitals. Lower-case input never matches a capitalized stem (`warszawa`).
    pub fn check(&self, w: &str) -> bool {
        if self.contains(w) {
            return true;
        }
        match casing(w) {
            Casing::Lower | Casing::Mixed => false,
            Casing::Initial => self.contains(&w.to_lowercase()),
            Casing::Upper => {
                let lower = w.to_lowercase();
                self.contains(&capitalize(&lower)) || self.contains(&lower)
            }
        }
    }

    /// Every form of the stem `stem` (itself included), unsorted, possibly with repeats.
    pub fn forms(&self, stem: &str) -> Vec<String> {
        let Some(f) = self.stem_flags(stem) else { return Vec::new() };
        if f & self.forbidden != 0 {
            return Vec::new();
        }
        let mut out = if f & self.need_affix == 0 { vec![stem.to_string()] } else { Vec::new() };
        let mut cross_sfx = Vec::new();
        for r in &self.suffixes {
            if out.len() >= MAX_FORMS {
                return out;
            }
            if f & r.bit == 0 || !r.cond_matches(stem, true) {
                continue;
            }
            let Some(base) = stem.strip_suffix(&*r.strip) else { continue };
            let form = format!("{base}{}", r.add);
            if r.cont != 0 {
                for next in self
                    .suffixes
                    .iter()
                    .filter(|n| r.cont & n.bit != 0 && n.cont & self.need_affix == 0 && n.cond_matches(&form, true))
                    .take(MAX_FORMS)
                {
                    if let Some(base) = form.strip_suffix(&*next.strip) {
                        let form = format!("{base}{}", next.add);
                        if r.cross && next.cross {
                            cross_sfx.push((form.clone(), r.cont | next.cont));
                        }
                        out.push(form);
                    }
                }
            }
            if r.cont & self.need_affix == 0 {
                if r.cross {
                    cross_sfx.push((form.clone(), r.cont));
                }
                out.push(form);
            }
        }
        for r in &self.prefixes {
            if out.len() >= MAX_FORMS {
                break;
            }
            let on_stem = f & r.bit != 0;
            if !on_stem && self.any_cont & r.bit == 0 || !r.cond_matches(stem, false) {
                continue;
            }
            let Some(rest) = stem.strip_prefix(&*r.strip) else { continue };
            if on_stem {
                out.push(format!("{}{rest}", r.add));
            }
            if r.cross {
                for (s, _) in cross_sfx.iter().filter(|(_, cont)| (f | cont) & r.bit != 0) {
                    if let Some(rest) = s.strip_prefix(&*r.strip) {
                        out.push(format!("{}{rest}", r.add));
                    }
                }
            }
        }
        out
    }

    /// The `TRY` letters, most frequent first (suggestions try these).
    pub fn try_chars(&self) -> &str {
        &self.try_chars
    }

    /// The Hunspell `KEY` keyboard rows, separated with `|`.
    pub fn key(&self) -> &str {
        &self.key
    }

    /// The `MAP` groups: letters often confused with each other (`aą`, `zżź`, `oóu`…).
    pub fn map(&self) -> &[Vec<char>] {
        &self.map
    }

    /// The `REP` table: common misspellings, `(wrong, right)`.
    pub fn rep(&self) -> &[(String, String)] {
        &self.rep
    }

    /// The provenance and licence lines.
    pub fn comments(&self) -> &[String] {
        &self.comments
    }

    /// Serialize to Doc4Me's compact format: raw-deflate of `WCAFF1`, the comments, the
    /// tables and rules as text lines, a `WORDS` line, then one line per stem, front-coded
    /// against the previous one (a byte with the shared prefix length in bytes, the rest of the
    /// word, `/` and its flags if any).
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = String::new();
        out.push_str(MAGIC);
        out.push('\n');
        for c in &self.comments {
            out.push_str("# ");
            out.push_str(c.trim());
            out.push('\n');
        }
        if !self.try_chars.is_empty() {
            out.push_str(&format!("TRY {}\n", self.try_chars));
        }
        if !self.key.is_empty() {
            out.push_str(&format!("KEY {}\n", self.key));
        }
        for m in &self.map {
            out.push_str(&format!("MAP {}\n", m.iter().collect::<String>()));
        }
        for (a, b) in &self.rep {
            out.push_str(&format!("REP {} {}\n", a.replace(' ', "_"), b.replace(' ', "_")));
        }
        let flags_of = |mask: u128| self.flag_chars.iter().enumerate().filter(|(bit, _)| mask & (1 << bit) != 0).map(|(_, c)| *c).collect::<String>();
        for (name, mask) in [("FORBIDDENWORD", self.forbidden), ("NEEDAFFIX", self.need_affix)] {
            if mask != 0 {
                out.push_str(&format!("{name} {}\n", flags_of(mask)));
            }
        }
        let z = |s: &str| if s.is_empty() { "0".to_string() } else { s.to_string() };
        for (kind, rules) in [("PFX", &self.prefixes), ("SFX", &self.suffixes)] {
            for r in rules {
                let y = if r.cross { "Y" } else { "N" };
                let class = if r.cont == 0 { String::new() } else { format!("/{}", flags_of(r.cont)) };
                out.push_str(&format!("{kind} {} {y} {} {}{class} {}\n", r.flag, z(&r.strip), z(&r.add), r.cond_text));
            }
        }
        out.push_str("WORDS\n");
        let mut raw = out.into_bytes();
        let mut prev: &[u8] = &[];
        for i in 0..self.len() {
            let Some(w) = self.word(i) else { continue };
            let b = w.as_bytes();
            let p = prev.iter().zip(b).take_while(|(x, y)| x == y).count().min(255);
            raw.push(p as u8);
            raw.extend_from_slice(b.get(p..).unwrap_or_default());
            let mask = self.flags.get(i).and_then(|&id| self.sets.get(usize::from(id))).copied().unwrap_or(0);
            if mask != 0 {
                raw.push(b'/');
                raw.extend_from_slice(flags_of(mask).as_bytes());
            }
            raw.push(b'\n');
            prev = b;
        }
        miniz_oxide::deflate::compress_to_vec(&raw, 10)
    }

    /// Read data written by [`AffixDict::to_bytes`].
    pub fn from_bytes(data: &[u8]) -> Result<AffixDict, String> {
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(data, 64 << 20)
            .map_err(|e| format!("affix dictionary: inflate failed: {:?}", e.status))?;
        let words_at = raw.windows(7).position(|w| w == b"\nWORDS\n").ok_or("affix dictionary: no WORDS section")?;
        let head = std::str::from_utf8(raw.get(..words_at).unwrap_or_default()).map_err(|_| "affix dictionary: bad utf-8 in the rules")?;
        let mut lines = head.lines();
        if lines.next() != Some(MAGIC) {
            return Err("affix dictionary: bad header".into());
        }
        let mut rules = Rules::default();
        let mut comments = Vec::new();
        for line in lines {
            if let Some(c) = line.strip_prefix("# ") {
                comments.push(c.to_string());
                continue;
            }
            let f: Vec<&str> = line.split_whitespace().collect();
            let at = |k: usize| f.get(k).copied().unwrap_or("");
            match at(0) {
                "TRY" => rules.try_chars = cap_try(at(1)),
                "KEY" => rules.key = at(1).to_string(),
                "MAP" => rules.map.push(at(1).chars().collect()),
                "REP" => rules.rep.push((at(1).replace('_', " "), at(2).replace('_', " "))),
                "FORBIDDENWORD" => rules.forbidden = at(1).to_string(),
                "NEEDAFFIX" => rules.need_affix = at(1).to_string(),
                kind @ ("PFX" | "SFX") => {
                    let mut fc = at(1).chars();
                    let (Some(flag), None) = (fc.next(), fc.next()) else { return Err(format!("affix dictionary: bad flag in `{line}`")) };
                    if f.len() != 6 {
                        return Err(format!("affix dictionary: bad rule `{line}`"));
                    }
                    let (add, class) = split_class(at(4));
                    let rule = (flag, at(2) == "Y", zero_empty(at(3)), zero_empty(add), at(5).to_string(), class.to_string());
                    if kind == "SFX" {
                        rules.suffixes.push(rule);
                    } else {
                        rules.prefixes.push(rule);
                    }
                }
                "" => {}
                other => return Err(format!("affix dictionary: unknown line `{other}`")),
            }
        }
        let body = raw.get(words_at + 7..).unwrap_or_default();
        let mut stems: Vec<(String, String)> = Vec::new();
        let mut cur: Vec<u8> = Vec::new();
        let mut i = 0;
        while let Some(&p) = body.get(i) {
            let rest = body.get(i + 1..).unwrap_or_default();
            let len = rest.iter().position(|&b| b == b'\n').ok_or("affix dictionary: truncated")?;
            let line = rest.get(..len).unwrap_or_default();
            i += len + 2;
            let p = p as usize;
            if p > cur.len() {
                return Err("affix dictionary: bad prefix".into());
            }
            let (tail, flags) = match line.iter().position(|&b| b == b'/') {
                Some(k) => (line.get(..k).unwrap_or_default(), line.get(k + 1..).unwrap_or_default()),
                None => (line, &[][..]),
            };
            cur.truncate(p);
            cur.extend_from_slice(tail);
            let word = std::str::from_utf8(&cur).map_err(|_| "affix dictionary: bad utf-8 in a stem")?;
            let flags = std::str::from_utf8(flags).map_err(|_| "affix dictionary: bad utf-8 in flags")?;
            if word.is_empty() || word.len() > MAX_WORD_BYTES {
                return Err("affix dictionary: bad stem".into());
            }
            stems.push((word.to_string(), flags.to_string()));
        }
        AffixDict::build(rules, stems, comments)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn try_alphabet_is_capped_and_deduplicated() {
        let aff = format!("TRY {}\n", "abcdefghijklmnopqrstuvwxyz".repeat(10_000));
        let d = AffixDict::from_hunspell(&aff, "1\nkot\n", &[]).unwrap();
        assert_eq!(d.try_chars(), "abcdefghijklmnopqrstuvwxyz");
        let compact = AffixDict::from_bytes(&d.to_bytes()).unwrap();
        assert_eq!(compact.try_chars(), "abcdefghijklmnopqrstuvwxyz");

        // More distinct characters than the cap, each repeated: keep the first 128 in order.
        let many: String = (0x100u32..0x100 + 300).filter_map(char::from_u32).collect();
        let aff = format!("TRY {many}{many}\n");
        let want: String = many.chars().take(128).collect();
        let d = AffixDict::from_hunspell(&aff, "1\nkot\n", &[]).unwrap();
        assert_eq!(d.try_chars(), want);
        let compact = AffixDict::from_bytes(&d.to_bytes()).unwrap();
        assert_eq!(compact.try_chars(), want);

        // An oversized TRY line fed straight to the compact reader is capped as well.
        let raw = format!("{MAGIC}\nTRY {many}{many}\nWORDS\n\0kot\n");
        let bytes = miniz_oxide::deflate::compress_to_vec(raw.as_bytes(), 6);
        assert_eq!(AffixDict::from_bytes(&bytes).unwrap().try_chars(), want);
    }

    const AFF: &str = "SET UTF-8\nTRY aeoiułkr\nKEY qwerty|asdf|zxcv\n\nPFX b Y 1\nPFX b   0   nie   .\n\nSFX a Y 3\nSFX a   0   y     [^y]\nSFX a   ek  ka    ek\nSFX a   0   em    .\n\nSFX c N 1\nSFX c   a   ą     a\n\nMAP 2\nMAP aą\nMAP oóu\nREP 2\nREP ż rz\nREP u ó\n";
    const DIC: &str = "4\nkot/ab\npiesek/a\nkrowa/c\nWarszawa/c\n";

    fn dict() -> AffixDict {
        AffixDict::from_hunspell(AFF, DIC, &["test data"]).unwrap()
    }

    #[test]
    fn stems_suffixes_prefixes_and_cross_products() {
        let d = dict();
        assert_eq!(d.len(), 4);
        for w in ["kot", "koty", "kotem", "piesek", "pieska", "piesekem", "krowa", "krową", "niekot", "niekoty", "niekotem", "Warszawa", "Warszawą"]
        {
            assert!(d.contains(w), "{w}");
        }
        for w in ["kotą", "pieseka", "pieskem", "niepiesek", "niekrową", "krowy", "warszawa", "", "nie", "y", "ka"] {
            assert!(!d.contains(w), "{w}");
        }
    }

    #[test]
    fn case_variants() {
        let d = dict();
        assert!(d.check("Kot") && d.check("KOT") && d.check("Koty") && d.check("WARSZAWĄ") && d.check("Warszawą"));
        assert!(!d.check("warszawa") && !d.check("kOT") && !d.check("KoT"));
        assert_eq!(casing("Kot"), Casing::Initial);
        assert_eq!(casing("KOT"), Casing::Upper);
        assert_eq!(casing("K"), Casing::Initial);
        assert_eq!(casing("kot"), Casing::Lower);
        assert_eq!(casing("McDonald"), Casing::Mixed);
        assert_eq!(capitalize("żółw"), "Żółw");
    }

    #[test]
    fn forms_are_all_accepted() {
        let d = dict();
        let mut forms = d.forms("kot");
        forms.sort();
        forms.dedup();
        assert_eq!(forms, ["kot", "kotem", "koty", "niekot", "niekotem", "niekoty"]);
        for stem in d.stems().map(str::to_string).collect::<Vec<_>>() {
            for f in d.forms(&stem) {
                assert!(d.contains(&f), "{stem} → {f}");
            }
        }
    }

    #[test]
    fn compact_format_round_trips() {
        let d = dict();
        let back = AffixDict::from_bytes(&d.to_bytes()).unwrap();
        assert_eq!(back.len(), d.len());
        assert_eq!(back.rule_count(), d.rule_count());
        assert_eq!(back.comments(), ["test data"]);
        assert_eq!(back.rep(), d.rep());
        assert_eq!(back.map(), d.map());
        assert_eq!(back.try_chars(), "aeoiułkr");
        assert_eq!(back.key(), "qwerty|asdf|zxcv");
        for w in ["kotem", "niekoty", "pieska", "krową", "Warszawą"] {
            assert!(back.contains(w), "{w}");
        }
        assert!(!back.contains("kotą"));
    }

    #[test]
    fn unsupported_and_broken_input_is_an_error() {
        assert!(AffixDict::from_hunspell("FLAG sideways\n", DIC, &[]).is_err());
        assert!(AffixDict::from_hunspell("COMPOUNDFLAG X\n", DIC, &[]).is_err());
        assert!(AffixDict::from_hunspell("FLAG long\nSFX abc Y 1\nSFX abc 0 y .\n", DIC, &[]).is_err());
        assert!(AffixDict::from_hunspell("SFX a Y 1\nSFX a 0 y [ab\n", DIC, &[]).is_err());
        assert!(AffixDict::from_bytes(b"not deflate").is_err());
        let ok = dict().to_bytes();
        assert!(AffixDict::from_bytes(&ok[..ok.len() / 2]).is_err());
        let garbage = miniz_oxide::deflate::compress_to_vec(b"WCAFF1\nWORDS\n\x09abc\n", 6);
        assert!(AffixDict::from_bytes(&garbage).is_err(), "prefix longer than the previous word");
        let empty = AffixDict::default();
        assert!(!empty.contains("kot") && !empty.check("Kot") && empty.forms("kot").is_empty());
    }

    /// Flags of every type, flag aliases, a suffix on a suffix, a prefix a suffix allows, forbidden
    /// words and stems that need an affix, through the compact format too.
    #[test]
    fn flag_types_continuation_classes_and_forbidden_words() {
        let rules = |a: &str, b: &str, c: &str, x: &str, f: &str, n: &str| {
            format!(
                "FORBIDDENWORD {f}\nNEEDAFFIX {n}\nSFX {a} Y 1\nSFX {a} o a o\nSFX {b} Y 1\nSFX {b} 0 e/{c}{comma}{x} .\n\
                 SFX {c} Y 1\nSFX {c} e ejší e\nPFX {x} Y 1\nPFX {x} 0 ne .\n",
                comma = if a.starts_with('1') { "," } else { "" }
            )
        };
        let dic = |a: &str, b: &str, f: &str, n: &str| format!("4\nměsto/{a}\nrychl/{b}{n}\nzlé/{f}\nkmen/{n}\n");
        let cases = [
            (rules("A", "B", "C", "X", "F", "N"), dic("A", "B", "F", "N")),
            (format!("FLAG UTF-8\n{}", rules("Á", "Б", "ค", "é", "ß", "ñ")), dic("Á", "Б", "ß", "ñ")),
            (format!("FLAG long\n{}", rules("Aa", "Ab", "Ac", "Xx", "Ff", "Nn")), dic("Aa", "Ab", "Ff", "Nn")),
            (format!("FLAG num\n{}", rules("1001", "12", "13", "14", "999", "7")), "4\nměsto/1001\nrychl/12,7\nzlé/999\nkmen/7\n".to_string()),
        ];
        for (aff, dic) in cases {
            let d = AffixDict::from_hunspell(&aff, &dic, &[]).unwrap();
            for d in [&d, &AffixDict::from_bytes(&d.to_bytes()).unwrap()] {
                for w in ["město", "města", "rychle", "rychlejší", "nerychle", "nerychlejší"] {
                    assert!(d.contains(w), "{w}: {aff}");
                }
                for w in ["rychl", "zlé", "kmen", "neměsto", "městoe", "rychleejší", "nerychl", "nezlé"] {
                    assert!(!d.contains(w), "{w}: {aff}");
                }
                let mut forms = d.forms("rychl");
                forms.sort();
                forms.dedup();
                assert_eq!(forms, ["nerychle", "nerychlejší", "rychle", "rychlejší"], "{aff}");
                assert!(d.forms("zlé").is_empty());
            }
        }
        // AF: a word's and an affix's flags are the number of a list.
        let aff = "AF 2\nAF AX # 1\nAF B # 2\nSFX A Y 1\nSFX A 0 s/2 .\nSFX B Y 1\nSFX B 0 ka .\nPFX X Y 1\nPFX X 0 ne .\n";
        let d = AffixDict::from_hunspell(aff, "2\nles/1\nhora/9\n", &[]).unwrap();
        assert!(["les", "less", "lesska", "neles", "neless", "nelesska", "hora"].iter().all(|w| d.contains(w)));
        assert!(!d.contains("leska") && !d.contains("nehora"));
        // Every flag in use at once, and one too many.
        let many = |n: u32| (0..n).map(|i| format!("w{i}/{i}\n")).collect::<String>();
        assert!(AffixDict::from_hunspell("FLAG num\n", &many(128), &[]).is_ok());
        assert!(AffixDict::from_hunspell("FLAG num\n", &many(129), &[]).is_err());
    }

    /// Thousands of suffixes that all take each other cost a lookup no more than a bounded search.
    #[test]
    fn hostile_twofold_suffixes_stay_bounded() {
        let n = 5_000;
        let mut aff = format!("SFX a Y {n}\n");
        for k in 0..n {
            aff.push_str(&format!("SFX a q{k} x/a .\n"));
        }
        let d = AffixDict::from_hunspell(&aff, "1\nbaq7/a\n", &[]).unwrap();
        let t = std::time::Instant::now();
        assert!(d.contains("bax") && !d.contains("cax"));
        assert!(d.forms("baq7").len() <= 2 * MAX_FORMS);
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
    }

    proptest::proptest! {
        #[test]
        fn lookups_never_panic(s in "\\PC{0,40}", bytes in proptest::collection::vec(proptest::num::u8::ANY, 0..200)) {
            let d = dict();
            let _ = d.check(&s);
            let _ = d.forms(&s);
            let _ = AffixDict::from_bytes(&bytes);
            let _ = AffixDict::from_bytes(&miniz_oxide::deflate::compress_to_vec(&bytes, 1));
        }
    }

    /// WordCraft #3613 finding 6: thousands of suffix rules sharing one append with different
    /// strips build the index in linear time, and each lookup still finds its rule.
    #[test]
    fn many_strips_for_one_append_index_quickly() {
        let n = 20_000;
        let mut aff = format!("SET UTF-8\nSFX a Y {n}\n");
        for k in 0..n {
            aff.push_str(&format!("SFX a q{k} x .\n"));
        }
        let t = std::time::Instant::now();
        let d = AffixDict::from_hunspell(&aff, "2\nbaq7/a\nbaq19999/a\n", &[]).unwrap();
        assert!(t.elapsed().as_secs() < 20, "{:?}", t.elapsed());
        assert!(d.contains("bax"));
    }
}
