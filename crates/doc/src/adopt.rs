//! Bringing a whole other document's content into this one: a document kept inside another
//! (`w:altChunk`) opens as part of the text around it. Pictures, lists, styles, notes, comments,
//! tracked changes, permission ranges and embedded objects get names and numbers of their own
//! here.

use std::collections::{BTreeMap, HashSet};
use std::sync::Arc;

use crate::edit::{Fragment, each_para};
use crate::graphic::{EMBEDDED_PARTS, Embedded, EmbeddedManifest, GraphicItem, MAX_EMBEDDED_PARTS};
use crate::props::{CellMergeChange, NumRef, PropChange, TableProps};
use crate::styles::{Style, StyleKind};
use crate::{Block, Comment, Document, InlineObject, Paragraph, Part, PartKind};

/// Deepest a group's members are followed.
const MAX_GROUP_DEPTH: usize = 16;

/// Names another document's content uses, and what they are called here.
struct Relink<'a> {
    media: &'a BTreeMap<String, String>,
    embedded: &'a BTreeMap<String, String>,
    nums: &'a BTreeMap<u32, u32>,
    notes: &'a BTreeMap<u32, u32>,
    comments: &'a BTreeMap<u32, u32>,
    boxes: &'a BTreeMap<u32, Part>,
    /// Added to permission range ids: ours come first.
    perms: u32,
    /// Added to revision numbers: ours come first; the document has `revs` of its own.
    rev: u32,
    revs: u32,
    styles: &'a BTreeMap<String, String>,
    default_style: Option<&'a str>,
}

impl Relink<'_> {
    /// Its own stack: tables however deeply nested are relinked.
    fn block(&self, b: &mut Block) {
        let mut todo = vec![b];
        while let Some(b) = todo.pop() {
            match b {
                Block::Para(p) => self.para(p),
                Block::Table(t) => {
                    self.table_props(&mut t.props);
                    for row in &mut t.rows {
                        self.shift_change(&mut row.props.fmt_change);
                        row.props.ins = row.props.ins.and_then(|r| self.rev_id(r));
                        row.props.del = row.props.del.and_then(|r| self.rev_id(r));
                        if let Some(ex) = &mut row.props.exceptions {
                            self.table_props(ex);
                        }
                        for cell in &mut row.cells {
                            if let Some(pic) = &mut cell.props.picture
                                && let Some(k) = self.media.get(pic.media.as_str())
                            {
                                pic.media = k.clone();
                            }
                            self.shift_change(&mut cell.props.fmt_change);
                            cell.props.ins = cell.props.ins.and_then(|r| self.rev_id(r));
                            cell.props.del = cell.props.del.and_then(|r| self.rev_id(r));
                            let merge = cell.props.merge_change.take();
                            cell.props.merge_change = merge.and_then(|m| Some(CellMergeChange { rev: self.rev_id(m.rev)?, ..m }));
                            todo.extend(cell.blocks.iter_mut().map(Arc::make_mut));
                        }
                    }
                }
            }
        }
    }

    fn table_props(&self, props: &mut TableProps) {
        self.style(&mut props.style);
        self.shift_change(&mut props.fmt_change);
        if let Some(ch) = props.fmt_change.as_mut() {
            self.style(&mut ch.old.style);
        }
    }

    fn style(&self, id: &mut Option<String>) {
        if let Some(new) = id.as_ref().and_then(|i| self.styles.get(i)) {
            *id = Some(new.clone());
        }
    }

    /// A paragraph's style: unstyled ones take `default_style` when it's given.
    fn para_style(&self, id: &mut Option<String>) {
        match (&*id, self.default_style) {
            (None, Some(d)) => *id = Some(d.to_string()),
            _ => self.style(id),
        }
    }

    fn num(&self, n: &mut Option<NumRef>) {
        if let Some(n) = n.as_mut().filter(|n| n.num != 0) {
            n.num = self.nums.get(&n.num).copied().unwrap_or(0);
        }
    }

    /// Our id for the other document's revision `r`, if it has one.
    fn rev_id(&self, r: u32) -> Option<u32> {
        if r < self.revs { self.rev.checked_add(r) } else { None }
    }

    fn shift_change<T>(&self, c: &mut Option<Box<PropChange<T>>>) {
        match (c.as_ref().and_then(|c| self.rev_id(c.rev)), c.as_mut()) {
            (Some(v), Some(x)) => x.rev = v,
            _ => *c = None,
        }
    }

    fn para(&self, p: &mut Paragraph) {
        self.num(&mut p.props.numbering);
        self.para_style(&mut p.props.style);
        for c in p.runs.iter_mut().map(|r| &mut r.props).chain([&mut p.mark]) {
            self.style(&mut c.style);
            c.ins = c.ins.and_then(|r| self.rev_id(r));
            c.del = c.del.and_then(|r| self.rev_id(r));
            self.shift_change(&mut c.fmt_change);
            // A tracked change's old formatting names styles and lists as the live one does.
            if let Some(f) = c.fmt_change.as_mut() {
                self.style(&mut f.old.style);
            }
        }
        self.shift_change(&mut p.props.fmt_change);
        if let Some(f) = p.props.fmt_change.as_mut() {
            self.para_style(&mut f.old.style);
            self.num(&mut f.old.numbering);
        }
        if let Some(s) = p.section.as_deref_mut() {
            self.shift_change(&mut s.fmt_change);
        }
        match (p.props.num_change.as_ref().and_then(|c| self.rev_id(c.rev)), p.props.num_change.as_mut()) {
            (Some(v), Some(c)) => c.rev = v,
            _ => p.props.num_change = None,
        }
        for o in &mut p.objects {
            self.object(o, 0);
        }
        p.touch();
    }

    fn embedded(&self, e: &mut Arc<Embedded>) {
        if e.refs.iter().any(|r| !r.external && self.embedded.contains_key(&r.target)) {
            for r in Arc::make_mut(e).refs.iter_mut().filter(|r| !r.external) {
                if let Some(new) = self.embedded.get(&r.target) {
                    r.target = new.clone();
                }
            }
        }
    }

    fn object(&self, o: &mut InlineObject, depth: usize) {
        // An id that names nothing here becomes one that names nothing at all.
        let map = |m: &BTreeMap<u32, u32>, id: &mut u32| *id = m.get(id).copied().unwrap_or(u32::MAX);
        match o {
            InlineObject::Image { media, ole, .. } => {
                if let Some(k) = self.media.get(media.as_str()) {
                    *media = k.clone();
                }
                if let Some(e) = ole {
                    self.embedded(e);
                }
            }
            InlineObject::Graphic { graphic, .. } => {
                let g = Arc::make_mut(graphic);
                if let Some(e) = &mut g.source {
                    self.embedded(e);
                }
                for i in &mut g.items {
                    if let GraphicItem::Image { media, .. } = i
                        && let Some(k) = self.media.get(media.as_str())
                    {
                        *media = k.clone();
                    }
                }
            }
            InlineObject::Group { children, .. } if depth <= MAX_GROUP_DEPTH => children.iter_mut().for_each(|c| self.object(&mut c.obj, depth + 1)),
            InlineObject::NoteRef { id, .. } => map(self.notes, id),
            InlineObject::CommentStart { id } | InlineObject::CommentEnd { id } => map(self.comments, id),
            InlineObject::PermStart { id, .. } | InlineObject::PermEnd { id } => *id = id.saturating_add(self.perms),
            _ => {}
        }
        for story in o.text_box_slots() {
            if story.is_some_and(|id| !self.boxes.contains_key(&id)) {
                *story = None;
            }
        }
    }
}

/// One past the largest permission range id in `blocks`.
fn perm_end<'a>(blocks: impl Iterator<Item = &'a Arc<Block>>) -> u32 {
    let mut end = 0u32;
    for b in blocks {
        each_para(b, 0, &mut |p| {
            for o in &p.objects {
                if let InlineObject::PermStart { id, .. } | InlineObject::PermEnd { id } = o {
                    end = end.max(id.saturating_add(1));
                }
            }
        });
    }
    end
}

impl Document {
    /// The body of `src` as blocks to place in a story of this document. A style both have keeps
    /// this document's formatting, unless `keep_styles`: then the content brings its own along
    /// under new names. `perms` is the first permission range id not given out yet, moved past
    /// the ones taken; `objects` lists the parts of this document's embedded objects, which those
    /// of `src` join.
    pub fn adopt_document(&mut self, mut src: Document, keep_styles: bool, perms: &mut u32, objects: &mut EmbeddedManifest) -> Vec<Block> {
        let mut renamed = BTreeMap::new();
        let mut default_style = None;
        if keep_styles {
            if src.styles.get("Normal").is_none() {
                Arc::make_mut(&mut src.styles).upsert(Style { id: "Normal".into(), name: "Normal".into(), ..Default::default() });
            }
            // Ids given out here are taken too: two styles never get the same new one.
            let mut given = HashSet::new();
            let room = src.styles.styles.len().saturating_mul(2).saturating_add(self.styles.styles.len()).saturating_add(1);
            for st in &src.styles.styles {
                if self.styles.get(&st.id).is_some() {
                    let fresh = (1..=room)
                        .map(|n| format!("{}{n}", st.id))
                        .find(|id| self.styles.get(id).is_none() && src.styles.get(id).is_none() && !given.contains(id));
                    if let Some(fresh) = fresh {
                        given.insert(fresh.clone());
                        renamed.insert(st.id.clone(), fresh);
                    }
                }
            }
            default_style = Some(renamed.get("Normal").cloned().unwrap_or_else(|| "Normal".into()));
        }
        let restyle = |id: &mut Option<String>| {
            if let Some(new) = id.as_ref().and_then(|i| renamed.get(i)) {
                *id = Some(new.clone());
            }
        };
        let mut media = BTreeMap::new();
        for (key, data) in &src.media {
            let ext = key.rsplit_once('.').map(|(_, e)| e).unwrap_or("png");
            media.insert(key.clone(), self.add_media(data.to_vec(), ext));
        }
        let embedded = self.adopt_embedded_parts(&src, objects);
        let nums = self.adopt_numbering(&src, &restyle);
        self.adopt_styles(&src, keep_styles, &renamed, &nums);

        let rev = u32::try_from(self.revisions.len()).unwrap_or(u32::MAX);
        self.revisions.extend(src.revisions.iter().cloned());
        // Notes and comments get stories (and comments ids) of their own here; their text is
        // relinked below, once every new id is known.
        let mut notes = BTreeMap::new();
        for (id, part) in src.parts.iter().filter(|(_, p)| matches!(p.kind, PartKind::Footnote | PartKind::Endnote)) {
            notes.insert(*id, self.add_part(part.kind, Vec::new()));
        }
        let mut comments = BTreeMap::new();
        // Ids past our largest, then, when they run out at u32::MAX (a file can use any id), the
        // free ones below it: each once, never one of ours.
        let used: Vec<u32> = self.comments.keys().copied().collect();
        let first = used.last().and_then(|k| k.checked_add(1)).unwrap_or(0);
        let mut free = (first..=u32::MAX).chain(0..first).filter(|id| used.binary_search(id).is_err());
        for (id, c) in &src.comments {
            if src.parts.get(&c.part).is_some_and(|p| p.kind == PartKind::Comment) {
                let Some(new) = free.next() else { break };
                notes.insert(c.part, self.add_part(PartKind::Comment, Vec::new()));
                comments.insert(*id, new);
            }
        }
        let boxes: BTreeMap<u32, Part> = src.parts.iter().filter(|(_, p)| p.kind == PartKind::TextBox).map(|(k, p)| (*k, p.clone())).collect();
        // Its permission ranges are numbered after ours, so no end of theirs closes one of ours.
        let first_perm = perm_end(self.body.iter().chain(self.parts.values().flat_map(|p| p.blocks.iter()))).max(*perms);
        *perms = first_perm.saturating_add(perm_end(src.body.iter().chain(src.parts.values().flat_map(|p| p.blocks.iter()))));
        let link = Relink {
            media: &media,
            embedded: &embedded,
            nums: &nums,
            notes: &notes,
            comments: &comments,
            boxes: &boxes,
            perms: first_perm,
            rev,
            revs: u32::try_from(src.revisions.len()).unwrap_or(u32::MAX),
            styles: &renamed,
            default_style: default_style.as_deref(),
        };
        let mut parts = boxes.clone();
        for part in parts.values_mut() {
            part.blocks.iter_mut().for_each(|b| link.block(Arc::make_mut(b)));
        }
        let mut relinked = |blocks: &[Arc<Block>], doc: &mut Document| -> Vec<Block> {
            let mut blocks: Vec<Block> = blocks.iter().map(|b| (**b).clone()).collect();
            blocks.iter_mut().for_each(|b| link.block(b));
            let frag = Fragment { blocks, parts: std::mem::take(&mut parts), ..Default::default() };
            let out = doc.adopt_fragment(&frag);
            parts = frag.parts;
            out
        };
        for (old, new) in &notes {
            let Some(part) = src.parts.get(old) else { continue };
            let blocks = relinked(&part.blocks, self);
            if let Some(p) = self.parts.get_mut(new) {
                p.blocks = blocks.into_iter().map(Arc::new).collect();
            }
        }
        for (id, c) in &src.comments {
            if let (Some(new), Some(part)) = (comments.get(id), notes.get(&c.part)) {
                let parent = c.parent.and_then(|p| comments.get(&p).copied());
                // Its durable id is unique in its own document only: the writer gives the copy one.
                self.comments.insert(*new, Comment { parent, part: *part, durable_id: None, ..c.clone() });
            }
        }
        relinked(&src.body, self)
    }

    /// `src`'s lists, after ours: their numbers here by their numbers there.
    fn adopt_numbering(&mut self, src: &Document, restyle: &dyn Fn(&mut Option<String>)) -> BTreeMap<u32, u32> {
        if src.numbering.abstracts.is_empty() && src.numbering.nums.is_empty() {
            return BTreeMap::new();
        }
        let numbering = Arc::make_mut(&mut self.numbering);
        let mut next = numbering.abstracts.iter().map(|a| a.id.saturating_add(1)).max().unwrap_or(0);
        let mut abstracts = BTreeMap::new();
        for a in &src.numbering.abstracts {
            let mut a = a.clone();
            abstracts.insert(a.id, next);
            a.id = next;
            a.levels.iter_mut().for_each(|l| restyle(&mut l.style));
            numbering.abstracts.push(a);
            next = next.saturating_add(1);
        }
        let mut next = numbering.nums.iter().map(|n| n.id.saturating_add(1)).max().unwrap_or(1).max(1);
        let mut nums = BTreeMap::new();
        for n in &src.numbering.nums {
            let mut n = n.clone();
            nums.insert(n.id, next);
            n.id = next;
            n.abstract_id = abstracts.get(&n.abstract_id).copied().unwrap_or(u32::MAX);
            n.level_overrides.iter_mut().for_each(|(_, l)| restyle(&mut l.style));
            numbering.nums.push(n);
            next = next.saturating_add(1);
        }
        nums
    }

    fn adopt_styles(&mut self, src: &Document, keep: bool, renamed: &BTreeMap<String, String>, nums: &BTreeMap<u32, u32>) {
        let restyle = |id: &mut Option<String>| {
            if let Some(new) = id.as_ref().and_then(|i| renamed.get(i)) {
                *id = Some(new.clone());
            }
        };
        // What a style in the other document doesn't set comes from its defaults there, and
        // Word's own (no space, single lines) where those don't say.
        let mut para_defaults = src.styles.default_para.clone();
        para_defaults.space_before.get_or_insert(0.0);
        para_defaults.space_after.get_or_insert(0.0);
        para_defaults.line_spacing.get_or_insert(crate::props::LineSpacing::Multiple(1.0));
        for st in &src.styles.styles {
            let mut st = st.without_changes();
            if keep {
                if let Some(new) = renamed.get(&st.id) {
                    st.name = format!("{} ({new})", st.name);
                    st.id = new.clone();
                    st.builtin = false;
                }
                restyle(&mut st.based_on);
                restyle(&mut st.next);
                restyle(&mut st.linked);
                // A character style's runs get the defaults through their paragraph's style.
                if st.based_on.is_none() && st.kind != StyleKind::Character {
                    let mut chr = src.styles.default_chr.clone();
                    chr.overlay(&st.chr);
                    st.chr = chr;
                    st.para = para_defaults.clone().overlaid(&st.para);
                }
            }
            if self.styles.get(&st.id).is_none() {
                if let Some(n) = st.para.numbering.as_mut().filter(|n| n.num != 0) {
                    n.num = nums.get(&n.num).copied().unwrap_or(0);
                }
                Arc::make_mut(&mut self.styles).upsert(st);
            }
        }
    }

    /// The parts of `src`'s embedded objects under names of their own here: new names by old.
    fn adopt_embedded_parts(&mut self, src: &Document, objects: &mut EmbeddedManifest) -> BTreeMap<String, String> {
        let theirs = src.passthrough.get(EMBEDDED_PARTS).map(|m| EmbeddedManifest::parse(m)).unwrap_or_default();
        let mut taken: HashSet<String> = self.passthrough.keys().map(|k| k.to_ascii_lowercase()).collect();
        let mut map = BTreeMap::new();
        let mut next = 1usize;
        for (name, _) in theirs.parts.iter().filter(|(name, _)| src.passthrough.contains_key(*name)) {
            if objects.parts.len().saturating_add(map.len()) >= MAX_EMBEDDED_PARTS {
                log::warn!("more than {MAX_EMBEDDED_PARTS} parts for embedded objects; the rest are dropped");
                break;
            }
            let ext = name
                .rsplit_once('.')
                .map(|(_, e)| e)
                .filter(|e| !e.is_empty() && e.len() <= 8 && e.bytes().all(|b| b.is_ascii_alphanumeric()))
                .unwrap_or("bin");
            let new = loop {
                let candidate = format!("word/embeddings/chunk{next}.{ext}");
                next = next.saturating_add(1);
                if taken.insert(candidate.to_ascii_lowercase()) {
                    break candidate;
                }
            };
            map.insert(name.clone(), new);
        }
        for (old, new) in &map {
            let (Some(part), Some(data)) = (theirs.parts.get(old), src.passthrough.get(old)) else { continue };
            let mut part = part.clone();
            part.rels.retain_mut(|r| match map.get(&r.target) {
                _ if r.external => true,
                Some(new) => {
                    r.target = new.clone();
                    true
                }
                None => false,
            });
            self.passthrough.insert(new.clone(), data.clone());
            objects.parts.insert(new.clone(), part);
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::para_block;
    use crate::props::CharProps;

    #[test]
    fn a_document_brought_in_keeps_apart_from_the_one_around_it() {
        let mut host = Document::from_text("Host");
        host.revisions.push(crate::Revision::default());
        let mut src = Document::from_text("Inner");
        src.revisions.push(crate::Revision { author: "Them".into(), ..Default::default() });
        let part = src.add_part(PartKind::Comment, vec![para_block(Paragraph::with_text("Note", CharProps::default()))]);
        src.comments.insert(0, Comment { author: "Them".into(), part, durable_id: Some("5A1B2C3D".into()), ..Default::default() });
        host.comments.insert(0, Comment { author: "Us".into(), ..Default::default() });
        if let Block::Para(p) = Arc::make_mut(&mut src.body[0]) {
            p.runs[0].props.ins = Some(0);
            p.insert_object(0, InlineObject::CommentStart { id: 0 }, &CharProps::default()).unwrap();
            p.insert_object(0, InlineObject::PermStart { id: 0, group: "everyone".into(), editor: String::new() }, &CharProps::default()).unwrap();
        }
        let mut perms = 4;
        let blocks = host.adopt_document(src, true, &mut perms, &mut EmbeddedManifest::default());
        assert_eq!(perms, 5);
        let p = blocks[0].as_para().unwrap();
        assert!(matches!(p.objects[0], InlineObject::PermStart { id: 4, .. }), "{:?}", p.objects);
        assert!(matches!(p.objects[1], InlineObject::CommentStart { id: 1 }));
        assert_eq!(p.runs.last().unwrap().props.ins, Some(1));
        assert_eq!(p.props.style.as_deref(), Some("Normal1"), "its own Normal comes along");
        assert_eq!(host.comments[&1].author, "Them");
        assert_eq!(host.comments[&1].durable_id, None);
        assert_eq!(host.comments[&0].author, "Us");
    }
}
