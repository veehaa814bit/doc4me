//! Range editing on a [`Document`]: insert text, split paragraphs, delete ranges across
//! paragraphs and tables, apply character/paragraph formatting, copy a range to a fragment and
//! paste a fragment.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::para::InlineObject;
use crate::props::{CharProps, ParaProps};
use crate::{Block, Blocks, DocError, Document, Paragraph, Part, PartKind, Path, Pos, Result, Table, para_block, table::MAX_TABLE_DEPTH};

/// A copied piece of a document: blocks, where the first and last paragraphs may be partial.
#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Fragment {
    pub blocks: Vec<Block>,
    /// Copies of the text box stories its shapes show, by the source document's part id. Pasting
    /// gives each box a new story made from these.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub parts: BTreeMap<u32, Part>,
    /// Referenced picture bytes survive closing the source document. Shared until edited.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty", with = "crate::byte_store")]
    pub media: BTreeMap<String, Arc<Vec<u8>>>,
    /// Original package graphs used by copied charts, diagrams and OLE objects.
    #[serde(skip)]
    pub passthrough: BTreeMap<String, Arc<Vec<u8>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub styles: Option<Arc<crate::styles::StyleSheet>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub numbering: Option<Arc<crate::numbering::Numbering>>,
    /// The tracked changes the blocks name, by the source document's numbers, so that text pasted
    /// into another document keeps who changed it ([`Document::adopt_revisions`]).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub revisions: BTreeMap<u32, crate::Revision>,
    /// The comments anchored in it with their replies, by the source document's comment id (their
    /// text is in [`Fragment::parts`]). Pasting gives them ids of their own; comments that were cut
    /// with their text move.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub comments: BTreeMap<u32, crate::Comment>,
    /// The open document it was copied from, as the program numbers them: 0 for a file, unknown
    /// when `None`. Radio groups pasted into another document become groups of their own.
    #[serde(skip)]
    pub radio_source: Option<u64>,
    /// More form numbers a paste of this copy from another document must leave alone.
    #[serde(skip)]
    pub radio_reserved: BTreeSet<u32>,
    /// The change stamps of the paragraphs of each of [`Fragment::parts`]' boxes, and of each box
    /// they link to, when it was copied, by part id. Part ids are reused once a box is deleted,
    /// and another document has ids of its own, so a paste takes a box of this document for the
    /// one that was copied, or for the one it linked to, only when it still has these stamps.
    #[serde(skip)]
    pub link_marks: BTreeMap<u32, Vec<u64>>,
    /// The boxes outside the fragment that linked to one of [`Fragment::parts`]' boxes when it was
    /// copied: by the id of the box linked to, the linking box's id and its stamps then.
    #[serde(skip)]
    pub link_in: BTreeMap<u32, (u32, Vec<u64>)>,
}

impl Fragment {
    /// The radio forms in these blocks and their text boxes.
    pub fn radio_forms(&self) -> BTreeSet<u32> {
        radio_form_ids(self.blocks.iter().chain(self.parts.values().flat_map(|part| part.blocks.iter().map(Arc::as_ref))))
    }

    /// Give every radio form a number not in `used`, so its groups don't join the ones there.
    pub fn renumber_radio_forms(&mut self, mut used: BTreeSet<u32>) -> Result<()> {
        let mut map = BTreeMap::new();
        for form in self.radio_forms() {
            // The numbers 1..=n+1 can't all be taken by n forms.
            let id = (1..=u32::MAX).take(used.len().saturating_add(1)).find(|id| !used.contains(id));
            let id = id.ok_or_else(|| DocError::Invalid("no free radio form number".into()))?;
            used.insert(id);
            map.insert(form, id);
        }
        if map.is_empty() {
            return Ok(());
        }
        for b in self.blocks.iter_mut().chain(self.parts.values_mut().flat_map(|part| part.blocks.iter_mut().map(Arc::make_mut))) {
            each_para_mut(b, 0, &mut |p| {
                let mut changed = false;
                for object in &mut p.objects {
                    if let InlineObject::ControlStart { control } = object
                        && let Some(radio) = &mut control.radio
                        && let Some(&id) = map.get(&radio.form)
                    {
                        changed |= radio.form != id;
                        radio.form = id;
                    }
                }
                if changed {
                    p.touch();
                }
            });
        }
        Ok(())
    }

    /// Conservative retained-content estimate for bounded clipboard history. The live clipboard
    /// may hold a larger item; the history must also charge shared images and object stories.
    pub fn retained_bytes(&self, limit: usize) -> usize {
        let mut bytes = self.media.values().chain(self.passthrough.values()).fold(0usize, |n, b| n.saturating_add(b.len()));
        if bytes > limit {
            return bytes;
        }
        for b in self.blocks.iter().chain(self.parts.values().flat_map(|p| p.blocks.iter().map(|b| &**b))) {
            bytes = bytes.saturating_add(block_cost(b));
            if bytes > limit {
                return bytes;
            }
        }
        bytes.saturating_add(serialized_len(&self.styles)).saturating_add(serialized_len(&self.numbering)).saturating_mul(2)
    }

    /// The fragment as the body of a new document (default styles).
    pub fn to_document(&self) -> Document {
        let mut d = Document::new();
        d.body = self.blocks.iter().cloned().map(Arc::new).collect();
        d.parts = self.parts.clone();
        d.media = self.media.clone();
        d
    }
    /// The fragment's text; that of its text boxes when it holds nothing else.
    pub fn plain_text(&self) -> String {
        self.text_of(|d, story| d.plain_text(story))
    }
    /// The text a copy puts on the clipboard: [`Self::plain_text`] with symbol-font characters
    /// (Wingdings…) as their Unicode equivalents.
    pub fn clipboard_text(&self) -> String {
        self.text_of(|d, story| d.shown_text(story))
    }
    fn text_of(&self, read: impl Fn(&Document, crate::StoryRef) -> String) -> String {
        let mut d = Document::new();
        d.body = self.blocks.iter().cloned().map(Arc::new).collect();
        let text = read(&d, crate::StoryRef::Body);
        if text.chars().any(|c| !c.is_whitespace() && c != crate::para::OBJ) || self.parts.is_empty() {
            return text;
        }
        d.parts = self.parts.clone();
        let boxes: Vec<String> = d.counted_stories().into_iter().skip(1).map(|story| read(&d, story)).filter(|t| !t.is_empty()).collect();
        if boxes.is_empty() { text } else { boxes.join("\n") }
    }
    /// The equation (its linear format and whether it is a display equation) when the fragment
    /// is that one equation and nothing else but white space and empty paragraphs: a copy of it
    /// also goes on the system clipboard in the MathML formats that equation editors read.
    pub fn sole_equation(&self) -> Option<(&str, bool)> {
        let mut found = None;
        for b in &self.blocks {
            let Block::Para(p) = b else { return None };
            for c in p.text.chars().filter(|c| !c.is_whitespace()) {
                if c != crate::para::OBJ || found.is_some() {
                    return None;
                }
                // The paragraph's only visible character, so its first object.
                match p.objects.first() {
                    Some(InlineObject::Equation { linear, display, .. }) => found = Some((linear.as_str(), *display)),
                    _ => return None,
                }
            }
        }
        found
    }
    /// A paragraph per line of `s`, with vertical tabs as manual line breaks.
    pub fn from_text(s: &str) -> Fragment {
        let para = |l: &str| Paragraph::with_text(&l.trim_end_matches('\r').replace('\u{B}', "\n"), CharProps::default());
        Fragment { blocks: s.split('\n').map(|l| Block::Para(para(l))).collect(), ..Default::default() }
    }
}

/// Whether block `b`, in a block list the paragraph walk reaches at `depth`, has cells the walk
/// skips ([`crate::PARA_WALK_DEPTH`]). Bounded by that depth.
fn deeper_than_walk(b: &Block, depth: usize) -> bool {
    match b {
        Block::Para(_) => false,
        Block::Table(t) => t
            .rows
            .iter()
            .flat_map(|r| &r.cells)
            .any(|c| depth + 1 > crate::PARA_WALK_DEPTH || c.blocks.iter().any(|x| deeper_than_walk(x, depth + 1))),
    }
}

fn order(a: &Pos, b: &Pos) -> (Pos, Pos) {
    if a <= b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) }
}

/// The blocks in `t`'s cells, row by row.
fn cell_blocks(t: &Table) -> impl DoubleEndedIterator<Item = &Block> {
    t.rows.iter().flat_map(|r| r.cells.iter()).flat_map(|c| c.blocks.iter()).map(|b| &**b)
}

/// How many tables deep `t` goes, itself included: 1 when its cells hold no table (without
/// recursion: a pasted fragment may be deep).
fn table_height(t: &Table) -> usize {
    let mut most = 1;
    let mut stack: Vec<(&Block, usize)> = cell_blocks(t).map(|b| (b, 1)).collect();
    while let Some((b, d)) = stack.pop() {
        if let Block::Table(inner) = b {
            let d = d.saturating_add(1);
            most = most.max(d);
            stack.extend(cell_blocks(inner).map(|cb| (cb, d)));
        }
    }
    most
}

/// `b` as blocks nesting at most `room` tables deep: a table that would go deeper is replaced by
/// its paragraphs (tables in its cells too, document order), as the DOCX reader does.
fn fit_tables(b: Block, room: usize, out: &mut Vec<Block>) {
    match b {
        Block::Table(t) if room == 0 => {
            let mut stack: Vec<&Block> = cell_blocks(&t).rev().collect();
            while let Some(cb) = stack.pop() {
                match cb {
                    Block::Para(p) => out.push(Block::Para(p.clone())),
                    Block::Table(inner) => stack.extend(cell_blocks(inner).rev()),
                }
            }
        }
        Block::Table(mut t) if table_height(&t) > room => {
            for cell in t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
                let mut kept = Vec::new();
                for cb in std::mem::take(&mut cell.blocks) {
                    fit_tables(Arc::unwrap_or_clone(cb), room.saturating_sub(1), &mut kept);
                }
                cell.blocks = kept.into_iter().map(Arc::new).collect();
            }
            out.push(Block::Table(t));
        }
        b => out.push(b),
    }
}

/// Nesting limit when following text boxes inside text boxes.
const MAX_BOX_DEPTH: usize = 8;
/// Most text box stories one paste may create (hostile documents can fan out).
const MAX_PASTED_BOXES: usize = 4096;
/// Most text box content (estimated bytes, see [`block_cost`]) one paste may adopt: thousands of
/// boxes can show the same large story, and each needs a story of its own.
const MAX_PASTED_BOX_BYTES: usize = 32 << 20;

/// What a paste may still spend on text box stories.
pub(crate) struct BoxBudget {
    stories: usize,
    bytes: usize,
    /// The source stories being copied, innermost last: a box inside one of them showing it
    /// again is a cycle. With the number of the copy, for a note.
    active: Vec<(u32, Option<u32>)>,
    /// Each source story's cost ([`block_cost`]), worked out once per paste: a story too big for
    /// what is left is not walked again for every box that shows it.
    costs: BTreeMap<u32, usize>,
    /// Boxes left without a story because the paste's budget couldn't hold theirs.
    skipped: usize,
    /// Notes are left as they are.
    boxes_only: bool,
    /// Which links (Create Link) the pasted boxes may keep ([`KeptLinks`]). `None`: every
    /// pasted box stands alone.
    links: Option<KeptLinks>,
}

/// A cut or moved text box comes back still linked, as Word keeps the chain when the anchor is
/// cut and pasted, or moved, in one document. Part ids mean nothing across documents,
/// so a box is only taken for the one that was copied when its paragraphs' change stamps are the
/// ones the fragment recorded ([`Fragment::link_marks`]): another document's box, or a later box
/// given a freed id, has others. A box whose story no box here shows any more (it was taken
/// away, not copied; tracked deletions count as taken away) keeps its link: to a box still shown,
/// still empty (as Create Link needs; text typed into it since would be hidden) and that no other
/// box links to, each claimed once, so a second paste of the same cut stands alone; to a box of
/// the same fragment that was taken away too, which is linked once every box is made; and a box
/// still shown that linked to a box of the fragment is linked to its new box. A paste that isn't
/// known to come from this document ([`Document::insert_fragment`]) does this only while the old
/// story is still in the document, as a one-step move leaves it before the end-of-command prune.
/// Never to the box the paste goes into, or to one whose chain flows on into it: the pasted
/// box's anchor would sit in text its own chain shows.
struct KeptLinks {
    /// The text boxes this document shows once every tracked change is accepted, before the paste.
    shown: std::collections::BTreeSet<u32>,
    /// Boxes something shown already links to, or an earlier box of this paste claimed.
    taken: std::collections::BTreeSet<u32>,
    /// The fragment's [`Fragment::link_marks`].
    marks: BTreeMap<u32, Vec<u64>>,
    /// The fragment's [`Fragment::link_in`].
    link_in: BTreeMap<u32, (u32, Vec<u64>)>,
    /// The text box story the paste goes into, if it goes into one.
    into: Option<u32>,
    /// The fragment is known to come from this document.
    same_doc: bool,
    /// The new story made for each box of the fragment (the first, for one shown twice), and
    /// whether the box was taken away rather than copied.
    made: BTreeMap<u32, (u32, bool)>,
    /// Links between boxes of the fragment, to make once all are: the new box and the fragment's
    /// id of the box it links to.
    within: Vec<(u32, u32)>,
    /// The fragment's boxes an earlier box of this paste links to.
    claimed: std::collections::BTreeSet<u32>,
}

/// What [`KeptLinks::keep`] decides for a pasted box.
#[derive(Default)]
struct Keep {
    /// The box it links to, a box already in the document.
    next: Option<u32>,
    /// The box of the fragment it links to, once that one is made.
    within: Option<u32>,
    /// Taken away, not copied.
    moved: bool,
}

impl KeptLinks {
    fn new(doc: &Document, frag: &Fragment, into: crate::StoryRef, same_doc: bool) -> KeptLinks {
        let shown = doc.accepted_text_boxes();
        let taken = shown.iter().filter_map(|id| doc.parts.get(id).and_then(|p| p.body.next)).collect();
        let into = match into {
            crate::StoryRef::Part(id) => Some(id),
            crate::StoryRef::Body => None,
        };
        KeptLinks {
            shown,
            taken,
            marks: frag.link_marks.clone(),
            link_in: frag.link_in.clone(),
            into,
            same_doc,
            made: BTreeMap::new(),
            within: Vec::new(),
            claimed: std::collections::BTreeSet::new(),
        }
    }

    /// Whether the fragment's copy of box `old` is still shown here, whose story the paste would
    /// copy. A shown box of that id with other change stamps is another box that was given the
    /// id after the copy was taken away. `copied`: the fragment has the box's story.
    fn original_shown(&self, doc: &Document, old: u32, copied: bool) -> bool {
        self.shown.contains(&old) && !(copied && self.marks.get(&old).is_some_and(|m| link_mark(doc, old).as_ref() != Some(m)))
    }

    /// Whether box `old` of the fragment was taken away (cut, or moved) and its link may come
    /// back; for a paste of unknown source, only while the old story is still here unchanged.
    fn moved(&self, doc: &Document, old: u32, copied: bool) -> bool {
        if self.original_shown(doc, old, copied) {
            return false;
        }
        self.same_doc || (copied && self.marks.get(&old).is_some_and(|m| link_mark(doc, old).as_ref() == Some(m)))
    }

    /// The link pasted box `old`, linking to `next`, keeps in `doc`. `parts`: the fragment's
    /// stories. A story in `parts` is the fragment's copy, whose link may name a box deleted since
    /// and its id given to another box; one that isn't is still in `doc`, whose link ended when
    /// its target went.
    fn keep(&mut self, doc: &Document, old: u32, next: Option<u32>, parts: &BTreeMap<u32, Part>) -> Keep {
        let copied = parts.contains_key(&old);
        let moved = self.moved(doc, old, copied);
        let mut kept = Keep { moved, ..Keep::default() };
        let Some(n) = next.filter(|n| moved && *n != old) else {
            return kept;
        };
        if !self.same_doc && doc.parts.get(&old).map(|p| p.body.next) != Some(Some(n)) {
            return kept;
        }
        if parts.contains_key(&n) && self.moved(doc, n, true) {
            // It travels with the box: linked once both are made.
            if self.claimed.insert(n) {
                kept.within = Some(n);
            }
            return kept;
        }
        if !self.shown.contains(&n) || self.taken.contains(&n) {
            return kept;
        }
        if copied && self.marks.get(&n) != link_mark(doc, n).as_ref() {
            return kept;
        }
        if let Some(into) = self.into {
            // `n` and the boxes it flows on into, each once (a broken file may loop).
            let mut seen = std::collections::BTreeSet::new();
            let mut at = Some(n);
            while let Some(id) = at.filter(|id| seen.insert(*id)) {
                if id == into {
                    return kept;
                }
                at = doc.parts.get(&id).and_then(|p| p.body.next);
            }
        }
        // Empty: nothing visible that linking would hide behind the pasted box's story.
        if !doc.story_is_empty(crate::StoryRef::Part(n)) {
            return kept;
        }
        self.taken.insert(n);
        kept.next = Some(n);
        kept
    }

    /// Box `old` of the fragment got the new story `id`.
    fn made(&mut self, old: u32, id: u32, kept: &Keep) {
        self.made.entry(old).or_insert((id, kept.moved));
        if let Some(n) = kept.within {
            self.within.push((id, n));
        }
    }

    /// Make the links that need every pasted box: between the fragment's boxes, and from a box
    /// still shown to the new story of the fragment's box it linked to.
    fn finish(self, doc: &mut Document) {
        for (id, n) in &self.within {
            let Some((to, _)) = self.made.get(n) else { continue };
            // Not into a circle.
            if !chain_from(doc, *to).contains(id)
                && let Some(p) = doc.parts.get_mut(id)
            {
                p.body.next = Some(*to);
            }
        }
        if self.link_in.is_empty() {
            return;
        }
        // A box of the fragment still in the text (a tracked deletion) is still linked to.
        let in_text = doc.shown_text_boxes();
        for (old, (from, mark)) in &self.link_in {
            let Some((to, true)) = self.made.get(old).copied() else { continue };
            let ends = doc.parts.get(from).map(|p| p.body.next);
            let free = match ends {
                Some(None) => true,
                // Not pruned yet: the box it linked to is only a story nobody shows.
                Some(Some(n)) => n == *old && !in_text.contains(old) && self.marks.get(old) == link_mark(doc, *old).as_ref(),
                None => false,
            };
            if !free || !self.shown.contains(from) || link_mark(doc, *from).as_ref() != Some(mark) {
                continue;
            }
            // The pasted box's anchor mustn't sit in text the chain shows.
            let chain = chain_around(doc, *from);
            if self.into.is_some_and(|i| chain.contains(&i)) || chain_from(doc, to).contains(from) {
                continue;
            }
            if let Some(p) = doc.parts.get_mut(from) {
                p.body.next = Some(to);
            }
        }
    }
}

/// `id` and the boxes it flows on into, each once (a broken file may loop).
fn chain_from(doc: &Document, id: u32) -> std::collections::BTreeSet<u32> {
    let mut seen = std::collections::BTreeSet::new();
    let mut at = Some(id);
    while let Some(id) = at.filter(|id| seen.insert(*id)) {
        at = doc.parts.get(&id).and_then(|p| p.body.next);
    }
    seen
}

/// The boxes of the chain `id` is in, before it and after it.
fn chain_around(doc: &Document, id: u32) -> std::collections::BTreeSet<u32> {
    let mut seen = chain_from(doc, id);
    let mut at = id;
    while let Some(before) = doc.parts.iter().find(|(b, p)| p.body.next == Some(at) && !seen.contains(b)).map(|(b, _)| *b) {
        seen.insert(before);
        at = before;
    }
    seen
}

/// What tells text box story `id` from a later box given the same id: its paragraphs' change
/// stamps, which no new paragraph shares. `None` when there is no such story.
fn link_mark(doc: &Document, id: u32) -> Option<Vec<u64>> {
    let blocks = doc.story(crate::StoryRef::Part(id))?;
    Some(blocks.iter().filter_map(|b| b.as_para().map(|p| p.rev)).collect())
}

impl BoxBudget {
    fn new() -> BoxBudget {
        BoxBudget {
            stories: MAX_PASTED_BOXES,
            bytes: MAX_PASTED_BOX_BYTES,
            active: Vec::new(),
            costs: BTreeMap::new(),
            skipped: 0,
            boxes_only: false,
            links: None,
        }
    }
}

/// Rough size of a block's content: its text, runs and object slots, plus what each object
/// carries (group members, equations, kept XML …), estimated by its serialized length.
fn block_cost(b: &Block) -> usize {
    let mut cost = std::mem::size_of::<Block>();
    each_para(b, 0, &mut |p| {
        let items = p
            .runs
            .len()
            .saturating_mul(std::mem::size_of::<crate::para::Run>())
            .saturating_add(p.objects.len().saturating_mul(std::mem::size_of::<InlineObject>()));
        let mut objects = p.objects.iter().fold(0usize, |n, o| n.saturating_add(serialized_len(o)));
        // Original package markup is intentionally skipped by JSON serialization.
        let mut todo: Vec<_> = p.objects.iter().collect();
        while let Some(o) = todo.pop() {
            let embedded = match o {
                InlineObject::Image { ole, .. } => ole.as_deref(),
                InlineObject::Graphic { graphic, .. } => graphic.source.as_deref(),
                InlineObject::Group { children, .. } => {
                    todo.extend(children.iter().map(|c| &c.obj));
                    None
                }
                _ => None,
            };
            if let Some(e) = embedded {
                objects = objects.saturating_add(e.xml.len());
                for r in &e.refs {
                    objects = objects.saturating_add(r.id.len()).saturating_add(r.kind.len()).saturating_add(r.target.len());
                }
            }
        }
        cost = cost.saturating_add(p.text.len()).saturating_add(items).saturating_add(objects);
    });
    cost
}

/// The length of `v` as JSON, counted without building the text.
fn serialized_len<T: serde::Serialize>(v: &T) -> usize {
    struct Count(usize);
    impl std::io::Write for Count {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(b.len());
            if self.0 > MAX_PASTED_BOX_BYTES {
                return Err(std::io::Error::other("clipboard content exceeds the size budget"));
            }
            Ok(b.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut c = Count(0);
    if serde_json::to_writer(&mut c, v).is_err() { usize::MAX } else { c.0 }
}

/// The radio forms in documents and their undo snapshots. A block shared by many snapshots is
/// walked once.
pub fn document_radio_forms<'a>(documents: impl Iterator<Item = &'a Document>) -> BTreeSet<u32> {
    let mut seen = HashSet::new();
    let stories = documents.flat_map(|doc| std::iter::once(&doc.body).chain(doc.parts.values().map(|part| &part.blocks)));
    let blocks = stories.flatten().filter(|block| seen.insert(Arc::as_ptr(block)));
    radio_form_ids(blocks.map(Arc::as_ref))
}

fn radio_form_ids<'a>(blocks: impl Iterator<Item = &'a Block>) -> BTreeSet<u32> {
    let mut ids = BTreeSet::new();
    for b in blocks {
        each_para(b, 0, &mut |p| {
            for object in &p.objects {
                if let InlineObject::ControlStart { control } = object
                    && let Some(radio) = control.radio_state()
                {
                    ids.insert(radio.form);
                }
            }
        });
    }
    ids
}

/// Call `f` on every paragraph of a block, in document order, however deep its tables nest. The
/// walk keeps its own stack instead of recursing, so it is complete: a text box it doesn't reach
/// is shown nowhere, which pruning relies on (#1339). `_depth` is unused (callers keep passing it).
pub fn each_para<'a>(b: &'a Block, _depth: usize, f: &mut dyn FnMut(&'a Paragraph)) {
    // Most blocks are paragraphs, which need no stack.
    if let Block::Para(p) = b {
        return f(p);
    }
    let mut todo = vec![b];
    while let Some(b) = todo.pop() {
        match b {
            Block::Para(p) => f(p),
            Block::Table(t) => {
                // Last first, so they come off the stack in document order.
                let cells = t.rows.iter().rev().flat_map(|r| r.cells.iter().rev());
                todo.extend(cells.flat_map(|c| c.blocks.iter().rev()).map(|cb| &**cb));
            }
        }
    }
}

/// [`each_para`], changing the paragraphs.
pub(crate) fn each_para_mut(b: &mut Block, _depth: usize, f: &mut dyn FnMut(&mut Paragraph)) {
    if let Block::Para(p) = b {
        return f(p);
    }
    let mut todo = vec![b];
    while let Some(b) = todo.pop() {
        match b {
            Block::Para(p) => f(p),
            Block::Table(t) => {
                let cells = t.rows.iter_mut().rev().flat_map(|r| r.cells.iter_mut().rev());
                todo.extend(cells.flat_map(|c| c.blocks.iter_mut().rev()).map(Arc::make_mut));
            }
        }
    }
}

/// Whether a paragraph anywhere in `b` (also inside tables) uses paragraph or character style
/// `id` (tables to 16 levels deep). Table styles are the engine's `table.deleteStyle`'s job.
fn uses_style(b: &Block, id: &str, depth: usize) -> bool {
    let is = |s: &Option<String>| s.as_deref() == Some(id);
    match b {
        Block::Para(p) => is(&p.props.style) || is(&p.mark.style) || p.runs.iter().any(|r| is(&r.props.style)),
        Block::Table(t) if depth < 16 => {
            t.rows.iter().flat_map(|r| r.cells.iter()).flat_map(|c| c.blocks.iter()).any(|cb| uses_style(cb, id, depth + 1))
        }
        Block::Table(_) => false,
    }
}

/// Point every paragraph and run in `b` that uses style `from` at `to`; returns how many
/// paragraphs changed.
fn restyle_block(b: &mut Block, from: &str, to: &Option<String>, depth: usize) -> usize {
    let fix = |s: &mut Option<String>| {
        if s.as_deref() == Some(from) {
            s.clone_from(to);
            true
        } else {
            false
        }
    };
    match b {
        Block::Para(p) => {
            let mut changed = fix(&mut p.props.style);
            changed |= fix(&mut p.mark.style);
            for r in &mut p.runs {
                changed |= fix(&mut r.props.style);
            }
            if changed {
                p.normalize();
                p.touch();
            }
            usize::from(changed)
        }
        Block::Table(t) => {
            let mut n = 0;
            if depth < 16 {
                for cell in t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
                    for cb in &mut cell.blocks {
                        if uses_style(cb, from, depth + 1) {
                            n += restyle_block(Arc::make_mut(cb), from, to, depth + 1);
                        }
                    }
                }
            }
            n
        }
    }
}

/// Text box story ids of a paragraph's shapes.
fn box_ids(p: &Paragraph) -> impl Iterator<Item = u32> + '_ {
    p.objects.iter().flat_map(InlineObject::text_boxes)
}

fn referenced_parts(p: &Paragraph) -> impl Iterator<Item = u32> + '_ {
    box_ids(p).chain(p.objects.iter().filter_map(|o| match o {
        InlineObject::NoteRef { id, .. } => Some(*id),
        _ => None,
    }))
}

/// `frag` with the tables that would nest too deep at `pos` as their paragraphs, which is how
/// [`Document::insert_fragment`] pastes them.
pub fn fit_fragment_tables(pos: &Pos, frag: &mut Fragment) {
    let room = MAX_TABLE_DEPTH.saturating_sub(pos.path.depth());
    if frag.blocks.iter().all(|b| b.as_table().is_none_or(|t| table_height(t) <= room)) {
        return;
    }
    let mut blocks = Vec::with_capacity(frag.blocks.len());
    for b in frag.blocks.drain(..) {
        fit_tables(b, room, &mut blocks);
    }
    frag.blocks = blocks;
}

/// Whether `p` holds more than bookmark starts and ends from `off` on.
fn has_content(p: &Paragraph, off: usize) -> bool {
    let Some(text) = p.text.get(off..) else { return false };
    let marks = p
        .objects_with_offsets()
        .filter(|(at, o)| *at >= off && matches!(o, InlineObject::BookmarkStart { .. } | InlineObject::BookmarkEnd { .. }))
        .count();
    text.len() > marks * crate::para::OBJ.len_utf8()
}

/// Where whole pasted paragraphs go in `p` for a caret at `off`: at the start when nothing but
/// bookmark starts come before the caret, so those bookmarks stay with the paragraph's text.
fn paste_off(p: &Paragraph, off: usize) -> usize {
    let mut starts = 0;
    for (at, o) in p.objects_with_offsets() {
        if at != starts || at >= off || !matches!(o, InlineObject::BookmarkStart { .. }) {
            break;
        }
        starts = at + crate::para::OBJ.len_utf8();
    }
    if starts == off { 0 } else { off }
}

impl Document {
    /// Convert notes between footnotes and endnotes: footnotes (`foot`) become endnotes and
    /// endnotes (`end`) footnotes, both at once to swap them. Each note's kind changes, as do its
    /// reference marks wherever they are (the body, text boxes, the note's own mark) and the
    /// note styles (Footnote Text and Footnote Reference to their endnote twins and back).
    /// Returns how many notes changed.
    pub fn convert_notes(&mut self, foot: bool, end: bool) -> usize {
        use crate::para::NoteKind;
        let flips: std::collections::HashSet<u32> = self
            .parts
            .iter()
            .filter(|(_, p)| (foot && p.kind == PartKind::Footnote) || (end && p.kind == PartKind::Endnote))
            .map(|(id, _)| *id)
            .collect();
        if flips.is_empty() {
            return 0;
        }
        let swap = |s: &mut Option<String>| {
            let to = match s.as_deref() {
                Some("FootnoteText") => "EndnoteText",
                Some("EndnoteText") => "FootnoteText",
                Some("FootnoteReference") => "EndnoteReference",
                Some("EndnoteReference") => "FootnoteReference",
                _ => return,
            };
            *s = Some(to.to_string());
        };
        let refers = |p: &Paragraph| p.objects.iter().any(|o| matches!(o, InlineObject::NoteRef { id, .. } if flips.contains(id)));
        // In a paragraph: flip the converted notes' marks and their runs' reference style; in a
        // converted note's own story also the paragraph style.
        let convert = |p: &mut Paragraph, in_note: bool| {
            if !in_note && !refers(p) {
                return;
            }
            let offs = p.object_offsets();
            let mut at = Vec::new();
            for (k, o) in p.objects.iter_mut().enumerate() {
                if let InlineObject::NoteRef { kind, id, .. } = o
                    && flips.contains(id)
                {
                    *kind = if *kind == NoteKind::Footnote { NoteKind::Endnote } else { NoteKind::Footnote };
                    at.extend(offs.get(k).copied());
                }
            }
            // Reference offsets and run boundaries are ordered; do not restart at the first
            // reference for every run, including runs after the last reference.
            let mut at = at.into_iter().peekable();
            let mut start = 0usize;
            for r in &mut p.runs {
                let end = start.saturating_add(r.len);
                while at.peek().is_some_and(|&o| o < start) {
                    at.next();
                }
                if at.peek().is_some_and(|&o| o < end) {
                    swap(&mut r.props.style);
                }
                start = end;
            }
            if in_note {
                swap(&mut p.props.style);
                swap(&mut p.mark.style);
            }
            p.touch();
        };
        let touches = |b: &Block| {
            let mut any = false;
            each_para(b, 0, &mut |p| any |= refers(p));
            any
        };
        for b in self.body.iter_mut() {
            if touches(b) {
                each_para_mut(Arc::make_mut(b), 0, &mut |p| convert(p, false));
            }
        }
        for (id, part) in self.parts.iter_mut() {
            let own = flips.contains(id);
            if own {
                part.kind = if part.kind == PartKind::Footnote { PartKind::Endnote } else { PartKind::Footnote };
            }
            for b in part.blocks.iter_mut() {
                if own || touches(b) {
                    each_para_mut(Arc::make_mut(b), 0, &mut |p| convert(p, own));
                }
            }
        }
        flips.len()
    }

    /// Point every paragraph and run that uses paragraph or character style `from` at `to`
    /// (`None`: the default style), in every story, tables included. Returns how many paragraphs
    /// changed. (Tables' own table styles are retargeted by the engine's table style deletion.)
    pub fn restyle(&mut self, from: &str, to: Option<String>) -> usize {
        let stories: Vec<crate::StoryRef> =
            std::iter::once(crate::StoryRef::Body).chain(self.parts.keys().map(|k| crate::StoryRef::Part(*k))).collect();
        let mut n = 0;
        for s in stories {
            let Ok(bl) = self.story_mut(s) else { continue };
            for b in bl.iter_mut() {
                if uses_style(b, from, 0) {
                    n += restyle_block(Arc::make_mut(b), from, &to, 0);
                }
            }
        }
        n
    }

    /// Insert plain text at `pos` (`\n` inside `s` is a manual line break; use
    /// [`Document::split_paragraph`] for paragraph breaks). Returns the position after it.
    pub fn insert_text(&mut self, pos: &Pos, s: &str, props: &CharProps) -> Result<Pos> {
        let p = self.para_mut(pos.story, &pos.path)?;
        let n = p.insert_text(pos.off, s, props)?;
        Ok(Pos { off: pos.off + n, ..pos.clone() })
    }

    /// Insert an inline object at `pos`; returns the position after it.
    pub fn insert_object(&mut self, pos: &Pos, obj: InlineObject, props: &CharProps) -> Result<Pos> {
        let p = self.para_mut(pos.story, &pos.path)?;
        p.insert_object(pos.off, obj, props)?;
        Ok(Pos { off: pos.off + crate::para::OBJ.len_utf8(), ..pos.clone() })
    }

    /// Split the paragraph at `pos`; returns the start of the new (second) paragraph.
    pub fn split_paragraph(&mut self, pos: &Pos) -> Result<Pos> {
        let i = pos.path.last();
        let mut tail = self.para_mut(pos.story, &pos.path)?.split_off(pos.off)?;
        // After the first letters, the drop cap stays with them: the new paragraph is plain. (One
        // from the paragraph's style isn't taken away.)
        if pos.off > 0 {
            (tail.props.drop_cap, tail.props.drop_cap_margin, tail.props.drop_cap_distance) = (None, None, None);
        }
        let bl = self.container_mut(pos.story, &pos.path)?;
        bl.insert((i + 1).min(bl.len()), para_block(tail));
        Ok(Pos { story: pos.story, path: pos.path.with_last(i + 1), off: 0 })
    }

    /// Insert a block before the block at `path` (same container). A table that would nest
    /// deeper than [`MAX_TABLE_DEPTH`] is refused.
    pub fn insert_block(&mut self, story: crate::StoryRef, path: &Path, block: Block) -> Result<()> {
        if let Block::Table(t) = &block
            && path.depth().saturating_add(table_height(t)) > MAX_TABLE_DEPTH
        {
            return Err(DocError::Invalid(format!("tables can't nest more than {MAX_TABLE_DEPTH} deep")));
        }
        let i = path.last();
        let bl = self.container_mut(story, path)?;
        if i > bl.len() {
            return Err(DocError::BadPath(path.to_string()));
        }
        bl.insert(i, Arc::new(block));
        Ok(())
    }

    /// Remove the block at `path` (keeps at least one paragraph in the container).
    pub fn remove_block(&mut self, story: crate::StoryRef, path: &Path) -> Result<Block> {
        let i = path.last();
        let bl = self.container_mut(story, path)?;
        if i >= bl.len() {
            return Err(DocError::BadPath(path.to_string()));
        }
        let b = bl.remove(i);
        if bl.is_empty() || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
            bl.push(para_block(Paragraph::new()));
        }
        if story == crate::StoryRef::Body
            && path.0.len() == 1
            && let Some(sec) = b.as_para().and_then(|p| p.section.as_ref())
            && (sec.compare_title_page.0.is_some() || self.has_live_compare_title_page())
        {
            self.sync_compare_hf_title_page();
        }
        Ok(Arc::try_unwrap(b).unwrap_or_else(|a| (*a).clone()))
    }

    /// Paragraph paths between `a` and `b` inclusive (same story), document order.
    pub fn paths_between(&self, a: &Pos, b: &Pos) -> Vec<Path> {
        let (a, b) = order(a, b);
        if a.story != b.story {
            return Vec::new();
        }
        self.para_paths(a.story).into_iter().filter(|p| *p >= a.path && *p <= b.path).collect()
    }

    /// Delete `a..b`. Returns the position where the deletion collapsed to. On error the document
    /// is unchanged: both ends are checked before anything is deleted.
    pub fn delete_range(&mut self, a: &Pos, b: &Pos) -> Result<Pos> {
        let (a, b) = order(a, b);
        if a == b {
            return Ok(a);
        }
        if a.story != b.story {
            return Err(DocError::Invalid("range spans stories".into()));
        }
        // Check both ends before the first edit, so an error never leaves the document half-deleted.
        for p in [&a, &b] {
            match self.para(p.story, &p.path) {
                Some(para) if para.clamp(p.off) == p.off => {}
                Some(_) => return Err(DocError::BadOffset(p.off)),
                None => return Err(DocError::BadPath(p.path.to_string())),
            }
        }
        // Content control markers whose partner is outside the range stay (the control is
        // emptied, not broken).
        let mut kept = self.kept_control_markers(&a, &b);
        // The walk below groups `kept` by paragraph (`chunk_by`) and looks offsets up
        // (`binary_search`), so it must be sorted; `kept_control_markers` returns it so, and this
        // keeps a change there from quietly losing markers.
        if !kept.is_sorted() {
            kept.sort();
        }
        let kept_in = |path: &Path| -> Vec<usize> { kept.iter().filter(|(p, _)| p == path).map(|(_, o)| *o).collect() };
        if a.path == b.path {
            self.para_mut(a.story, &a.path)?.delete_except(a.off, b.off, &kept_in(&a.path))?;
            return Ok(a);
        }
        if a.path.parent() == b.path.parent() {
            // Same container: trim the ends, drop the blocks between, join.
            let (ia, ib) = (a.path.last(), b.path.last());
            // Removing an already-empty paragraph must not impose its style or mark formatting
            // on the following content. Test before trimming: deleting actual heading text is
            // still an ordinary merge that keeps the first paragraph's properties.
            let empty_start = self.para(a.story, &a.path).is_some_and(Paragraph::is_empty);
            // Kept markers of the paragraphs in between move to the join.
            let mut moved: Vec<(InlineObject, CharProps)> = Vec::new();
            // `kept` is sorted: one walk of each paragraph's objects and runs.
            for group in kept.chunk_by(|x, y| x.0 == y.0) {
                let Some((path, _)) = group.first() else { continue };
                if *path == a.path || *path == b.path {
                    continue;
                }
                let Some(p) = self.para(a.story, path) else { continue };
                let mut runs = p.run_ranges().peekable();
                for (off, o) in p.objects_with_offsets() {
                    if group.binary_search_by_key(&off, |(_, k)| *k).is_err() {
                        continue;
                    }
                    while runs.next_if(|(r, _)| r.end <= off).is_some() {}
                    let props = runs.peek().filter(|(r, _)| r.contains(&off)).map_or(&p.mark, |(_, c)| *c);
                    moved.push((o.clone(), props.clone()));
                }
            }
            {
                let pa = self.para_mut(a.story, &a.path)?;
                let end = pa.len();
                pa.delete_except(a.off, end, &kept_in(&a.path))?;
                for (o, props) in moved {
                    let at = pa.len();
                    pa.insert_object(at, o, &props)?;
                }
            }
            let mut tail = {
                let pb = self.para_mut(b.story, &b.path)?;
                pb.delete_except(0, b.off, &kept_in(&b.path))?;
                pb.clone()
            };
            let bl = self.container_mut(a.story, &a.path)?;
            // Section breaks on the marks in between go with their paragraphs.
            let between: Vec<_> = bl
                .get(ia + 1..ib)
                .unwrap_or_default()
                .iter()
                .filter_map(|b| match &**b {
                    Block::Para(p) => p.section.clone(),
                    Block::Table(_) => None,
                })
                .collect();
            if ib < bl.len() && ia < ib {
                bl.drain(ia + 1..=ib);
            }
            // The deleted marks include `a`'s, so a section break there goes too: the joined
            // paragraph ends where `b`'s mark did, and its text takes the following section's
            // setup, as in Word.
            let sect = tail.section.take();
            let pa = self.para_mut(a.story, &a.path)?;
            let keep_props = if empty_start { tail.props.clone() } else { pa.props.clone() };
            let keep_mark = empty_start.then(|| tail.mark.clone());
            pa.append(tail);
            pa.props = keep_props;
            if let Some(mark) = keep_mark {
                pa.mark = mark;
            }
            let before = std::mem::replace(&mut pa.section, sect);
            if a.story == crate::StoryRef::Body && a.path.0.len() == 1 {
                // Nearest first, as "link to previous" resolved them before the delete.
                let following = self.section_mut(a.path.last());
                for s in between.iter().rev().chain(before.iter()) {
                    following.absorb(s);
                }
                let mut dropped = between.iter().chain(before.iter()).peekable();
                if dropped.peek().is_some() && (dropped.any(|s| s.compare_title_page.0.is_some()) || self.has_live_compare_title_page()) {
                    self.sync_compare_hf_title_page();
                }
            }
            return Ok(a);
        }
        // Different containers (range enters or leaves a table): clear text in every paragraph
        // inside, then remove the tables it covers whole (below).
        // Whether `b` is at its paragraph's end, before that paragraph is trimmed.
        let b_at_end = self.para(b.story, &b.path).is_some_and(|p| p.len() == b.off);
        let paths = self.paths_between(&a, &b);
        for p in paths.iter().rev() {
            let (from, to) = {
                let Some(para) = self.para(a.story, p) else { continue };
                let from = if *p == a.path { a.off } else { 0 };
                let to = if *p == b.path { b.off } else { para.len() };
                (from, to)
            };
            self.para_mut(a.story, p)?.delete_except(from, to, &kept_in(p))?;
        }
        // Tables the range covers whole, in the innermost container holding both ends, go (#1198,
        // #1844): those strictly between the ends, the one `a` is in when it starts at that
        // table's very start, and the one `b` is in when it ends at that table's very end. A range
        // that is one table and nothing else only empties it (Word's Delete keeps the table).
        let common = a.path.0.iter().zip(&b.path.0).take_while(|(x, y)| x == y).count();
        let level = common - common % 3;
        let (Some(&ia), Some(&ib)) = (a.path.0.get(level), b.path.0.get(level)) else { return Ok(a) };
        let (ia, ib) = (ia as usize, ib as usize);
        if ia >= ib {
            return Ok(a);
        }
        let prefix = a.path.0.get(..level).unwrap_or_default().to_vec();
        let block_path = |i: usize| {
            let mut v = prefix.clone();
            v.push(i as u32);
            Path(v)
        };
        // Paragraphs inside the block at index `i` of the container, in document order.
        let paths = self.para_paths(a.story);
        let inside = |i: usize| -> Vec<&Path> {
            let pre = block_path(i);
            paths.iter().filter(|q| q.0.len() > pre.0.len() && q.0.starts_with(&pre.0)).collect()
        };
        // A table with cells deeper than the paragraph walk goes has paragraphs `inside` never
        // lists, so where it starts or ends isn't known: it is never taken as covered.
        let walked = |i: usize| self.container(a.story, &block_path(i)).and_then(|bl| bl.get(i)).is_some_and(|b| !deeper_than_walk(b, level / 3));
        let a_covers = a.path.0.len() > level + 1 && a.off == 0 && walked(ia) && inside(ia).first() == Some(&&a.path);
        let b_covers = b.path.0.len() > level + 1 && walked(ib) && inside(ib).last() == Some(&&b.path) && b_at_end;
        let first = if a_covers { ia } else { ia + 1 };
        let last = if b_covers { ib } else { ib - 1 };
        let mut removed = 0;
        {
            let bl = self.container_mut(a.story, &block_path(ia))?;
            for i in (first..=last.min(bl.len().saturating_sub(1))).rev() {
                if matches!(bl.get(i).map(|b| &**b), Some(Block::Table(_))) {
                    bl.remove(i);
                    removed += 1;
                }
            }
            if removed == 0 {
                return Ok(a);
            }
            // A story or cell always ends with a paragraph.
            if bl.is_empty() || matches!(bl.last().map(|b| &**b), Some(Block::Table(_))) {
                bl.push(para_block(Paragraph::new()));
            }
        }
        // The paragraphs left between the ends join, as in a range within one container.
        let at = if a_covers { Pos { story: a.story, path: block_path(ia), off: 0 } } else { a.clone() };
        let end = if b_covers {
            Pos { story: a.story, path: block_path((ib + 1).saturating_sub(removed)), off: 0 }
        } else {
            Pos { story: a.story, path: block_path(ib.saturating_sub(removed)), off: 0 }
        };
        let paras = |p: &Pos| p.path.0.len() == level + 1 && self.para(p.story, &p.path).is_some();
        if paras(&at) && paras(&end) && at.path <= end.path {
            return self.delete_range(&at, &end);
        }
        if self.para(at.story, &at.path).is_some() {
            return Ok(at);
        }
        Ok(self.clamp(&at))
    }

    /// Apply `f` to the character formatting of `a..b`. A collapsed range changes nothing (the
    /// engine keeps "pending" formatting for the caret instead).
    pub fn format_range(&mut self, a: &Pos, b: &Pos, f: &dyn Fn(&mut CharProps)) -> Result<()> {
        let (a, b) = order(a, b);
        for p in self.paths_between(&a, &b) {
            let para = self.para_mut(a.story, &p)?;
            let from = if p == a.path { a.off } else { 0 };
            let to = if p == b.path { b.off } else { para.len() };
            para.format(from, to, f)?;
            // A fully selected paragraph also gets the mark formatted (Word does), but a hyperlink
            // ends before the mark: a linked mark would carry the link into every paragraph Enter
            // makes from it (issue #413).
            if to == para.len() && (from == 0 || p != a.path) {
                let style = para.mark.style.clone();
                f(&mut para.mark);
                if para.mark.link.take().is_some() {
                    para.mark.style = style.filter(|s| s != "Hyperlink");
                }
                // An empty paragraph has nothing else to say that it changed.
                para.touch();
            }
        }
        Ok(())
    }

    /// The paragraphs paragraph formatting of `a..b` applies to: [`Self::paths_between`] without
    /// the last paragraph when a non-empty range ends at its start (Select Paragraph ends there
    /// to include the paragraph mark). A caret applies to its own paragraph (Word, #418).
    pub fn para_paths_in(&self, a: &Pos, b: &Pos) -> Vec<Path> {
        let (a, b) = order(a, b);
        let mut paths = self.paths_between(&a, &b);
        if b.off == 0 && a.path != b.path && paths.len() > 1 && paths.last() == Some(&b.path) {
            paths.pop();
        }
        paths
    }

    /// Apply `f` to the paragraph properties of every paragraph `a..b` covers ([`Self::para_paths_in`]).
    pub fn format_paragraphs(&mut self, a: &Pos, b: &Pos, f: &dyn Fn(&mut ParaProps)) -> Result<()> {
        for p in self.para_paths_in(a, b) {
            let para = self.para_mut(a.story, &p)?;
            f(&mut para.props);
            para.touch();
        }
        Ok(())
    }

    /// Copy `a..b` into a fragment (with copies of the text boxes in it).
    pub fn copy_range(&self, a: &Pos, b: &Pos) -> Fragment {
        self.blocks_fragment(self.copy_blocks(a, b))
    }

    /// Copy complete blocks with the text-box stories they reference, including nested boxes.
    /// This also supports rectangular cell selections and separately selected drawings.
    pub fn blocks_fragment(&self, mut blocks: Vec<Block>) -> Fragment {
        // Half a content control (one marker without the other) isn't copied.
        crate::control::balance_blocks(&mut blocks);
        let parts = self.fragment_parts(&blocks);
        let media = crate::clipboard::copied_media(self, &blocks, &parts);
        let passthrough = crate::clipboard::copied_embedded(self, &blocks, &parts);
        // Revision numbers mean nothing in another document: what they stand for comes along.
        let revisions = crate::clipboard::revisions_in(blocks.iter().chain(parts.values().flat_map(|p| p.blocks.iter().map(|b| &**b))))
            .into_iter()
            .filter_map(|id| Some((id, self.revisions.get(id as usize)?.clone())))
            .collect();
        let styles = if self.styles.has_changes() { Arc::new(self.styles.without_changes()) } else { self.styles.clone() };
        let numbering = Some(self.numbering.clone());
        let mut f =
            self.with_link_marks(Fragment { blocks, parts, media, passthrough, styles: Some(styles), numbering, revisions, ..Default::default() });
        f.comments = self.copied_comments(&f.blocks, &mut f.parts);
        f
    }

    /// `f`, built from this document's stories, with its boxes and the boxes they link to marked,
    /// and the boxes that link to them noted, so a paste can tell them from later boxes given the
    /// same ids and keep a cut box's links; [`Document::copy_range`] marks its own.
    fn with_link_marks(&self, mut f: Fragment) -> Fragment {
        let targets: Vec<u32> = f.parts.values().filter_map(|p| p.body.next).collect();
        for id in f.parts.keys().copied().chain(targets) {
            if let Some(mark) = link_mark(self, id) {
                f.link_marks.insert(id, mark);
            }
        }
        for (from, p) in &self.parts {
            if let Some(n) = p.body.next.filter(|n| f.parts.contains_key(n))
                && p.kind == PartKind::TextBox
                && !f.parts.contains_key(from)
                && let Some(mark) = link_mark(self, *from)
            {
                f.link_in.entry(n).or_insert((*from, mark));
            }
        }
        f
    }

    /// Make `frag`'s tracked changes this document's: its revisions are added here (those already
    /// here aren't added again) and its blocks name them by their numbers here.
    pub fn adopt_revisions(&mut self, frag: &mut Fragment) {
        if frag.revisions.is_empty() {
            return;
        }
        let map = crate::clipboard::adopt_revisions(self, &std::mem::take(&mut frag.revisions));
        if map.iter().all(|(a, b)| a == b) {
            return;
        }
        for b in &mut frag.blocks {
            crate::clipboard::renumber_revisions(b, &map);
        }
        for b in frag.parts.values_mut().flat_map(|p| &mut p.blocks) {
            if !crate::clipboard::revisions_in([&**b]).is_empty() {
                crate::clipboard::renumber_revisions(Arc::make_mut(b), &map);
            }
        }
    }

    /// Make another document's blocks name its `revisions` as this document's.
    pub fn adopt_block_revisions(&mut self, blocks: &mut Blocks, revisions: &[crate::Revision]) {
        let used = crate::clipboard::revisions_in(blocks.iter().map(|b| &**b));
        let theirs = used.into_iter().filter_map(|id| Some((id, revisions.get(id as usize)?.clone()))).collect();
        let map = crate::clipboard::adopt_revisions(self, &theirs);
        for b in blocks {
            if !crate::clipboard::revisions_in([&**b]).is_empty() {
                crate::clipboard::renumber_revisions(Arc::make_mut(b), &map);
            }
        }
    }

    /// The whole body as a fragment (with its text boxes), to insert into another document.
    pub fn body_fragment(&self) -> Fragment {
        let blocks: Vec<Block> = self.body.iter().map(|b| (**b).clone()).collect();
        self.blocks_fragment(blocks)
    }

    /// Copies of referenced text boxes and notes, including their nested stories.
    fn fragment_parts(&self, blocks: &[Block]) -> BTreeMap<u32, Part> {
        let mut out = BTreeMap::new();
        let mut todo = Vec::new();
        for b in blocks {
            each_para(b, 0, &mut |p| todo.extend(referenced_parts(p)));
        }
        while let Some(id) = todo.pop() {
            if out.contains_key(&id) {
                continue;
            }
            let Some(part) = self.parts.get(&id).filter(|p| matches!(p.kind, PartKind::TextBox | PartKind::Footnote | PartKind::Endnote)) else {
                continue;
            };
            for b in &part.blocks {
                each_para(b, 0, &mut |p| todo.extend(referenced_parts(p)));
            }
            out.insert(id, part.clone());
        }
        out
    }

    fn copy_blocks(&self, a: &Pos, b: &Pos) -> Vec<Block> {
        let (a, b) = order(a, b);
        let mut out = Vec::new();
        if a.story != b.story {
            return out;
        }
        if a.path.parent() == b.path.parent() {
            let Some(bl) = self.container(a.story, &a.path) else { return out };
            for i in a.path.last()..=b.path.last() {
                let Some(blk) = bl.get(i) else { break };
                match &**blk {
                    Block::Para(p) => {
                        let mut p = p.clone();
                        let to = if i == b.path.last() { b.off } else { p.len() };
                        let from = if i == a.path.last() { a.off } else { 0 };
                        let _ = p.delete(to.min(p.len()), p.len());
                        let _ = p.delete(0, from.min(p.len()));
                        if i == b.path.last() && to < self.para(a.story, &b.path).map(Paragraph::len).unwrap_or(0) {
                            p.section = None;
                        }
                        out.push(Block::Para(p));
                    }
                    Block::Table(t) => out.push(Block::Table(t.clone())),
                }
            }
            return out;
        }
        // Exactly a whole table (or one nested in a cell): the table, not its cells' paragraphs.
        if let Some(t) = self.whole_table(&a, &b).and_then(|tp| self.table(a.story, &tp)) {
            out.push(Block::Table(t.clone()));
            return out;
        }
        // The ends are in different containers (a table and the text around it, two tables…):
        // copy in the innermost container holding both, and a table an end is inside comes along
        // from (or up to) that end's row, as Word extends such a selection to whole rows.
        if let Some(blocks) = self.copy_across_tables(&a, &b) {
            return blocks;
        }
        for p in self.paths_between(&a, &b) {
            if let Some(para) = self.para(a.story, &p) {
                let mut q = para.clone();
                let to = if p == b.path { b.off } else { q.len() };
                let from = if p == a.path { a.off } else { 0 };
                let _ = q.delete(to.min(q.len()), q.len());
                let _ = q.delete(0, from.min(q.len()));
                q.section = None;
                out.push(Block::Para(q));
            }
        }
        out
    }

    /// The table whose whole text `a..b` covers when the range runs across its cells: from the
    /// start of its first paragraph to the end of its last. Of the tables holding both ends, the
    /// outermost one covered whole (a table nested in a cell when the range covers just it).
    /// `None` for a range inside one cell, or one that doesn't cover a whole table.
    pub fn whole_table(&self, a: &Pos, b: &Pos) -> Option<Path> {
        let (a, b) = order(a, b);
        if a.story != b.story || a.off != 0 || a.path.parent() == b.path.parent() {
            return None;
        }
        let mut paths: Option<Vec<Path>> = None;
        // Table block paths are the prefixes of a cell paragraph's path one block deep, then
        // every three steps (block, row, cell) deeper.
        let mut n = 1usize;
        while n.saturating_add(3) <= a.path.0.len() {
            let pre = a.path.0.get(..n)?;
            if !b.path.0.starts_with(pre) {
                return None;
            }
            let tp = Path(pre.to_vec());
            if self.table(a.story, &tp).is_some() {
                let paths = paths.get_or_insert_with(|| self.para_paths(a.story));
                let mut inside = paths.iter().filter(|p| p.0.starts_with(pre));
                if let Some(first) = inside.next() {
                    let last = inside.next_back().unwrap_or(first);
                    let end = self.para(a.story, last).map_or(0, Paragraph::len);
                    if *first == a.path && *last == b.path && b.off >= end {
                        return Some(tp);
                    }
                }
            }
            n = n.saturating_add(3);
        }
        None
    }

    /// [`Document::copy_blocks`] for ends in different containers: the blocks of the innermost
    /// container holding both, tables an end is inside cut to whole rows. `None` when the paths
    /// don't lead there (the caller then copies the paragraphs between).
    fn copy_across_tables(&self, a: &Pos, b: &Pos) -> Option<Vec<Block>> {
        let (pa, pb) = (&a.path.0, &b.path.0);
        // The deepest container level (0, 3, 6…) both paths go through.
        let mut c = 0usize;
        while c + 3 < pa.len() && c + 3 < pb.len() && pa.get(c..c + 3) == pb.get(c..c + 3) {
            c += 3;
        }
        let (ia, ib) = (*pa.get(c)? as usize, *pb.get(c)? as usize);
        // Text from one cell to another of the same table is the characters between them: the ones
        // Cut and the Spike take out. (Selected cells and rows are copied by the table commands.)
        if ia >= ib {
            return None;
        }
        let container = self.container(a.story, &Path(pa.get(..=c)?.to_vec()))?;
        let row_of = |p: &[u32]| if p.len() > c + 1 { p.get(c + 1).map(|r| *r as usize) } else { None };
        let (ra, rb) = (row_of(pa), row_of(pb));
        let mut out = Vec::new();
        for i in ia..=ib {
            let blk = container.get(i)?;
            match &**blk {
                Block::Table(t) if (i == ia && ra.is_some()) || (i == ib && rb.is_some()) => {
                    let first = if i == ia { ra.unwrap_or(0) } else { 0 };
                    let last = if i == ib { rb.unwrap_or(usize::MAX) } else { usize::MAX };
                    let mut t = t.clone();
                    let end = last.saturating_add(1).min(t.rows.len());
                    if first >= end {
                        continue;
                    }
                    t.rows = t.rows.drain(first..end).collect();
                    // A merge continuing from a row left behind starts in the first row copied.
                    if let Some(row) = t.rows.first_mut() {
                        for cell in &mut row.cells {
                            if cell.props.vmerge == crate::props::VMerge::Continue {
                                cell.props.vmerge = crate::props::VMerge::Restart;
                            }
                        }
                    }
                    out.push(Block::Table(t));
                }
                Block::Para(p) => {
                    let mut p = p.clone();
                    let to = if i == ib && rb.is_none() { b.off } else { p.len() };
                    let from = if i == ia && ra.is_none() { a.off } else { 0 };
                    let _ = p.delete(to.min(p.len()), p.len());
                    let _ = p.delete(0, from.min(p.len()));
                    if i == ib && rb.is_none() && to < self.para(b.story, &b.path).map(Paragraph::len).unwrap_or(0) {
                        p.section = None;
                    }
                    out.push(Block::Para(p));
                }
                Block::Table(t) => out.push(Block::Table(t.clone())),
            }
        }
        Some(out)
    }

    /// Make the list references of `blocks`, which come from another document whose lists are
    /// `src`, name lists of this document (#6900: Compare puts the revised document's
    /// paragraphs in the original). A list of `src` whose definition this document has too
    /// (the same levels, start overrides and level overrides, as two versions of one document
    /// have) takes this document's list, the one of the same id first, so their numbers
    /// continue; each list here is taken once at most, so two lists of `src` keep counting
    /// apart. Any other is copied here with free ids of its own, its definition reused when this
    /// document has it. A reference to a list `src` doesn't have, or to one whose definition it
    /// lacks, names none (`0`), as it showed no numbers there. Every paragraph is changed, in
    /// tables too, and the old numbering of a tracked paragraph change with it.
    pub fn adopt_lists(&mut self, src: &crate::numbering::Numbering, blocks: &mut [Arc<Block>]) {
        let mut used = std::collections::BTreeSet::new();
        for b in blocks.iter() {
            each_para(b, 0, &mut |p| {
                let old = p.props.fmt_change.as_ref().and_then(|c| c.old.numbering);
                used.extend(p.props.numbering.iter().chain(old.iter()).map(|n| n.num).filter(|n| *n != 0));
            });
        }
        if used.is_empty() {
            return;
        }
        // A definition apart from its own id.
        let same_abs = |a: &crate::numbering::AbstractNum, b: &crate::numbering::AbstractNum| {
            a.levels == b.levels
                && a.name == b.name
                && a.nsid == b.nsid
                && a.template == b.template
                && a.restart_after_section_break == b.restart_after_section_break
                && a.multi_level_type == b.multi_level_type
        };
        let mut map: BTreeMap<u32, u32> = BTreeMap::new();
        // A list here is taken by one list of `src` at most, so two lists there keep counting
        // apart here. Those of the same id go first, so a list both have keeps its own.
        let mut taken = std::collections::BTreeSet::new();
        for same_id in [true, false] {
            for &id in &used {
                if map.contains_key(&id) {
                    continue;
                }
                let Some(n) = src.nums.iter().find(|n| n.id == id) else {
                    map.insert(id, 0);
                    continue;
                };
                let abs = src.abstracts.iter().find(|a| a.id == n.abstract_id);
                let same_list = |m: &crate::numbering::Num| {
                    m.start_overrides == n.start_overrides
                        && m.level_overrides == n.level_overrides
                        && match (abs, self.numbering.abstracts.iter().find(|a| a.id == m.abstract_id)) {
                            (Some(x), Some(y)) => same_abs(x, y),
                            (None, None) => true,
                            _ => false,
                        }
                };
                let here =
                    self.numbering.nums.iter().filter(|m| (!same_id || m.id == id) && !taken.contains(&m.id) && same_list(m)).map(|m| m.id).min();
                if let Some(here) = here {
                    map.insert(id, here);
                    taken.insert(here);
                    continue;
                }
                if same_id {
                    continue;
                }
                // A list whose definition `src` lacks shows no numbers there: none here either,
                // rather than a definition of this document that has the same id.
                let Some(a) = abs else {
                    map.insert(id, 0);
                    continue;
                };
                let abstracts = &self.numbering.abstracts;
                let abstract_id = match abstracts.iter().find(|b| same_abs(a, b)) {
                    Some(b) => b.id,
                    None => {
                        let fresh = crate::free_id(abstracts.iter().map(|b| b.id), 0);
                        Arc::make_mut(&mut self.numbering).abstracts.push(crate::numbering::AbstractNum { id: fresh, ..a.clone() });
                        fresh
                    }
                };
                let fresh = crate::free_id(self.numbering.nums.iter().map(|m| m.id), 1);
                Arc::make_mut(&mut self.numbering).nums.push(crate::numbering::Num { id: fresh, abstract_id, ..n.clone() });
                map.insert(id, fresh);
                taken.insert(fresh);
            }
        }
        if map.iter().all(|(a, b)| a == b) {
            return;
        }
        let remap = |n: &mut Option<crate::props::NumRef>| {
            if let Some(n) = n.as_mut()
                && let Some(to) = map.get(&n.num)
            {
                n.num = *to;
            }
        };
        for b in blocks.iter_mut() {
            let mut refers = false;
            each_para(b, 0, &mut |p| refers |= p.props.numbering.is_some_and(|n| n.num != 0) || p.props.fmt_change.is_some());
            if !refers {
                continue;
            }
            each_para_mut(Arc::make_mut(b), 0, &mut |p| {
                remap(&mut p.props.numbering);
                if let Some(c) = p.props.fmt_change.as_mut() {
                    remap(&mut c.old.numbering);
                }
                p.touch();
            });
        }
    }

    /// The blocks of `frag` for this document: its text boxes get stories of their own here. Notes
    /// keep their numbers and pictures their names: the caller has brought those over already.
    pub fn adopt_fragment(&mut self, frag: &Fragment) -> Vec<Block> {
        let mut blocks = frag.blocks.clone();
        let mut budget = BoxBudget { boxes_only: true, ..BoxBudget::new() };
        if let Err(e) = self.adopt_parts(&mut blocks, &frag.parts, false, 0, &mut budget) {
            log::warn!("text boxes are left empty: {e}");
        }
        if budget.skipped > 0 {
            log::warn!("{} text boxes are left empty: their stories are past what one copy brings", budget.skipped);
        }
        blocks
    }

    /// Give copied boxes and notes independent stories. Captured fragments never fall back to
    /// an unrelated story with the same id in the destination.
    pub(crate) fn adopt_parts(
        &mut self,
        blocks: &mut [Block],
        parts: &BTreeMap<u32, Part>,
        fallback: bool,
        depth: usize,
        budget: &mut BoxBudget,
    ) -> Result<()> {
        let mut any = false;
        for b in blocks.iter() {
            each_para(b, 0, &mut |p| any |= referenced_parts(p).next().is_some());
        }
        if !any {
            return Ok(());
        }
        let mut error = None;
        for b in blocks.iter_mut() {
            each_para_mut(b, 0, &mut |p| {
                if error.is_some() {
                    return;
                }
                let mut changed = false;
                for o in &mut p.objects {
                    for story in o.text_box_slots() {
                        if let Some(old) = *story {
                            match self.adopt_part(old, PartKind::TextBox, parts, fallback, depth, budget) {
                                Ok(id) => {
                                    *story = id;
                                    changed = true;
                                }
                                Err(e) => {
                                    error = Some(e);
                                    return;
                                }
                            }
                        }
                    }
                    if !budget.boxes_only
                        && let InlineObject::NoteRef { id, kind, .. } = o
                    {
                        let part_kind = match kind {
                            crate::para::NoteKind::Footnote => PartKind::Footnote,
                            crate::para::NoteKind::Endnote => PartKind::Endnote,
                        };
                        match self.adopt_part(*id, part_kind, parts, fallback, depth, budget) {
                            Ok(Some(new)) => {
                                *id = new;
                                changed = true;
                            }
                            Ok(None) => {
                                error = Some(DocError::Invalid("a copied note is missing or exceeds the paste limit".into()));
                                return;
                            }
                            Err(e) => {
                                error = Some(e);
                                return;
                            }
                        }
                    }
                }
                if changed {
                    p.touch();
                }
            });
            if let Some(e) = error.take() {
                return Err(e);
            }
        }
        Ok(())
    }

    fn adopt_part(
        &mut self,
        old: u32,
        kind: PartKind,
        parts: &BTreeMap<u32, Part>,
        fallback: bool,
        depth: usize,
        budget: &mut BoxBudget,
    ) -> Result<Option<u32>> {
        // A note's text starts with the note's own mark, which goes to the copy.
        if let Some((_, new)) = budget.active.iter().find(|(id, _)| *id == old) {
            return Ok(new.filter(|_| kind != PartKind::TextBox));
        }
        if depth >= MAX_BOX_DEPTH {
            return Ok(None);
        }
        if budget.stories == 0 {
            budget.skipped = budget.skipped.saturating_add(1);
            return Ok(None);
        }
        let src = parts.get(&old).or_else(|| if fallback { self.parts.get(&old) } else { None }).filter(|p| p.kind == kind);
        let Some(src) = src else { return Ok(None) };
        let cost = *budget.costs.entry(old).or_insert_with(|| src.blocks.iter().fold(0usize, |a, b| a.saturating_add(block_cost(b))));
        let Some(left) = budget.bytes.checked_sub(cost) else {
            budget.skipped = budget.skipped.saturating_add(1);
            return Ok(None);
        };
        budget.bytes = left;
        budget.stories -= 1;
        let src_blocks = src.blocks.clone();
        // The copy keeps its text direction and alignment, not its link (a copy stands alone),
        // unless the box moved here ([`KeptLinks`]).
        let next = src.body.next;
        let mut body = crate::TextBody { next: None, ..src.body };
        let kept = budget.links.as_mut().filter(|_| kind == PartKind::TextBox).map(|l| l.keep(self, old, next, parts));
        body.next = kept.as_ref().and_then(|k| k.next);
        // The marks in a note need its number before its text is copied.
        let reserved = (kind != PartKind::TextBox).then(|| self.add_part(kind, Vec::new()));
        budget.active.push((old, reserved));
        let result = (|| -> Result<Blocks> {
            let mut blocks = Vec::with_capacity(src_blocks.len());
            for b in src_blocks {
                let mut refs = false;
                each_para(&b, 0, &mut |p| refs |= referenced_parts(p).next().is_some());
                if refs {
                    let mut copy = (*b).clone();
                    self.adopt_parts(std::slice::from_mut(&mut copy), parts, fallback, depth + 1, budget)?;
                    blocks.push(Arc::new(copy));
                } else {
                    blocks.push(b);
                }
            }
            Ok(blocks)
        })();
        budget.active.pop();
        let id = match (result, reserved) {
            (Ok(blocks), None) => self.add_part(kind, blocks),
            (Ok(blocks), Some(id)) => {
                if let Some(p) = self.parts.get_mut(&id).filter(|_| !blocks.is_empty()) {
                    p.blocks = blocks;
                }
                id
            }
            (Err(e), reserved) => {
                if let Some(id) = reserved {
                    self.parts.remove(&id);
                }
                return Err(e);
            }
        };
        if let Some(p) = self.parts.get_mut(&id) {
            p.body = body;
        }
        if let (Some(l), Some(k)) = (budget.links.as_mut(), kept) {
            l.made(old, id, &k);
        }
        Ok(Some(id))
    }

    /// Insert a fragment at `pos`; returns the position after the pasted content.
    pub fn insert_fragment(&mut self, pos: &Pos, frag: &Fragment) -> Result<Pos> {
        self.insert_fragment_inner(pos, frag, false, &mut None)
    }

    /// [`Document::insert_fragment`] for a fragment cut or copied from this document: a text box
    /// that was cut or moved (no box here shows its story any more, whether or not it was
    /// dropped yet) keeps its link (Create Link) to a box still here, as Word keeps the chain. A
    /// copied box still stands alone.
    pub fn insert_fragment_linked(&mut self, pos: &Pos, frag: &Fragment) -> Result<Pos> {
        self.insert_fragment_inner(pos, frag, true, &mut None)
    }

    /// [`Document::insert_fragment`], or [`Document::insert_fragment_linked`] with `same_doc`, and
    /// the formatting of the fragment's first paragraph as this document has it: its list and
    /// style may have another number and name here.
    pub fn insert_fragment_first(&mut self, pos: &Pos, frag: &Fragment, same_doc: bool) -> Result<(Pos, Option<crate::ParaProps>)> {
        let mut first = None;
        let end = self.insert_fragment_inner(pos, frag, same_doc, &mut first)?;
        Ok((end, first))
    }

    fn insert_fragment_inner(&mut self, pos: &Pos, frag: &Fragment, same_doc: bool, first_props: &mut Option<crate::ParaProps>) -> Result<Pos> {
        // Tables that would nest deeper than the limit here become their paragraphs.
        let room = MAX_TABLE_DEPTH.saturating_sub(pos.path.depth());
        let mut blocks = Vec::with_capacity(frag.blocks.len());
        for b in frag.blocks.iter().cloned() {
            fit_tables(b, room, &mut blocks);
        }
        if blocks.is_empty() {
            return Ok(pos.clone());
        }
        if self.para_at(pos).is_none() {
            return Err(DocError::BadPath(pos.path.to_string()));
        }
        if self.para_at(pos).is_some_and(|p| pos.off > p.len() || !p.text.is_char_boundary(pos.off)) {
            return Err(DocError::BadOffset(pos.off));
        }
        let dest_empty = self.para_at(pos).is_some_and(Paragraph::is_empty);
        // The background a table style gives the cell's paragraphs is the destination's own too.
        let table_para = self.table_style_para(pos);
        let dest_shading = self.para_at(pos).and_then(|p| self.styles.resolve_para_in(&p.props, table_para.as_ref()).shading);
        self.bring_in(&mut blocks, frag, pos.story, same_doc)?;
        *first_props = blocks.first().and_then(|b| b.as_para()).map(|p| p.props.clone());
        // A table pasted at a paragraph's start stands before it. Splitting at offset zero
        // would leave a new blank paragraph above the table (also in an empty document).
        if pos.off == 0
            && blocks.len() == 1
            && matches!(blocks.first(), Some(Block::Table(_)))
            && let Some(table) = blocks.pop()
        {
            self.insert_block(pos.story, &pos.path, table)?;
            return Ok(Pos { path: pos.path.with_last(pos.path.last().saturating_add(1)), off: 0, ..pos.clone() });
        }
        // Single paragraph: inline insert keeping runs.
        if blocks.len() == 1
            && let Some(Block::Para(src)) = blocks.first()
        {
            let src = src.clone();
            let src_shading = self.styles.resolve_para(&src.props).shading;
            let target = self.para_mut(pos.story, &pos.path)?;
            let tail = target.split_off(pos.off)?;
            let added = src.len();
            let keep = target.props.clone();
            let sect = tail.section.clone();
            let mut src = src;
            src.section = None;
            target.append(src);
            target.append(tail);
            target.props = keep;
            // Paragraph shading is the pasted text's background (an HTML container's becomes
            // it), so an empty paragraph without one takes the source's; a paste into text
            // leaves the paragraph's formatting alone.
            if dest_empty && dest_shading.is_none() && src_shading.is_some() {
                target.props.shading = src_shading;
            }
            target.section = sect;
            return Ok(Pos { off: pos.off + added, ..pos.clone() });
        }
        // Multi-block: split, merge first into left part, last into right part. Bookmarks that
        // start the paragraph stay with its text: the paste goes in front of them. A list item at the
        // end of the paste takes the words after it into the list, so there the caret's place counts.
        let (off, keep_tail) = self.fragment_split(pos, blocks.last());
        let pos = &Pos { off, ..pos.clone() };
        // Taken before the split, which gives the second half the formatting and revision at the caret.
        let end_mark = self.para_at(pos).map(|p| p.mark.clone()).unwrap_or_default();
        let after = self.split_paragraph(pos)?;
        let left = pos.path.clone();
        let first = blocks.remove(0);
        let last = blocks.pop();
        let mut idx = left.last() + 1;
        match first {
            Block::Para(p) => {
                let src_shading = self.styles.resolve_para(&p.props).shading;
                let styles = self.styles.clone();
                let l = self.para_mut(pos.story, &left)?;
                let keep = l.props.clone();
                let mut p2 = p;
                let pprops = p2.props.clone();
                // The pasted paragraph's own mark comes along, and a section break with it: only
                // the body's top level has sections.
                let sect = p2.section.take().filter(|_| pos.story == crate::StoryRef::Body && left.depth() == 0);
                l.append(p2);
                let keep_empty = keep.is_empty();
                let own_shading = keep.shading;
                l.props = if keep_empty { pprops } else { keep };
                if dest_shading.is_some() {
                    // The paragraph keeps its background: inherited where it was inherited, so it
                    // still follows its style, and stated only where the source's style, which
                    // came along, would paint another over it.
                    l.props.shading = own_shading;
                    if styles.resolve_para_in(&l.props, table_para.as_ref()).shading != dest_shading {
                        l.props.shading = dest_shading;
                    }
                } else if dest_empty && !keep_empty && l.props.shading.is_none() {
                    l.props.shading = src_shading;
                }
                l.section = sect;
            }
            t @ Block::Table(_) => {
                self.insert_block(pos.story, &left.with_last(idx), t)?;
                idx += 1;
            }
        }
        for b in blocks {
            self.insert_block(pos.story, &left.with_last(idx), b)?;
            idx += 1;
        }
        let right = after.path.with_last(idx);
        match last {
            Some(Block::Para(p)) => {
                let r = self.para_mut(pos.story, &right)?;
                let tail = std::mem::replace(r, p.clone());
                let off = r.len();
                let sect = tail.section.clone();
                // Words after the paste end with the paragraph's own mark and keep its formatting.
                let own = keep_tail.then(|| {
                    let mut props = tail.props.clone();
                    // A split at zero (also before leading bookmarks) keeps the drop cap.
                    // Keep it on the tail only when the paste leaves its first letter intact.
                    if pos.off == 0 && has_content(r, 0) {
                        clear_drop_cap(&mut props);
                    }
                    (props, end_mark)
                });
                r.append(tail);
                r.section = sect;
                if let Some((props, mark)) = own {
                    (r.props, r.mark) = (props, mark);
                }
                Ok(Pos { story: pos.story, path: right, off })
            }
            Some(t @ Block::Table(_)) => {
                self.insert_block(pos.story, &right, t)?;
                Ok(Pos { story: pos.story, path: right.with_last(idx + 1), off: 0 })
            }
            None => Ok(Pos { story: pos.story, path: right, off: 0 }),
        }
    }

    /// Where a paste of several blocks ending in `last` splits the paragraph at `pos`, and whether
    /// the last pasted paragraph takes the formatting of the words that follow the caret.
    pub fn fragment_split(&self, pos: &Pos, last: Option<&Block>) -> (usize, bool) {
        // A pasted list item at the end takes the words after the caret into the list.
        if matches!(last, Some(Block::Para(p)) if has_content(p, 0) && self.styles.resolve_para(&p.props).numbering.is_some()) {
            return (pos.off, false);
        }
        let Some(p) = self.para_at(pos) else { return (pos.off, false) };
        let off = paste_off(p, pos.off);
        (off, matches!(last, Some(Block::Para(_))) && has_content(p, off))
    }

    /// What the style of the table around `pos` gives the paragraphs in it.
    fn table_style_para(&self, pos: &Pos) -> Option<crate::ParaProps> {
        let (tp, _, _) = pos.path.cell()?;
        let id = self.table(pos.story, &tp)?.props.style.as_deref()?;
        Some(self.styles.table_style(id)?.para.clone())
    }

    /// The blocks of `frag`, to put in `story` cell by cell: what they refer to (pictures, lists,
    /// styles, notes and text boxes) comes along as in [`Document::insert_fragment`], or as in
    /// [`Document::insert_fragment_linked`] with `same_doc`.
    pub fn adopt_copied(&mut self, frag: &Fragment, story: crate::StoryRef, same_doc: bool) -> Result<Vec<Block>> {
        let mut blocks = frag.blocks.clone();
        self.bring_in(&mut blocks, frag, story, same_doc)?;
        Ok(blocks)
    }

    /// Bring what copied `blocks` refer to into this document.
    fn bring_in(&mut self, blocks: &mut [Block], frag: &Fragment, story: crate::StoryRef, same_doc: bool) -> Result<()> {
        // Pasted text boxes get stories of their own (never shared with the copy's source).
        let mut budget = BoxBudget::new();
        let resources =
            (self.media.clone(), self.passthrough.clone(), self.styles.clone(), self.numbering.clone(), self.parts.clone(), self.comments.clone());
        let mut parts = crate::clipboard::adopt(self, blocks, frag)?;
        if !frag.link_in.is_empty() || parts.values().chain(self.parts.values()).any(|p| p.kind == PartKind::TextBox && p.body.next.is_some()) {
            budget.links = Some(KeptLinks::new(self, frag, story, same_doc));
        }
        // Its comments too, unless they were cut from here with their text.
        let adopted = self
            .adopt_comments(blocks, &mut parts, frag, &mut budget)
            .and_then(|()| self.adopt_parts(blocks, &parts, frag.styles.is_none(), 0, &mut budget));
        if let Err(e) = adopted {
            (self.media, self.passthrough, self.styles, self.numbering, self.parts, self.comments) = resources;
            return Err(e);
        }
        if let Some(links) = budget.links.take() {
            links.finish(self);
        }
        if budget.skipped > 0 {
            log::warn!("paste: {} text boxes were left empty: their stories were past the paste's limit", budget.skipped);
        }
        Ok(())
    }

    /// Replace every block of a story.
    pub fn set_story(&mut self, story: crate::StoryRef, blocks: Blocks) -> Result<()> {
        let s = self.story_mut(story)?;
        *s = blocks;
        if s.is_empty() {
            s.push(para_block(Paragraph::new()));
        }
        Ok(())
    }
}

/// Take the drop cap (and its options) off a paragraph's properties.
fn clear_drop_cap(props: &mut crate::props::ParaProps) {
    props.drop_cap = None;
    props.drop_cap_margin = None;
    props.drop_cap_distance = None;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{StoryRef, Table};

    fn doc(lines: &[&str]) -> Document {
        Document::from_text(&lines.join("\n"))
    }

    #[test]
    fn split_and_join() {
        let mut d = doc(&["Hello world"]);
        let p = d.split_paragraph(&Pos::body(0, 5)).unwrap();
        assert_eq!(p, Pos::body(1, 0));
        assert_eq!(d.plain_text(StoryRef::Body), "Hello\n world");
        let at = d.delete_range(&Pos::body(0, 5), &Pos::body(1, 0)).unwrap();
        assert_eq!(at, Pos::body(0, 5));
        assert_eq!(d.plain_text(StoryRef::Body), "Hello world");
    }

    #[test]
    fn joining_across_section_break_keeps_the_following_section() {
        let mut d = doc(&["first", "second", "third"]);
        let first = crate::section::SectionProps { page_w: 400.0, ..Default::default() };
        let second = crate::section::SectionProps { page_w: 500.0, ..Default::default() };
        d.para_mut(StoryRef::Body, &Path::top(0)).unwrap().section = Some(Box::new(first));
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().section = Some(Box::new(second));
        d.delete_range(&Pos::body(0, 5), &Pos::body(1, 0)).unwrap();
        assert_eq!(d.plain_text(StoryRef::Body), "firstsecond\nthird");
        assert_eq!(d.sections().len(), 2);
        assert_eq!(d.para(StoryRef::Body, &Path::top(0)).unwrap().section.as_ref().unwrap().page_w, 500.0);
    }

    #[test]
    fn delete_range_with_bad_end_leaves_document_unchanged() {
        let mut d = doc(&["one", "two", "three"]);
        let before = d.plain_text(StoryRef::Body);
        // Missing paragraph as the second end.
        assert!(d.delete_range(&Pos::body(0, 1), &Pos::body(9, 0)).is_err());
        assert_eq!(d.plain_text(StoryRef::Body), before);
        // Offset past the end of the second paragraph.
        assert!(d.delete_range(&Pos::body(0, 1), &Pos::body(1, 99)).is_err());
        assert_eq!(d.plain_text(StoryRef::Body), before);
        // Offset inside a multi-byte character.
        let mut d = doc(&["abc", "\u{e9}x"]);
        assert!(d.delete_range(&Pos::body(0, 1), &Pos::body(1, 1)).is_err());
        assert_eq!(d.plain_text(StoryRef::Body), "abc\n\u{e9}x");
        // Range entering a table with a bad offset at its start: the cell text stays.
        let mut d = doc(&["before", "after"]);
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(Table::new(2, 1, 200.0))).unwrap();
        d.insert_text(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, 0]), off: 0 }, "x", &CharProps::default()).unwrap();
        let before = d.plain_text(StoryRef::Body);
        let cell = Pos { story: StoryRef::Body, path: Path(vec![1, 1, 0, 0]), off: 0 };
        assert!(d.delete_range(&Pos::body(0, 99), &cell).is_err());
        assert_eq!(d.plain_text(StoryRef::Body), before);
    }

    #[test]
    fn delete_multi() {
        let mut d = doc(&["one", "two", "three"]);
        d.delete_range(&Pos::body(2, 2), &Pos::body(0, 1)).unwrap();
        assert_eq!(d.plain_text(StoryRef::Body), "oree");
        assert_eq!(d.body.len(), 1);
    }

    #[test]
    fn format_across() {
        let mut d = doc(&["abc", "def"]);
        d.format_range(&Pos::body(0, 1), &Pos::body(1, 2), &|c| c.bold = Some(true)).unwrap();
        let p0 = d.para(StoryRef::Body, &Path::top(0)).unwrap();
        assert_eq!(p0.props_of_char(0).bold, None);
        assert_eq!(p0.props_of_char(1).bold, Some(true));
        let p1 = d.para(StoryRef::Body, &Path::top(1)).unwrap();
        assert_eq!(p1.props_of_char(1).bold, Some(true));
        assert_eq!(p1.props_of_char(2).bold, None);
    }

    #[test]
    fn copy_paste_round_trip() {
        let mut d = doc(&["alpha", "beta", "gamma"]);
        let f = d.copy_range(&Pos::body(0, 2), &Pos::body(2, 3));
        assert_eq!(f.plain_text(), "pha\nbeta\ngam");
        let end = d.insert_fragment(&Pos::body(2, 5), &f).unwrap();
        assert_eq!(d.plain_text(StoryRef::Body), "alpha\nbeta\ngammapha\nbeta\ngam");
        assert_eq!(end, Pos::body(4, 3));
        let one = Fragment::from_text("XY");
        let e = d.insert_fragment(&Pos::body(0, 0), &one).unwrap();
        assert_eq!(e, Pos::body(0, 2));
        assert!(d.plain_text(StoryRef::Body).starts_with("XYalpha"));
    }

    fn text_box(d: &mut Document, pos: &Pos, text: &str) -> u32 {
        let id = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text(text, CharProps::default()))]);
        d.insert_object(pos, box_shape(Some(id)), &CharProps::default()).unwrap();
        id
    }

    fn box_shape(story: Option<u32>) -> InlineObject {
        InlineObject::Shape {
            kind: crate::para::ShapeKind::TextBox,
            w: 144.0,
            h: 72.0,
            fill: None,
            stroke: None,
            stroke_width: 0.75,
            float: Default::default(),
            story,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        }
    }

    /// Story ids of the boxes in a body paragraph, in order.
    fn boxes_in(d: &Document, path: &Path) -> Vec<Option<u32>> {
        let p = d.para(StoryRef::Body, path).unwrap();
        p.objects.iter().filter_map(|o| if let InlineObject::Shape { story, .. } = o { Some(*story) } else { None }).collect()
    }

    #[test]
    fn pasted_text_box_gets_its_own_story() {
        let mut d = doc(&["ab", "cd"]);
        let id = text_box(&mut d, &Pos::body(0, 1), "Inside");
        let f = d.copy_range(&Pos::body(0, 0), &Pos::body(0, 5));
        assert_eq!(f.parts.keys().copied().collect::<Vec<_>>(), vec![id]);
        // Edit the original after copying: the paste keeps the copied text.
        d.insert_text(&Pos { story: StoryRef::Part(id), path: Path::top(0), off: 6 }, " later", &CharProps::default()).unwrap();
        d.insert_fragment(&Pos::body(1, 2), &f).unwrap();
        let pasted = boxes_in(&d, &Path::top(1));
        let [Some(new)] = pasted[..] else { panic!("{pasted:?}") };
        assert_ne!(new, id);
        assert_eq!(d.parts.get(&new).map(|p| p.kind), Some(PartKind::TextBox));
        assert_eq!(d.plain_text(StoryRef::Part(new)), "Inside");
        assert_eq!(d.plain_text(StoryRef::Part(id)), "Inside later");
        // Editing the copy leaves the original alone; a second paste is a third story.
        d.insert_text(&Pos { story: StoryRef::Part(new), path: Path::top(0), off: 0 }, "Copy: ", &CharProps::default()).unwrap();
        assert_eq!(d.plain_text(StoryRef::Part(id)), "Inside later");
        d.insert_fragment(&Pos::body(1, 0), &f).unwrap();
        let again = boxes_in(&d, &Path::top(1));
        assert_eq!(again.len(), 2);
        assert!(again.iter().all(|s| s.is_some_and(|s| s != id)) && again[0] != again[1], "{again:?}");
        // Multi-paragraph pastes too.
        let f2 = d.copy_range(&Pos::body(0, 0), &Pos::body(1, 1));
        let before = d.parts.len();
        d.insert_fragment(&Pos::body(1, 0), &f2).unwrap();
        assert_eq!(d.parts.len(), before + 1);
    }

    #[test]
    fn text_box_pasted_into_another_document_brings_its_text() {
        let mut src = doc(&["x"]);
        let id = text_box(&mut src, &Pos::body(0, 1), "From the source");
        let f = src.copy_range(&Pos::body(0, 0), &Pos::body(0, 1 + 3));
        // The target already has a header with the same part id.
        let mut dst = doc(&["target"]);
        let hdr = dst.add_part(PartKind::Header, vec![para_block(Paragraph::with_text("Header text", CharProps::default()))]);
        assert_eq!(hdr, id);
        dst.insert_fragment(&Pos::body(0, 6), &f).unwrap();
        let [Some(new)] = boxes_in(&dst, &Path::top(0))[..] else { panic!() };
        assert_ne!(new, hdr);
        assert_eq!(dst.plain_text(StoryRef::Part(new)), "From the source");
        assert_eq!(dst.plain_text(StoryRef::Part(hdr)), "Header text");
        // The whole body of a document, as Insert › Text from File uses it.
        let mut dst2 = doc(&["t"]);
        dst2.insert_fragment(&Pos::body(0, 1), &src.body_fragment()).unwrap();
        let [Some(n2)] = boxes_in(&dst2, &Path::top(0))[..] else { panic!() };
        assert_eq!(dst2.plain_text(StoryRef::Part(n2)), "From the source");
    }

    #[test]
    fn text_box_in_a_copied_table_gets_its_own_story() {
        let mut d = doc(&["before", "after"]);
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(Table::new(1, 1, 200.0))).unwrap();
        let cell = Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, 0]), off: 0 };
        let id = text_box(&mut d, &cell, "In a cell");
        let f = d.copy_range(&Pos::body(0, 0), &Pos::body(2, 5));
        assert!(f.parts.contains_key(&id));
        d.insert_fragment(&Pos::body(2, 5), &f).unwrap();
        let ids: Vec<u32> = d
            .para_paths(StoryRef::Body)
            .iter()
            .filter_map(|p| d.para(StoryRef::Body, p))
            .flat_map(|p| p.objects.iter())
            .filter_map(|o| if let InlineObject::Shape { story, .. } = o { *story } else { None })
            .collect();
        assert_eq!(ids.len(), 2, "{ids:?}");
        assert_ne!(ids[0], ids[1]);
        assert!(ids.iter().all(|i| d.plain_text(StoryRef::Part(*i)) == "In a cell"));
    }

    #[test]
    fn fragment_without_parts_never_shows_an_unrelated_story() {
        let mut d = doc(&["x"]);
        let hdr = d.add_part(PartKind::Header, Vec::new());
        let own = d.add_part(PartKind::TextBox, vec![para_block(Paragraph::with_text("Mine", CharProps::default()))]);
        let mut p = Paragraph::new();
        p.insert_object(0, box_shape(Some(hdr)), &CharProps::default()).unwrap();
        p.insert_object(0, box_shape(Some(own)), &CharProps::default()).unwrap();
        p.insert_object(0, box_shape(Some(999)), &CharProps::default()).unwrap();
        let f = Fragment { blocks: vec![Block::Para(p)], ..Default::default() };
        d.insert_fragment(&Pos::body(0, 1), &f).unwrap();
        let got = boxes_in(&d, &Path::top(0));
        assert_eq!(got.len(), 3);
        assert_eq!(got[0], None, "missing story");
        let Some(copy) = got[1] else { panic!("{got:?}") };
        assert_ne!(copy, own);
        assert_eq!(d.plain_text(StoryRef::Part(copy)), "Mine");
        assert_eq!(got[2], None, "a header isn't a text box");
    }

    #[test]
    fn self_nested_text_box_paste_is_bounded() {
        let mut d = doc(&["x"]);
        let id = text_box(&mut d, &Pos::body(0, 1), "loop");
        // The box contains a box showing itself.
        d.insert_object(&Pos { story: StoryRef::Part(id), path: Path::top(0), off: 0 }, box_shape(Some(id)), &CharProps::default()).unwrap();
        let f = d.copy_range(&Pos::body(0, 0), &Pos::body(0, 1 + 3));
        let before = d.parts.len();
        d.insert_fragment(&Pos::body(0, 0), &f).unwrap();
        let added = d.parts.len() - before;
        // The copy's inner box would show the story being copied: a cycle, so it gets none.
        assert_eq!(added, 1);
    }

    /// A fragment whose body is one paragraph of `refs` text boxes all showing story 1.
    fn fan_out(story: Vec<Arc<Block>>, refs: usize) -> Fragment {
        let mut p = Paragraph::new();
        for _ in 0..refs {
            p.insert_object(0, box_shape(Some(1)), &CharProps::default()).unwrap();
        }
        let mut parts = BTreeMap::new();
        parts.insert(1, crate::Part { kind: PartKind::TextBox, blocks: story, body: Default::default() });
        Fragment { blocks: vec![Block::Para(p)], parts, ..Default::default() }
    }

    #[test]
    fn pasted_boxes_share_the_blocks_they_need_not_copy() {
        let big = para_block(Paragraph::with_text(&"x".repeat(100_000), CharProps::default()));
        let f = fan_out(vec![big.clone()], 3);
        let mut d = doc(&["x"]);
        d.insert_fragment(&Pos::body(0, 1), &f).unwrap();
        let got = boxes_in(&d, &Path::top(0));
        assert_eq!(got.len(), 3);
        let ids: Vec<u32> = got.into_iter().flatten().collect();
        assert_eq!(ids.len(), 3, "each box has a story");
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "stories of their own: {ids:?}");
        for id in ids {
            let b = d.parts[&id].blocks.first().unwrap();
            assert!(Arc::ptr_eq(b, &big), "no text box inside: shared, not copied");
        }
    }

    #[test]
    fn pasted_box_copies_are_capped_in_bytes() {
        // Story 1 is a 1 MiB paragraph that holds a text box itself, so each box showing it needs
        // its own copy; 64 of them used to copy 64 MiB.
        let mut p = Paragraph::with_text(&"x".repeat(1 << 20), CharProps::default());
        p.insert_object(0, box_shape(Some(999)), &CharProps::default()).unwrap();
        let f = fan_out(vec![para_block(p)], 64);
        let mut d = doc(&["x"]);
        let before = d.parts.len();
        d.insert_fragment(&Pos::body(0, 1), &f).unwrap();
        let added = d.parts.len() - before;
        let copied: usize = d.parts.values().flat_map(|p| p.blocks.iter()).map(|b| if let Block::Para(p) = &**b { p.text.len() } else { 0 }).sum();
        assert!((1..64).contains(&added), "{added}");
        assert!(copied <= MAX_PASTED_BOX_BYTES, "{copied}");
        // The boxes past the cap keep no story rather than a shared one.
        let got = boxes_in(&d, &Path::top(0));
        assert_eq!(got.iter().flatten().count(), added);
    }

    #[test]
    fn pasted_box_copies_count_the_objects_they_copy() {
        // A story holding a text box and a 1 MiB kept-for-round-trip object costs the object's
        // XML too, not only its slot: 64 copies used to copy 64 MiB of it.
        let mut p = Paragraph::with_text("x", CharProps::default());
        p.insert_object(0, box_shape(Some(999)), &CharProps::default()).unwrap();
        let opaque = InlineObject::Opaque { format: "docx".into(), xml: "x".repeat(1 << 20), text: String::new() };
        p.insert_object(0, opaque, &CharProps::default()).unwrap();
        let f = fan_out(vec![para_block(p)], 64);
        let mut d = doc(&["x"]);
        let before = d.parts.len();
        d.insert_fragment(&Pos::body(0, 1), &f).unwrap();
        let added = d.parts.len() - before;
        let xml = |o: &InlineObject| if let InlineObject::Opaque { xml, .. } = o { xml.len() } else { 0 };
        let copied: usize =
            d.parts.values().flat_map(|p| p.blocks.iter()).map(|b| if let Block::Para(p) = &**b { p.objects.iter().map(xml).sum() } else { 0 }).sum();
        assert!((1..64).contains(&added), "{added}");
        assert!(copied <= MAX_PASTED_BOX_BYTES, "{copied}");
    }

    #[test]
    fn a_box_over_the_budget_leaves_later_smaller_boxes_their_stories() {
        // Once one story didn't fit, every later box would be left empty however small its
        // story; only the box that doesn't fit is.
        let big = para_block(Paragraph::with_text(&"x".repeat(100_000), CharProps::default()));
        let small = para_block(Paragraph::with_text("small", CharProps::default()));
        let mut p = Paragraph::new();
        for story in [2, 1, 2, 1] {
            p.insert_object(0, box_shape(Some(story)), &CharProps::default()).unwrap();
        }
        let mut parts = BTreeMap::new();
        parts.insert(1, crate::Part { kind: PartKind::TextBox, blocks: vec![big], body: Default::default() });
        parts.insert(2, crate::Part { kind: PartKind::TextBox, blocks: vec![small], body: Default::default() });
        let mut blocks = vec![Block::Para(p)];
        let mut d = doc(&["x"]);
        let mut budget = BoxBudget { bytes: 50_000, ..BoxBudget::new() };
        d.adopt_parts(&mut blocks, &parts, true, 0, &mut budget).unwrap();
        let Some(Block::Para(p)) = blocks.first() else { panic!() };
        let got: Vec<Option<u32>> = p.objects.iter().map(|o| if let InlineObject::Shape { story, .. } = o { *story } else { None }).collect();
        assert_eq!(got.iter().map(Option::is_some).collect::<Vec<_>>(), [false, true, false, true], "{got:?}");
        assert_eq!(budget.skipped, 2);
        assert_eq!(budget.costs.len(), 2, "each story costed once");
    }

    #[test]
    fn tables_in_paths() {
        let mut d = doc(&["before", "after"]);
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(Table::new(2, 2, 200.0))).unwrap();
        let paths = d.para_paths(StoryRef::Body);
        assert_eq!(paths.len(), 6);
        assert_eq!(paths[1], Path(vec![1, 0, 0, 0]));
        let cell = Pos { story: StoryRef::Body, path: Path(vec![1, 0, 1, 0]), off: 0 };
        let e = d.insert_text(&cell, "x", &CharProps::default()).unwrap();
        assert_eq!(e.off, 1);
        assert_eq!(d.next_para(StoryRef::Body, &Path(vec![1, 0, 1, 0])), Some(Path(vec![1, 1, 0, 0])));
        assert!(d.plain_text(StoryRef::Body).contains("\tx"));
        // Delete from before the table into a cell: text cleared, table kept (partially covered).
        d.delete_range(&Pos::body(0, 2), &cell).unwrap();
        assert_eq!(d.para(StoryRef::Body, &Path::top(0)).unwrap().text, "be");
        assert!(d.container(StoryRef::Body, &Path(vec![1, 0, 0, 0])).is_some());
        assert_eq!(Path(vec![1, 0, 1, 0]).cell(), Some((Path::top(1), 0, 1)));
    }

    #[test]
    fn bad_positions_error() {
        let mut d = doc(&["é"]);
        assert!(d.insert_text(&Pos::body(0, 1), "x", &CharProps::default()).is_err());
        assert!(d.insert_text(&Pos::body(5, 0), "x", &CharProps::default()).is_err());
        assert!(d.split_paragraph(&Pos::body(0, 99)).is_err());
        let c = d.clamp(&Pos::body(9, 9));
        assert_eq!(c, Pos::body(0, 2));
        assert!(d.delete_range(&Pos { story: StoryRef::Part(3), path: Path::top(0), off: 0 }, &Pos::body(0, 0)).is_err());
    }

    /// The path of the first paragraph of the deepest table: each table sits in the first cell of
    /// the one around it, ahead of that cell's paragraph.
    fn deepest(d: &Document) -> Path {
        let mut path = vec![];
        let mut blocks: &[Arc<Block>] = &d.body;
        while let Some((i, Block::Table(t))) = blocks.iter().enumerate().find_map(|(i, b)| matches!(&**b, Block::Table(_)).then_some((i, &**b))) {
            path.extend([i as u32, 0, 0]);
            blocks = &t.rows[0].cells[0].blocks;
        }
        path.push(0);
        Path(path)
    }

    fn body_height(d: &Document) -> usize {
        d.body.iter().filter_map(|b| if let Block::Table(t) = &**b { Some(table_height(t)) } else { None }).max().unwrap_or(0)
    }

    /// How many times `c` is in `blocks`, the deepest cells too.
    fn count(blocks: &[Arc<Block>], c: char) -> usize {
        blocks
            .iter()
            .map(|b| match &**b {
                Block::Para(p) => p.text.matches(c).count(),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).map(|cell| count(&cell.blocks, c)).sum(),
            })
            .sum()
    }

    #[test]
    fn tables_nest_at_most_max_table_depth() {
        let mut d = doc(&["x", ""]);
        for _ in 0..MAX_TABLE_DEPTH {
            let at = deepest(&d);
            d.insert_block(StoryRef::Body, &at, Block::Table(Table::new(1, 1, 100.0))).unwrap();
        }
        assert_eq!(body_height(&d), MAX_TABLE_DEPTH);
        // One more in the deepest cell is refused and changes nothing; a paragraph is fine.
        let (at, before) = (deepest(&d), d.clone());
        assert_eq!(at.depth(), MAX_TABLE_DEPTH);
        assert!(d.insert_block(StoryRef::Body, &at, Block::Table(Table::new(1, 1, 100.0))).is_err());
        assert_eq!(d, before);
        d.insert_block(StoryRef::Body, &at, Block::Para(Paragraph::new())).unwrap();
        // One level up, a table fits but a table holding a table doesn't.
        let up = Path(at.0[..at.0.len() - 3].to_vec());
        let mut two = Table::new(1, 1, 100.0);
        two.rows[0].cells[0].blocks.insert(0, Arc::new(Block::Table(Table::new(1, 1, 100.0))));
        assert!(d.insert_block(StoryRef::Body, &up, Block::Table(two)).is_err());
        d.insert_block(StoryRef::Body, &up, Block::Table(Table::new(1, 1, 100.0))).unwrap();
        assert_eq!(body_height(&d), MAX_TABLE_DEPTH);
    }

    #[test]
    fn pasting_a_table_into_its_own_cell_stops_at_max_table_depth() {
        // Copy everything and paste it into the deepest cell, again and again: each round
        // doubled the nesting, until saving, copying or closing the document could overflow
        // the stack.
        let mut d = doc(&["x", ""]);
        d.insert_block(StoryRef::Body, &Path::top(1), Block::Table(Table::new(1, 1, 100.0))).unwrap();
        d.insert_text(&Pos { story: StoryRef::Body, path: Path(vec![1, 0, 0, 0]), off: 0 }, "a", &CharProps::default()).unwrap();
        for _ in 0..8 {
            let all = d.copy_range(&Pos::body(0, 0), &Pos::body(d.body.len() - 1, 0));
            let at = deepest(&d);
            let off = d.para(StoryRef::Body, &at).map_or(0, Paragraph::len);
            d.insert_fragment(&Pos { story: StoryRef::Body, path: at, off }, &all).unwrap();
        }
        assert_eq!(body_height(&d), MAX_TABLE_DEPTH);
        // Nothing is lost: every copy's text is there, below the limit as paragraphs.
        assert_eq!((count(&d.body, 'x'), count(&d.body, 'a')), (256, 256));
    }

    /// #12082: the initial caret and the end of a story only need its outermost
    /// paragraphs, even when those are inside tables with empty cells.
    #[test]
    fn story_edges_are_found_inside_nested_tables() {
        let story = StoryRef::Body;
        let mut d = doc(&["middle"]);
        let mut table = Table::new(1, 3, 300.0);
        table.rows[0].cells[0].blocks.clear();
        table.rows[0].cells[2].blocks.clear();
        let mut inner = Table::new(1, 2, 100.0);
        inner.rows[0].cells[1].blocks = vec![crate::para_block(crate::Paragraph::with_text("Last", Default::default()))];
        table.rows[0].cells[1].blocks = vec![Arc::new(Block::Table(inner))];
        let edge = Arc::new(Block::Table(table));
        d.body.insert(0, edge.clone());
        d.body.push(edge);
        let edges = |d: &Document| {
            let paths = d.para_paths(story);
            let last = paths.last().unwrap();
            assert_eq!(d.start_of(story), Pos::new(story, paths[0].clone(), 0));
            assert_eq!(d.end_of(story), Pos::new(story, last.clone(), d.para(story, last).unwrap().len()));
        };
        edges(&d);
        let middle = d.body[1].clone();
        d.body.splice(1..2, vec![middle; 64]);
        edges(&d);

        d.body.clear();
        assert_eq!(d.start_of(story), Pos::body(0, 0));
        assert_eq!(d.end_of(story), d.start_of(story));
    }

    /// Pictures inside groups nested past the box depth limit are copied and remapped like any other:
    /// pasted into a document that uses their key for other bytes, or for none, each shows its own.
    #[test]
    fn copy_paste_keeps_pictures_in_deeply_nested_groups() {
        let image = serde_json::json!({"type": "image", "media": "image1.png", "w": 10.0, "h": 10.0});
        let mut obj: InlineObject = serde_json::from_value(image).unwrap();
        for _ in 0..MAX_BOX_DEPTH + 4 {
            let children = vec![crate::para::GroupChild { x: 0.0, y: 0.0, obj }];
            obj = InlineObject::Group { w: 10.0, h: 10.0, ch_w: 10.0, ch_h: 10.0, float: Default::default(), children, canvas: None };
        }
        let mut src = doc(&[""]);
        src.media.insert("image1.png".into(), Arc::new(vec![2; 3]));
        src.para_mut(StoryRef::Body, &Path::top(0)).unwrap().insert_object(0, obj, &CharProps::default()).unwrap();
        let frag = src.copy_range(&Pos::body(0, 0), &Pos::body(0, src.para(StoryRef::Body, &Path::top(0)).unwrap().len()));
        for taken in [true, false] {
            let mut d = doc(&[""]);
            if taken {
                d.media.insert("image1.png".into(), Arc::new(vec![1; 3]));
            }
            d.insert_fragment(&Pos::body(0, 0), &frag).unwrap();
            let mut o = &d.para(StoryRef::Body, &Path::top(0)).unwrap().objects[0];
            while let InlineObject::Group { children, .. } = o {
                o = &children[0].obj;
            }
            let InlineObject::Image { media, .. } = o else { panic!("the picture came through") };
            assert_eq!(d.media.get(media), src.media.get("image1.png"), "destination key taken: {taken}");
        }
    }

    /// A document with one section per line, the last one being `last_section`.
    fn sectioned(lines: &[&str]) -> Document {
        let mut d = doc(lines);
        for i in 0..lines.len() - 1 {
            if let Some(Block::Para(p)) = d.body.get_mut(i).map(Arc::make_mut) {
                p.section = Some(Box::default());
            }
        }
        d
    }

    /// Turns on section `block`'s `title_page` as Compare does, keeping the value it had.
    fn compare_turns_title_page_on(d: &mut Document, block: usize) {
        let sec = d.section_mut(block);
        sec.compare_title_page.0 = Some(sec.title_page);
        sec.title_page = true;
    }

    /// #5837: the values from before Compare come back, once.
    #[test]
    fn restore_compare_hf_puts_the_flags_back_and_consumes_the_record() {
        let mut d = sectioned(&["A", "B"]);
        compare_turns_title_page_on(&mut d, 0);
        compare_turns_title_page_on(&mut d, 1);
        d.settings.even_odd_headers = true;
        d.compare_hf = Some(crate::CompareHfFlags { even_odd: Some(false), ..Default::default() });
        d.restore_compare_hf();
        assert!(d.sections().iter().all(|(_, s)| !s.title_page));
        assert!(!d.settings.even_odd_headers);
        assert!(d.compare_hf.is_none() && !d.has_live_compare_title_page());
    }

    /// #5837: however a section break goes, the record follows the section that owns the value.
    #[test]
    fn removing_section_breaks_keeps_the_compare_record_on_its_section() {
        let removals: [fn(&mut Document, usize); 3] = [
            |d, i| assert!(d.remove_section_break(i)),
            |d, i| drop(d.remove_block(StoryRef::Body, &Path::top(i)).unwrap()),
            |d, i| drop(d.delete_range(&Pos::body(i, 0), &Pos::body(i + 1, 0)).unwrap()),
        ];
        for remove in removals {
            let mut d = sectioned(&["A", "B", "C"]);
            compare_turns_title_page_on(&mut d, 1);
            d.compare_hf = Some(crate::CompareHfFlags { title_page: vec![(Some(1), false)], even_odd: Some(false) });
            remove(&mut d, 0);
            assert_eq!(d.compare_hf.as_ref().unwrap().title_page, [(Some(0), false)]);
            let mut rejected = d.clone();
            rejected.restore_compare_hf();
            assert!(!rejected.sections()[0].1.title_page);
            let own_break = d.sections()[0].0;
            remove(&mut d, own_break);
            assert!(d.compare_hf.unwrap().title_page.is_empty());
        }
    }

    /// #12289: a leading bookmark moves the split back to zero. A new paragraph joined
    /// to the original words must not get a second copy of the destination drop cap.
    #[test]
    fn pasting_before_a_bookmark_does_not_repeat_the_drop_cap() {
        let source = doc(&["First", "Second"]);
        for end in [0, "Second".len()] {
            let fragment = source.copy_range(&Pos::body(0, 0), &Pos::body(1, end));
            let mut d = doc(&["original"]);
            let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
            p.props.drop_cap = Some(3);
            p.props.drop_cap_margin = Some(true);
            p.props.drop_cap_distance = Some(4.0);
            p.props.keep_next = Some(true);
            let cap = p.props.clone();
            let caret = d.insert_object(&Pos::body(0, 0), InlineObject::BookmarkStart { name: "start".into() }, &CharProps::default()).unwrap();
            d.insert_fragment(&caret, &fragment).unwrap();

            assert_eq!(d.para_at(&Pos::body(0, 0)).unwrap().props, cap);
            let joined = d.para_at(&Pos::body(1, 0)).unwrap();
            assert_eq!(joined.text, format!("{}{}original", &"Second"[..end], crate::para::OBJ));
            if end == 0 {
                // A trailing paragraph break leaves the bookmarked paragraph untouched.
                assert_eq!(joined.props, cap);
            } else {
                assert_eq!(joined.props, ParaProps { keep_next: Some(true), ..Default::default() });
            }
        }
    }

    /// Whole paragraphs pasted at a caret with only bookmark starts before it go in front of them,
    /// so the bookmarks stay with the paragraph's text; past any other mark or text, the paste goes
    /// at the caret as before.
    #[test]
    fn pasted_paragraphs_leave_the_bookmarks_that_start_a_paragraph() {
        let obj = crate::para::OBJ.len_utf8();
        let start = |n: &str| InlineObject::BookmarkStart { name: n.into() };
        let end = |n: &str| InlineObject::BookmarkEnd { name: n.into() };
        let src = doc(&["new", "x"]);
        let f = src.copy_range(&Pos::body(0, 0), &Pos::body(1, 0));
        // (marks at the start of "kept", caret offset, the paragraph each start ends up in)
        let cases: [(Vec<InlineObject>, usize, &[&str]); 4] = [
            (vec![start("a")], obj, &["kept"]),
            (vec![start("a"), start("b")], 2 * obj, &["kept", "kept"]),
            (vec![end("z"), start("a")], 2 * obj, &["new"]),
            (vec![start("a")], obj + 2, &["kenew"]),
        ];
        for (marks, off, want) in cases {
            let mut d = doc(&["first", "kept"]);
            let p = d.para_mut(StoryRef::Body, &Path::top(1)).unwrap();
            for (i, m) in marks.into_iter().enumerate() {
                p.insert_object(i * obj, m, &CharProps::default()).unwrap();
            }
            d.insert_fragment(&Pos::body(1, off), &f).unwrap();
            let mut got = Vec::new();
            for path in d.para_paths(StoryRef::Body) {
                let p = d.para(StoryRef::Body, &path).unwrap();
                let words = p.text.replace(crate::para::OBJ, "");
                got.extend(p.objects.iter().filter(|o| matches!(o, InlineObject::BookmarkStart { .. })).map(|_| words.clone()));
            }
            assert_eq!(got, want, "caret at {off}");
        }
        // The last pasted paragraph has words: they join the front of the paragraph, the bookmark
        // staying just before its own words.
        let two = doc(&["new", "more", "x"]).copy_range(&Pos::body(0, 0), &Pos::body(1, 4));
        let mut d = doc(&["first", "kept"]);
        d.para_mut(StoryRef::Body, &Path::top(1)).unwrap().insert_object(0, start("a"), &CharProps::default()).unwrap();
        d.insert_fragment(&Pos::body(1, obj), &two).unwrap();
        let p = d.para(StoryRef::Body, &Path::top(2)).unwrap();
        assert_eq!(p.text, format!("more{}kept", crate::para::OBJ));
        assert!(matches!(p.object_at(4), Some(InlineObject::BookmarkStart { .. })));
    }

    #[test]
    fn inserting_a_document_relinks_cell_backgrounds() {
        use crate::props::{CellPicture, CellProps, PropChange};
        use crate::{Revision, RevisionKind};

        let (mut src, mut dst) = (doc(&["source"]), doc(&["destination"]));
        let picture = |doc: &mut Document, bytes: &[u8]| {
            let media = doc.add_media(bytes.to_vec(), "png");
            Some(Box::new(CellPicture { media, ..Default::default() }))
        };
        let mut outer = Table::new(1, 1, 100.0);
        let cell = &mut outer.rows[0].cells[0];
        cell.props.picture = picture(&mut src, b"current");
        src.revisions.push(Revision { kind: RevisionKind::Format, ..Revision::default() });
        let old = CellProps { picture: picture(&mut src, b"previous"), ..Default::default() };
        cell.props.fmt_change = PropChange::boxed(0, old);
        let mut nested = Table::new(1, 1, 50.0);
        nested.rows[0].cells[0].props.picture = picture(&mut src, b"nested");
        cell.blocks.insert(0, Arc::new(Block::Table(nested)));
        src.insert_block(StoryRef::Body, &Path::top(0), Block::Table(outer)).unwrap();
        for bytes in [b"one", b"two", b"abc"] {
            dst.add_media(bytes.to_vec(), "png");
        }

        for b in dst.adopt_document(src, false, &mut 0, &mut Default::default()) {
            dst.body.push(Arc::new(b));
        }
        let cell = &dst.body.iter().find_map(|b| b.as_table()).unwrap().rows[0].cells[0];
        let previous = &cell.props.fmt_change.as_ref().unwrap().old;
        let nested = &cell.blocks[0].as_table().unwrap().rows[0].cells[0].props;
        for (props, expected) in [(&cell.props, "current"), (previous, "previous"), (nested, "nested")] {
            assert_eq!(dst.media[&props.picture.as_ref().unwrap().media].as_slice(), expected.as_bytes());
        }
    }

    /// Cell backgrounds (in a nested table, a text box and a tracked change) come with a copy, under
    /// new keys where the other document already uses theirs for something else.
    #[test]
    fn copied_cell_backgrounds_bring_their_pictures() {
        use crate::props::{CellPicture, CellProps, PropChange};
        let picture =
            |key: &str| CellProps { picture: Some(Box::new(CellPicture { media: key.into(), ..Default::default() })), ..Default::default() };
        let table = |props: CellProps| {
            let mut t = Table::new(1, 1, 100.0);
            t.rows[0].cells[0].props = props;
            t
        };
        let (mut src, mut dst) = (doc(&["x"]), doc(&["y"]));
        for key in ["nested", "boxed", "tracked"] {
            src.media.insert(key.into(), Arc::new(key.into()));
            dst.media.insert(key.into(), Arc::new(b"other".to_vec()));
        }
        let change = |old| CellProps { fmt_change: PropChange::boxed(0, old), ..Default::default() };
        src.insert_block(StoryRef::Body, &Path::top(0), Block::Table(table(change(change(picture("tracked")))))).unwrap();
        let id = text_box(&mut src, &Pos { story: StoryRef::Body, path: Path(vec![0, 0, 0, 0]), off: 0 }, "box");
        src.parts.get_mut(&id).unwrap().blocks.insert(0, Arc::new(Block::Table(table(picture("boxed")))));
        src.table_mut(StoryRef::Body, &Path::top(0)).unwrap().rows[0].cells[0].blocks.insert(0, Arc::new(Block::Table(table(picture("nested")))));

        let copy = src.copy_range(&Pos { story: StoryRef::Body, path: Path(vec![0, 0, 0, 0]), off: 0 }, &Pos::body(1, 0));
        dst.insert_fragment(&Pos { story: StoryRef::Body, path: Path::top(0), off: 0 }, &copy).unwrap();

        let cell = &dst.body.iter().find_map(|b| b.as_table()).unwrap().rows[0].cells[0];
        let tracked = &cell.props.fmt_change.as_ref().unwrap().old.fmt_change.as_ref().unwrap().old;
        let nested = &cell.blocks[0].as_table().unwrap().rows[0].cells[0].props;
        let boxed = &dst.parts.values().find_map(|p| p.blocks[0].as_table()).unwrap().rows[0].cells[0].props;
        for (props, bytes) in [(nested, "nested"), (boxed, "boxed"), (tracked, "tracked")] {
            assert_eq!(dst.media[&props.picture.as_ref().unwrap().media].as_slice(), bytes.as_bytes(), "{bytes}");
        }
    }
}
