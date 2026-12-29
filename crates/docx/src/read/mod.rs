//! DOCX → [`Document`].

pub(crate) mod chart;
mod chart_look;
mod chunk;
mod color_math;
pub(crate) mod diagram;
mod drawing_color;
mod embed;
mod freeform;
mod locked_canvas;
pub(crate) mod math;
mod props;
mod sdt;
mod shape_style;
mod story;
pub(crate) use story::vml_box;
pub(crate) mod toc;
mod wordart;

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use doc4me_doc::graphic::{Graphic, GraphicKind};
use doc4me_doc::numbering::{AbstractNum, Level, LevelSuffix, Num};
use doc4me_doc::para::NoteKind;
use doc4me_doc::props::{PropChange, Rgb};
use doc4me_doc::section::NumFormat;
use doc4me_doc::styles::{PartFormat, Style, StyleKind, StyleSheet, TABLE_REGIONS, TableStyleParts};
use doc4me_doc::{Blocks, Comment, Document, InlineObject, Paragraph, PartKind, Revision, RevisionKind, StoryRef, para_block};

use crate::DocxError;
use crate::package::{ContentTypes, EMBEDDED_PARTS, EmbeddedManifest, MAX_VBA_RELATED, Package, Rels, VBA_PROJECT_PART, VBA_RELATED, rel_is, rt};
use crate::units::{flag, int, on_off, tw, tw_i16, u32_of};
use crate::xml::El;
use chunk::ChunkState;
pub use chunk::{AltChunk, ChunkImporter, ReadOptions};
pub(crate) use props::PropCtx;
use story::StoryCtx;

/// The corner cell regions of a table style, in the order of `TableStyleParts::corners`.
pub(crate) const CORNERS: [&str; 4] = ["neCell", "nwCell", "seCell", "swCell"];
/// Most parts (headers, notes, comments, text boxes) we create from one file.
const MAX_PARTS: usize = 50_000;
/// Deepest chain of headers/footers whose own sections reference further headers/footers.
const MAX_HF_DEPTH: usize = 4;
/// Most graphic work (items plus path segments, see `story::graphic_work`) built for one file's
/// charts and diagrams; later ones are left empty.
const MAX_GRAPHIC_WORK: usize = 2_000_000;
/// Bibliography sources kept from a file (Word's own source manager holds far fewer).
pub(crate) const MAX_SOURCES: usize = 10_000;
/// Custom XML parts looked at for bibliography sources.
const MAX_BIBLIOGRAPHY_PARTS: usize = 64;
/// Characters kept of a bibliography's citation style name.
const MAX_STYLE_NAME: usize = 64;
/// Font-table entries needed for alternate-name substitution.
const MAX_FONT_ALIASES: usize = 4096;
/// Font family names in OOXML font tables are short identifiers, not arbitrary descriptions.
const MAX_FONT_NAME: usize = 256;

/// Bibliography sources already read: tags, and (title, author) of untagged ones.
#[derive(Default)]
struct BibSeen {
    tags: HashSet<String>,
    untagged: HashSet<(String, String)>,
}

/// Longest attached-template path we keep (bytes); a longer one is not a real path.
const MAX_TEMPLATE_PATH: usize = 32 * 1024;

pub(crate) struct Reader<'p> {
    pkg: &'p Package,
    pub doc: Document,
    pub pc: PropCtx,
    revs: HashMap<(u8, String, String, Option<String>), u32>,
    /// Move ranges (`w:moveFromRangeStart` …) seen so far.
    pub moves: MoveCtx,
    media_by_path: HashMap<String, String>,
    unlisted_missing_pictures: HashSet<u64>,
    /// `None`: a header written only for the document's watermark, which isn't kept.
    hf_by_path: HashMap<String, Option<u32>>,
    /// The header being read holds the watermark and was written only for it.
    watermark_header: bool,
    /// Header/footer parts being read right now (see [`MAX_HF_DEPTH`]).
    hf_depth: usize,
    pub footnotes: HashMap<i64, u32>,
    pub endnotes: HashMap<i64, u32>,
    /// The note being read (kind, part id): its `w:footnoteRef` / `w:endnoteRef` mark is a
    /// reference to itself.
    current_note: Option<(NoteKind, u32)>,
    /// Reading a footnote or endnote separator or continuation notice (where the `w:separator`
    /// and `w:continuationSeparator` run elements belong).
    in_note_sep: bool,
    pub comment_map: HashMap<String, u32>,
    pub comments_ended: HashSet<u32>,
    pub bookmarks: HashMap<String, String>,
    /// Restrict Editing exception ranges (`w:permStart`): the file's id → ours.
    pub perms: HashMap<String, u32>,
    /// Chart and diagram parts by path, parsed once.
    graphic_parts: HashMap<String, Option<Arc<El>>>,
    /// Charts and diagrams by (kind, part path, width bits, height bits), built once.
    graphics: HashMap<(GraphicKind, String, u32, u32), Arc<Graphic>>,
    /// What alternative format chunks may still bring in, and how (see [`chunk`]).
    chunks: ChunkState<'p>,
    /// The first permission range id not given out yet (chunks bring ranges of their own).
    pub next_perm: u32,
    /// Graphic work left before charts and diagrams are left empty (see [`MAX_GRAPHIC_WORK`]).
    graphic_budget: usize,
    /// The theme's fill styles, for shapes that take their fill from it.
    theme_fills: shape_style::ThemeFills,
    /// The package has no default table style (no styles part, or none marked `w:default`): Word
    /// then gives a table that names no style no cell margins.
    no_default_table_style: bool,
    /// The fill of the group being read (what its members' `a:grpFill` stands for).
    group_fill: Option<shape_style::ReadFill>,
    /// Drawing ids connectors are glued to (`a:stCxn`, `a:endCxn`), and whether any shape's id
    /// was kept while reading (those not glued to are dropped at the end).
    pub glued: HashSet<u32>,
    pub shape_ids: bool,
    /// The main document part's name.
    main: String,
    /// The package's content types, read when first needed.
    content_types: Option<ContentTypes>,
    /// Parts kept for charts, diagrams and OLE objects (see `embed`).
    embedded: EmbeddedManifest,
    /// Linked text boxes as read: (`wps:txbx/@id` or `wps:linkedTxbx/@id`, `seq` (0 for the box
    /// holding the text), text box part). See [`link_text_boxes`].
    pub txbx_links: Vec<(u32, u32, u32)>,
}

/// The package path that internal relationship `id` points at, if it has type `kind` (an `rt`
/// constant): a crafted id can't make a chart of some other, possibly huge, part.
fn part_of(rels: &Rels, id: &str, kind: &str) -> Option<String> {
    rels.by_id(id).filter(|r| !r.external && rel_is(&r.kind, kind)).map(|r| r.target.clone())
}

/// Read a `.docx` package.
pub fn read(bytes: &[u8]) -> Result<Document, DocxError> {
    // A password-protected document is a compound file, not a zip: say so rather than failing
    // as a broken zip (`read_with_password` opens it).
    if crate::is_encrypted(bytes) {
        return crate::read_with_password(bytes, None);
    }
    read_package(bytes, None)
}

/// [`read`] for bytes known not to be an encrypted package.
pub(crate) fn read_package(bytes: &[u8], chunks: Option<ChunkImporter>) -> Result<Document, DocxError> {
    read_opened(&Package::open(bytes)?, chunks)
}

/// Read a package whose parts are already unpacked (from a zip, a Flat OPC file or a converted
/// Word 2003 XML document).
pub(crate) fn read_opened(pkg: &Package, chunks: Option<ChunkImporter>) -> Result<Document, DocxError> {
    read_opened_in(pkg, ChunkState::new(chunks)).map(|(doc, _)| doc)
}

/// [`read_opened`] with what chunks may still bring in; also gives what is left of it.
fn read_opened_in<'p>(pkg: &'p Package, chunks: ChunkState<'p>) -> Result<(Document, ChunkState<'p>), DocxError> {
    let root_rels = pkg.rels("");
    let main = root_rels.by_type(rt::OFFICE_DOC).filter(|r| !r.external).map(|r| r.target.clone()).unwrap_or_else(|| "word/document.xml".to_string());
    let Some(root) = pkg.xml_strict(&main)? else {
        return Err(DocxError::MissingPart(main));
    };
    if root.name != "w:document" {
        return Err(DocxError::NotWord(format!("root element is {}", root.name)));
    }
    let rels = pkg.rels(&main);
    let mut doc = Document::new();
    doc.body.clear();
    let mut r = Reader {
        pkg,
        doc,
        pc: PropCtx::default(),
        revs: HashMap::new(),
        moves: MoveCtx::default(),
        media_by_path: HashMap::new(),
        unlisted_missing_pictures: HashSet::new(),
        hf_by_path: HashMap::new(),
        watermark_header: false,
        hf_depth: 0,
        footnotes: HashMap::new(),
        endnotes: HashMap::new(),
        current_note: None,
        in_note_sep: false,
        comment_map: HashMap::new(),
        comments_ended: HashSet::new(),
        bookmarks: HashMap::new(),
        perms: HashMap::new(),
        graphic_parts: HashMap::new(),
        graphics: HashMap::new(),
        graphic_budget: chunks.graphic,
        theme_fills: Default::default(),
        no_default_table_style: true,
        group_fill: None,
        chunks,
        next_perm: 0,
        glued: HashSet::new(),
        shape_ids: false,
        main: main.clone(),
        content_types: None,
        embedded: EmbeddedManifest::default(),
        txbx_links: Vec::new(),
    };
    r.pc.major_font = r.doc.settings.major_font.clone();
    r.pc.minor_font = r.doc.settings.minor_font.clone();
    let part = |t: &str| rels.by_type(t).filter(|x| !x.external).map(|x| x.target.clone());

    if let Some(p) = part(rt::THEME) {
        r.read_theme(&p);
    }
    // Secondary parts are optional: a broken one is skipped (logged), not fatal.
    let lenient = |what: &str, part: &str, res: Result<(), DocxError>| {
        if let Err(e) = res {
            log::warn!("docx: ignoring unreadable {what}: {e}");
            pkg.note_repair(crate::package::REPAIR_PART, part);
        }
    };
    if let Some(p) = part(rt::FONT_TABLE) {
        lenient("font table", &p, r.read_font_table(&p));
    }
    // Styles come before settings, but their theme colours already follow its colour mapping.
    if let Some(p) = part(rt::SETTINGS) {
        r.read_color_mapping(&p);
        r.read_theme_languages(&p);
    }
    if let Some(p) = part(rt::STYLES) {
        lenient("styles", &p, r.read_styles(&p));
    }
    if let Some(p) = part(rt::NUMBERING) {
        lenient("numbering", &p, r.read_numbering(&p));
    }
    // Without a stated mode (or settings at all) Word lays a document out as Word 2007 did.
    r.doc.settings.compat_mode = doc4me_doc::LEGACY_COMPAT_MODE;
    // Its complex-script properties are the file's: saved back as read.
    r.doc.complex_script_from_file = true;
    if let Some(p) = part(rt::SETTINGS) {
        lenient("settings", &p, r.read_settings(&p));
    }
    if let Some(p) = part(rt::WEB_SETTINGS) {
        lenient("web settings", &p, r.read_web_settings(&p));
    }
    // Comments come first: a comment range inside a note finds its comment by id.
    if let Some(p) = part(rt::COMMENTS) {
        let ex = part(rt::COMMENTS_EX);
        let utc = (part(rt::COMMENTS_IDS), part(rt::COMMENTS_EXTENSIBLE));
        lenient("comments", &p, r.read_comments(&p, ex.as_deref(), (utc.0.as_deref(), utc.1.as_deref())));
    }
    if let Some(p) = part(rt::FOOTNOTES) {
        lenient("footnotes", &p, r.read_notes(&p, true));
    }
    if let Some(p) = part(rt::ENDNOTES) {
        lenient("endnotes", &p, r.read_notes(&p, false));
    }
    // Bibliography sources live in a custom XML data store (`b:Sources`), related from the
    // package root or the main part; Word's own files sometimes leave the relationship out, so
    // the conventional `customXml/itemN.xml` names are tried too. Each part is read at most once.
    let mut bib_parts: Vec<String> = Vec::new();
    for rel in root_rels.list.iter().chain(rels.list.iter()) {
        if rel_is(&rel.kind, rt::CUSTOM_XML) && !rel.external && !bib_parts.contains(&rel.target) {
            bib_parts.push(rel.target.clone());
            if bib_parts.len() >= MAX_BIBLIOGRAPHY_PARTS {
                break;
            }
        }
    }
    for i in 1..=16 {
        let path = format!("customXml/item{i}.xml");
        if bib_parts.len() < MAX_BIBLIOGRAPHY_PARTS && pkg.get(&path).is_some() && !bib_parts.contains(&path) {
            bib_parts.push(path);
        }
    }
    let mut seen_sources = BibSeen::default();
    for path in &bib_parts {
        if r.doc.sources.len() >= MAX_SOURCES {
            break;
        }
        lenient("customXml bibliography", path, r.read_bibliography(path, &mut seen_sources));
    }

    if let Some(bg) = root.child("w:background").and_then(|b| b.attr("w:color")).and_then(Rgb::parse) {
        r.doc.settings.page_color = Some(bg);
    }
    // A picture or texture fill: `w:background/v:background/v:fill` with a relationship id.
    if let Some(fill) = root.child("w:background").and_then(|b| b.child("v:background")).and_then(|b| b.child("v:fill")) {
        let rid = fill.attr("r:id").or_else(|| fill.attr("r:embed")).or_else(|| fill.attr("o:relid"));
        if let Some(media) = rid.and_then(|id| r.media_for(&rels, id)) {
            r.doc.settings.page_picture = Some(doc4me_doc::PagePicture {
                media,
                fill_type: fill.attr("type").unwrap_or("").chars().take(32).collect(),
                title: fill.attr("o:title").unwrap_or("").chars().take(255).collect(),
            });
        }
    }
    if let Some(body) = root.child("w:body") {
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        r.read_blocks(&mut sc, body, &rels, &mut blocks, r.chunks.depth);
        r.flush_pending(&mut sc, &mut blocks);
        toc::toc_field_to_heading(&mut blocks);
        toc::toc_control_to_toc(&mut blocks);
        r.doc.body = blocks;
        if let Some(s) = body.child("w:sectPr") {
            r.doc.last_section = r.read_section(s, &rels);
        }
    }

    let core = root_rels.by_type(rt::CORE).map(|x| x.target.clone()).unwrap_or_else(|| "docProps/core.xml".into());
    r.read_core(&core);
    if let Some(a) = root_rels.by_type(rt::APP).map(|x| x.target.clone()) {
        r.read_app(&a);
    }
    if let Some(c) = root_rels.by_type(rt::CUSTOM)
        && let Ok(Some(x)) = r.xml(&c.target)
    {
        r.doc.custom_props = crate::custom::read(&x);
    }
    // A macro project and every part it relates to (VBA data, signatures…) ride along as opaque
    // bytes, never parsed or run, so a .docm/.dotm saved again carries exactly what the file had.
    // Only the relationships and content types are read.
    if let Some(v) = part(rt::VBA_PROJECT)
        && let Some(b) = pkg.get(&v).filter(|b| !b.is_empty())
    {
        r.doc.passthrough.insert(VBA_PROJECT_PART.into(), Arc::new(b.to_vec()));
        r.read_vba_related(&v);
    }
    r.keep_custom_xml(&root_rels, &rels);
    crate::fit::take(&mut r.doc);
    crate::radio::take(&mut r.doc);
    r.keep_unmodelled_related_parts(&root_rels, &rels, &root);
    if !r.embedded.parts.is_empty() {
        let manifest = r.embedded.to_bytes();
        r.doc.passthrough.insert(EMBEDDED_PARTS.into(), Arc::new(manifest));
    }
    r.finish_moves();
    toc::unstyle_toc_links(&mut r.doc);
    let links = std::mem::take(&mut r.txbx_links);
    link_text_boxes(&mut r.doc, links);
    if r.shape_ids {
        keep_glued_ids(&mut r.doc, &r.glued);
    }
    let left = ChunkState { graphic: r.graphic_budget, ..r.chunks };
    let mut doc = r.doc;
    doc.unmarked_rtl_from_file = has_unmarked_rtl(&doc);
    doc.halve_book_fold_sheets();
    doc.ensure_nonempty();
    // Show Repairs: what the package and its parts had to leave out.
    for (message, what) in pkg.repairs() {
        doc.note_repair(message, what);
    }
    Ok((doc, left))
}

/// Most move ranges open at once, and most move names tracked, per file.
const MAX_OPEN_MOVES: usize = 64;
const MAX_MOVES: usize = 100_000;

/// The move ranges of a file (ECMA-376 §17.13.5.22–27): a `w:moveFrom` / `w:moveTo` is one end
/// of a move when it sits inside a range of that kind; the range's name links both ends.
#[derive(Default)]
pub(crate) struct MoveCtx {
    /// Open source and destination ranges: (`w:id`, `w:name`).
    open: [Vec<(String, String)>; 2],
    /// Per name: a source range started / ended, a destination range started / ended (bits 0–3).
    seen: HashMap<String, u8>,
    /// The range of each kind that ended last in the paragraph being read (for its mark).
    pub closed_here: [Option<String>; 2],
}

impl Reader<'_> {
    /// A `w:moveFromRangeStart/End` or `w:moveToRangeStart/End`.
    pub fn move_range(&mut self, e: &El) {
        let (side, start) = match e.name.as_str() {
            "w:moveFromRangeStart" => (0, true),
            "w:moveFromRangeEnd" => (0, false),
            "w:moveToRangeStart" => (1, true),
            "w:moveToRangeEnd" => (1, false),
            _ => return,
        };
        let id = e.attr("w:id").unwrap_or("").chars().take(64).collect::<String>();
        let m = &mut self.moves;
        let Some(open) = m.open.get_mut(side) else { return };
        if start {
            let name = e.attr("w:name").unwrap_or("").chars().take(256).collect::<String>();
            if name.is_empty() || open.len() >= MAX_OPEN_MOVES || (m.seen.len() >= MAX_MOVES && !m.seen.contains_key(&name)) {
                return;
            }
            *m.seen.entry(name.clone()).or_default() |= 1 << (side * 2);
            open.push((id, name));
        } else if let Some(i) = open.iter().rposition(|(x, _)| *x == id) {
            let (_, name) = open.remove(i);
            *m.seen.entry(name.clone()).or_default() |= 2 << (side * 2);
            if let Some(c) = m.closed_here.get_mut(side) {
                *c = Some(name);
            }
        }
    }

    /// The revision of a `w:moveFrom` (`to` false) or `w:moveTo`: one end of the innermost open
    /// range of its kind, else (no range) a plain deletion or insertion.
    pub fn move_revision(&mut self, to: bool, e: &El, mark: bool) -> u32 {
        let side = usize::from(to);
        let open = self.moves.open.get(side).and_then(|o| o.last()).map(|(_, n)| n.clone());
        // A paragraph mark comes after its paragraph's text: a range that ended in it counts.
        let name = if mark { open.or_else(|| self.moves.closed_here.get(side).cloned().flatten()) } else { open };
        let kind = if to { RevisionKind::Insert } else { RevisionKind::Delete };
        self.revision_named(kind, e, name)
    }

    /// Moves missing an end (a source or destination range, or its text) are plain deletions
    /// and insertions.
    fn finish_moves(&mut self) {
        let mut ends: HashMap<&str, u8> = HashMap::new();
        for r in &self.doc.revisions {
            if let Some(n) = r.move_name.as_deref() {
                *ends.entry(n).or_default() |= if r.kind == RevisionKind::Delete { 1 } else { 2 };
            }
        }
        let ok: HashSet<String> =
            ends.into_iter().filter(|(n, e)| *e == 3 && self.moves.seen.get(*n) == Some(&0b1111)).map(|(n, _)| n.to_string()).collect();
        for r in &mut self.doc.revisions {
            if r.move_name.as_ref().is_some_and(|n| !ok.contains(n)) {
                r.move_name = None;
            }
        }
    }
}

/// Whether some run has right-to-left letters but doesn't say it is right-to-left.
fn has_unmarked_rtl(doc: &Document) -> bool {
    std::iter::once(StoryRef::Body).chain(doc.parts.keys().map(|id| StoryRef::Part(*id))).any(|story| {
        doc.para_paths(story).iter().filter_map(|path| doc.para(story, path)).any(|p| {
            !p.text.is_ascii()
                && p.run_ranges()
                    .any(|(range, props)| props.rtl.is_none() && p.text.get(range).is_some_and(|t| t.chars().any(doc4me_doc::bidi::is_rtl_script)))
        })
    })
}

/// Link the text boxes read as (id, seq, part) into chains (see [`Reader::txbx_links`]): each
/// id's boxes in `seq` order after the box holding the text. A repeated seq, a chain without its
/// first box or more than [`doc4me_doc::MAX_LINKED_BOXES`] boxes: the extra boxes stay apart.
fn link_text_boxes(doc: &mut Document, mut links: Vec<(u32, u32, u32)>) {
    links.sort_by_key(|l| (l.0, l.1));
    links.dedup_by_key(|l| (l.0, l.1));
    for group in links.chunk_by(|a, b| a.0 == b.0) {
        if group.first().is_none_or(|l| l.1 != 0) {
            continue;
        }
        let chain: Vec<u32> = group.iter().take(doc4me_doc::MAX_LINKED_BOXES).map(|l| l.2).collect();
        for pair in chain.windows(2) {
            if let [a, b] = pair
                && let Some(p) = doc.parts.get_mut(a)
            {
                p.body.next = Some(*b);
            }
        }
    }
}

/// Drop the drawing ids read with shapes, except those connectors are glued to (so a shape
/// without connectors reads back as it was written).
fn keep_glued_ids(doc: &mut Document, glued: &HashSet<u32>) {
    let has_id = |o: &InlineObject| match o {
        InlineObject::Shape { extra, .. } => extra.id != 0,
        InlineObject::Group { children, .. } => children.iter().any(|c| matches!(&c.obj, InlineObject::Shape { extra, .. } if extra.id != 0)),
        _ => false,
    };
    let clear = |o: &mut InlineObject| {
        if let InlineObject::Shape { extra, .. } = o
            && !glued.contains(&extra.id)
        {
            extra.id = 0;
        }
    };
    doc.objects_mut(&has_id, &mut |o| match o {
        InlineObject::Group { children, .. } => children.iter_mut().for_each(|c| clear(&mut c.obj)),
        o => clear(o),
    });
}

/// Styles that give only a list level take the list from the style they are based on (Heading 3:
/// level 3 of Heading 2's outline list), in the formatting before a tracked change too.
fn resolve_style_lists(sheet: &mut StyleSheet) {
    let of = |s: &Style, n: Option<doc4me_doc::props::NumRef>| match n {
        Some(n) if n.num == props::LEVEL_ONLY => {
            let base = s.based_on.as_deref().and_then(|b| props::chain_list(sheet, b));
            base.map(|num| doc4me_doc::props::NumRef { num, level: n.level })
        }
        other => other,
    };
    let level_only = |n: &Option<doc4me_doc::props::NumRef>| n.is_some_and(|n| n.num == props::LEVEL_ONLY);
    let fixed: Vec<(usize, Option<doc4me_doc::props::NumRef>, bool)> = sheet
        .styles
        .iter()
        .enumerate()
        .flat_map(|(i, s)| {
            let now = level_only(&s.para.numbering).then(|| (i, of(s, s.para.numbering), false));
            let old = s.para_change.as_ref().filter(|ch| level_only(&ch.old.numbering)).map(|ch| (i, of(s, ch.old.numbering), true));
            now.into_iter().chain(old)
        })
        .collect();
    for (i, n, old) in fixed {
        let Some(s) = sheet.styles.get_mut(i) else { continue };
        match (old, &mut s.para_change) {
            (true, Some(ch)) => ch.old.numbering = n,
            (true, None) => {}
            (false, _) => s.para.numbering = n,
        }
    }
    if level_only(&sheet.default_para.numbering) {
        sheet.default_para.numbering = None;
    }
}

/// Built-in style names Word stores in lower case, and how the UI shows them.
pub(crate) const LOWER_NAMES: &[(&str, &str)] = &[
    ("caption", "Caption"),
    ("header", "Header"),
    ("footer", "Footer"),
    ("footnote text", "Footnote Text"),
    ("footnote reference", "Footnote Reference"),
    ("endnote text", "Endnote Text"),
    ("endnote reference", "Endnote Reference"),
    ("annotation text", "Annotation Text"),
    ("annotation reference", "Annotation Reference"),
    ("annotation subject", "Annotation Subject"),
    ("table of figures", "Table of Figures"),
    ("normal indent", "Normal Indent"),
    ("line number", "Line Number"),
    ("page number", "Page Number"),
    ("index heading", "Index Heading"),
    ("envelope address", "Envelope Address"),
    ("envelope return", "Envelope Return"),
    ("toa heading", "TOA Heading"),
    ("table of authorities", "Table of Authorities"),
];

/// File style name → display name.
pub(crate) fn ui_style_name(n: &str) -> String {
    if let Some((_, ui)) = LOWER_NAMES.iter().find(|(f, _)| *f == n) {
        return (*ui).to_string();
    }
    for (pre, ui) in [("heading ", "Heading "), ("toc ", "TOC "), ("index ", "Index ")] {
        if let Some(d) = n.strip_prefix(pre)
            && d.len() == 1
            && d.chars().all(|c| c.is_ascii_digit())
        {
            return format!("{ui}{d}");
        }
    }
    n.to_string()
}

impl Reader<'_> {
    /// Keep the parts the VBA project at `project` relates to, with their relationship types and
    /// content types (see [`VBA_RELATED`]). Parts outside `word/`, relationship parts, the project
    /// itself and missing targets are skipped (logged); at most [`MAX_VBA_RELATED`] are kept.
    fn read_vba_related(&mut self, project: &str) {
        let pkg = self.pkg;
        let types = self.content_types.get_or_insert_with(|| ContentTypes::read(pkg));
        let mut manifest = String::new();
        let mut kept = 0usize;
        for rel in self.pkg.rels(project).list.iter().filter(|r| !r.external) {
            // Part names compare case-insensitively (OPC): `/WORD/x` names the part the writer
            // stores as `word/x`.
            let target = rel.target.as_str();
            let path = match (target.get(..5), target.get(5..)) {
                (Some(dir), Some(rest)) if dir.eq_ignore_ascii_case("word/") => format!("word/{rest}"),
                _ => target.to_string(),
            };
            let path = path.as_str();
            let ct = types.of(path).unwrap_or("application/octet-stream");
            let usable = path.strip_prefix("word/").is_some_and(|t| !t.is_empty())
                && !path.to_ascii_lowercase().ends_with(".rels")
                && !path.eq_ignore_ascii_case(project)
                && !path.eq_ignore_ascii_case(VBA_PROJECT_PART)
                && ![rel.kind.as_str(), path, ct].iter().any(|f| f.is_empty() || f.contains(['\t', '\r', '\n']));
            if !usable {
                log::warn!("docx: not carrying VBA-related part {path:?}");
                continue;
            }
            let Some(bytes) = self.pkg.get(path) else {
                log::warn!("docx: VBA-related part {path} is missing; keeping the project without it");
                continue;
            };
            if kept >= MAX_VBA_RELATED {
                log::warn!("docx: more than {MAX_VBA_RELATED} VBA-related parts; the rest are dropped");
                break;
            }
            kept += 1;
            manifest.push_str(&format!("{}\t{path}\t{ct}\n", rel.kind));
            self.doc.passthrough.entry(path.to_string()).or_insert_with(|| Arc::new(bytes.to_vec()));
        }
        if !manifest.is_empty() {
            self.doc.passthrough.insert(VBA_RELATED.into(), Arc::new(manifest.into_bytes()));
        }
    }

    fn xml(&self, path: &str) -> Result<Option<El>, DocxError> {
        self.pkg.xml(path)
    }

    fn read_font_table(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        self.read_embedded_fonts(path, &root);
        let of_family = |family: &str, but: &[&str]| -> Vec<String> {
            root.children("w:font")
                .filter(|f| f.child_val("w:family") == Some(family))
                .filter(|f| f.child_val("w:charset").is_none_or(|c| !but.iter().any(|b| c.trim().eq_ignore_ascii_case(b))))
                // A name may be a list of fallbacks (`Liberation Serif;Times New Roman`).
                .filter_map(|f| f.attr("w:name"))
                .flat_map(|n| n.split(';'))
                .map(str::trim)
                .filter(|n| !n.is_empty() && n.len() <= MAX_FONT_NAME)
                .take(MAX_FONT_ALIASES)
                .map(str::to_string)
                .collect()
        };
        self.doc.settings.roman_fonts = of_family("roman", &[]);
        // Not the East Asian ones (MS Gothic, SimHei…: Shift-JIS, Hangul, GB2312 and Big5).
        self.doc.settings.modern_fonts = of_family("modern", &["80", "81", "86", "88"]);
        for font in root.children("w:font").take(MAX_FONT_ALIASES) {
            let (Some(name), Some(alternate)) = (font.attr("w:name"), font.child_val("w:altName")) else { continue };
            let (name, alternate) = (name.trim(), alternate.trim());
            if name.is_empty() || alternate.is_empty() || name.len() > MAX_FONT_NAME || alternate.len() > MAX_FONT_NAME {
                continue;
            }
            let key = name.to_lowercase();
            let mac_charset = font.child_val("w:charset").is_some_and(|c| c.trim().eq_ignore_ascii_case("4D"));
            self.doc.font_aliases.entry(key).or_insert_with(|| doc4me_doc::FontAlias { font: name.into(), alternate: alternate.into(), mac_charset });
        }
        Ok(())
    }

    /// The fonts the font table embeds (`w:embedRegular`, `w:embedBold`…, ECMA-376 §17.8.3.3),
    /// each de-obfuscated with its `w:fontKey` (§17.8.1). A part that isn't a font afterwards is
    /// skipped; counts and sizes are capped (hostile files).
    fn read_embedded_fonts(&mut self, path: &str, root: &El) {
        let rels = self.pkg.rels(path);
        let mut total = 0usize;
        for font in root.children("w:font").take(MAX_FONT_ALIASES) {
            let Some(family) = font.attr("w:name").map(str::trim).filter(|n| !n.is_empty() && n.len() <= MAX_FONT_NAME) else { continue };
            for (kind, bold, italic) in
                [("w:embedRegular", false, false), ("w:embedBold", true, false), ("w:embedItalic", false, true), ("w:embedBoldItalic", true, true)]
            {
                let Some(e) = font.child(kind) else { continue };
                if self.doc.embedded_fonts.len() >= MAX_EMBEDDED_FONTS {
                    return;
                }
                let Some(rel) = e.attr("r:id").and_then(|id| rels.by_id(id)).filter(|r| !r.external) else { continue };
                let Some(bytes) = self.pkg.get(&rel.target).filter(|b| b.len() <= MAX_EMBEDDED_FONT_BYTES) else { continue };
                if total.saturating_add(bytes.len()) > MAX_EMBEDDED_FONTS_BYTES {
                    return;
                }
                let mut data = bytes.to_vec();
                if let Some(key) = e.attr("w:fontKey").and_then(font_key) {
                    deobfuscate_font(&mut data, &key);
                }
                if is_font_file(&data) {
                    total = total.saturating_add(data.len());
                    self.doc.embedded_fonts.push(doc4me_doc::EmbeddedFont {
                        family: family.to_string(),
                        bold,
                        italic,
                        data: std::sync::Arc::new(data),
                    });
                }
            }
        }
    }

    pub fn revision(&mut self, kind: RevisionKind, e: &El) -> u32 {
        self.revision_named(kind, e, None)
    }

    fn revision_named(&mut self, kind: RevisionKind, e: &El, move_name: Option<String>) -> u32 {
        let author = e.attr("w:author").unwrap_or("").chars().take(256).collect::<String>();
        let date = e.attr("w:date").unwrap_or("").chars().take(64).collect::<String>();
        let k = match kind {
            RevisionKind::Insert => 0,
            RevisionKind::Delete => 1,
            RevisionKind::Format => 2,
        };
        let key = (k, author.clone(), date.clone(), move_name.clone());
        if let Some(i) = self.revs.get(&key) {
            return *i;
        }
        let date_utc = e.attr("w16du:dateUtc").filter(|d| looks_iso(d)).unwrap_or("").to_string();
        let i = self.doc.revisions.len() as u32;
        self.doc.revisions.push(Revision { kind, author, date, date_utc, move_name });
        self.revs.insert(key, i);
        i
    }

    /// Media key for an image relationship (loads the bytes once).
    pub fn media_for(&mut self, rels: &Rels, id: &str) -> Option<String> {
        use doc4me_doc::MissingPictureReason;
        let Some(rel) = rels.by_id(id) else {
            self.missing_picture(rels, id, MissingPictureReason::MissingPart);
            return None;
        };
        if rel.external {
            // Named by where it is, as the person reading the report would look for it.
            let target = if rel.target.is_empty() { id } else { &rel.target };
            self.missing_picture(rels, target, MissingPictureReason::ExternalTarget);
            return None;
        }
        if let Some(k) = self.media_by_path.get(&rel.target) {
            return Some(k.clone());
        }
        let Some(bytes) = self.pkg.get(&rel.target) else {
            self.missing_picture(rels, &rel.target, MissingPictureReason::MissingPart);
            return None;
        };
        let base: String =
            rel.target.rsplit('/').next().unwrap_or("image").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')).collect();
        let base = if base.is_empty() || base.starts_with('.') { format!("image{base}") } else { base };
        let mut key = base.clone();
        let mut n = 1;
        while self.doc.media.contains_key(&key) {
            n += 1;
            key = match base.rsplit_once('.') {
                Some((stem, ext)) => format!("{stem}_{n}.{ext}"),
                None => format!("{base}_{n}"),
            };
        }
        self.doc.media.insert(key.clone(), Arc::new(bytes.to_vec()));
        self.media_by_path.insert(rel.target.clone(), key.clone());
        Some(key)
    }

    fn missing_picture(&mut self, rels: &Rels, part: &str, reason: doc4me_doc::MissingPictureReason) {
        let bounded = |s: &str| s.chars().take(1024).collect::<String>();
        let picture = doc4me_doc::MissingPicture { part: bounded(part), source_part: bounded(&rels.source_part), reason };
        if self.doc.missing_pictures.contains(&picture) {
            return;
        }
        if self.doc.missing_pictures.len() < doc4me_doc::MAX_MISSING_PICTURES {
            self.doc.missing_pictures.push(picture);
        } else {
            self.doc.missing_pictures_truncated = true;
            // Track distinct reports beyond the display limit without retaining all their paths.
            if self.unlisted_missing_pictures.len() >= 65_536
                || !self.unlisted_missing_pictures.insert({
                    use std::hash::{Hash, Hasher};
                    let mut hash = std::hash::DefaultHasher::new();
                    picture.hash(&mut hash);
                    hash.finish()
                })
            {
                return;
            }
        }
        self.doc.missing_pictures_total += 1;
    }

    /// A chart or diagram part, parsed once however often it's referenced (`None` when unreadable).
    fn graphic_part(&mut self, path: &str) -> Option<Arc<El>> {
        if let Some(p) = self.graphic_parts.get(path) {
            return p.clone();
        }
        let p = self.xml(path).ok().flatten().map(Arc::new);
        self.graphic_parts.insert(path.to_string(), p.clone());
        p
    }

    pub fn load_header_footer(&mut self, path: &str, footer: bool) -> Option<u32> {
        if let Some(id) = self.hf_by_path.get(path) {
            return *id;
        }
        if self.doc.parts.len() >= MAX_PARTS || self.hf_depth >= MAX_HF_DEPTH {
            return None;
        }
        // Reserve the id first so a (malformed) self-reference can't recurse.
        let kind = if footer { PartKind::Footer } else { PartKind::Header };
        let id = self.doc.add_part(kind, Blocks::new());
        self.hf_by_path.insert(path.to_string(), Some(id));
        self.watermark_header = false;
        let root = match self.xml(path) {
            Ok(Some(r)) => r,
            _ => return Some(id),
        };
        let rels = self.pkg.rels(path);
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        self.hf_depth += 1;
        self.read_blocks(&mut sc, &root, &rels, &mut blocks, self.chunks.depth);
        self.hf_depth = self.hf_depth.saturating_sub(1);
        self.flush_pending(&mut sc, &mut blocks);
        // Unless another program wrote something into it since.
        if std::mem::take(&mut self.watermark_header) && !footer && matches!(&blocks[..], [b] if b.as_para().is_some_and(Paragraph::is_empty)) {
            self.doc.parts.remove(&id);
            self.hf_by_path.insert(path.to_string(), None);
            return None;
        }
        if let Some(p) = self.doc.parts.get_mut(&id)
            && !blocks.is_empty()
        {
            p.blocks = blocks;
        }
        Some(id)
    }

    fn read_theme(&mut self, path: &str) {
        let Ok(Some(t)) = self.xml(path) else { return };
        if let Some(n) = t.attr("name").filter(|n| !n.is_empty()) {
            self.doc.settings.theme_name = n.to_string();
        }
        let Some(el) = t.child("a:themeElements") else { return };
        if let Some(cs) = el.child("a:clrScheme") {
            let names = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
            let mut colors = self.doc.settings.theme_colors.clone();
            colors.resize(12, Rgb::BLACK);
            for (i, n) in names.iter().enumerate() {
                let Some(c) = cs.child(&format!("a:{n}")) else { continue };
                let rgb = c
                    .child("a:srgbClr")
                    .and_then(|x| x.attr("val"))
                    .and_then(Rgb::parse)
                    .or_else(|| c.child("a:sysClr").and_then(|x| x.attr("lastClr")).and_then(Rgb::parse));
                if let (Some(rgb), Some(slot)) = (rgb, colors.get_mut(i)) {
                    *slot = rgb;
                }
            }
            self.pc.theme_colors = colors.clone();
            self.doc.settings.theme_colors = colors;
        }
        self.theme_fills = shape_style::ThemeFills::read(el.child("a:fmtScheme"));
        if let Some(fs) = el.child("a:fontScheme") {
            // Complex-script and East Asian typefaces, and the per-script fonts, for
            // `majorBidi`/`majorEastAsia` (picked once the theme language is known).
            for (i, n) in ["a:majorFont", "a:minorFont"].iter().enumerate() {
                let Some(f) = fs.child(n) else { continue };
                let tf = |c: &str| {
                    f.child(c).and_then(|x| x.attr("typeface")).map(str::trim).filter(|t| !t.is_empty() && t.len() < 256).unwrap_or("").to_string()
                };
                let scripts = f
                    .children("a:font")
                    .take(64)
                    .filter_map(|x| {
                        let (s, t) = (x.attr("script")?.trim(), x.attr("typeface")?.trim());
                        (!s.is_empty() && s.len() <= 8 && !t.is_empty() && t.len() < 256).then(|| (s.to_string(), t.to_string()))
                    })
                    .collect();
                self.pc.theme_sets[i] = props::ThemeFontSet { cs: tf("a:cs"), ea: tf("a:ea"), scripts };
            }
            // Kept for the save, which writes the theme from the model.
            let kept: String = self.pc.theme_sets.iter().zip(["major", "minor"]).map(|(set, key)| set.lines(key)).collect();
            if !kept.is_empty() {
                self.doc.passthrough.insert(crate::package::THEME_FONTS.into(), Arc::new(kept.into_bytes()));
            }
            let face =
                |n: &str| fs.child(n).and_then(|f| f.child("a:latin")).and_then(|l| l.attr("typeface")).filter(|t| !t.is_empty()).map(str::to_string);
            if let Some(f) = face("a:majorFont") {
                self.doc.settings.major_font = f;
            }
            if let Some(f) = face("a:minorFont") {
                self.doc.settings.minor_font = f;
            }
        }
        self.pc.major_font = self.doc.settings.major_font.clone();
        self.pc.minor_font = self.doc.settings.minor_font.clone();
        self.pc.theme = self.doc.settings.theme_colors.clone();
        // Until the settings name the theme languages.
        self.apply_theme_languages(None, None);
    }

    /// Pick the theme's fonts for complex-script and East Asian text, and keep them in the model.
    fn apply_theme_languages(&mut self, bidi: Option<&str>, east_asia: Option<&str>) {
        self.pc.apply_theme_languages(bidi, east_asia);
        self.doc.settings.theme_script_fonts = self.pc.script_fonts();
    }

    /// `w:settings/w:clrSchemeMapping`: which scheme colour text1, background1… stand for.
    fn read_color_mapping(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else { return };
        let Some(m) = root.child("w:clrSchemeMapping") else { return };
        let names = [
            "dark1",
            "light1",
            "dark2",
            "light2",
            "accent1",
            "accent2",
            "accent3",
            "accent4",
            "accent5",
            "accent6",
            "hyperlink",
            "followedHyperlink",
        ];
        let attrs = [
            "w:t1",
            "w:bg1",
            "w:t2",
            "w:bg2",
            "w:accent1",
            "w:accent2",
            "w:accent3",
            "w:accent4",
            "w:accent5",
            "w:accent6",
            "w:hyperlink",
            "w:followedHyperlink",
        ];
        let mut map = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];
        for (slot, a) in map.iter_mut().zip(attrs) {
            if let Some(i) = m.attr(a).and_then(|v| names.iter().position(|n| *n == v)) {
                *slot = i;
            }
        }
        self.pc.color_map = Some(map);
    }

    /// `w:themeFontLang`: the languages whose scripts pick the theme's complex-script and East
    /// Asian fonts (read before the styles, which name theme fonts).
    fn read_theme_languages(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else { return };
        let lang = root.child("w:themeFontLang");
        let bidi = lang.and_then(|l| l.attr("w:bidi")).map(str::to_string);
        let ea = lang.and_then(|l| l.attr("w:eastAsia")).map(str::to_string);
        self.apply_theme_languages(bidi.as_deref(), ea.as_deref());
    }

    /// Whether a style the reader keeps is a default table style. One defined again is its last
    /// definition.
    fn has_default_table_style(&self, root: &El) -> bool {
        let mut defaults: HashSet<String> = HashSet::new();
        for s in root.children("w:style").take(10_000) {
            let Some(raw_id) = s.attr("w:styleId").filter(|i| !i.is_empty()) else { continue };
            let id = self.pc.style_id(raw_id);
            let default = s.attr("w:default").is_some_and(|v| !matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "false" | "off"));
            if default && s.attr("w:type") == Some("table") {
                defaults.insert(id);
            } else {
                defaults.remove(&id);
            }
        }
        !defaults.is_empty()
    }

    fn read_styles(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        if root.child("w:latentStyles").is_some()
            && let Some(bytes) = self.pkg.get(path).filter(|bytes| bytes.len() <= 1_048_576)
        {
            self.doc.passthrough.insert(crate::package::STYLES_ORIG.into(), Arc::new(bytes.to_vec()));
        }
        // The default paragraph style must be called `Normal` in our model.
        let has_normal = root.children("w:style").any(|s| s.attr("w:styleId") == Some("Normal"));
        if !has_normal
            && let Some(def) = root
                .children("w:style")
                .find(|s| s.attr("w:type") == Some("paragraph") && s.attr("w:default").is_some_and(|v| v == "1" || v == "true"))
            && let Some(id) = def.attr("w:styleId")
        {
            self.pc.alias.insert(id.to_string(), "Normal".into());
        }
        // Word in other languages names the TOC styles' ids in that language (`toc 1` is `Sumrio1`
        // in Portuguese): they take the engine's ids, which Update Table and the writer's TOC
        // recognise the entries by. Not when the file or an earlier style has that id.
        let mut taken: HashSet<String> = root.children("w:style").take(10_000).filter_map(|s| s.attr("w:styleId")).map(str::to_string).collect();
        for s in root.children("w:style").take(10_000).filter(|s| s.attr("w:type").is_none_or(|t| t == "paragraph")) {
            let (Some(id), Some(name)) = (s.attr("w:styleId"), s.child_val("w:name")) else { continue };
            let canonical = match name.trim().to_ascii_lowercase().as_str() {
                "toc heading" => "TOCHeading".to_string(),
                n => match n.strip_prefix("toc ").and_then(|d| d.parse::<u8>().ok()).filter(|d| (1..=9).contains(d)) {
                    Some(d) => format!("TOC{d}"),
                    None => continue,
                },
            };
            if !self.pc.alias.contains_key(id) && taken.insert(canonical.clone()) {
                self.pc.alias.insert(id.to_string(), canonical);
            }
        }
        self.no_default_table_style = !self.has_default_table_style(&root);
        let mut sheet = StyleSheet::empty();
        sheet.default_para_present = root.child("w:docDefaults").and_then(|dd| dd.child("w:pPrDefault")).is_some();
        if let Some(dd) = root.child("w:docDefaults") {
            if let Some(r) = dd.child("w:rPrDefault").and_then(|d| d.child("w:rPr")) {
                sheet.default_chr = self.pc.rpr(r);
            }
            if let Some(p) = dd.child("w:pPrDefault").and_then(|d| d.child("w:pPr")) {
                sheet.default_para = self.pc.ppr(p).0;
                // Word makes no paragraph a text frame from the document defaults: the sizeless
                // top-left `w:framePr` Apple Pages writes there would put every paragraph at the
                // page's corner.
                sheet.default_para.frame = None;
            }
        }
        if sheet.default_chr.size.is_none() {
            sheet.default_chr.size = Some(10.0);
        }
        for s in root.children("w:style").take(10_000) {
            let Some(raw_id) = s.attr("w:styleId").filter(|i| !i.is_empty()) else { continue };
            let id = self.pc.style_id(raw_id);
            let kind = match s.attr("w:type").unwrap_or("paragraph") {
                "character" => StyleKind::Character,
                "table" => StyleKind::Table,
                "numbering" => StyleKind::Numbering,
                _ => StyleKind::Paragraph,
            };
            let name = s.child_val("w:name").map(ui_style_name).unwrap_or_else(|| id.clone());
            let r = |n: &str| s.child_val(n).filter(|v| !v.is_empty()).map(|v| self.pc.style_id(v));
            let mut st = Style {
                id: id.clone(),
                name,
                kind,
                based_on: r("w:basedOn").filter(|b| *b != id),
                next: r("w:next"),
                linked: r("w:link"),
                priority: s.child_val("w:uiPriority").and_then(u32_of),
                quick: flag(s, "w:qFormat").unwrap_or(false),
                hidden: flag(s, "w:semiHidden").unwrap_or(false) || flag(s, "w:hidden").unwrap_or(false),
                builtin: !s.attr("w:customStyle").is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on")),
                locked: flag(s, "w:locked").unwrap_or(false),
                ..Default::default()
            };
            if let Some(p) = s.child("w:pPr") {
                st.para = self.pc.ppr(p).0;
                if let Some(ch) = p.child("w:pPrChange") {
                    let old = ch.child("w:pPr").map(|o| self.pc.ppr(o).0.formatting()).unwrap_or_default();
                    st.para_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
                }
            }
            // Word assigns an outline level to its built-in Heading 1 through Heading 9 styles
            // even when older producers omit `w:outlineLvl`. A custom style with the same name
            // does not get this built-in behavior, and an explicit level always takes priority.
            if kind == StyleKind::Paragraph && st.builtin {
                let name = st.name.trim().to_ascii_lowercase();
                if let Some(level) = name.strip_prefix("heading ").and_then(|n| n.parse::<u8>().ok()).filter(|n| (1..=9).contains(n)) {
                    st.para.outline_level.get_or_insert(level - 1);
                    if let Some(ch) = &mut st.para_change {
                        ch.old.outline_level.get_or_insert(level - 1);
                    }
                }
            }
            if let Some(rp) = s.child("w:rPr") {
                st.chr = self.pc.rpr(rp);
                if let Some(ch) = rp.child("w:rPrChange") {
                    let old = ch.child("w:rPr").map(|o| self.pc.rpr(o).formatting()).unwrap_or_default();
                    st.chr_change = PropChange::boxed(self.revision(RevisionKind::Format, ch), old);
                }
            }
            if kind == StyleKind::Table {
                let parts = self.table_style_parts(s, &mut st);
                st.table = (parts != TableStyleParts::default()).then_some(parts);
            }
            // A styleId defined twice: Word uses the later definition (zenodo-026's bold 12 pt
            // Heading 2 follows a 13 pt one with the same id).
            match sheet.get_mut(&id) {
                Some(old) => *old = st,
                None => sheet.styles.push(st),
            }
        }
        resolve_style_lists(&mut sheet);
        // A producer that never writes `w:qFormat` (LibreOffice) still gets Word's usual gallery.
        if !sheet.styles.is_empty() && !sheet.styles.iter().any(|s| s.quick) {
            sheet.add_default_gallery();
        }
        self.doc.styles = std::sync::Arc::new(sheet);
        Ok(())
    }

    /// A table style's table-level formatting and conditional formats. The `wholeTable` region
    /// applies to every cell, so its paragraph and run properties go to the style's own (`st`).
    fn table_style_parts(&self, s: &El, st: &mut Style) -> TableStyleParts {
        let mut t = TableStyleParts::default();
        if let Some(tp) = s.child("w:tblPr") {
            if let Some(b) = tp.child("w:tblBorders") {
                t.borders = Some(self.pc.borders(b));
            }
            t.fill = tp.child("w:shd").and_then(|e| self.pc.shd_fill(e));
            t.cell_margins = tp.child("w:tblCellMar").map(|m| props::margins_over(m, [0.0, 5.4, 0.0, 5.4]));
            // As on a table: a width in twips, within Word's 22 in limit (govuk-031's "Table Web 2").
            t.cell_spacing = tp
                .child("w:tblCellSpacing")
                .filter(|k| matches!(k.attr("w:type"), None | Some("dxa")))
                .and_then(|k| tw(k, "w:w"))
                .map(|v| v.clamp(0.0, 1584.0))
                .filter(|v| *v > 0.0);
            t.band_size = tp.child_val("w:tblStyleRowBandSize").and_then(u32_of).map(|n| n.min(1000));
            t.col_band_size = tp.child_val("w:tblStyleColBandSize").and_then(u32_of).map(|n| n.min(1000));
        }
        for c in s.children("w:tblStylePr").take(64) {
            let fill = c.child("w:tcPr").and_then(|p| p.child("w:shd")).and_then(|e| self.pc.shd_fill(e));
            let cell_borders = c.child("w:tcPr").and_then(|p| p.child("w:tcBorders")).map(|b| self.pc.borders(b));
            let chr = c.child("w:rPr").map(|r| self.pc.rpr(r)).unwrap_or_default();
            if let Some(name) = c.attr("w:type").filter(|n| TABLE_REGIONS.contains(n))
                && let Some(a) = c.child("w:pPr").and_then(|p| self.pc.ppr(p).0.align)
            {
                t.aligns.insert(name.to_string(), a);
            }
            match c.attr("w:type") {
                Some("wholeTable") => {
                    if let Some(p) = c.child("w:pPr") {
                        st.para.overlay(&self.pc.ppr(p).0);
                    }
                    st.chr.overlay(&chr);
                    if fill.is_some() {
                        t.fill = fill;
                    }
                    if let Some(b) = c.child("w:tblPr").and_then(|p| p.child("w:tblBorders")) {
                        t.borders = Some(self.pc.borders(b));
                    }
                }
                Some("firstRow") => {
                    t.header_fill = fill;
                    t.header_chr = chr;
                    t.header_borders = cell_borders;
                }
                Some("band1Horz") => {
                    t.band_fill = fill;
                    t.band_chr = chr;
                    t.band_borders = cell_borders;
                }
                Some("firstCol") => {
                    t.first_col_chr = chr;
                    t.first_col_fill = fill;
                    t.first_col_borders = cell_borders;
                }
                Some("lastCol") => {
                    t.last_col_chr = chr;
                    t.last_col_fill = fill;
                    t.last_col_borders = cell_borders;
                }
                Some("lastRow") => {
                    t.total_chr = chr;
                    t.total_fill = fill;
                    // The top rule is kept on its own (as built-in styles have it); the other edges
                    // are the region's borders.
                    t.total_border_top = cell_borders.and_then(|b| b.top);
                    t.total_borders = cell_borders.map(|b| doc4me_doc::props::Borders { top: None, ..b }).filter(|b| *b != Default::default());
                }
                Some("band1Vert") => {
                    t.col_band_fill = fill;
                    t.col_band_chr = chr;
                    t.col_band_borders = cell_borders;
                }
                Some("band2Horz") => t.band2 = PartFormat { fill, chr, borders: cell_borders },
                Some("band2Vert") => t.col_band2 = PartFormat { fill, chr, borders: cell_borders },
                Some(corner) => {
                    let at = CORNERS.iter().position(|c| *c == corner);
                    if let Some(c) = at.and_then(|i| t.corners.get_mut(i)) {
                        *c = PartFormat { fill, chr, borders: cell_borders };
                    }
                }
                None => {}
            }
        }
        t
    }

    fn read_numbering(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let mut abstracts = Vec::new();
        let mut links: Vec<(u32, String)> = Vec::new();
        for a in root.children("w:abstractNum").take(10_000) {
            let Some(id) = a.attr("w:abstractNumId").and_then(u32_of) else { continue };
            let mut levels: Vec<Level> = (0..9).map(default_level).collect();
            for l in a.children("w:lvl") {
                let i = l.attr("w:ilvl").and_then(u32_of).unwrap_or(0) as usize;
                if let Some(slot) = levels.get_mut(i) {
                    *slot = self.level(l, i);
                }
            }
            if let Some(link) = a.child_val("w:numStyleLink") {
                links.push((id, link.to_string()));
            }
            let valid_hex =
                |value: &str| (value.len() == 8 && value.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| value.to_ascii_uppercase());
            let nsid = a.child_val("w:nsid").and_then(valid_hex);
            let multi_level_type = a.child_val("w:multiLevelType").and_then(|value| {
                let default = if a.children("w:lvl").take(2).count() > 1 { "multilevel" } else { "singleLevel" };
                (matches!(value, "singleLevel" | "multilevel" | "hybridMultilevel") && value != default).then(|| value.to_string())
            });
            let template = a.child_val("w:tmpl").and_then(valid_hex);
            let restart_after_section_break = a.attr("w15:restartNumberingAfterBreak").is_some_and(|v| matches!(v, "1" | "true" | "on"));
            abstracts.push(AbstractNum {
                id,
                name: a.child_val("w:name").map(str::to_string),
                nsid,
                multi_level_type,
                template,
                levels,
                restart_after_section_break,
            });
        }
        let mut nums = Vec::new();
        for n in root.children("w:num").take(10_000) {
            let (Some(id), Some(abs)) = (n.attr("w:numId").and_then(u32_of), n.child_val("w:abstractNumId").and_then(u32_of)) else { continue };
            let (mut start_overrides, mut level_overrides) = (Vec::new(), Vec::new());
            for o in n.children("w:lvlOverride").take(9) {
                let lvl = o.attr("w:ilvl").and_then(u32_of).unwrap_or(0).min(8) as u8;
                // Only a `w:startOverride` restarts the level, and then at the start of the level
                // this list defines, if it gives one, else at the override's (measured in Word for
                // Windows). A `w:lvl` alone goes on counting with the abstract list.
                let override_start = o.child_val("w:startOverride").and_then(u32_of);
                let own = o.child("w:lvl").and_then(|l| l.child_val("w:start")).and_then(u32_of);
                if let Some(s) = override_start {
                    start_overrides.push((lvl, own.unwrap_or(s)));
                }
                // A whole level definition replaces the abstract list's for this list. One with no
                // start beside a start override takes the override's, as Word does.
                if let Some(l) = o.child("w:lvl") {
                    let mut level = self.level(l, lvl as usize);
                    if let (None, Some(s)) = (own, override_start) {
                        level.start = s;
                    }
                    level_overrides.push((lvl, level));
                }
            }
            nums.push(Num { id, abstract_id: abs, start_overrides, level_overrides });
        }
        // Abstracts that only link to a numbering style take that style's list levels.
        for (aid, style) in links {
            let num = self.doc.styles.get(&self.pc.style_id(&style)).and_then(|s| s.para.numbering).map(|n| n.num);
            let src = num.and_then(|n| nums.iter().find(|x: &&Num| x.id == n)).map(|x| x.abstract_id);
            let levels = src.filter(|s| *s != aid).and_then(|s| abstracts.iter().find(|a: &&AbstractNum| a.id == s)).map(|a| a.levels.clone());
            if let (Some(levels), Some(a)) = (levels, abstracts.iter_mut().find(|a| a.id == aid)) {
                a.levels = levels;
            }
        }
        std::sync::Arc::make_mut(&mut self.doc.numbering).abstracts = abstracts;
        std::sync::Arc::make_mut(&mut self.doc.numbering).nums = nums;
        Ok(())
    }

    fn level(&self, l: &El, i: usize) -> Level {
        let mut lv = default_level(i);
        // ISO/IEC 29500-1 §17.9.25: an omitted start is zero.
        if l.child("w:start").is_none() {
            lv.start = 0;
        }
        if let Some(s) = l.child_val("w:start").and_then(u32_of) {
            lv.start = s;
        }
        if let Some(f) = l.child_val("w:numFmt") {
            lv.format = NumFormat::from_ooxml(f);
        }
        lv.text = l.child_val("w:lvlText").map(|t| t.chars().take(64).collect()).unwrap_or_default();
        if let Some(j) = l.child_val("w:lvlJc") {
            lv.align = props::align(j);
        }
        if let Some(ind) = l.child("w:pPr").and_then(|p| p.child("w:ind")) {
            if let Some(v) = tw_i16(ind, "w:left").or_else(|| tw_i16(ind, "w:start")) {
                lv.indent = v;
            }
            if let Some(h) = tw_i16(ind, "w:hanging") {
                lv.hanging = h;
            } else if let Some(f) = tw_i16(ind, "w:firstLine") {
                lv.hanging = -f;
            }
        }
        if let Some(r) = l.child("w:rPr") {
            lv.chr = self.pc.rpr(r);
        }
        lv.suffix = match l.child_val("w:suff") {
            Some("space") => LevelSuffix::Space,
            Some("nothing") => LevelSuffix::Nothing,
            _ => LevelSuffix::Tab,
        };
        lv.legal = flag(l, "w:isLgl").unwrap_or(false);
        let restart = l.child_val("w:lvlRestart").and_then(int);
        lv.restart = restart.is_none_or(|v| v != 0);
        lv.restart_after = restart.filter(|v| (1..=9).contains(v)).map(|v| v as u8);
        // The tab stop after the number ("num" tab in the level's paragraph properties).
        lv.tab = l
            .child("w:pPr")
            .and_then(|p| p.child("w:tabs"))
            .and_then(|t| t.children("w:tab").find(|t| t.attr("w:val") == Some("num")))
            .and_then(|t| tw(t, "w:pos"))
            .filter(|v| v.is_finite())
            .map(|v| v.clamp(-1584.0, 1584.0));
        lv.style = l.child_val("w:pStyle").filter(|s| !s.is_empty()).map(|s| self.pc.style_id(s));
        lv
    }

    /// `w:webSettings` (§17.15.2): Web Options. Frames and HTML `div`s are not kept.
    fn read_web_settings(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let w = &mut self.doc.settings.web;
        w.present = true;
        let on = |k: &El| !k.attr("w:val").is_some_and(|v| matches!(v, "0" | "false" | "off"));
        for k in root.els() {
            match k.name.as_str() {
                "w:encoding" => {
                    w.encoding =
                        k.attr("w:val").map(str::trim).filter(|v| !v.is_empty() && v.len() <= doc4me_doc::MAX_ENCODING_NAME).map(str::to_string);
                }
                "w:optimizeForBrowser" => {
                    w.optimize_for_browser = on(k);
                    w.browser_target = k.attr("w:target").map(str::trim).filter(|v| !v.is_empty() && v.len() <= 64).map(str::to_string);
                }
                "w:relyOnVML" => w.rely_on_vml = on(k),
                "w:allowPNG" => w.allow_png = on(k),
                "w:doNotRelyOnCSS" => w.rely_on_css = !on(k),
                "w:doNotSaveAsSingleFile" => w.save_as_single_file = !on(k),
                "w:doNotOrganizeInFolder" => w.organize_in_folder = !on(k),
                "w:doNotUseLongFileNames" => w.long_file_names = !on(k),
                "w:pixelsPerInch" => {
                    w.pixels_per_inch =
                        k.attr("w:val").and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| doc4me_doc::PIXELS_PER_INCH.contains(n));
                }
                "w:targetScreenSz" => {
                    w.target_screen = k.attr("w:val").filter(|v| doc4me_doc::TARGET_SCREENS.contains(v)).map(str::to_string);
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn read_settings(&mut self, path: &str) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        if let Some(b) = self.pkg.get(path).filter(|b| crate::write::settings_has_unowned(b)) {
            self.doc.passthrough.insert(crate::package::SETTINGS_ORIG.into(), Arc::new(b.to_vec()));
        }
        let rels = self.pkg.rels(path);
        if let Some(b) = self.pkg.get(path).filter(|_| root.child("w:mailMerge").is_some())
            && let Some(kept) = crate::write::mail_merge_rels(&rels)
        {
            self.doc.passthrough.insert(crate::package::SETTINGS_ORIG.into(), Arc::new(b.to_vec()));
            self.doc.passthrough.insert(crate::package::MAIL_MERGE_RELS.into(), Arc::new(kept));
        }
        let s = &mut self.doc.settings;
        for k in root.els() {
            match k.name.as_str() {
                // §17.15.1.6: the template, by a relationship (usually external) of the settings part.
                "w:attachedTemplate" => {
                    s.attached_template = k
                        .attr("r:id")
                        .and_then(|id| rels.by_id(id))
                        .map(|r| r.target.trim().to_string())
                        .filter(|t| !t.is_empty() && t.len() <= MAX_TEMPLATE_PATH);
                }
                "w:linkStyles" => s.link_styles = on_off(k),
                "w:compat" => {
                    // Only Word's own setting: another `w:uri` names a different application's.
                    let mode = k
                        .children("w:compatSetting")
                        .find(|c| {
                            c.attr("w:name") == Some("compatibilityMode")
                                && c.attr("w:uri").is_none_or(|u| u == "http://schemas.microsoft.com/office/word")
                        })
                        .and_then(|c| c.attr("w:val"));
                    if let Some(m) = mode.and_then(u32_of) {
                        s.compat_mode = m.clamp(11, 99);
                    }
                    s.add_para_spacing = k.children("w:doNotUseHTMLParagraphAutoSpacing").next().is_some_and(on_off);
                    s.do_not_expand_shift_return = k.children("w:doNotExpandShiftReturn").any(on_off);
                    s.allow_space_of_same_style_in_table = k.children("w:allowSpaceOfSameStyleInTable").any(on_off);
                    s.do_not_suppress_indentation = k.children("w:doNotSuppressIndentation").any(on_off);
                    s.split_page_break_mark = k.children("w:splitPgBreakAndParaMark").next().is_some_and(on_off);
                    s.adjust_line_height_in_table = k.children("w:adjustLineHeightInTable").next().is_some_and(on_off);
                }
                "w:trackRevisions" => s.track_changes = on_off(k),
                "w:doNotTrackMoves" => s.track_moves = !on_off(k),
                "w:defaultTabStop" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        s.default_tab = v.clamp(1.0, 1584.0);
                    }
                }
                "w:evenAndOddHeaders" => s.even_odd_headers = on_off(k),
                "w:bookFoldPrinting" => s.book_fold = on_off(k),
                "w:bookFoldPrintingSheets" => {
                    if let Some(v) = k.attr("w:val").and_then(u32_of) {
                        s.book_fold_sheets = v.min(doc4me_doc::MAX_BOOK_FOLD_SHEETS);
                    }
                }
                "w:drawingGridHorizontalSpacing" | "w:drawingGridVerticalSpacing" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| *v > 0.0) {
                        let v = v.clamp(0.5, 1584.0);
                        if k.name == "w:drawingGridHorizontalSpacing" { s.grid_h = v } else { s.grid_v = v }
                    }
                }
                "m:mathPr" => s.math = Some(math::read_math_pr(k)),
                "w:mirrorMargins" => s.mirror_margins = on_off(k),
                "w:gutterAtTop" => s.gutter_at_top = on_off(k),
                "w:hideSpellingErrors" => s.hide_spelling_errors = on_off(k),
                "w:hideGrammaticalErrors" => s.hide_grammar_errors = on_off(k),
                "w:zoom" => {
                    // ST_Zoom: the whole page, the page's width or its text's width.
                    let fit = match k.attr("w:val") {
                        Some("fullPage") => Some(doc4me_doc::ZoomFit::OnePage),
                        Some("bestFit") => Some(doc4me_doc::ZoomFit::PageWidth),
                        Some("textFit") => Some(doc4me_doc::ZoomFit::TextWidth),
                        _ => None,
                    };
                    // A file may write the percentage with its sign ("120%").
                    let percent = k.attr("w:percent").and_then(|p| p.trim().trim_end_matches('%').parse::<u32>().ok()).unwrap_or(100).clamp(10, 500);
                    s.zoom = Some(doc4me_doc::Zoom { percent, fit }).filter(|z| z.percent != 100 || z.fit.is_some());
                }
                "w:removePersonalInformation" => s.remove_personal_info = on_off(k),
                "w:removeDateAndTime" => s.remove_date_time = on_off(k),
                "w:embedTrueTypeFonts" => s.embed_fonts = on_off(k),
                "w:saveSubsetFonts" => {
                    s.embed_subset = on_off(k);
                    self.doc.embedded_fonts_subset = s.embed_subset;
                }
                "w:embedSystemFonts" => s.embed_system_fonts = on_off(k),
                "w:autoHyphenation" => s.auto_hyphenation = on_off(k),
                "w:characterSpacingControl" => {
                    if let Some(v) = k.attr("w:val").and_then(doc4me_doc::CharSpacing::from_ooxml) {
                        s.char_spacing = v;
                    }
                }
                "w:strictFirstAndLastChars" => s.kinsoku.strict = on_off(k),
                "w:noLineBreaksBefore" | "w:noLineBreaksAfter" => {
                    let list = k.attr("w:val").and_then(doc4me_doc::Kinsoku::clean_list);
                    if k.name == "w:noLineBreaksBefore" {
                        s.kinsoku.no_start = list;
                    } else {
                        s.kinsoku.no_end = list;
                    }
                    if let Some(l) = k.attr("w:lang").filter(|l| !l.is_empty() && l.len() < 64) {
                        s.kinsoku.lang = Some(l.to_string());
                    }
                }
                "w:doNotHyphenateCaps" => s.hyphenate_caps = !on_off(k),
                "w:hyphenationZone" => {
                    if let Some(v) = tw(k, "w:val").filter(|v| v.is_finite() && *v >= 0.0) {
                        s.hyphenation_zone = v.min(1584.0);
                    }
                }
                "w:consecutiveHyphenLimit" => {
                    if let Some(v) = k.attr("w:val").and_then(u32_of) {
                        s.consecutive_hyphen_limit = v.min(32_767);
                    }
                }
                "w:footnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.footnote_format = NumFormat::from_ooxml(f);
                    }
                    s.footnote_pr = props::note_pr(k, false);
                }
                "w:endnotePr" => {
                    if let Some(f) = k.child_val("w:numFmt") {
                        s.endnote_format = NumFormat::from_ooxml(f);
                    }
                    s.endnote_pr = props::note_pr(k, false);
                }
                "w:documentProtection" => read_protection(k, s),
                _ => {}
            }
        }
        Ok(())
    }

    fn read_notes(&mut self, path: &str, foot: bool) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let rels = self.pkg.rels(path);
        let tag = if foot { "w:footnote" } else { "w:endnote" };
        for n in root.children(tag) {
            match n.attr("w:type") {
                None | Some("normal") => {}
                Some(t @ ("separator" | "continuationSeparator" | "continuationNotice")) => {
                    self.read_note_sep(n, &rels, foot, t);
                    continue;
                }
                Some(_) => continue,
            }
            let Some(fid) = n.attr("w:id").and_then(int) else { continue };
            if self.doc.parts.len() >= MAX_PARTS {
                break;
            }
            // Reserve the id first: the note's own reference mark points at it.
            let (pk, kind) = if foot { (PartKind::Footnote, NoteKind::Footnote) } else { (PartKind::Endnote, NoteKind::Endnote) };
            let id = self.doc.add_part(pk, Blocks::new());
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.current_note = Some((kind, id));
            self.read_blocks(&mut sc, n, &rels, &mut blocks, self.chunks.depth);
            self.flush_pending(&mut sc, &mut blocks);
            self.current_note = None;
            if let Some(p) = self.doc.parts.get_mut(&id)
                && !blocks.is_empty()
            {
                p.blocks = blocks;
            }
            if foot {
                self.footnotes.insert(fid, id);
            } else {
                self.endnotes.insert(fid, id);
            }
        }
        Ok(())
    }

    /// A document's own separator, continuation separator or continuation notice (`kind`, the
    /// note's `w:type`) for its footnotes or endnotes. The first of each kind counts.
    fn read_note_sep(&mut self, n: &El, rels: &Rels, foot: bool, kind: &str) {
        let seps = if foot { &self.doc.footnote_separators } else { &self.doc.endnote_separators };
        let taken = match kind {
            "separator" => seps.separator.is_some(),
            "continuationSeparator" => seps.continuation_separator.is_some(),
            _ => seps.continuation_notice.is_some(),
        };
        if taken {
            return;
        }
        let mut sc = StoryCtx::default();
        let mut blocks = Blocks::new();
        self.in_note_sep = true;
        self.read_blocks(&mut sc, n, rels, &mut blocks, self.chunks.depth);
        self.flush_pending(&mut sc, &mut blocks);
        self.in_note_sep = false;
        if blocks.is_empty() {
            blocks.push(para_block(Paragraph::new()));
        }
        let seps = if foot { &mut self.doc.footnote_separators } else { &mut self.doc.endnote_separators };
        let slot = match kind {
            "separator" => &mut seps.separator,
            "continuationSeparator" => &mut seps.continuation_separator,
            _ => &mut seps.continuation_notice,
        };
        *slot = Some(blocks);
    }

    /// `utc`: the commentsIds and commentsExtensible parts, which give each comment's UTC time.
    fn read_comments(&mut self, path: &str, ext: Option<&str>, utc: (Option<&str>, Option<&str>)) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        let rels = self.pkg.rels(path);
        let mut by_para: HashMap<String, u32> = HashMap::new();
        let mut next_id = 0u32;
        // Straight into the document, beside the comments that content brought in with a chunk
        // (`w:altChunk`) in a comment has.
        for c in root.children("w:comment") {
            if self.doc.parts.len() >= MAX_PARTS {
                break;
            }
            let file_id = c.attr("w:id").unwrap_or("").to_string();
            if self.comment_map.contains_key(&file_id) {
                continue;
            }
            let id = match file_id.parse::<u32>() {
                Ok(v) if !self.doc.comments.contains_key(&v) => v,
                _ => {
                    while self.doc.comments.contains_key(&next_id) {
                        next_id += 1;
                    }
                    next_id
                }
            };
            // Taken before its text is read: a chunk there brings comments of its own.
            self.doc.comments.insert(id, Comment::default());
            let mut sc = StoryCtx::default();
            let mut blocks = Blocks::new();
            self.read_blocks(&mut sc, c, &rels, &mut blocks, self.chunks.depth);
            self.flush_pending(&mut sc, &mut blocks);
            let part = self.doc.add_part(PartKind::Comment, blocks);
            if let Some(pid) = c.children("w:p").last().and_then(|p| p.attr("w14:paraId")) {
                by_para.insert(pid.to_string(), id);
            }
            self.doc.comments.insert(
                id,
                Comment {
                    author: c.attr("w:author").unwrap_or("").to_string(),
                    initials: c.attr("w:initials").unwrap_or("").to_string(),
                    date: c.attr("w:date").unwrap_or("").to_string(),
                    date_utc: String::new(),
                    durable_id: None,
                    parent: None,
                    resolved: false,
                    part,
                },
            );
            self.comment_map.insert(file_id, id);
        }
        if let Some(ext) = ext
            && let Ok(Some(x)) = self.xml(ext)
        {
            for e in x.els().filter(|e| e.local() == "commentEx") {
                let Some(cid) = e.attr("w15:paraId").and_then(|p| by_para.get(p)).copied() else { continue };
                let parent = e.attr("w15:paraIdParent").and_then(|p| by_para.get(p)).copied().filter(|p| *p != cid);
                let done = e.attr("w15:done").is_some_and(|v| v == "1" || v == "true");
                if let Some(c) = self.doc.comments.get_mut(&cid) {
                    c.parent = parent;
                    c.resolved = done;
                }
            }
        }
        // Word 2019 and later keep each comment's UTC time in commentsExtensible, by the durable
        // id commentsIds gives the paragraph id of the comment's last paragraph (`w:date` is
        // the author's local time).
        const NS: &[(&str, &str)] = &[
            ("w16cid", "http://schemas.microsoft.com/office/word/2016/wordml/cid"),
            ("w16cex", "http://schemas.microsoft.com/office/word/2018/wordml/cex"),
        ];
        let parse = |p: &str| self.pkg.get(p).and_then(|b| crate::xml::parse_ns(b, NS).ok());
        let mut durable = HashMap::new();
        if let Some(ids) = utc.0.and_then(parse) {
            for e in ids.els().filter(|e| e.local() == "commentId") {
                let (Some(raw), Some(cid)) = (e.attr("w16cid:durableId"), e.attr("w16cid:paraId").and_then(|p| by_para.get(p))) else { continue };
                let Some(id) = crate::normalized_durable_id(raw) else { continue };
                if let std::collections::hash_map::Entry::Vacant(entry) = durable.entry(id.clone()) {
                    entry.insert(*cid);
                    if let Some(comment) = self.doc.comments.get_mut(cid) {
                        comment.durable_id = Some(id);
                    }
                }
            }
        }
        if let Some(cex) = utc.1.and_then(parse) {
            for e in cex.els().filter(|e| e.local() == "commentExtensible") {
                let (Some(d), Some(when)) = (e.attr("w16cex:durableId"), e.attr("w16cex:dateUtc")) else { continue };
                let Some(d) = crate::normalized_durable_id(d) else { continue };
                if looks_iso(when)
                    && let Some(c) = durable.get(&d).and_then(|id| self.doc.comments.get_mut(id))
                {
                    c.date_utc = when.to_string();
                }
            }
        }
        Ok(())
    }

    /// Sources from a `b:Sources` custom XML part (other custom XML is left alone); at most
    /// [`MAX_SOURCES`] in all, and the document's citation style from `StyleName`.
    fn read_bibliography(&mut self, path: &str, seen: &mut BibSeen) -> Result<(), DocxError> {
        let Some(root) = self.xml(path)? else { return Ok(()) };
        if root.local() != "Sources" {
            return Ok(());
        }
        read_sources_xml(&mut self.doc, &root, seen);
        Ok(())
    }

    /// The major version of the Word that saved the file (`AppVersion`, "15.0000"), kept in the
    /// settings ([`doc4me_doc::Settings::app_version`]).
    fn read_app(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else { return };
        let version = root.els().find(|k| k.name.rsplit(':').next() == Some("AppVersion")).map(|k| k.text());
        self.doc.settings.app_version = version.and_then(|v| v.trim().split('.').next()?.parse::<u16>().ok()).filter(|v| (1..=99).contains(v));
        // Doc4Me left out the band sizes of its styles before it knew that Word shows no bands
        // then: the tables of its own older files keep theirs.
        let ours = root.els().any(|k| k.local() == "Application" && matches!(k.text().trim(), "Doc4Me" | "WordCraft"));
        if ours {
            let unsized_bands = |t: &TableStyleParts| {
                let (rows, cols) = t.has_bands();
                (rows && t.band_size.is_none()) || (cols && t.col_band_size.is_none())
            };
            if self.doc.styles.styles.iter().filter_map(|s| s.table.as_ref()).any(unsized_bands) {
                for t in Arc::make_mut(&mut self.doc.styles).styles.iter_mut().filter_map(|s| s.table.as_mut()) {
                    let (rows, cols) = t.has_bands();
                    t.band_size = t.band_size.or(rows.then_some(1));
                    t.col_band_size = t.col_band_size.or(cols.then_some(1));
                }
            }
        }
        let bytes = root.to_xml().into_bytes();
        if bytes.len() <= 1_048_576 {
            self.doc.passthrough.insert(crate::package::APP_PROPERTIES_ORIG.into(), Arc::new(bytes));
        }
    }

    fn read_core(&mut self, path: &str) {
        let Ok(Some(root)) = self.xml(path) else { return };
        let c = &mut self.doc.core;
        for k in root.els() {
            let t = k.text().trim().to_string();
            match k.name.as_str() {
                "dc:title" => c.title = t,
                "dc:subject" => c.subject = t,
                "dc:creator" => c.creator = t,
                "cp:keywords" => c.keywords = t,
                "dc:description" => c.description = t,
                "cp:lastModifiedBy" => c.last_modified_by = t,
                "cp:revision" => c.revision = u32_of(&t).unwrap_or(0),
                "dcterms:created" => c.created = t,
                "dcterms:modified" => c.modified = t,
                "cp:category" => c.category = t,
                _ => {}
            }
        }
    }
}

/// A level as the file defines it before its own elements: no indents (a level without `w:ind`
/// leaves the label at the paragraph's left edge, as Word shows it), no text.
fn default_level(_i: usize) -> Level {
    Level { indent: 0.0, hanging: 0.0, text: String::new(), ..Level::default() }
}

/// The password hash attributes of `w:documentProtection` that are kept (ECMA-376 §17.15.1.29:
/// the current `algorithmName`/`hashValue`/`saltValue`/`spinCount`, and the older transitional
/// `crypt*`/`hash`/`salt` set).
pub(crate) const PROTECTION_HASH_ATTRS: [&str; 16] = [
    "w:algorithmName",
    "w:hashValue",
    "w:saltValue",
    "w:spinCount",
    "w:cryptProviderType",
    "w:cryptAlgorithmClass",
    "w:cryptAlgorithmType",
    "w:cryptAlgorithmSid",
    "w:cryptSpinCount",
    "w:cryptProvider",
    "w:algIdExt",
    "w:algIdExtSource",
    "w:cryptProviderTypeExt",
    "w:cryptProviderTypeExtSource",
    "w:hash",
    "w:salt",
];

/// Restrict Editing (`w:documentProtection`, §17.15.1.29): the editing restriction, whether
/// formatting is limited to unlocked styles, and the password hash. Only enforced protection is
/// kept; a hostile attribute value can't be longer than a hash needs.
fn read_protection(k: &El, s: &mut doc4me_doc::Settings) {
    let on = |v: &str| !matches!(v, "0" | "false" | "off");
    if !k.attr("w:enforcement").is_some_and(on) {
        return;
    }
    let edit = k.attr("w:edit").filter(|e| matches!(*e, "readOnly" | "comments" | "trackedChanges" | "forms"));
    let formatting = k.attr("w:formatting").is_some_and(on);
    if edit.is_none() && !formatting {
        return;
    }
    s.protection = Some(edit.unwrap_or("none").to_string());
    s.protect_formatting = formatting;
    s.protect_hash = PROTECTION_HASH_ATTRS
        .iter()
        .filter_map(|n| k.attr(n).filter(|v| !v.is_empty() && v.len() <= 1024).map(|v| (n.to_string(), v.to_string())))
        .collect();
}

/// Whether `s` looks like an xsd:dateTime (`2025-10-10T07:53:00Z`): the UTC times Word keeps
/// apart (`dateUtc`) are written back as they were read, so anything else is dropped.
fn looks_iso(s: &str) -> bool {
    (16..=40).contains(&s.len()) && s.as_bytes().get(4) == Some(&b'-') && s.bytes().all(|b| b.is_ascii_digit() || b"-:TZ.+".contains(&b))
}

/// Most fonts and bytes taken from one file's font table.
const MAX_EMBEDDED_FONTS: usize = 64;
const MAX_EMBEDDED_FONT_BYTES: usize = 32 << 20;
const MAX_EMBEDDED_FONTS_BYTES: usize = 128 << 20;

/// A `w:fontKey` GUID (`{8F3E…}`) as the 16 key bytes, in the order ECMA-376 §17.8.1 applies
/// them: the GUID's hex digits read from the end, two at a time.
pub(crate) fn font_key(guid: &str) -> Option<[u8; 16]> {
    let hex: Vec<u8> = guid.bytes().filter(|b| b.is_ascii_hexdigit()).collect();
    if hex.len() != 32 {
        return None;
    }
    let digit = |b: u8| char::from(b).to_digit(16).and_then(|d| u8::try_from(d).ok());
    let mut key = [0u8; 16];
    for (i, k) in key.iter_mut().enumerate() {
        let at = 30usize.checked_sub(i * 2)?;
        let (hi, lo) = (digit(*hex.get(at)?)?, digit(*hex.get(at + 1)?)?);
        *k = hi << 4 | lo;
    }
    Some(key)
}

/// Undo an embedded font's obfuscation: its first 32 bytes are XORed with the key (§17.8.1).
fn deobfuscate_font(data: &mut [u8], key: &[u8; 16]) {
    for (i, b) in data.iter_mut().take(32).enumerate() {
        *b ^= key[i % 16];
    }
}

/// Whether `data` starts like a TrueType/OpenType font or collection.
fn is_font_file(data: &[u8]) -> bool {
    matches!(data.get(..4), Some([0, 1, 0, 0] | b"OTTO" | b"true" | b"ttcf"))
}

/// Adds the sources of a `b:Sources` element to `doc` (see [`Reader::read_bibliography`]).
fn read_sources_xml(doc: &mut Document, root: &El, seen: &mut BibSeen) {
    if doc.settings.bib_style.is_none()
        && let Some(name) = root.attrs.iter().find(|(k, _)| k.rsplit(':').next() == Some("StyleName")).map(|(_, v)| v.trim())
        && !name.is_empty()
    {
        doc.settings.bib_style = Some(name.chars().take(MAX_STYLE_NAME).collect());
    }
    let child_text = |el: &El, local: &str| el.els().find(|e| e.local() == local).map(|e| e.text()).unwrap_or_default();
    let parse_persons = |parent: &El| -> String {
        let mut names = Vec::new();
        let person_els: Vec<&El> = {
            let in_lists: Vec<&El> =
                parent.els().filter(|e| e.local() == "NameList").flat_map(|n| n.els().filter(|e| e.local() == "Person")).collect();
            if in_lists.is_empty() { parent.els().filter(|e| e.local() == "Person").collect() } else { in_lists }
        };
        for name_el in person_els {
            let last = child_text(name_el, "Last");
            let first = child_text(name_el, "First");
            let middle = child_text(name_el, "Middle");
            let name = if !first.is_empty() && !middle.is_empty() {
                format!("{last}, {first} {middle}")
            } else if !first.is_empty() {
                format!("{last}, {first}")
            } else {
                last
            };
            if !name.is_empty() {
                names.push(name);
            }
        }
        names.join("; ")
    };

    for src_el in root.els().filter(|e| e.local() == "Source") {
        if doc.sources.len() >= MAX_SOURCES {
            log::warn!("docx: more than {MAX_SOURCES} bibliography sources; the rest are dropped");
            break;
        }
        let tag = child_text(src_el, "Tag");
        let raw_kind = child_text(src_el, "SourceType");
        let kind = crate::write::from_source_type(&raw_kind);
        // `b:Author` containers and the roles in them may both repeat (ECMA-376 `CT_SourceType` and
        // `CT_AuthorType`), so a role's names are gathered from all of them.
        let role_names = |role: &str| -> String {
            src_el
                .els()
                .filter(|e| e.local() == "Author")
                .flat_map(|a| a.els().filter(move |e| e.local() == role))
                .chain(src_el.els().filter(|e| role != "Author" && e.local() == role))
                .map(parse_persons)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("; ")
        };
        let (author, corporate) = match src_el.els().find(|e| e.local() == "Author") {
            Some(a) => {
                let role = a.els().find(|e| e.local() == "Author");
                let names = role.map(parse_persons).filter(|s| !s.is_empty()).unwrap_or_else(|| parse_persons(a));
                // One name, kept whole.
                (names, role.map(|r| child_text(r, "Corporate").trim().to_string()).unwrap_or_default())
            }
            None => Default::default(),
        };
        let (editor, translator) = (role_names("Editor"), role_names("Translator"));
        let title = child_text(src_el, "Title");
        let year = child_text(src_el, "Year");
        let month = child_text(src_el, "Month");
        let day = child_text(src_el, "Day");
        let city = child_text(src_el, "City");
        let publisher = child_text(src_el, "Publisher");
        let journal = child_text(src_el, "JournalName");
        let edition = child_text(src_el, "Edition");
        let volume = child_text(src_el, "Volume");
        let issue = child_text(src_el, "Issue");
        let pages = child_text(src_el, "Pages");
        let url = child_text(src_el, "URL");
        let accessed = match child_text(src_el, "Accessed") {
            a if !a.is_empty() => a,
            _ => {
                let y = child_text(src_el, "YearAccessed");
                let m = child_text(src_el, "MonthAccessed");
                let d = child_text(src_el, "DayAccessed");
                if !y.is_empty() && !m.is_empty() && !d.is_empty() {
                    format!("{y}-{m}-{d}")
                } else if !y.is_empty() && !m.is_empty() {
                    format!("{y}-{m}")
                } else {
                    y
                }
            }
        };
        let doi = match child_text(src_el, "DOI") {
            d if !d.is_empty() => d,
            _ => child_text(src_el, "StandardNumber"),
        };

        // Keep sources with some content, once each (by tag, or title and author untagged).
        if tag.is_empty() && title.is_empty() && [&author, &corporate, &editor, &translator].iter().all(|w| w.is_empty()) {
            continue;
        }
        let fresh = if tag.is_empty() {
            let who = [&author, &corporate, &editor, &translator].into_iter().find(|w| !w.is_empty()).cloned().unwrap_or_default();
            seen.untagged.insert((title.clone(), who))
        } else {
            seen.tags.insert(tag.clone())
        };
        if fresh {
            doc.sources.push(doc4me_doc::Source {
                tag,
                kind,
                author,
                corporate,
                title,
                year,
                city,
                publisher,
                journal,
                volume,
                pages,
                url,
                editor,
                translator,
                edition,
                issue,
                month,
                day,
                accessed,
                doi,
            });
        }
    }
}

/// The sources of a bibliography file (`b:Sources`, such as Word's own `Sources.xml`).
pub(crate) fn read_sources_file(bytes: &[u8]) -> Result<Vec<doc4me_doc::Source>, DocxError> {
    let root = crate::xml::parse(bytes)?;
    if root.local() != "Sources" {
        return Err(DocxError::NotWord("no bibliography sources in the file".into()));
    }
    let mut doc = Document::new();
    doc.sources.clear();
    read_sources_xml(&mut doc, &root, &mut BibSeen::default());
    Ok(doc.sources)
}

#[cfg(test)]
mod embedded_font_tests {
    use super::*;

    #[test]
    fn font_keys_deobfuscate_the_first_32_bytes() {
        let key = font_key("{00112233-4455-6677-8899-AABBCCDDEEFF}").unwrap();
        // The hex digits read from the end: FF, EE, DD … 00.
        assert_eq!(key[0], 0xFF);
        assert_eq!(key[15], 0x00);
        let mut font = vec![0u8, 1, 0, 0];
        font.resize(64, 7);
        let plain = font.clone();
        deobfuscate_font(&mut font, &key);
        assert!(!is_font_file(&font));
        deobfuscate_font(&mut font, &key);
        assert_eq!(font, plain);
        assert!(is_font_file(&font));
        assert_eq!(font_key("{0011}"), None);
        assert_eq!(font_key("not a guid at all, not even close to it"), None);
        // Short data: only what there is.
        let mut short = vec![1u8, 2];
        deobfuscate_font(&mut short, &key);
        assert_eq!(short, vec![1 ^ 0xFF, 2 ^ 0xEE]);
    }
}
