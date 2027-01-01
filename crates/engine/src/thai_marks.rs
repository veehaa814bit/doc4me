//! Thai "type and replace" for vowels and marks above and below a consonant, as
//! input sequence checking does: a consonant holds at most one vowel above or
//! below it and one mark on top: a tone mark or a sign (การันต์ and friends), not both, so ่ then
//! ์ gives ์ (ก์, not ก่์). Typing another one of a kind replaces the one there (อิ then ี gives
//! อี, not อิี), typing the same one again changes
//! nothing, and a tone typed before its vowel moves after it (ก่ then ิ gives กิ่). Backspace then
//! removes one mark at a time, as before. Off unless
//! [`crate::cmd::tools::AutoCorrectPrefs::thai_marks`] is on.

/// Where a Thai combining mark sits over or under its consonant.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Slot {
    /// ั ิ ี ึ ื ุ ู ฺ ็: one vowel per consonant (ไม้ไต่คู้ ็ takes no tone or sign either).
    Vowel,
    /// ่ ้ ๊ ๋ (tone marks), ์ (ทัณฑฆาต) ํ (นิคหิต) ๎ (ยามักการ): one per consonant, a tone mark
    /// and การันต์ replace each other.
    Top,
}

const MAITAIKHU: char = '\u{0E47}';

fn slot(c: char) -> Option<Slot> {
    match c {
        '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | MAITAIKHU => Some(Slot::Vowel),
        '\u{0E48}'..='\u{0E4E}' => Some(Slot::Top),
        _ => None,
    }
}

/// A Thai consonant (ก–ฮ, ฤ and ฦ included): what the marks sit on.
fn consonant(c: char) -> bool {
    ('\u{0E01}'..='\u{0E2E}').contains(&c)
}

/// What typing `typed` right after `before` (the text up to the caret) should do instead of
/// inserting it: replace the marks already on the consonant before the caret (`chars`
/// characters, `bytes` UTF-8 bytes) with `text`. `None` types `typed` as it is: it isn't a Thai
/// mark, or no marks sit on a consonant before the caret yet.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Retype {
    pub chars: usize,
    pub bytes: usize,
    pub text: String,
}

pub fn retype(before: &str, typed: &str) -> Option<Retype> {
    let mut it = typed.chars();
    let (Some(mark), None) = (it.next(), it.next()) else { return None };
    let new_slot = slot(mark)?;
    let marks: Vec<char> = before.chars().rev().take_while(|c| slot(*c).is_some()).collect();
    if marks.is_empty() {
        return None;
    }
    let bytes: usize = marks.iter().map(|c| c.len_utf8()).sum();
    if !before.get(..before.len().saturating_sub(bytes))?.chars().next_back().is_some_and(consonant) {
        return None;
    }
    // The marks there, the later of two of a kind winning (tidies marks stacked before).
    let (mut vowel, mut top) = (None, None);
    for c in marks.iter().rev().copied().chain([mark]) {
        match slot(c) {
            Some(Slot::Vowel) => vowel = Some(c),
            Some(Slot::Top) => top = Some(c),
            None => {}
        }
    }
    // ไม้ไต่คู้ takes no tone or sign: the one typed last stays.
    if vowel == Some(MAITAIKHU) && top.is_some() {
        if new_slot == Slot::Top {
            vowel = None;
        } else {
            top = None;
        }
    }
    let text: String = [vowel, top].into_iter().flatten().collect();
    Some(Retype { chars: marks.len(), bytes, text })
}

#[cfg(test)]
mod thai_marks_tests {
    use super::*;

    /// Types `keys` one character at a time at the end, as the editors do.
    fn typed(keys: &str) -> String {
        let mut s = String::new();
        for k in keys.chars() {
            let k = k.to_string();
            match retype(&s, &k) {
                Some(r) => {
                    s.truncate(s.len() - r.bytes);
                    s.push_str(&r.text);
                }
                None => s.push_str(&k),
            }
        }
        s
    }

    #[test]
    fn a_new_vowel_above_replaces_the_old_one() {
        assert_eq!(typed("อิี"), "อี");
        assert_eq!(typed("อิีืึั"), "อั");
        assert_eq!(typed("กุิ"), "กิ");
        assert_eq!(typed("กิู"), "กู");
    }

    #[test]
    fn tone_marks_and_signs_do_not_stack() {
        assert_eq!(typed("อิ่่่"), "อิ่");
        assert_eq!(typed("อิ่้๊"), "อิ๊");
        assert_eq!(typed("ก์์์"), "ก์");
        assert_eq!(typed("ธิ์์"), "ธิ์");
    }

    #[test]
    fn a_tone_mark_and_karan_replace_each_other() {
        assert_eq!(typed("ก่์"), "ก์");
        assert_eq!(typed("ก์่"), "ก่");
        assert_eq!(typed("อิ่์"), "อิ์");
        assert_eq!(typed("อิ์้"), "อิ้");
        assert_eq!(typed("ก่์้์๊"), "ก๊");
        assert_eq!(typed("ก็์"), "ก์");
        assert_eq!(typed("ก์็"), "ก็");
    }

    #[test]
    fn vowels_and_tones_keep_their_order() {
        assert_eq!(typed("ก่ิ"), "กิ่");
        assert_eq!(typed("กิ่ี"), "กี่");
        assert_eq!(typed("กุ้"), "กุ้");
        assert_eq!(typed("ก็่"), "ก่");
        assert_eq!(typed("ก่็"), "ก็");
    }

    #[test]
    fn ordinary_thai_is_typed_as_it_is() {
        for w in ["สวัสดีครับ", "เก็บ", "น้ำ", "ที่นี่", "ฤทธิ์", "พิมพ์", "กี่", "ปั้น", "ภาษาไทย"]
        {
            assert_eq!(typed(w), w);
        }
        // Not on a consonant: left alone.
        assert_eq!(retype("a", "\u{0E34}"), None);
        assert_eq!(retype("กา", "\u{0E48}"), None);
        assert_eq!(retype("ก", "\u{0E48}"), None);
        assert_eq!(retype("กิ", "a"), None);
    }
}
