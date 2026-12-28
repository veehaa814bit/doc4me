//! Zip archives for the fixtures.
#![allow(dead_code)]
use std::io::{Cursor, Write};
pub enum Compression {
    Stored,
    Deflated,
}
pub struct Writer(zip::ZipWriter<Cursor<Vec<u8>>>);
impl Writer {
    pub fn new() -> Self {
        Writer(zip::ZipWriter::new(Cursor::new(Vec::new())))
    }
    pub fn add(&mut self, name: &str, bytes: &[u8], how: Compression) -> zip::result::ZipResult<()> {
        let method = match how {
            Compression::Stored => zip::CompressionMethod::Stored,
            Compression::Deflated => zip::CompressionMethod::Deflated,
        };
        self.0.start_file(name, zip::write::SimpleFileOptions::default().compression_method(method))?;
        Ok(self.0.write_all(bytes)?)
    }
    pub fn finish(self) -> zip::result::ZipResult<Vec<u8>> {
        Ok(self.0.finish()?.into_inner())
    }
}
