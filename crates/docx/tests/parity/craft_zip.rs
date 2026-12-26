//! `craft_zip` as the tests use it, over the `zip` crate.
#![allow(dead_code)]
use std::io::{Read, Write};
#[derive(Clone, Copy)]
pub enum Compression {
    Deflated,
    Stored,
}
pub struct Limits {
    pub max_entries: usize,
    pub max_total_bytes: u64,
}
pub struct Writer(zip::ZipWriter<std::io::Cursor<Vec<u8>>>);
impl Writer {
    pub fn new() -> Self {
        Writer(zip::ZipWriter::new(std::io::Cursor::new(Vec::new())))
    }
    pub fn add(&mut self, n: &str, b: &[u8], c: Compression) -> Result<(), String> {
        let o = zip::write::SimpleFileOptions::default().compression_method(match c {
            Compression::Deflated => zip::CompressionMethod::Deflated,
            Compression::Stored => zip::CompressionMethod::Stored,
        });
        self.0.start_file(n, o).map_err(|e| e.to_string())?;
        self.0.write_all(b).map_err(|e| e.to_string())
    }
    pub fn finish(self) -> Result<Vec<u8>, String> {
        self.0.finish().map(|c| c.into_inner()).map_err(|e| e.to_string())
    }
}
pub struct Archive<'a>(zip::ZipArchive<std::io::Cursor<&'a [u8]>>);
impl<'a> Archive<'a> {
    pub fn open(b: &'a [u8], _: Limits) -> Result<Self, String> {
        zip::ZipArchive::new(std::io::Cursor::new(b)).map(Archive).map_err(|e| e.to_string())
    }
    pub fn read(&mut self, n: &str, _: u64) -> Result<Option<Vec<u8>>, String> {
        let Ok(mut f) = self.0.by_name(n) else { return Ok(None) };
        let mut v = Vec::new();
        f.read_to_end(&mut v).map_err(|e| e.to_string())?;
        Ok(Some(v))
    }
    pub fn contains(&self, n: &str) -> bool {
        self.names().any(|x| x == n)
    }
    pub fn names(&self) -> impl Iterator<Item = std::borrow::Cow<'_, str>> {
        self.0.file_names().filter_map(Result::ok)
    }
}
