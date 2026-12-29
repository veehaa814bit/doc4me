//! What the proofing languages are called, and which tags mean the same one.
//!
//! A document names its text's language with a tag (`de-AT`). The status bar, Review › Language and
//! the Language dialog show it by name in the interface's language: a listed language by its own
//! name, another region of one by the two together ("German (Austria)"), and the tag only when the
//! language isn't known here.

use std::borrow::Cow;

use doc4me_engine::proof::{ProofLang, packs};

/// Languages by the tag text is marked with, and their English names (the catalogs translate them).
/// Where a language is written in several regions, the one meant by its name alone comes first.
const LANGUAGES: [(&str, &str); 66] = [
    ("en-US", "English (United States)"),
    ("en-GB", "English (United Kingdom)"),
    ("en-AU", "English (Australia)"),
    ("en-CA", "English (Canada)"),
    ("en-IN", "English (India)"),
    ("en-IE", "English (Ireland)"),
    ("en-NZ", "English (New Zealand)"),
    ("en-ZA", "English (South Africa)"),
    ("de-DE", "German (Germany)"),
    ("fr-FR", "French (France)"),
    ("es-ES", "Spanish (Spain)"),
    ("es-MX", "Spanish (Mexico)"),
    ("es-419", "Spanish (Latin America)"),
    ("it-IT", "Italian"),
    ("pt-BR", "Portuguese (Brazil)"),
    ("pt-PT", "Portuguese (Portugal)"),
    ("nl-NL", "Dutch"),
    ("sv-SE", "Swedish"),
    ("da-DK", "Danish"),
    ("nb-NO", "Norwegian (Bokmål)"),
    ("fi-FI", "Finnish"),
    ("et-EE", "Estonian"),
    ("pl-PL", "Polish"),
    ("cs-CZ", "Czech"),
    ("hr-HR", "Croatian"),
    ("uk-UA", "Ukrainian"),
    ("ru-RU", "Russian"),
    ("sr-Cyrl-RS", "Serbian (Cyrillic)"),
    ("sr-Latn-RS", "Serbian (Latin)"),
    ("el-GR", "Greek"),
    ("tr-TR", "Turkish"),
    ("ja-JP", "Japanese"),
    ("zh-CN", "Chinese (Simplified)"),
    ("zh-TW", "Chinese (Traditional)"),
    ("ko-KR", "Korean"),
    ("th-TH", "Thai"),
    ("ar-SA", "Arabic"),
    ("he-IL", "Hebrew"),
    ("id-ID", "Indonesian"),
    ("af-ZA", "Afrikaans"),
    ("be-BY", "Belarusian"),
    ("bg-BG", "Bulgarian"),
    ("bs-BA", "Bosnian"),
    ("ca-ES", "Catalan"),
    ("ca-ES-valencia", "Catalan (Valencian)"),
    ("cy-GB", "Welsh"),
    ("eo", "Esperanto"),
    ("fa-IR", "Persian"),
    ("ga-IE", "Irish"),
    ("gl-ES", "Galician"),
    ("hi-IN", "Hindi"),
    ("hu-HU", "Hungarian"),
    ("hy-AM", "Armenian"),
    ("is-IS", "Icelandic"),
    ("ka-GE", "Georgian"),
    ("lt-LT", "Lithuanian"),
    ("lv-LV", "Latvian"),
    ("mk-MK", "Macedonian"),
    ("nn-NO", "Norwegian (Nynorsk)"),
    ("ro-RO", "Romanian"),
    ("sk-SK", "Slovak"),
    ("sl-SI", "Slovenian"),
    ("sq-AL", "Albanian"),
    ("sw-KE", "Swahili"),
    ("ta-IN", "Tamil"),
    ("vi-VN", "Vietnamese"),
];

/// English names of the regions a listed language is also used in.
const REGIONS: [(&str, &str); 69] = [
    ("AE", "U.A.E."),
    ("AO", "Angola"),
    ("AR", "Argentina"),
    ("AT", "Austria"),
    ("AU", "Australia"),
    ("BA", "Bosnia and Herzegovina"),
    ("BE", "Belgium"),
    ("BO", "Bolivia"),
    ("BR", "Brazil"),
    ("BY", "Belarus"),
    ("CA", "Canada"),
    ("CH", "Switzerland"),
    ("CL", "Chile"),
    ("CN", "China"),
    ("CO", "Colombia"),
    ("CR", "Costa Rica"),
    ("CU", "Cuba"),
    ("CV", "Cabo Verde"),
    ("CY", "Cyprus"),
    ("DE", "Germany"),
    ("DO", "Dominican Republic"),
    ("EC", "Ecuador"),
    ("EG", "Egypt"),
    ("ES", "Spain"),
    ("FI", "Finland"),
    ("FR", "France"),
    ("GB", "United Kingdom"),
    ("GQ", "Equatorial Guinea"),
    ("GT", "Guatemala"),
    ("HK", "Hong Kong SAR"),
    ("HN", "Honduras"),
    ("IE", "Ireland"),
    ("IN", "India"),
    ("IQ", "Iraq"),
    ("IT", "Italy"),
    ("JM", "Jamaica"),
    ("JO", "Jordan"),
    ("KW", "Kuwait"),
    ("KZ", "Kazakhstan"),
    ("LB", "Lebanon"),
    ("LI", "Liechtenstein"),
    ("LU", "Luxembourg"),
    ("MA", "Morocco"),
    ("MC", "Monaco"),
    ("ME", "Montenegro"),
    ("MO", "Macao SAR"),
    ("MX", "Mexico"),
    ("MY", "Malaysia"),
    ("MZ", "Mozambique"),
    ("NI", "Nicaragua"),
    ("NL", "Netherlands"),
    ("NZ", "New Zealand"),
    ("PA", "Panama"),
    ("PE", "Peru"),
    ("PH", "Philippines"),
    ("PR", "Puerto Rico"),
    ("PT", "Portugal"),
    ("PY", "Paraguay"),
    ("QA", "Qatar"),
    ("RU", "Russia"),
    ("SG", "Singapore"),
    ("SV", "El Salvador"),
    ("SY", "Syria"),
    ("TW", "Taiwan"),
    ("UA", "Ukraine"),
    ("US", "United States"),
    ("UY", "Uruguay"),
    ("VE", "Venezuela"),
    ("ZA", "South Africa"),
];

/// A tag's parts in lower case.
#[derive(Default, PartialEq)]
struct Parts {
    language: String,
    script: String,
    region: String,
    variants: Vec<String>,
}

fn is_region(part: &str) -> bool {
    (part.len() == 2 && part.bytes().all(|b| b.is_ascii_alphabetic())) || (part.len() == 3 && part.bytes().all(|b| b.is_ascii_digit()))
}

fn parts(tag: &str) -> Parts {
    let lower = tag.trim().replace('_', "-").to_ascii_lowercase();
    // A tag is a handful of short parts; what follows a single letter (`-x-…`) is private.
    let mut subtags = lower.split('-').take(8);
    let mut out = Parts { language: subtags.next().unwrap_or_default().to_string(), ..Default::default() };
    for part in subtags.take_while(|p| p.len() > 1) {
        if out.region.is_empty() && out.script.is_empty() && part.len() == 4 && part.bytes().all(|b| b.is_ascii_alphabetic()) {
            out.script = part.to_string();
        } else if out.region.is_empty() && is_region(part) {
            out.region = part.to_string();
        } else {
            out.variants.push(part.to_string());
        }
    }
    // Chinese is told apart by its region here; its script says the same.
    if out.language == "zh" {
        if out.region.is_empty() && !out.script.is_empty() {
            out.region = if out.script == "hant" { "tw" } else { "cn" }.into();
        }
        out.script.clear();
    }
    out
}

/// The listed language a tag without a region means: `nl` is `nl-NL`, `sr-Latn` is `sr-Latn-RS`.
fn usual(tag: &Parts) -> Option<&'static (&'static str, &'static str)> {
    if tag.language.is_empty() {
        return None;
    }
    let own = LANGUAGES.iter().find(|(listed, _)| {
        let listed = parts(listed);
        listed.language == tag.language && (tag.script.is_empty() || listed.script == tag.script) && listed.variants == tag.variants
    });
    // An older code (`ces`, `eng`) for a language that is proofed.
    let proofed = ProofLang::from_tag(Some(&tag.language));
    own.or_else(|| LANGUAGES.iter().find(|(listed, _)| proofed != ProofLang::Other && ProofLang::from_tag(Some(listed)) == proofed))
}

/// Whether two tags name the same language as the lists show it: the same but for case, a region or
/// script one leaves out, or an older code (`ces` and `cs-CZ`).
pub(crate) fn same(a: &str, b: &str) -> bool {
    if a.eq_ignore_ascii_case(b) {
        return true;
    }
    let (mut x, mut y) = (parts(a), parts(b));
    let proofed = |tag| ProofLang::from_tag(Some(tag));
    if x.language.is_empty() || y.language.is_empty() || (x.language != y.language && (proofed(a) != proofed(b) || proofed(a) == ProofLang::Other)) {
        return false;
    }
    for tag in [&mut x, &mut y] {
        if tag.region.is_empty()
            && let Some((listed, _)) = usual(tag)
        {
            let listed = parts(listed);
            tag.region = listed.region;
            tag.script = if tag.script.is_empty() { listed.script } else { std::mem::take(&mut tag.script) };
        }
        if tag.language == "sr" && tag.script.is_empty() {
            tag.script = "cyrl".into();
        }
    }
    let agree = |a: &str, b: &str| a.is_empty() || b.is_empty() || a == b;
    x.region == y.region && agree(&x.script, &y.script) && x.variants == y.variants
}

/// The tag text in a pack's language is marked with, as Word writes it: `hu-HU` for the pack `hu`,
/// `de-AT` for `de-at`.
pub(crate) fn tag_for_pack(locale: &str) -> String {
    let tag = parts(locale);
    if tag.region.is_empty()
        && let Some((listed, _)) = usual(&tag)
    {
        return (*listed).to_string();
    }
    let script = tag.script.char_indices().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect();
    let all = [tag.language, script, tag.region.to_ascii_uppercase()].into_iter().chain(tag.variants);
    all.filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-")
}

/// A language's name: one the lists have, or a language and a region they don't have together.
enum Name<'a> {
    Listed(&'a str),
    Regional(&'static str, Cow<'static, str>),
}

fn name_of(tag: &str) -> Name<'_> {
    let listed = LANGUAGES.iter().find(|(t, _)| t.eq_ignore_ascii_case(tag)).or_else(|| LANGUAGES.iter().find(|(t, _)| same(t, tag)));
    if let Some((_, name)) = listed {
        return Name::Listed(name);
    }
    let own = parts(tag);
    match LANGUAGES.iter().find(|(t, _)| parts(t).language == own.language) {
        Some((_, name)) if !own.region.is_empty() => {
            let code = own.region.to_ascii_uppercase();
            let region = REGIONS.iter().find(|(c, _)| *c == code).map_or(Cow::Owned(code), |(_, name)| Cow::Borrowed(*name));
            Name::Regional(name.split(" (").next().unwrap_or(name), region)
        }
        _ => Name::Listed(tag),
    }
}

/// The language's name in the interface's language. No tag is US English, as in the text.
pub(crate) fn shown(tag: Option<&str>) -> String {
    match name_of(tag.unwrap_or("en-US")) {
        Name::Listed(name) => tl!(name).to_string(),
        Name::Regional(language, region) => crate::i18n::fmt(tl!("{language} ({region})"), &[("language", tl!(language)), ("region", tl!(&region))]),
    }
}

/// The languages named here, in this order: tags and names in the interface's language.
pub(crate) fn named() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().map(|(tag, name)| (*tag, tl!(name)))
}

/// The Language dialog's list: every language named here, those of the language packs, and
/// `current` when it is none of them. Tags and names, by name.
pub(crate) fn all(current: &str) -> Vec<(String, String)> {
    let mut tags: Vec<String> = LANGUAGES.iter().map(|(t, _)| t.to_string()).collect();
    let packs = packs::PACKS.iter().map(|pack| tag_for_pack(pack.locale));
    for tag in packs.chain((!current.is_empty()).then(|| current.to_string())) {
        if !tags.contains(&tag) && !tags.iter().any(|t| same(t, &tag)) {
            tags.push(tag);
        }
    }
    let mut out: Vec<(String, String)> = tags.into_iter().map(|t| (shown(Some(&t)), t)).map(|(name, tag)| (tag, name)).collect();
    out.sort_by_cached_key(|(_, name)| name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_show_by_name() {
        for (tag, name) in [
            ("en-US", "English (United States)"),
            ("EN-us", "English (United States)"),
            ("en", "English (United States)"),
            ("en-SG", "English (Singapore)"),
            ("de_AT", "German (Austria)"),
            ("de", "German (Germany)"),
            ("hu", "Hungarian"),
            ("ces", "Czech"),
            ("pt", "Portuguese (Brazil)"),
            ("pt-AO", "Portuguese (Angola)"),
            ("PT-br-x-test", "Portuguese (Brazil)"),
            ("fr-CA", "French (Canada)"),
            ("es-419", "Spanish (Latin America)"),
            ("sr-RS", "Serbian (Cyrillic)"),
            ("sr-Latn", "Serbian (Latin)"),
            ("sr-Latn-BA", "Serbian (Bosnia and Herzegovina)"),
            ("ca-valencia", "Catalan (Valencian)"),
            ("zh-Hans", "Chinese (Simplified)"),
            ("zh-Hant-TW", "Chinese (Traditional)"),
            ("zh-HK", "Chinese (Hong Kong SAR)"),
            ("sv-FI", "Swedish (Finland)"),
            ("en-ZZ", "English (ZZ)"),
            ("xx-YY", "xx-YY"),
            ("", ""),
            ("ไทย", "ไทย"),
        ] {
            assert_eq!(shown(Some(tag)), name, "{tag}");
        }
        assert_eq!(shown(None), "English (United States)");
    }

    #[test]
    fn tags_of_one_language_are_the_same() {
        for (a, b) in [("nl", "nl-NL"), ("ces", "cs-CZ"), ("PL-pl", "pl"), ("pt", "pt-BR"), ("zh-Hans-CN", "zh-CN"), ("sr", "sr-Cyrl-RS")] {
            assert!(same(a, b) && same(b, a), "{a} {b}");
        }
        for (a, b) in [
            ("en-NZ", "en-GB"),
            ("sv-FI", "sv-SE"),
            ("sr-Latn-RS", "sr-RS"),
            ("ca-ES-valencia", "ca"),
            ("zh-Hant", "zh-CN"),
            ("xx", "yy"),
            ("xx", "xx-AA"),
            ("", "en"),
        ] {
            assert!(!same(a, b) && !same(b, a), "{a} {b}");
        }
    }

    /// Every pack's language is listed once, by a name rather than a code, under a tag that is
    /// proofed with that pack.
    #[test]
    fn the_list_has_every_pack_once() {
        let list = all("de-LI");
        assert!(list.iter().any(|(tag, name)| tag == "de-LI" && name == "German (Liechtenstein)"));
        for (i, (tag, name)) in list.iter().enumerate() {
            assert!(name != tag && !list.iter().skip(i + 1).any(|(t, n)| n == name || same(t, tag)), "{tag}: {name}");
        }
        for pack in packs::PACKS {
            let tag = tag_for_pack(pack.locale);
            assert!(list.iter().any(|(t, _)| *t == tag), "{tag}");
            assert_eq!(ProofLang::from_tag(Some(&tag)), ProofLang::from_tag(Some(pack.locale)), "{tag}");
        }
        assert_eq!((tag_for_pack("hu"), tag_for_pack("de-at"), tag_for_pack("sr-latn")), ("hu-HU".into(), "de-AT".into(), "sr-Latn-RS".into()));
    }
}
