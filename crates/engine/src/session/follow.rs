//! Positions that follow edits made elsewhere: a window's caret stays in its text while another
//! window on the same document types above it.

use std::sync::Arc;

use doc4me_doc::{Block, Cell, Path, Pos, Row, StoryRef, Table};

use super::find_results::follow_offset;
use super::{Selection, Session};

/// Tables in tables looked into; positions deeper than that are clamped.
const MAX_DEPTH: usize = 32;

/// The stories a view's positions are in, as they were at a revision of its document. Blocks are
/// shared, so this costs a list of pointers.
#[derive(Clone, Default)]
pub(super) struct Seen {
    document_id: u64,
    rev: u64,
    stories: Vec<(StoryRef, Vec<Arc<Block>>)>,
}

impl Seen {
    /// The stories `wanted` as they are in `s` now. `last`, when it is of this very revision,
    /// gives those it has, so windows drawn frame after frame copy nothing.
    pub fn of(s: &Session, wanted: impl Iterator<Item = StoryRef>, last: Seen) -> Seen {
        let mut seen = if last.document_id == s.document_id && last.rev == s.rev {
            last
        } else {
            Seen { document_id: s.document_id, rev: s.rev, stories: Vec::new() }
        };
        for story in wanted {
            if !seen.stories.iter().any(|(r, _)| *r == story)
                && let Some(blocks) = s.doc.story(story)
            {
                seen.stories.push((story, blocks.clone()));
            }
        }
        seen
    }

    /// Where `sel` is in `s` now. `caret` is where the last edit left the other window's.
    pub fn follow(&self, s: &Session, sel: &Selection, caret: &Pos) -> Selection {
        if self.document_id != s.document_id {
            return sel.clone();
        }
        let range = !sel.is_collapsed();
        let first = sel.ordered().0;
        // Text put in right at a caret or at the end of a selection stays after it, and text put
        // in right before a selection stays out of it.
        let to = |p: &Pos| self.moved(s, p, !(range && *p == first), caret);
        Selection { anchor: to(&sel.anchor), focus: to(&sel.focus) }
    }

    fn moved(&self, s: &Session, p: &Pos, stay: bool, caret: &Pos) -> Pos {
        let before = self.stories.iter().find(|(r, _)| *r == p.story).map(|(_, b)| b);
        let (Some(before), Some(after)) = (before, s.doc.story(p.story)) else { return p.clone() };
        let caret = (caret.story == p.story).then_some((caret.path.0.as_slice(), caret.off));
        match in_blocks(before, after, &p.path.0, p.off, stay, caret, 0) {
            Some((path, off)) => Pos { story: p.story, path: Path(path), off },
            None => p.clone(),
        }
    }
}

/// How many items at the start and at the end two lists have in common.
fn common<T>(a: &[T], b: &[T], same: impl Fn(&T, &T) -> bool) -> (usize, usize) {
    let head = a.iter().zip(b).take_while(|(x, y)| same(x, y)).count();
    let room = a.len().min(b.len()).saturating_sub(head);
    let tail = a.iter().rev().zip(b.iter().rev()).take(room).take_while(|(x, y)| same(x, y)).count();
    (head, tail)
}

/// Where item `i` of a list `old` long is in one `new` long, `None` when it is among the changed.
fn moved_index(i: usize, (head, tail): (usize, usize), old: usize, new: usize) -> Option<usize> {
    if i < head {
        return Some(i);
    }
    let left = old.checked_sub(i)?;
    (left <= tail).then(|| new.checked_sub(left)).flatten()
}

type Place = (Vec<u32>, usize);

/// Where offset `off` of the paragraph at `path` in `before` is in `after`. `None` when the edit
/// leaves no telling.
fn in_blocks(
    before: &[Arc<Block>],
    after: &[Arc<Block>],
    path: &[u32],
    off: usize,
    stay: bool,
    caret: Option<(&[u32], usize)>,
    depth: usize,
) -> Option<Place> {
    let (first, rest) = path.split_first()?;
    let first = *first as usize;
    let ends = common(before, after, |a, b| Arc::ptr_eq(a, b) || a == b);
    let at = |i: usize, rest: Vec<u32>, off: usize| Some((std::iter::once(u32::try_from(i).ok()?).chain(rest).collect(), off));
    if let Some(i) = moved_index(first, ends, before.len(), after.len()) {
        return at(i, rest.to_vec(), off);
    }
    let (head, tail) = ends;
    let (old, new) = (before.get(head..before.len().checked_sub(tail)?)?, after.get(head..after.len().checked_sub(tail)?)?);
    // As many blocks as before: each is its old self, edited.
    if old.len() == new.len() {
        let inside = caret.and_then(|(p, off)| p.split_first().filter(|(i, _)| **i as usize == first).map(|(_, rest)| (rest, off)));
        return match (before.get(first)?.as_ref(), after.get(first)?.as_ref()) {
            (Block::Para(a), Block::Para(b)) if rest.is_empty() => {
                let caret = inside.filter(|(rest, _)| rest.is_empty()).map(|(_, off)| off);
                at(first, Vec::new(), in_text(a.text.as_bytes(), b.text.as_bytes(), off, stay, caret))
            }
            (Block::Table(a), Block::Table(b)) if depth < MAX_DEPTH => {
                let (rest, off) = in_table(a, b, rest, off, stay, inside, depth)?;
                at(first, rest, off)
            }
            _ => None,
        };
    }
    // Paragraphs split, joined, added or taken out: they are one run of text around the edit.
    let texts = |blocks: &[Arc<Block>]| blocks.iter().map(|b| b.as_para().map(|p| p.text.len())).collect::<Option<Vec<usize>>>();
    if let (true, Some(old_lens), Some(new_lens)) = (rest.is_empty(), texts(old), texts(new)) {
        let joined =
            |blocks: &[Arc<Block>]| blocks.iter().filter_map(|b| b.as_para()).flat_map(|p| p.text.bytes().chain(*b"\n")).collect::<Vec<u8>>();
        let start = |lens: &[usize], n: usize| lens.iter().take(n).map(|l| l.saturating_add(1)).sum::<usize>();
        let caret = caret.and_then(|(p, off)| match p {
            [i] => (*i as usize).checked_sub(head).filter(|i| *i < new_lens.len()).map(|i| start(&new_lens, i).saturating_add(off)),
            _ => None,
        });
        let mut left = in_text(&joined(old), &joined(new), start(&old_lens, first.checked_sub(head)?).saturating_add(off), stay, caret);
        for (i, len) in new_lens.iter().enumerate() {
            if left <= *len {
                return at(head.checked_add(i)?, Vec::new(), left);
            }
            left = left.checked_sub(len.checked_add(1)?)?;
        }
        // All of it went, or the end did: the start of what follows.
        return at(head.checked_add(new_lens.len())?, Vec::new(), 0);
    }
    // A table came or went among the changed blocks: the same table edited, else where it was.
    let near = new.iter().position(|b| Arc::ptr_eq(b, before.get(first).unwrap_or(b)) || Some(b) == before.get(first))?;
    at(head.checked_add(near)?, rest.to_vec(), off)
}

fn same_cell(a: &Cell, b: &Cell) -> bool {
    a.blocks == b.blocks
}

fn same_row(a: &Row, b: &Row) -> bool {
    a.cells.len() == b.cells.len() && a.cells.iter().zip(&b.cells).all(|(x, y)| same_cell(x, y))
}

fn in_table(a: &Table, b: &Table, path: &[u32], off: usize, stay: bool, caret: Option<(&[u32], usize)>, depth: usize) -> Option<Place> {
    let [r, c, rest @ ..] = path else { return None };
    let (r, c) = (*r as usize, *c as usize);
    // Told apart by what they hold: a new column narrows every cell. An edited row or cell is its old self while there are as many of them.
    let index = |i: usize, ends, old: usize, new: usize| moved_index(i, ends, old, new).or_else(|| (old == new).then_some(i));
    let r2 = index(r, common(&a.rows, &b.rows, same_row), a.rows.len(), b.rows.len())?;
    let (old, new) = (&a.rows.get(r)?.cells, &b.rows.get(r2)?.cells);
    let c2 = index(c, common(old, new, same_cell), old.len(), new.len())?;
    let caret = caret.and_then(|(p, off)| match p {
        [cr, cc, rest @ ..] if (*cr as usize, *cc as usize) == (r2, c2) => Some((rest, off)),
        _ => None,
    });
    let (inner, off) = in_blocks(&old.get(c)?.blocks, &new.get(c2)?.blocks, rest, off, stay, caret, depth.saturating_add(1))?;
    Some(([u32::try_from(r2).ok()?, u32::try_from(c2).ok()?].into_iter().chain(inner).collect(), off))
}

/// Where byte `off` of `old` is in `new`; inside replaced text, where the change starts.
fn in_text(old: &[u8], new: &[u8], off: usize, stay: bool, caret: Option<usize>) -> usize {
    follow_offset(old, new, off, stay, caret).unwrap_or_else(|| off.min(old.iter().zip(new).take_while(|(a, b)| a == b).count()))
}
