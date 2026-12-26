//! Rich Text Format (`.rtf`) import and export via `craft-rtf`.

use doc4me_doc::Document;

use crate::shared::{from_shared, to_shared};

pub fn import(bytes: &[u8]) -> Result<Document, String> {
    let shared = craft_rtf::doc::import(bytes)?;
    from_shared(shared)
}

/// The document's text as a flow (tests and callers that need no layout).
pub fn parse(bytes: &[u8]) -> Result<crate::model::Flow, String> {
    Ok(crate::model::from_doc(&import(bytes)?))
}

pub fn export(doc: &Document) -> Result<String, String> {
    Ok(craft_rtf::doc::export(&to_shared(doc)?))
}

#[cfg(test)]
#[path = "rtf_tests.rs"]
mod tests;
