//! Load System Installed Fonts: which of the browser's local fonts are read, how many of them, and
//! what the status bar says about it. Free of browser types, so it is tested natively.

use std::collections::BTreeSet;

use doc4me_engine::cmd::font::font_key;
use doc4me_fonts::UserFontError;

/// Most local fonts looked at, including those that are passed over.
const MAX_LISTED: u32 = 4000;
/// Most local fonts that one load adds (a designer's machine has thousands).
const MAX_FONTS: usize = 500;
/// Most font bytes that one load takes in (wasm memory is small).
const MAX_BYTES: usize = 256 << 20;

/// The order to read `count` listed fonts in: every face of the families the document asks for
/// (`preferred`, as [`font_key`]s) and then the rest, each group in the browser's own order.
pub(crate) fn reading_order(count: u32, preferred: &BTreeSet<String>, mut family_at: impl FnMut(u32) -> Option<String>) -> Vec<u32> {
    let all = 0..count.min(MAX_LISTED);
    if preferred.is_empty() {
        return all.collect();
    }
    let (mut asked_for, rest): (Vec<_>, Vec<_>) = all.partition(|&i| family_at(i).is_some_and(|family| preferred.contains(&font_key(&family))));
    asked_for.extend(rest);
    asked_for
}

/// What one load has taken in so far.
#[derive(Default)]
pub(crate) struct Budget {
    pub(crate) fonts: usize,
    pub(crate) bytes: usize,
}

impl Budget {
    pub(crate) fn is_spent(&self) -> bool {
        self.fonts >= MAX_FONTS || self.bytes >= MAX_BYTES
    }

    pub(crate) fn has_room_for(&self, bytes: usize) -> bool {
        self.bytes.saturating_add(bytes) <= MAX_BYTES
    }

    /// A font that is there already isn't kept, so it leaves its room to the fonts after it; a second
    /// load would otherwise spend everything on the fonts of the first. A refused font counts.
    pub(crate) fn record<T>(&mut self, bytes: usize, result: &Result<T, UserFontError>) {
        if matches!(result, Err(UserFontError::AlreadyAvailable(_))) {
            return;
        }
        self.fonts += usize::from(result.is_ok());
        self.bytes = self.bytes.saturating_add(bytes);
    }
}

/// How a load ended.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Outcome {
    /// This many fonts were added.
    Loaded(usize),
    /// None was added, and some were passed over or never looked at.
    NoneLoaded,
    /// The browser listed no fonts.
    NoneFound,
    /// None was added because each of them was available already.
    AllAvailable,
}

/// The outcome after looking at `examined` of the `listed` fonts, adding `loaded` of them and
/// passing over `skipped` that couldn't be read, were too large or were refused.
pub(crate) fn outcome(listed: u32, examined: u32, loaded: usize, skipped: usize) -> Outcome {
    if loaded > 0 {
        Outcome::Loaded(loaded)
    } else if listed == 0 {
        Outcome::NoneFound
    } else if skipped > 0 || examined < listed {
        Outcome::NoneLoaded
    } else {
        Outcome::AllAvailable
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_the_document_asks_for_are_read_first() {
        let preferred = [font_key("Requested Sans"), font_key("Requested Serif")].into_iter().collect();
        let families = [Some("Ordinary"), Some(" requested sans "), None, Some("Requested Serif"), Some("REQUESTED SANS"), Some("Last")];
        let order = reading_order(families.len() as u32, &preferred, |i| families[i as usize].map(str::to_owned));
        assert_eq!(order, [1, 3, 4, 0, 2, 5]);
        assert_eq!(reading_order(3, &BTreeSet::new(), |_| panic!("no need to look")), [0, 1, 2]);
        let mut looked_at = 0;
        let order = reading_order(u32::MAX, &preferred, |_| {
            looked_at += 1;
            None
        });
        assert_eq!((looked_at, order.len()), (MAX_LISTED, MAX_LISTED as usize));
    }

    /// Eight fonts of 40 MB: six fit in one load, and the next goes on after them.
    #[test]
    fn a_second_load_goes_on_after_the_fonts_of_the_first() {
        const SIZE: usize = 40 << 20;
        let mut installed = BTreeSet::new();
        let mut load = || {
            let mut budget = Budget::default();
            for font in 1..=8 {
                if budget.is_spent() || !budget.has_room_for(SIZE) {
                    continue;
                }
                let result = if installed.insert(font) { Ok(()) } else { Err(UserFontError::AlreadyAvailable(Vec::new())) };
                budget.record(SIZE, &result);
            }
            (budget.fonts, installed.len())
        };
        assert_eq!([load(), load(), load()], [(6, 6), (2, 8), (0, 8)]);
        // A file that is no font was read for nothing: it counts.
        let mut budget = Budget::default();
        budget.record::<()>(MAX_BYTES, &Err(UserFontError::TooMany));
        assert!(budget.is_spent());
    }

    #[test]
    fn the_status_says_what_happened() {
        assert_eq!(outcome(5, 5, 2, 3), Outcome::Loaded(2));
        assert_eq!(outcome(0, 0, 0, 0), Outcome::NoneFound);
        assert_eq!(outcome(5, 5, 0, 0), Outcome::AllAvailable);
        assert_eq!(outcome(5, 5, 0, 1), Outcome::NoneLoaded);
        assert_eq!(outcome(5, 3, 0, 0), Outcome::NoneLoaded, "a limit stopped the load");
    }
}
