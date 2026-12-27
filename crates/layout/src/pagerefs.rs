//! Where bookmarks fall in the paginated body, for PAGEREF fields in headers and footers ("page 2
//! of 9 of this letter"). After WordCraft's `headers.rs` (MIT OR Apache-2.0).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use doc4me_doc::para::InlineObject;
use doc4me_doc::section::SectionProps;
use doc4me_doc::{BoxBudget, Document, PartKind, Path, StoryRef};

use crate::fields::{BookmarkPages, field_name};
use crate::{Page, Placed};

/// Whether a header, a footer or a text box shows a PAGEREF field, which headers and footers
/// resolve from the paginated body.
pub(crate) fn headers_refer_to_pages(doc: &Document) -> bool {
    doc.parts.iter().filter(|(_, part)| matches!(part.kind, PartKind::Header | PartKind::Footer | PartKind::TextBox)).any(|(id, _)| {
        let story = StoryRef::Part(*id);
        doc.para_paths(story)
            .iter()
            .filter_map(|path| doc.para(story, path))
            .any(|p| p.objects.iter().any(|o| matches!(o, InlineObject::Field { instr, .. } if field_name(instr) == "PAGEREF")))
    })
}

/// A bookmark to find: its name, its offset in its paragraph, and its line in the paragraph layout
/// last looked up (the pieces of a paragraph usually share one).
type Mark = (String, usize, Option<(usize, usize)>);
type Wanted = HashMap<StoryRef, HashMap<Path, Vec<Mark>>>;

/// The page each bookmark in the body, its notes, or a text box anchored in them starts on: its
/// number and its section's number format. Of two with one name, the first counts. One in a text
/// box is on the page of the box's anchor.
pub(crate) fn bookmark_pages(doc: &Document, pages: &[Page], sections: &[(usize, &SectionProps)]) -> BookmarkPages {
    let mut wanted = Wanted::new();
    let mut seen = HashSet::new();
    let mut notes: Vec<u32> =
        doc.parts.iter().filter(|(_, part)| matches!(part.kind, PartKind::Footnote | PartKind::Endnote)).map(|(id, _)| *id).collect();
    notes.sort_unstable();
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(notes.into_iter().map(StoryRef::Part)).collect();
    for &story in &stories {
        for path in doc.para_paths(story) {
            let Some(p) = doc.para(story, &path) else { continue };
            for (off, o) in p.object_offsets().into_iter().zip(&p.objects) {
                if let InlineObject::BookmarkStart { name } = o
                    && seen.insert(name.clone())
                {
                    wanted.entry(story).or_default().entry(path.clone()).or_default().push((name.clone(), off, None));
                }
            }
        }
    }
    if doc.parts.values().any(|part| part.kind == PartKind::TextBox) {
        let mut boxes = HashSet::new();
        for &story in &stories {
            for path in doc.para_paths(story) {
                let Some(p) = doc.para(story, &path) else { continue };
                for (off, o) in p.object_offsets().into_iter().zip(&p.objects) {
                    let mut found = Vec::new();
                    for id in o.text_boxes() {
                        box_bookmarks(doc, id, &mut boxes, &mut BoxBudget::default(), &mut seen, &mut found);
                    }
                    if !found.is_empty() {
                        let marks = wanted.entry(story).or_default().entry(path.clone()).or_default();
                        marks.extend(found.into_iter().map(|name| (name, off, None)));
                    }
                }
            }
        }
    }
    let mut out = BookmarkPages::new();
    for page in pages {
        if wanted.is_empty() {
            break;
        }
        let format = sections.get(page.section).map(|(_, s)| s.page_num_format).unwrap_or_default();
        for it in &page.items {
            let Placed::Lines { story, path, para, l0, l1, .. } = it else { continue };
            let Some(paras) = wanted.get_mut(story) else { continue };
            let Some(marks) = paras.get_mut(path) else { continue };
            let layout = Arc::as_ptr(para) as usize;
            marks.retain_mut(|(name, off, line)| {
                let li = match *line {
                    Some((of, li)) if of == layout => li,
                    _ => para.line_of(*off),
                };
                *line = Some((layout, li));
                if !(*l0..*l1).contains(&li) {
                    return true;
                }
                out.insert(std::mem::take(name), (page.number, format));
                false
            });
            if marks.is_empty() {
                paras.remove(path);
                if paras.is_empty() {
                    wanted.remove(story);
                }
            }
        }
    }
    out
}

/// Add the bookmarks of text box `id` and of the boxes inside it to `found`. A box shown twice, or
/// inside itself, counts once, and nested ones only as deep as layout shows them.
fn box_bookmarks(doc: &Document, id: u32, boxes: &mut HashSet<u32>, budget: &mut BoxBudget, seen: &mut HashSet<String>, found: &mut Vec<String>) {
    if boxes.contains(&id) || !budget.enter(id) {
        return;
    }
    boxes.insert(id);
    let story = StoryRef::Part(id);
    for path in doc.para_paths(story) {
        let Some(p) = doc.para(story, &path) else { continue };
        for o in &p.objects {
            if let InlineObject::BookmarkStart { name } = o
                && seen.insert(name.clone())
            {
                found.push(name.clone());
            }
            for inner in o.text_boxes() {
                box_bookmarks(doc, inner, boxes, budget, seen, found);
            }
        }
    }
    budget.leave();
}
