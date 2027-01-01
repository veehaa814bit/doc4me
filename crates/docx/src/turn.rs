//! Which sections hold a page turned on its own (Rotate This Page), in a custom XML part of the
//! package: turning the page back takes its section breaks out again. To Word they are ordinary
//! sections. Ignored when another program has changed the sections since.

use doc4me_doc::Document;
use doc4me_doc::section::TurnBreak;

use crate::DocxError;
use crate::fit::OwnPart;

const OWN: OwnPart = OwnPart { part: "customXml/doc4meTurn.xml", root: "doc4meTurn", ns: "urn:doc4me:turn", kind: "doc4me-turn-v1" };

/// A section: landscape, turned, the break it starts with.
type Row = (bool, bool, Option<TurnBreak>);

pub(crate) fn any(doc: &Document) -> bool {
    doc.sections().iter().any(|(_, s)| s.turned || s.turn_break.is_some())
}

pub(crate) fn put(doc: &mut Document) -> Result<(), DocxError> {
    if any(doc) {
        let rows: Vec<Row> = doc.sections().iter().map(|(_, s)| (s.landscape, s.turned, s.turn_break)).collect();
        let json = serde_json::to_string(&rows).map_err(|e| DocxError::Xml(e.to_string()))?;
        crate::fit::put_part(doc, &OWN, &json);
    }
    Ok(())
}

pub(crate) fn take(doc: &mut Document) {
    let Some(rows) = crate::fit::take_part(doc, &OWN, |json| serde_json::from_str::<Vec<Row>>(json).ok()) else { return };
    let sections: Vec<(usize, bool)> = doc.sections().iter().map(|(end, s)| (*end, s.landscape)).collect();
    if sections.len() != rows.len() || sections.iter().zip(&rows).any(|((_, landscape), row)| *landscape != row.0) {
        return;
    }
    for ((end, _), (_, turned, kind)) in sections.into_iter().zip(rows) {
        if turned || kind.is_some() {
            let s = doc.section_mut(end);
            (s.turned, s.turn_break) = (turned, kind);
        }
    }
}
