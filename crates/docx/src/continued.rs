//! Which tables say their caption again on each further page, in a custom XML part of the package:
//! the file format has nothing for it. Ignored when another program has added or removed tables.

use std::sync::Arc;

use doc4me_doc::{Block, Document};

use crate::DocxError;
use crate::fit::OwnPart;

const OWN: OwnPart =
    OwnPart { part: "customXml/doc4meContinued.xml", root: "doc4meContinued", ns: "urn:doc4me:continued", kind: "doc4me-continued-v1" };

/// The longest words kept from a file.
const MAX_CHARS: usize = 200;

/// Every table of the body in order: the words after its repeated caption, when it repeats it.
fn words(doc: &Document) -> Vec<Option<String>> {
    doc.body.iter().filter_map(|b| b.as_table()).map(|t| t.props.continued_caption.clone()).collect()
}

pub(crate) fn any(doc: &Document) -> bool {
    doc.body.iter().filter_map(|b| b.as_table()).any(|t| t.props.continued_caption.is_some())
}

pub(crate) fn put(doc: &mut Document) -> Result<(), DocxError> {
    if any(doc) {
        let json = serde_json::to_string(&words(doc)).map_err(|e| DocxError::Xml(e.to_string()))?;
        crate::fit::put_part(doc, &OWN, &json);
    }
    Ok(())
}

pub(crate) fn take(doc: &mut Document) {
    let Some(rows) = crate::fit::take_part(doc, &OWN, |json| serde_json::from_str::<Vec<Option<String>>>(json).ok()) else { return };
    let tables: Vec<usize> = doc.body.iter().enumerate().filter(|(_, b)| b.as_table().is_some()).map(|(i, _)| i).collect();
    if tables.len() != rows.len() {
        return;
    }
    for (i, words) in tables.into_iter().zip(rows) {
        if let Some(words) = words
            && let Some(Block::Table(t)) = doc.body.get_mut(i).map(Arc::make_mut)
        {
            t.props.continued_caption = Some(words.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect());
        }
    }
}
