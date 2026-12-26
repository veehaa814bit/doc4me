//! The text of an RTF file: `\uN` with its fallback characters, and 8-bit text in a code page.

use crate::codepage::{code_page_byte, multibyte_encoding_name};

fn multibyte(code_page: u16) -> Option<&'static encoding_rs::Encoding> {
    encoding_rs::Encoding::for_label(multibyte_encoding_name(code_page)?.as_bytes())
}

/// Decodes the text tokens of one RTF file into `String`s the caller supplies.
///
/// The caller says which code page applies to each piece of 8-bit text (the current font's,
/// else the default font's, else the document's) and how many fallback characters follow a
/// `\uN` (`\ucN`, 1 when not set).
///
/// - `\uN` is one UTF-16 code unit in the signed/unsigned 16-bit range. A high surrogate pairs
///   only with a low surrogate in the very next `\u`; unmatched surrogates and out-of-range
///   values are dropped, matching the historical DesignCraft reader.
/// - After a `\uN`, the next `\ucN` characters are its fallback and are skipped: a text byte,
///   a `\'hh`, a control word and a control symbol each count as one ([`TextDecoder::skip`]).
///   The skipping ends with the group ([`TextDecoder::group`]).
/// - A single-byte code page maps each byte. A multibyte one (932, 936, 949, 950) streams
///   through one decoder, so a lead byte and its trail byte decode together even when a
///   `\'hh`, a text run or a formatting word falls between them, and a run that happens to
///   start `EF BB BF` is not taken for a UTF-8 byte order mark. A lead byte without its trail
///   byte reads as U+FFFD.
#[derive(Default)]
pub struct TextDecoder {
    skip: usize,
    high: Option<u16>,
    mb: Option<encoding_rs::Decoder>,
    mb_cp: u16,
}

impl TextDecoder {
    pub fn new() -> TextDecoder {
        TextDecoder::default()
    }

    /// A held high surrogate that nothing paired with.
    fn flush_high(&mut self) {
        self.high = None;
    }

    /// `\uN` with `uc` fallback characters to skip after it.
    pub fn unicode(&mut self, param: i32, uc: usize, out: &mut String) {
        self.finish_multibyte(out);
        if !(-32_768..=65_535).contains(&param) {
            self.skip = uc;
            return;
        }
        let u = i64::from(param).rem_euclid(65_536) as u16;
        if (0xD800..0xDC00).contains(&u) {
            self.flush_high();
            self.high = Some(u);
        } else {
            match self.high.take() {
                Some(h) if (0xDC00..0xE000).contains(&u) => {
                    if let Some(c) = char::decode_utf16([h, u]).next().and_then(Result::ok) {
                        out.push(c);
                    }
                }
                Some(_) | None if (0xDC00..0xE000).contains(&u) => {}
                Some(_) | None => {
                    if let Some(c) = char::from_u32(u32::from(u)) {
                        out.push(c);
                    }
                }
            }
        }
        self.skip = uc;
    }

    /// Is the control word or symbol just read a fallback character of the last `\uN`? Then it
    /// is used up and the caller ignores it.
    pub fn skip(&mut self) -> bool {
        let skipped = self.skip > 0;
        self.skip = self.skip.saturating_sub(1);
        skipped
    }

    /// A character a control word or symbol stands for (`\emdash`, `\~`).
    pub fn char(&mut self, c: char, out: &mut String) {
        self.finish_multibyte(out);
        self.flush_high();
        out.push(c);
    }

    /// `\'hh`: one byte in `code_page`.
    pub fn byte(&mut self, b: u8, code_page: u16, out: &mut String) {
        if !self.skip() {
            self.decode(&[b], code_page, out);
        }
    }

    /// A run of text bytes in `code_page`.
    pub fn bytes(&mut self, chunk: &[u8], code_page: u16, out: &mut String) {
        let skip = self.skip.min(chunk.len());
        self.skip -= skip;
        let chunk = chunk.get(skip..).unwrap_or_default();
        if !chunk.is_empty() {
            self.decode(chunk, code_page, out);
        }
    }

    fn decode(&mut self, chunk: &[u8], cp: u16, out: &mut String) {
        self.flush_high();
        if self.mb.is_none() && chunk.is_ascii() {
            // ASCII is itself in every code page here; with no lead byte pending, as it is.
            out.push_str(std::str::from_utf8(chunk).unwrap_or_default());
            return;
        }
        let Some(encoding) = multibyte(cp) else {
            self.finish_multibyte(out);
            out.extend(chunk.iter().map(|b| code_page_byte(cp, *b)));
            return;
        };
        // A code page switch ends the previous run before the new decoder starts.
        if self.mb_cp != cp {
            self.finish_multibyte(out);
        }
        self.mb_cp = cp;
        let decoder = self.mb.get_or_insert_with(|| encoding.new_decoder_without_bom_handling());
        let mut rest = chunk;
        loop {
            out.reserve(rest.len().saturating_mul(3).saturating_add(16));
            let (result, read, _) = decoder.decode_to_string(rest, out, false);
            rest = rest.get(read..).unwrap_or_default();
            if !matches!(result, encoding_rs::CoderResult::OutputFull) {
                break;
            }
        }
    }

    /// Ends the current multibyte run: a lead byte still waiting for its trail byte becomes
    /// U+FFFD.
    fn finish_multibyte(&mut self, out: &mut String) {
        if let Some(mut decoder) = self.mb.take() {
            out.reserve(16);
            let _ = decoder.decode_to_string(&[], out, true);
        }
    }

    /// A group opened or closed: the fallback of a `\uN` ends with its group, and so does a
    /// multibyte run.
    pub fn group(&mut self, out: &mut String) {
        self.finish_multibyte(out);
        self.skip = 0;
    }

    /// The text ends here (a paragraph end, a cell end, the end of the file): nothing waits
    /// for a partner any longer.
    pub fn finish(&mut self, out: &mut String) {
        self.finish_multibyte(out);
        self.flush_high();
    }
}
