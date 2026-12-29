//! Find results that follow the document: the Navigation pane lists them long after the search.

use std::sync::Arc;

use doc4me_doc::{Block, Path, Pos, StoryRef};

use super::Session;

/// What a search looked for and where. The same search run again has an equal key, whatever it
/// finds then; another text, option, story or limit to a selection makes it another search.
#[derive(Clone, Debug, PartialEq)]
pub struct FindKey {
    document: u64,
    query: String,
    options: [bool; 9],
    fuzzy: crate::cmd::find_pattern::Fuzzy,
    story: StoryRef,
    in_selection: bool,
}

/// What the current results were found in, so that they can be found again after an edit.
#[derive(Clone, Debug)]
pub struct FoundIn {
    key: FindKey,
    document: u64,
    rev: u64,
    story: StoryRef,
    /// The selection the search was limited to, with the story's blocks as they were then.
    scope: Option<(Pos, Pos, Vec<Arc<Block>>)>,
}

impl Session {
    /// Keep `found` as the current results: every match in `story`, or in `scope` of it.
    pub(crate) fn set_find_results(&mut self, found: Vec<(Pos, Pos)>, story: StoryRef, scope: Option<(Pos, Pos)>) {
        let scope = scope.and_then(|(a, b)| self.doc.story(story).map(|blocks| (a, b, blocks.clone())));
        let key = self.key_of_search(story, scope.is_some());
        self.find.results = found;
        self.find.found_in = Some(FoundIn { key, document: self.document_id(), rev: self.rev(), story, scope });
    }

    /// The key a search of `story` with the settings as they are now has.
    fn key_of_search(&self, story: StoryRef, in_selection: bool) -> FindKey {
        let f = &self.find;
        FindKey {
            document: self.document_id(),
            query: f.query.clone(),
            options: [f.match_case, f.whole_word, f.regex, f.wildcards, f.literal, f.match_prefix, f.match_suffix, f.ignore_punct, f.ignore_space],
            fuzzy: f.fuzzy,
            story,
            in_selection,
        }
    }

    /// The search the current results came from (`None`: there are none, or they were cleared).
    /// A list of results is its owner's for as long as this stays the search it ran.
    pub fn find_key(&self) -> Option<&FindKey> {
        self.find.found_in.as_ref().map(|from| &from.key)
    }

    /// The search [`Session::find_highlights`] marks.
    pub fn highlight_key(&self) -> FindKey {
        self.key_of_search(StoryRef::Body, false)
    }

    pub fn clear_find_results(&mut self) {
        self.find.results.clear();
        self.find.found_in = None;
    }

    /// After a command: a search limited to a selection follows its edit while the caret still
    /// tells where that was, rather than when the results are next looked at.
    pub(crate) fn follow_find_scope(&mut self) {
        if self.find.found_in.as_ref().is_some_and(|from| from.scope.is_some() && from.rev != self.rev()) {
            self.find_results();
        }
    }

    /// The document was put back after a command failed: whatever the command searched is of a
    /// document that is no more, though the revision may read the same. They are found again when
    /// next asked for.
    pub(crate) fn find_again(&mut self) {
        if let Some(from) = &mut self.find.found_in {
            from.rev = u64::MAX;
        }
    }

    /// The results of a search limited to a selection, for [`Self::keep_find_scope`].
    pub(crate) fn scoped_find(&self) -> Option<(Vec<(Pos, Pos)>, Option<FoundIn>)> {
        let from = self.find.found_in.as_ref().filter(|from| from.scope.is_some())?;
        Some((self.find.results.clone(), Some(from.clone())))
    }

    /// Put back the results `kept` of a search limited to a selection that a Replace searched over.
    pub(crate) fn keep_find_scope(&mut self, (results, from): (Vec<(Pos, Pos)>, Option<FoundIn>)) {
        if from.as_ref().is_some_and(|f| f.scope.is_some()) {
            self.find.results = results;
            self.find.found_in = from;
        }
    }

    /// The current Find results, searched again after an edit in the story they were found in,
    /// wherever the caret is now. Moves no selection and changes no document. A search limited to
    /// a selection follows it, and ends when the edit leaves no telling where it is.
    pub fn find_results(&mut self) -> &[(Pos, Pos)] {
        let Some(from) = self.find.found_in.clone() else { return &self.find.results };
        if from.document == self.document_id() && from.rev == self.rev() {
            return &self.find.results;
        }
        let now = self.doc.story(from.story).cloned();
        let caret = self.sel.focus.clone();
        let scope = match (&from.scope, &now) {
            _ if from.document != self.document_id() => None,
            (None, Some(_)) => Some(None),
            (Some((a, b, before)), Some(now)) => {
                follow(before, now, a, false, &caret).zip(follow(before, now, b, true, &caret)).filter(|(a, b)| a < b).map(Some)
            }
            (_, None) => None,
        };
        let Some(scope) = scope else {
            self.clear_find_results();
            return &self.find.results;
        };
        let mut found = crate::cmd::edit::search(self, from.story).unwrap_or_default();
        if let Some((a, b)) = &scope {
            found.retain(|(x, y)| x >= a && y <= b);
        }
        self.find.current = self.find.current.min(found.len().saturating_sub(1));
        self.set_find_results(found, from.story, scope);
        &self.find.results
    }
}

/// Where position `p` of `before` is in `after`: moved with the blocks, or the text of its one
/// paragraph, around the edit. `end`: `p` ends a range, so text put in right at it stays outside.
fn follow(before: &[Arc<Block>], after: &[Arc<Block>], p: &Pos, end: bool, caret: &Pos) -> Option<Pos> {
    let same = |(a, b): &(&Arc<Block>, &Arc<Block>)| Arc::ptr_eq(a, b) || a == b;
    let head = before.iter().zip(after).take_while(same).count();
    let room = before.len().min(after.len()).saturating_sub(head);
    let tail = before.iter().rev().zip(after.iter().rev()).take(room).take_while(same).count();
    let (Some(first), rest) = (p.path.0.first().copied().map(|i| i as usize), p.path.0.get(1..)?) else { return None };
    if first < head {
        return Some(p.clone());
    }
    let changed_end = before.len().checked_sub(tail)?;
    if first >= changed_end {
        let at = after.len().checked_sub(before.len().checked_sub(first)?)?;
        let path = std::iter::once(u32::try_from(at).ok()?).chain(rest.iter().copied()).collect();
        return Some(Pos { path: Path(path), ..p.clone() });
    }
    // One paragraph changed into one other.
    if changed_end != head.checked_add(1)? || after.len().checked_sub(tail)? != changed_end || !rest.is_empty() {
        return None;
    }
    let (Block::Para(old), Block::Para(new)) = (before.get(head)?.as_ref(), after.get(head)?.as_ref()) else { return None };
    let off =
        follow_offset(old.text.as_bytes(), new.text.as_bytes(), p.off, end, (caret.story == p.story && caret.path == p.path).then_some(caret.off))?;
    Some(Pos { off: new.clamp(off), ..p.clone() })
}

/// Where byte `off` of `old` is in `new`. Repeated words can leave two readings of one edit
/// ("cat" typed before or after another "cat"): `caret`, at the end of what was typed or where
/// text was deleted, tells which. `None` when nothing does, or the edit replaced the text there.
pub(super) fn follow_offset(old: &[u8], new: &[u8], off: usize, end: bool, caret: Option<usize>) -> Option<usize> {
    let same_start = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let same_end = old.iter().rev().zip(new.iter().rev()).take_while(|(a, b)| a == b).count();
    let before = (off <= same_start).then_some(off);
    let after = old.len().checked_sub(off).filter(|left| *left <= same_end).and_then(|left| new.len().checked_sub(left));
    let (Some(kept), Some(moved)) = (before, after) else { return before.or(after) };
    if kept == moved {
        return before;
    }
    // `old[from..to]` became `new[from..caret]`: what follows the caret is what followed `to`.
    let by_caret = caret.and_then(|c| {
        let left = new.len().checked_sub(c).filter(|left| *left <= same_end)?;
        let to = old.len().checked_sub(left)?;
        Some((same_start.min(to).min(c), to))
    });
    // Without a caret in the text, the edit is certain only where the two readings touch.
    let (from, to) = by_caret.or_else(|| (old.len().checked_sub(same_end) == Some(same_start)).then_some((same_start, same_start)))?;
    if off < from || (off == from && (end || from < to)) { Some(kept) } else { (off >= to).then_some(moved) }
}
