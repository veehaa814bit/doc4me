//! What a copy puts on the browser's clipboard, free of browser types so that it is tested natively.

use doc4me_engine::clip_transfer::SystemClip;

/// A copy as the browser takes it: its text, and its HTML when it has formatting to carry. Browsers take no RTF or
/// MathML from a page.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Copy {
    pub text: String,
    pub html: Option<String>,
}

pub(crate) fn browser_copy(clip: &SystemClip) -> Copy {
    Copy { text: clip.text.clone(), html: Some(clip.html.clone()).filter(|html| !html.trim().is_empty()) }
}

/// The copies on their way to the browser's clipboard. Its writes end later and share one buffer, so two at a time lose
/// formats: a Cut, which the app puts on the clipboard twice, left only its HTML there.
#[derive(Default)]
pub(crate) struct Writes {
    current: Option<Copy>,
    next: Option<Copy>,
}

impl Writes {
    /// Whether to write `copy` now. If not, a write is under way: `copy` is what it writes, or waits for its end in
    /// place of an older one.
    pub(crate) fn start(&mut self, copy: &Copy) -> bool {
        if let Some(current) = &self.current {
            self.next = (current != copy).then(|| copy.clone());
            return false;
        }
        self.current = Some(copy.clone());
        true
    }

    /// The write under way has ended: the copy to write now, if one waits.
    pub(crate) fn ended(&mut self) -> Option<Copy> {
        self.current = self.next.take();
        self.current.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_keeps_its_html_beside_the_text() {
        let clip = |html: &str| SystemClip { text: "Bold".into(), html: html.into(), rtf: Some("{\\rtf1}".into()), ..Default::default() };
        let copy = |html: Option<&str>| Copy { text: "Bold".into(), html: html.map(Into::into) };
        assert_eq!(browser_copy(&clip("<b>Bold</b>")), copy(Some("<b>Bold</b>")));
        assert_eq!(browser_copy(&clip(" \n")), copy(None), "blank HTML is no formatting");
    }

    #[test]
    fn one_write_at_a_time_and_the_latest_copy_last() {
        let copy = |text: &str| Copy { text: text.into(), html: None };
        let mut writes = Writes::default();
        assert!(writes.start(&copy("a")));
        assert!(!writes.start(&copy("a")), "a Cut's second write is the one under way");
        assert_eq!(writes.ended(), None);
        assert!(writes.start(&copy("a")), "the same copy again, later");
        assert!(!writes.start(&copy("b")));
        assert!(!writes.start(&copy("c")));
        assert!(!writes.start(&copy("c")));
        assert_eq!(writes.ended(), Some(copy("c")), "only the latest waits");
        assert!(!writes.start(&copy("b")));
        assert!(!writes.start(&copy("c")), "copied again while it is written");
        assert_eq!(writes.ended(), None);
    }
}
