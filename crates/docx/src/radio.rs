//! Radio groups (from OpenDocument forms) in Word files. Word has no radio content control, so
//! saving one as a Word document is refused (`file.save`); but crash recovery, the clipboard and
//! building blocks use this format, and there the groups travel in a custom XML part. The choices
//! are written as check boxes, and the part says which control is in which group.

use std::collections::{BTreeMap, BTreeSet};

use doc4me_doc::control::{ControlKind, RadioState};
use doc4me_doc::{Block, Document, InlineObject};

use crate::DocxError;
use crate::fit::OwnPart;

const OWN: OwnPart = OwnPart { part: "customXml/doc4meRadio.xml", root: "doc4meRadio", ns: "urn:doc4me:radio", kind: "doc4me-radio-v1" };

/// Call `f` on every content control inside paragraphs, in tables too.
fn each(doc: &mut Document, f: &mut dyn FnMut(&mut doc4me_doc::ContentControl)) {
    let blocks = doc.body.iter_mut().chain(doc.parts.values_mut().flat_map(|p| p.blocks.iter_mut()));
    let mut todo: Vec<&mut Block> = blocks.map(std::sync::Arc::make_mut).collect();
    while let Some(b) = todo.pop() {
        match b {
            Block::Para(p) => {
                for o in &mut p.objects {
                    if let InlineObject::ControlStart { control } = o {
                        f(control);
                    }
                }
            }
            Block::Table(t) => {
                let cells = t.rows.iter_mut().flat_map(|r| r.cells.iter_mut());
                todo.extend(cells.flat_map(|c| c.blocks.iter_mut()).map(std::sync::Arc::make_mut));
            }
        }
    }
}

/// Write the groups in a kept part, by control id: each choice gets an id of its own.
pub(crate) fn put(doc: &mut Document) -> Result<(), DocxError> {
    if !doc.has_radio_controls() {
        return Ok(());
    }
    let mut used = BTreeSet::new();
    each(doc, &mut |c| {
        if c.radio_state().is_none() {
            used.extend(c.id);
        }
    });
    let mut groups: BTreeMap<i64, RadioState> = BTreeMap::new();
    let mut next = 1i64;
    each(doc, &mut |c| {
        let Some(radio) = c.radio_state().cloned() else { return };
        let own = c.id.filter(|id| (1..=i64::from(i32::MAX)).contains(id) && !used.contains(id));
        let id = own.unwrap_or_else(|| {
            while used.contains(&next) {
                next = next.saturating_add(1);
            }
            next
        });
        used.insert(id);
        c.id = Some(id);
        groups.insert(id, radio);
    });
    if !groups.is_empty() {
        let json = serde_json::to_string(&groups).map_err(|e| DocxError::Xml(e.to_string()))?;
        crate::fit::put_part(doc, &OWN, &json);
    }
    Ok(())
}

/// Put the groups back on the check boxes of a document just read.
pub(crate) fn take(doc: &mut Document) {
    let parse = |json: &str| serde_json::from_str::<BTreeMap<i64, RadioState>>(json).ok();
    let Some(mut groups) = crate::fit::take_part(doc, &OWN, parse) else { return };
    each(doc, &mut |c| {
        if matches!(c.kind, ControlKind::CheckBox { .. })
            && let Some(radio) = c.id.and_then(|id| groups.remove(&id))
        {
            c.radio = Some(radio);
        }
    });
}
