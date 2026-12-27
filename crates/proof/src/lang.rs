//! Proofing languages: which dictionary, grammar rules and hyphenation patterns apply to a run of
//! text. A run's language is its BCP 47 tag (`w:lang` in .docx, `CharProps::lang` in the model),
//! resolved with [`ProofLang::from_tag`].

/// A language Doc4Me can proof, or [`ProofLang::Other`] for one it can't.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ProofLang {
    /// American English (`en`, `en-US` and every region not listed for the other two): the
    /// public-domain Moby word list with American spellings ([`crate::en_variants`]), the English
    /// grammar rules and the English hyphenation dictionary and patterns. Also text with no
    /// language at all (Doc4Me's default editing language is US English, like Word's).
    #[default]
    En,
    /// British-spelling English (`en-GB`, `en-AU`, `en-NZ`, `en-IE`, `en-IN`, `en-SG`…): as
    /// [`ProofLang::En`], with British spellings.
    EnGb,
    /// Canadian English (`en-CA`): as [`ProofLang::En`], with Canadian spellings.
    EnCa,
    /// Polish (`pl`, `pl-PL`): the installed Hunspell dictionary (when there is one), the Polish grammar rules and the Polish
    /// hyphenation patterns.
    Pl,
    /// Thai (`th`, `th-TH`): common misspellings with the Royal Society's spelling and characters
    /// typed in an order no Thai word has ([`crate::th`]). Thai text is checked that way whatever
    /// its run's language; this tag also checks Latin words in Thai runs as English.
    Th,
    /// Bulgarian (`bg`, `bg-BG`): syllable based hyphenation; no spelling dictionary.
    Bg,
    /// Portuguese (`pt`, `pt-BR`): spelling and suggestions when a Hunspell dictionary is installed.
    Pt,
    /// Italian (`it`, `it-IT`): spelling and suggestions when a Hunspell dictionary is installed.
    It,
    /// Croatian (`hr`, `hr-HR`): spelling and suggestions when a Hunspell dictionary is installed.
    Hr,
    /// Turkish (`tr`, `tr-TR`): spelling, suggestions and TDK syllable rules when available.
    Tr,
    /// Russian (`ru`, `ru-RU`): spelling and suggestions when a Hunspell dictionary is installed.
    Ru,
    /// Czech (`cs`, `cs-CZ`): spelling and suggestions when a Hunspell dictionary is installed.
    Cs,
    /// A language or regional variant supplied by an optional Hunspell pack, or one Doc4Me only has
    /// grammar or hyphenation rules for (`gu`, `mr`, `fr-ca`…).
    Pack(&'static str),
    /// A language without proofing tools here (`fr-FR`, `ja-JP`, `x-none`…). Like Word without
    /// the language's proofing tools: no spelling or grammar marks, so its words are never
    /// flagged as English misspellings. Hyphenation keeps using the English patterns, as before
    /// languages were told apart.
    Other,
}

impl ProofLang {
    /// Languages with spelling support, in display order (Hunspell dictionaries may need to be installed).
    pub const PROOFED: [ProofLang; 9] =
        [ProofLang::En, ProofLang::Pl, ProofLang::Th, ProofLang::Pt, ProofLang::It, ProofLang::Hr, ProofLang::Tr, ProofLang::Ru, ProofLang::Cs];

    /// The proofing language of a BCP 47 tag (`pl-PL`, `en_GB`, `PL`…). Only the primary subtag
    /// counts, and the region of English. No tag (or an empty one) is English, Doc4Me's default editing language.
    pub fn from_tag(tag: Option<&str>) -> ProofLang {
        let Some(tag) = tag.map(str::trim).filter(|t| !t.is_empty()) else { return ProofLang::En };
        if tag.len() <= 35 && tag.contains(['-', '_']) {
            let tag = tag.replace('_', "-").to_ascii_lowercase();
            let mut regional = if tag == "ca-es-valencia" { "ca-valencia" } else { &tag };
            while let Some((parent, _)) = regional.rsplit_once('-') {
                if let Some(pack) = crate::packs::find(regional) {
                    return ProofLang::Pack(pack.locale);
                }
                regional = parent;
            }
        }
        let primary = tag.split(['-', '_']).next().unwrap_or("");
        if primary.eq_ignore_ascii_case("en") || primary.eq_ignore_ascii_case("eng") {
            match region(tag) {
                Some(r) if r.eq_ignore_ascii_case("CA") => ProofLang::EnCa,
                Some(r) if BRITISH_SPELLING.iter().any(|b| b.eq_ignore_ascii_case(r)) => ProofLang::EnGb,
                _ => ProofLang::En,
            }
        } else if primary.eq_ignore_ascii_case("pl") || primary.eq_ignore_ascii_case("pol") {
            ProofLang::Pl
        } else if primary.eq_ignore_ascii_case("th") || primary.eq_ignore_ascii_case("tha") {
            ProofLang::Th
        } else if primary.eq_ignore_ascii_case("bg") || primary.eq_ignore_ascii_case("bul") {
            ProofLang::Bg
        } else if primary.eq_ignore_ascii_case("pt") || primary.eq_ignore_ascii_case("por") {
            ProofLang::Pt
        } else if primary.eq_ignore_ascii_case("it") || primary.eq_ignore_ascii_case("ita") {
            ProofLang::It
        } else if primary.eq_ignore_ascii_case("hr") || primary.eq_ignore_ascii_case("hrv") {
            ProofLang::Hr
        } else if primary.eq_ignore_ascii_case("tr") || primary.eq_ignore_ascii_case("tur") {
            ProofLang::Tr
        } else if primary.eq_ignore_ascii_case("ru") || primary.eq_ignore_ascii_case("rus") {
            ProofLang::Ru
        } else if primary.eq_ignore_ascii_case("cs") || primary.eq_ignore_ascii_case("ces") || primary.eq_ignore_ascii_case("cze") {
            ProofLang::Cs
        } else if let Some(rules) = rules_only(tag) {
            ProofLang::Pack(rules)
        } else if primary.len() <= 8 {
            crate::packs::find(&primary.to_ascii_lowercase()).map_or(ProofLang::Other, |pack| ProofLang::Pack(pack.locale))
        } else {
            ProofLang::Other
        }
    }

    /// The primary language subtag (`en`, `pl`, `bg`, `pt`, `it`, `hr`, `tr`, `ru`, `cs`);
    /// empty for [`ProofLang::Other`].
    pub fn code(self) -> &'static str {
        match self {
            ProofLang::En | ProofLang::EnGb | ProofLang::EnCa => "en",
            ProofLang::Pl => "pl",
            ProofLang::Th => "th",
            ProofLang::Bg => "bg",
            ProofLang::Pt => "pt",
            ProofLang::It => "it",
            ProofLang::Hr => "hr",
            ProofLang::Tr => "tr",
            ProofLang::Ru => "ru",
            ProofLang::Cs => "cs",
            ProofLang::Pack(tag) => tag,
            ProofLang::Other => "",
        }
    }

    /// Is this one of the Englishes ([`ProofLang::En`], [`ProofLang::EnGb`], [`ProofLang::EnCa`])?
    pub fn is_english(self) -> bool {
        matches!(self, ProofLang::En | ProofLang::EnGb | ProofLang::EnCa)
    }

    /// The primary subtag alone (`fr` of `fr-ca`); empty for [`ProofLang::Other`].
    pub(crate) fn primary(self) -> &'static str {
        self.code().split('-').next().unwrap_or("")
    }

    /// Does Doc4Me have spelling proofing for this language?
    pub fn is_proofed(self) -> bool {
        self.is_english()
            || Self::PROOFED.contains(&self)
            || crate::packs::dictionary(self).is_some()
            || self.fallback().is_some_and(Self::is_proofed)
    }

    pub(crate) fn fallback(self) -> Option<Self> {
        match self {
            ProofLang::Pack(tag) => tag.split_once('-').map(|(primary, _)| Self::from_tag(Some(primary))),
            _ => None,
        }
    }
}

/// Regions whose English uses British spelling ([`ProofLang::EnGb`]): the United Kingdom (and the
/// non-standard `UK`), Ireland, Australia, New Zealand, South Africa, India and other Commonwealth
/// countries, the Crown dependencies and Europe (`150`).
const BRITISH_SPELLING: [&str; 26] = [
    "GB", "UK", "IE", "AU", "NZ", "ZA", "IN", "SG", "HK", "MY", "MT", "CY", "GI", "IM", "JE", "GG", "JM", "TT", "BS", "BB", "BZ", "KE", "NG", "GH",
    "PK", "150",
];

/// The region of a tag: the first two-letter or three-digit subtag after the language and script,
/// before any singleton (`x-…` private use, `u-…` extensions); a POSIX `.UTF-8` or `@…` tail is
/// ignored.
fn region(tag: &str) -> Option<&str> {
    let tag = tag.split(['.', '@']).next().unwrap_or("");
    tag.split(['-', '_'])
        .skip(1)
        .take_while(|p| p.len() > 1)
        .find(|p| (p.len() == 2 && p.bytes().all(|b| b.is_ascii_alphabetic())) || (p.len() == 3 && p.bytes().all(|b| b.is_ascii_digit())))
}

/// The languages and regions Doc4Me has rules for but no Language pack: Quebec French (its own
/// typography, the French pack's dictionary) and the languages of India whose words break between
/// syllables ([`crate::indic`]), in the script those rules are for.
fn rules_only(tag: &str) -> Option<&'static str> {
    let tag = tag.split(['.', '@']).next().unwrap_or("");
    let mut parts = tag.split(['-', '_']);
    let primary = parts.next()?.to_ascii_lowercase();
    // Subtags after a singleton (`x-…` private use, `u-…` extensions) are neither script nor region.
    let rest: Vec<String> = parts.take_while(|p| p.len() > 1).map(str::to_ascii_lowercase).collect();
    let script = rest.iter().find(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic())).map(String::as_str);
    let written_in = |s: &str| script.is_none_or(|x| x == s);
    match primary.as_str() {
        "fr" | "fra" | "fre" => Some(if rest.iter().any(|p| p == "ca") { "fr-ca" } else { "fr" }),
        "gu" | "guj" if written_in("gujr") => Some("gu"),
        "mr" | "mar" if written_in("deva") => Some("mr"),
        "ne" | "npi" | "nep" if written_in("deva") => Some("ne"),
        "sa" | "san" if written_in("deva") => Some("sa"),
        "mai" if written_in("deva") => Some("mai"),
        "bho" if written_in("deva") => Some("bho"),
        "kok" | "gom" if written_in("deva") => Some("kok"),
        // Kashmiri is written in Arabic script unless its tag says otherwise.
        "ks" | "kas" if script == Some("deva") => Some("ks"),
        "bn" | "ben" if written_in("beng") => Some("bn"),
        "as" | "asm" if written_in("beng") => Some("as"),
        "pa" | "pan" if written_in("guru") => Some("pa"),
        "or" | "ori" | "ory" if written_in("orya") => Some("or"),
        "te" | "tel" if written_in("telu") => Some("te"),
        "kn" | "kan" if written_in("knda") => Some("kn"),
        "ml" | "mal" if written_in("mlym") => Some("ml"),
        // These have packs; only their three-letter codes are new here.
        "hin" => Some("hi"),
        "tam" => Some("ta"),
        "spa" => Some("es"),
        "ind" => Some("id"),
        _ => None,
    }
}

/// A BCP 47 tag in canonical case (`pl-PL`, `en-GB`, `zh-Hant-TW`, `x-none`), or `None` when
/// `tag` isn't shaped like one: 1–35 ASCII letters, digits and `-`/`_` separators, starting with
/// a 2–8 letter language (or `x`/`i` for private and grandfathered tags). `_` becomes `-`.
pub fn normalize_tag(tag: &str) -> Option<String> {
    let tag = tag.trim();
    if tag.is_empty() || tag.len() > 35 || !tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let parts: Vec<&str> = tag.split(['-', '_']).collect();
    if parts.iter().any(|p| p.is_empty() || p.len() > 8) {
        return None;
    }
    let first = parts.first()?;
    let language = (2..=8).contains(&first.len()) && first.chars().all(|c| c.is_ascii_alphabetic());
    if !language && !first.eq_ignore_ascii_case("x") && !first.eq_ignore_ascii_case("i") {
        return None;
    }
    let letters = |p: &str| p.chars().all(|c| c.is_ascii_alphabetic());
    // After a singleton (`x-…` private use, `u-…` extensions) subtags are lower case.
    let singleton = parts.iter().position(|p| p.len() == 1).unwrap_or(usize::MAX);
    let out: Vec<String> = parts
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i >= singleton {
                p.to_ascii_lowercase()
            } else if i > 0 && p.len() == 2 && letters(p) {
                p.to_ascii_uppercase() // region
            } else if i > 0 && p.len() == 4 && letters(p) {
                let lower = p.to_ascii_lowercase();
                let mut c = lower.chars();
                c.next().map(|f| f.to_ascii_uppercase().to_string() + c.as_str()).unwrap_or_default() // script
            } else {
                p.to_ascii_lowercase()
            }
        })
        .collect();
    Some(out.join("-"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_normalize() {
        assert_eq!(normalize_tag("PL-pl").as_deref(), Some("pl-PL"));
        assert_eq!(normalize_tag(" pl_pl ").as_deref(), Some("pl-PL"));
        assert_eq!(normalize_tag("pl").as_deref(), Some("pl"));
        assert_eq!(normalize_tag("zh-hant-tw").as_deref(), Some("zh-Hant-TW"));
        assert_eq!(normalize_tag("es-419").as_deref(), Some("es-419"));
        assert_eq!(normalize_tag("x-none").as_deref(), Some("x-none"));
        assert_eq!(normalize_tag("de-DE-u-co-PHONEBK").as_deref(), Some("de-DE-u-co-phonebk"));
        for bad in ["", " ", "p", "1pl", "pl--PL", "pl PL", "pl-PL;", "polski język", "-pl", "pl-", "abcdefghi", &"a".repeat(40)] {
            assert_eq!(normalize_tag(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn tags_resolve() {
        for t in ["pl", "pl-PL", "PL-pl", "pl_PL", "pl_PL.UTF-8", " pl-PL ", "pol"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::Pl, "{t}");
        }
        for t in ["en", "en-US", "en-PH", "en-Latn-US", "eng", "en-US-x-gb"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::En, "{t}");
        }
        for t in ["en-GB", "EN_au", "en_GB.UTF-8", "en-Latn-IN", "en-SG", "en-150"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::EnGb, "{t}");
            assert_eq!(ProofLang::from_tag(Some(t)).code(), "en");
        }
        assert_eq!(ProofLang::from_tag(Some("en-CA")), ProofLang::EnCa);
        assert!(ProofLang::EnGb.is_proofed() && ProofLang::EnCa.is_proofed());
        for t in ["th", "th-TH", "TH_th", "tha"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::Th, "{t}");
        }
        for t in ["x-none", "ja-JP", "plx", "e", "-", "thx"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::Other, "{t}");
        }
        assert_eq!(ProofLang::from_tag(None), ProofLang::En);
        assert_eq!(ProofLang::from_tag(Some("")), ProofLang::En);
        assert_eq!(ProofLang::from_tag(Some("  ")), ProofLang::En);
        assert!(ProofLang::Pl.is_proofed() && !ProofLang::Other.is_proofed());
        assert_eq!(ProofLang::Pl.code(), "pl");
        assert_eq!(ProofLang::from_tag(Some("fr-FR")), ProofLang::Pack("fr"));
        for (t, code) in [
            ("fr", "fr"),
            ("fr-CA", "fr-ca"),
            ("fr_CA.UTF-8", "fr-ca"),
            ("fr-Latn-CA", "fr-ca"),
            ("fr-FR-x-ca", "fr"),
            ("gu-IN", "gu"),
            ("mar", "mr"),
            ("hin", "hi"),
            ("ta-IN", "ta"),
            ("pa-Guru-IN", "pa"),
            ("ks-Deva-IN", "ks"),
        ] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::Pack(code), "{t}");
        }
        for t in ["pa-Arab", "ks", "kok-Latn", "guz"] {
            assert_eq!(ProofLang::from_tag(Some(t)), ProofLang::Other, "{t}");
        }
        assert!(!ProofLang::Pack("gu").is_proofed(), "no dictionary, so no spelling");
        assert_eq!(ProofLang::from_tag(Some("de_CH")), ProofLang::Pack("de-ch"));
        assert_eq!(ProofLang::from_tag(Some("pt-BR")), ProofLang::Pack("pt-br"));
        assert_eq!(ProofLang::from_tag(Some("pt-PT")), ProofLang::Pack("pt-pt"));
        assert_eq!(ProofLang::from_tag(Some("sr-Latn-RS")), ProofLang::Pack("sr-latn"));
        assert_eq!(ProofLang::from_tag(Some("ca-ES-valencia")), ProofLang::Pack("ca-valencia"));
    }
}
