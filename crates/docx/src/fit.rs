//! What Fit One Page has reduced so far, in a custom XML part of the package. It is Doc4Me's own
//! bookkeeping, so it stays out of the custom properties people see; Word keeps the part as it is.

use std::sync::Arc;

use doc4me_doc::graphic::EMBEDDED_PARTS;
use doc4me_doc::shrink::FitState;
use doc4me_doc::{Document, props::LineSpacing};

use crate::DocxError;
use crate::package::CUSTOM_XML_ROOTS;

/// Largest state read or written; a longer one is dropped.
const MAX_BYTES: usize = 4 << 20;

/// Put the document's state in as a kept part, for the writer.
pub(crate) fn put(doc: &mut Document) -> Result<(), DocxError> {
    let Some(fit) = doc.fit_state.take() else { return Ok(()) };
    let json = serde_json::to_string(&fit).map_err(|e| DocxError::Xml(e.to_string()))?;
    put_part(doc, &OWN, &json);
    Ok(())
}

/// Take the state out of the kept parts of a document just read.
pub(crate) fn take(doc: &mut Document) {
    if let Some(state) = take_part(doc, &OWN, |json| serde_json::from_str::<FitState>(json).ok().filter(sane)) {
        doc.fit_state = Some(state);
    }
}

const OWN: OwnPart = OwnPart { part: "customXml/doc4meFit.xml", root: "doc4meFit", ns: "urn:doc4me:fit", kind: "doc4me-fit-v1" };

/// A custom XML part Doc4Me keeps bookkeeping of its own in, as JSON.
pub(crate) struct OwnPart {
    pub part: &'static str,
    pub root: &'static str,
    pub ns: &'static str,
    pub kind: &'static str,
}

/// Add `json` as the kept part `own`, for the writer. One over the limit is left out.
pub(crate) fn put_part(doc: &mut Document, own: &OwnPart, json: &str) {
    if json.len() > MAX_BYTES {
        return;
    }
    let OwnPart { part, root, ns, kind } = own;
    let xml = format!(r#"<?xml version="1.0" encoding="UTF-8"?><{root} xmlns="{ns}" kind="{kind}">{}</{root}>"#, crate::xml::esc(json));
    doc.passthrough.insert(part.to_string(), Arc::new(xml.into_bytes()));
    let mut add = |key: &str, line: String| {
        let mut text = doc.passthrough.get(key).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
        if !text.lines().any(|l| l == line) {
            text = format!("{line}\n{text}");
        }
        doc.passthrough.insert(key.into(), Arc::new(text.into_bytes()));
    };
    add(EMBEDDED_PARTS, format!("P\t{part}\tapplication/xml"));
    add(CUSTOM_XML_ROOTS, format!("D\t{}\t{part}", crate::package::rt::CUSTOM_XML));
}

/// Take the part `own` out of the kept parts of a document just read, when `parse` accepts what
/// it holds. The part is known by its content: a writer may have renamed it.
pub(crate) fn take_part<T>(doc: &mut Document, own: &OwnPart, parse: impl Fn(&str) -> Option<T>) -> Option<T> {
    let ours = |bytes: &[u8]| -> Option<T> {
        if bytes.len() > MAX_BYTES * 2 || !bytes.windows(own.kind.len()).any(|w| w == own.kind.as_bytes()) {
            return None;
        }
        let root = crate::xml::parse(bytes).ok()?;
        if root.local() != own.root || root.attr("kind") != Some(own.kind) {
            return None;
        }
        parse(&root.text())
    };
    let (name, value) = doc
        .passthrough
        .iter()
        .filter(|(name, _)| name.to_ascii_lowercase().starts_with("customxml/"))
        .find_map(|(name, bytes)| Some((name.clone(), ours(bytes)?)))?;
    // Its lines in the kept-part lists go too, so saving again lists it once.
    doc.passthrough.remove(&name);
    for key in [EMBEDDED_PARTS, CUSTOM_XML_ROOTS] {
        let Some(old) = doc.passthrough.get(key) else { continue };
        let text = String::from_utf8_lossy(old);
        let left: String = text.lines().filter(|l| !l.split('\t').any(|f| f == name)).map(|l| format!("{l}\n")).collect();
        if left.is_empty() {
            doc.passthrough.remove(key);
        } else {
            doc.passthrough.insert(key.into(), Arc::new(left.into_bytes()));
        }
    }
    Some(value)
}

/// Numbers a file may hold: finite, and within what a fit can reduce.
fn sane(fit: &FitState) -> bool {
    let line = |l: &LineSpacing| match l {
        LineSpacing::Multiple(n) | LineSpacing::AtLeast(n) | LineSpacing::Exactly(n) => n.is_finite(),
    };
    (0.0..=20.0).contains(&fit.cum_delta)
        && (0.1..=1.0).contains(&fit.cum_space)
        && [&fit.reduced_font_sizes, &fit.reduced_paragraph_spacings, &fit.original_font_sizes, &fit.original_paragraph_spacings]
            .into_iter()
            .flatten()
            .chain(fit.original_font_locations.values())
            .chain(fit.original_paragraph_spacing_locations.values())
            .all(|n| n.is_finite())
        && fit.reduced_line_spacings.iter().chain(&fit.original_line_spacings).chain(fit.original_line_spacing_locations.values()).all(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_survives_saving_twice_and_shows_nowhere() {
        let mut doc = Document::from_text("Alpha\nไทย");
        let state = FitState { cum_delta: 1.0, cum_space: 0.94, original_font_sizes: vec![12.0], ..Default::default() };
        doc.fit_state = Some(state.clone());
        for _ in 0..2 {
            doc = crate::read(&crate::write(&doc).unwrap()).unwrap();
            assert_eq!(doc.fit_state.as_ref(), Some(&state));
            assert!(doc.custom_props.is_empty() && doc.passthrough.keys().all(|k| !k.to_lowercase().contains("fit")), "{:?}", doc.passthrough.keys());
        }
        // Junk numbers are not taken.
        doc.fit_state = Some(FitState { cum_delta: 1e9, ..state });
        assert_eq!(crate::read(&crate::write(&doc).unwrap()).unwrap().fit_state, None);
    }
}
