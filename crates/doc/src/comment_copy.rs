//! Comments in copied text (after KhianKrub's `comment_copy.rs`): a copy carries the comments anchored in it with their
//! replies, and pasting it gives them ids and text of their own, so editing or deleting the
//! pasted comment leaves the original alone. Text that was cut keeps its comment: a move.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::edit::{BoxBudget, Fragment, each_para, each_para_mut};
use crate::para::{InlineObject, OBJ};
use crate::{Block, Comment, Document, Paragraph, Part, PartKind, Pos, Result, free_id};

/// Which of a comment's two anchors some content holds.
#[derive(Clone, Copy, Default)]
struct Ends {
    start: bool,
    end: bool,
}

/// What pasting does with a comment's anchors.
#[derive(Clone, Copy)]
enum Fate {
    /// They come back to the comment they were cut from.
    Keep,
    /// They go to this new comment.
    Copy(u32),
    /// Part of the commented text was copied, or its comment is unknown: no comment.
    Drop,
}

/// The comment an anchor belongs to, and whether it is the start.
fn anchor(o: &InlineObject) -> Option<(u32, bool)> {
    match o {
        InlineObject::CommentStart { id } => Some((*id, true)),
        InlineObject::CommentEnd { id } => Some((*id, false)),
        _ => None,
    }
}

fn add_ends(p: &Paragraph, out: &mut BTreeMap<u32, Ends>) {
    for (id, start) in p.objects.iter().filter_map(anchor) {
        let e = out.entry(id).or_default();
        if start {
            e.start = true;
        } else {
            e.end = true;
        }
    }
}

fn ends_in<'a>(blocks: impl Iterator<Item = &'a Block>) -> BTreeMap<u32, Ends> {
    let mut out = BTreeMap::new();
    for b in blocks {
        each_para(b, 0, &mut |p| add_ends(p, &mut out));
    }
    out
}

/// The topmost comment of `id`'s thread among `comments` (a parent cycle from a hostile file ends
/// the walk).
fn root(comments: &BTreeMap<u32, Comment>, id: u32) -> u32 {
    let mut seen = BTreeSet::from([id]);
    let mut at = id;
    while let Some(up) = comments.get(&at).and_then(|c| c.parent).filter(|p| comments.contains_key(p)) {
        if !seen.insert(up) {
            break;
        }
        at = up;
    }
    at
}

fn rewrite(b: &mut Block, fates: &BTreeMap<u32, Fate>, unknown: Fate) {
    each_para_mut(b, 0, &mut |p| {
        let mut changed = false;
        for off in p.object_offsets().into_iter().rev() {
            let Some((id, _)) = p.object_at(off).and_then(anchor) else { continue };
            match fates.get(&id).copied().unwrap_or(unknown) {
                Fate::Keep => {}
                Fate::Copy(new) => {
                    if let Some(InlineObject::CommentStart { id } | InlineObject::CommentEnd { id }) = p.object_at_mut(off) {
                        *id = new;
                        changed = true;
                    }
                }
                Fate::Drop => changed |= p.delete(off, off + OBJ.len_utf8()).is_ok(),
            }
        }
        if changed {
            p.touch();
        }
    });
}

impl Document {
    /// `a..b` in order, widened over the comment anchors right beside it when it covers all of
    /// the text they enclose. Anchors take no room on the page, so a selection of a comment's
    /// whole text can end up on either side of them.
    pub fn widen_to_comments(&self, a: &Pos, b: &Pos) -> (Pos, Pos) {
        let (mut a, mut b) = if a <= b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) };
        if a == b || a.story != b.story {
            return (a, b);
        }
        let len = OBJ.len_utf8();
        // The anchors touching each end from outside, nearest first: (position, comment, start?).
        let (mut before, mut after) = (Vec::new(), Vec::new());
        if let Some(p) = self.para_at(&a) {
            let mut off = a.off;
            while let Some(at) = off.checked_sub(len)
                && let Some((id, start)) = p.object_at(at).and_then(anchor)
            {
                before.push((at, id, start));
                off = at;
            }
        }
        if let Some(p) = self.para_at(&b) {
            let mut off = b.off;
            while let Some((id, start)) = p.object_at(off).and_then(anchor) {
                off += len;
                after.push((off, id, start));
            }
        }
        if before.is_empty() && after.is_empty() {
            return (a, b);
        }
        let mut inside: BTreeMap<u32, Ends> = BTreeMap::new();
        for path in self.paths_between(&a, &b) {
            let Some(p) = self.para(a.story, &path) else { continue };
            let from = if path == a.path { a.off } else { 0 };
            let to = if path == b.path { b.off } else { p.len() };
            for (id, start) in p.object_offsets().into_iter().filter(|o| (from..to).contains(o)).filter_map(|o| p.object_at(o).and_then(anchor)) {
                let e = inside.entry(id).or_default();
                e.start |= start;
                e.end |= !start;
            }
        }
        let ends = |id: u32| inside.get(&id).copied().unwrap_or_default();
        let first = before.iter().rev().find(|(_, id, start)| *start && (ends(*id).end || after.iter().any(|(_, i, s)| i == id && !s)));
        let last = after.iter().rev().find(|(_, id, start)| !start && (ends(*id).start || before.iter().any(|(_, i, s)| i == id && *s)));
        if let Some((off, ..)) = first {
            a.off = *off;
        }
        if let Some((off, ..)) = last {
            b.off = *off;
        }
        (a, b)
    }

    /// The comments anchored in copied content (`blocks` and its text boxes, `parts`) with every
    /// reply below them; their text is added to `parts`.
    pub(crate) fn copied_comments(&self, blocks: &[Block], parts: &mut BTreeMap<u32, Part>) -> BTreeMap<u32, Comment> {
        if self.comments.is_empty() {
            return BTreeMap::new();
        }
        let stories = parts.values().flat_map(|p| p.blocks.iter().map(|b| &**b));
        let mut todo: Vec<u32> = ends_in(blocks.iter().chain(stories)).into_keys().collect();
        let mut replies: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
        for (id, c) in &self.comments {
            if let Some(parent) = c.parent {
                replies.entry(parent).or_default().push(*id);
            }
        }
        let mut out = BTreeMap::new();
        while let Some(id) = todo.pop() {
            let Some(c) = self.comments.get(&id).filter(|_| !out.contains_key(&id)) else { continue };
            if let Some(part) = self.parts.get(&c.part) {
                parts.insert(c.part, part.clone());
            }
            out.insert(id, c.clone());
            todo.extend(replies.get(&id).into_iter().flatten());
        }
        out
    }

    /// Give the comments anchored in content about to be pasted (`blocks` and its text boxes,
    /// `parts`) ids and text of their own, replies included. A comment of this document whose
    /// anchors are gone was cut with its text, so it is kept: the paste moves it.
    pub(crate) fn adopt_comments(
        &mut self,
        blocks: &mut [Block],
        parts: &mut BTreeMap<u32, Part>,
        frag: &Fragment,
        budget: &mut BoxBudget,
    ) -> Result<()> {
        let comments = &frag.comments;
        // Blocks moved about within the document without the rest of it keep the anchors they have;
        // a whole copy's unknown anchors belong to a comment that didn't come with it.
        let unknown = if frag.styles.is_some() { Fate::Drop } else { Fate::Keep };
        let boxes = parts.values().filter(|p| p.kind == PartKind::TextBox).flat_map(|p| p.blocks.iter().map(|b| &**b));
        let pasted = ends_in(blocks.iter().chain(boxes));
        if pasted.is_empty() {
            return Ok(());
        }
        let here = ends_in(self.body.iter().chain(self.parts.values().flat_map(|p| p.blocks.iter())).map(|b| &**b));
        // The same comment, not one of another document that happens to have its id.
        let ours = |id: u32| {
            self.comments
                .get(&id)
                .zip(comments.get(&id))
                .is_some_and(|(x, y)| x.part == y.part && x.author == y.author && x.date == y.date && x.parent == y.parent)
        };
        // A thread stays together, so its first comment decides for all of it.
        let mut fates: BTreeMap<u32, Fate> = BTreeMap::new();
        let mut copies: Vec<(u32, &Comment)> = Vec::new();
        for (id, c) in comments {
            let top = root(comments, *id);
            let (new, old) = (pasted.get(&top).copied().unwrap_or_default(), here.get(&top).copied().unwrap_or_default());
            if ours(top) && ours(*id) && !(new.start && old.start) && !(new.end && old.end) {
                fates.insert(*id, Fate::Keep);
            } else if new.start && new.end {
                copies.push((*id, c));
            }
        }
        let mut new_ids: BTreeMap<u32, u32> = BTreeMap::new();
        for (old, c) in &copies {
            let mut text = parts.get(&c.part).filter(|p| p.kind == PartKind::Comment).map(|p| p.blocks.clone()).unwrap_or_default();
            for b in text.iter_mut() {
                self.adopt_parts(std::slice::from_mut(Arc::make_mut(b)), parts, frag.styles.is_none(), 0, budget)?;
            }
            let id = free_id(self.comments.keys().copied(), 0);
            let part = self.add_part(PartKind::Comment, text);
            // Word's durable id names one comment, so the copy gets its own when saved.
            self.comments.insert(id, Comment { part, durable_id: None, parent: None, ..(*c).clone() });
            new_ids.insert(*old, id);
            fates.insert(*old, Fate::Copy(id));
        }
        for (old, c) in &copies {
            let parent = c.parent.and_then(|p| new_ids.get(&p)).copied();
            if let Some(copy) = new_ids.get(old).and_then(|id| self.comments.get_mut(id)) {
                copy.parent = parent;
            }
        }
        for b in blocks.iter_mut() {
            rewrite(b, &fates, unknown);
        }
        for p in parts.values_mut().filter(|p| p.kind == PartKind::TextBox) {
            for b in &mut p.blocks {
                if !ends_in(std::iter::once(&**b)).is_empty() {
                    rewrite(Arc::make_mut(b), &fates, unknown);
                }
            }
        }
        Ok(())
    }
}
