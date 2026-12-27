//! Generated lists (index, bibliography, table of figures or authorities) held as a field that runs
//! around its entries, as Word and ODT files save them. Updating one makes it a field in a
//! paragraph of its own, as Doc4Me inserts one, and drops the saved entries for new ones.
//!
//! Ported from WordCraft (MIT OR Apache-2.0).

use doc4me_doc::para::{InlineObject, OBJ};
use doc4me_doc::props::{CharProps, TabLeader};
use doc4me_doc::{Block, Path, StoryRef};

use super::citations::{list_field, list_instr};
use crate::{CmdError, Session};

/// Most paragraphs a list held as a field around its entries spans.
const MAX_WRAPPED: usize = 10_000;

/// A list held as a field around its entries.
pub(crate) struct Wrapped {
    /// The field code.
    pub instr: String,
    /// Where the field starts in the list's first block.
    pub start: usize,
    /// The block the field ends in, and the offset past its end there.
    pub last: usize,
    pub end: usize,
}

/// The list whose field starts body block `i` and runs over its entries. `None` for anything else
/// (a table of contents has its own update).
pub(crate) fn wrapped_list(s: &Session, i: usize) -> Option<Wrapped> {
    let p = s.doc.body.get(i)?.as_para()?;
    let (k, start, instr) = p.objects_with_offsets().enumerate().find_map(|(k, (off, o))| match o {
        InlineObject::FieldStart { instr, .. } => list_instr(instr).map(|instr| (k, off, instr)),
        _ => None,
    })?;
    // Only when it starts the paragraph: text before it is the document's, not the list's.
    if !p.text.get(..start).is_some_and(|t| t.chars().all(|c| c.is_whitespace() || c == OBJ)) {
        return None;
    }
    // The field end that closes it, nested fields counted from its own start (a field before it in
    // its paragraph closes before it and isn't it).
    let mut depth = 0usize;
    for (j, b) in s.doc.body.iter().enumerate().skip(i).take(MAX_WRAPPED) {
        let Some(q) = b.as_para() else { continue };
        for (at, o) in q.objects_with_offsets().skip(if j == i { k } else { 0 }) {
            match o {
                InlineObject::FieldStart { .. } => depth = depth.saturating_add(1),
                InlineObject::FieldEnd => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some(Wrapped { instr, start, last: j, end: at + OBJ.len_utf8() });
                    }
                }
                _ => {}
            }
        }
    }
    None
}

/// What [`unwrap_list`] made of a list.
pub(crate) struct Unwrapped {
    /// The list's field code; `None` when it moved to the paragraph after, to be rebuilt in its turn.
    pub instr: Option<String>,
    /// The leader before an index's page numbers.
    pub leader: Option<TabLeader>,
    /// The paragraph an index with that leader moved to, by its revision.
    pub moved: Option<(u64, TabLeader)>,
}

/// Make the list `w` at body block `i` the field's own paragraph, its saved entries gone. What
/// follows its closing field end, and its first paragraph's properties and section break, are the
/// document's and stay; so does what comes before the field in its paragraph.
pub(crate) fn unwrap_list(s: &mut Session, i: usize, w: Wrapped) -> Result<Unwrapped, CmdError> {
    let Wrapped { instr, start, last, end } = w;
    let body = StoryRef::Body;
    let mut leader = if instr.starts_with("INDEX") { super::index::wrapped_entry_leader(s, i, start, last, end) } else { None };
    // The entries between its first and last paragraphs go.
    for _ in i.saturating_add(1)..last {
        s.doc.remove_block(body, &Path::top(i + 1))?;
    }
    // Its last paragraph loses what is up to the field end, and goes when nothing is left of it
    // and it ends no section.
    let first_end = if last > i {
        let q = s.doc.para_mut(body, &Path::top(i + 1))?;
        q.delete(0, end)?;
        if q.is_empty() && q.section.is_none() {
            s.doc.remove_block(body, &Path::top(i + 1))?;
        }
        s.doc.para_mut(body, &Path::top(i))?.len()
    } else {
        end
    };
    let p = s.doc.para_mut(body, &Path::top(i))?;
    p.delete(start, first_end)?;
    let mut kind = Some(instr.clone());
    let field = InlineObject::Field { instr, result: String::new(), locked: false, dirty: false, code: false, form: None };
    p.insert_object(start, field, &CharProps::default())?;
    // What followed the field end in its own paragraph comes after the list, in a paragraph of its
    // own that takes the section break.
    let field_end = start + OBJ.len_utf8();
    if p.len() > field_end {
        let rest = p.split_off(field_end)?;
        s.doc.insert_block(body, &Path::top(i + 1), Block::Para(rest))?;
    }
    // Another list's field before it would be the paragraph's list on later updates: this one gets
    // a paragraph of its own after it.
    let mut moved = None;
    let p = s.doc.para_mut(body, &Path::top(i))?;
    if p.objects_with_offsets().any(|(off, o)| off < start && list_field(o).is_some()) {
        let list = p.split_off(start)?;
        moved = leader.take().map(|leader| (list.rev, leader));
        s.doc.insert_block(body, &Path::top(i + 1), Block::Para(list))?;
        kind = None;
    }
    s.touch();
    Ok(Unwrapped { instr: kind, leader, moved })
}
