//! What Compare changed besides the text, so that rejecting everything can put it back.

use serde::{Deserialize, Serialize};

use crate::Document;

/// The header/footer selection flags Compare changed to show the First and Even stories it
/// inserted, with the values they had, so `Reject All` can put them back (#5837).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct CompareHfFlags {
    /// Sections whose `title_page` Compare changed: the section's ordinal index in
    /// `Document::sections()` (`None` = the last section) and the value it had.
    pub title_page: Vec<(Option<usize>, bool)>,
    /// `even_odd_headers` before Compare changed it.
    pub even_odd: Option<bool>,
}

impl Document {
    /// Whether any section carries a `compare_title_page` tag.
    pub fn has_live_compare_title_page(&self) -> bool {
        !self.live_compare_title_page().is_empty()
    }

    /// The [`CompareHfFlags::title_page`] entries of the sections tagged now.
    fn live_compare_title_page(&self) -> Vec<(Option<usize>, bool)> {
        let sections = self.sections();
        let last = sections.len().saturating_sub(1);
        sections.iter().enumerate().filter_map(|(i, (_, s))| s.compare_title_page.0.map(|orig| ((i != last).then_some(i), orig))).collect()
    }

    /// Rebuilds the record's `title_page` list from the section tags, dropping the record when
    /// nothing remains tracked.
    pub fn sync_compare_hf_title_page(&mut self) {
        let title_page = self.live_compare_title_page();
        if let Some(flags) = self.compare_hf.as_mut() {
            flags.title_page = title_page;
            if flags.title_page.is_empty() && flags.even_odd.is_none() {
                self.compare_hf = None;
            }
        }
    }

    /// Drops the record and the section tags, leaving the flags as they are.
    pub fn clear_compare_hf(&mut self) {
        self.end_compare_hf(false);
    }

    /// Puts back the `title_page` and `even_odd_headers` values from before Compare, then drops
    /// the record and the section tags.
    pub fn restore_compare_hf(&mut self) {
        self.end_compare_hf(true);
    }

    fn end_compare_hf(&mut self, restore: bool) {
        if let Some(even_odd) = self.compare_hf.take().and_then(|f| f.even_odd)
            && restore
        {
            self.settings.even_odd_headers = even_odd;
        }
        for b in &mut self.body {
            if matches!(&**b, crate::Block::Para(p) if p.section.as_ref().is_some_and(|s| s.compare_title_page.0.is_some()))
                && let crate::Block::Para(p) = std::sync::Arc::make_mut(b)
                && let Some(sec) = p.section.as_deref_mut()
                && let Some(orig) = sec.compare_title_page.0.take()
                && restore
            {
                sec.title_page = orig;
                p.touch();
            }
        }
        if let Some(orig) = self.last_section.compare_title_page.0.take()
            && restore
        {
            self.last_section.title_page = orig;
        }
    }
}
