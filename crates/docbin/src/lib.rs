//! Doc4Me's reader for Word 97-2003 binary documents (`.doc`, [MS-DOC]) and Word 6.0/95 files.
//!
//! The file format itself is read by the shared `craft-doc-binary` (from craft-libs, MIT OR
//! Apache-2.0); this crate turns the shared model into Doc4Me's and keeps the read and password
//! API. Stories are converted a paragraph at a time and pictures are moved, not copied.
//!
//! [MS-DOC]: https://learn.microsoft.com/en-us/openspecs/office_file_formats/ms-doc/
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub use craft_doc_binary::DocbinError;
use doc4me_doc::Document;

/// Is this a Word 97-2003 file with a password?
pub fn is_encrypted(bytes: &[u8]) -> bool {
    craft_doc_binary::is_encrypted(bytes)
}

/// Read a `.doc` file into a [`Document`].
pub fn read(bytes: &[u8]) -> Result<Document, DocbinError> {
    read_with_password(bytes, None)
}

/// [`read`] for a file that may be password-protected (XOR obfuscation, RC4 or RC4 CryptoAPI).
/// The password is checked before anything is decrypted; a file without one ignores it.
pub fn read_with_password(bytes: &[u8], password: Option<&str>) -> Result<Document, DocbinError> {
    // A DIFAT that names sectors without end is refused before anything is built from it.
    doc4me_doc::cfb_guard::check(bytes).map_err(DocbinError::Container)?;
    let shared = craft_doc_binary::read_with_password(bytes, password)?;
    doc4me_formats::from_shared(shared).map_err(DocbinError::Malformed)
}

#[cfg(test)]
mod tests;
