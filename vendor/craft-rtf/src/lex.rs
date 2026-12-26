//! The tokens of an RTF file. Nothing is interpreted here: a token is what the bytes say.

/// Is this an RTF file? Leading white space, then `{\rtf`.
pub fn is_rtf(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"{\\rtf")
}

/// One token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token<'a> {
    /// `{`
    Open,
    /// `}`
    Close,
    /// A control word: `\par`, `\fs24`, `\li-720`. The parameter is clamped into `i32`.
    Word { name: &'a str, param: Option<i32> },
    /// `\*`: the destination that follows may be ignored by a reader that does not know it.
    Star,
    /// `\'hh`: one byte of text in the current code page.
    Hex(u8),
    /// Any other control symbol, by the byte after the backslash: `\~`, `\-`, `\_`, `\\`,
    /// `\{`, `\}`, and `\` before a line end (which is `\par`).
    Symbol(u8),
    /// The data of `\binN`: the `N` bytes after the word's delimiter, as they are.
    Bin(&'a [u8]),
    /// A run of text bytes in the current code page: no `{`, `}`, `\`, line end or NUL.
    Text(&'a [u8]),
}

/// The tokens of `bytes`, in order. Never fails: a malformed escape is dropped and whatever
/// follows it is read as the structure it is.
///
/// - A control word is at most 32 letters and its parameter at most 10 digits; what follows is
///   text. A `-` starts a parameter only when a digit follows it.
/// - One space after a control word is its delimiter and not text.
/// - Line ends and NUL bytes between tokens are not tokens.
/// - `\'` without two hex digits gives no token: it and the hex digits it does have are
///   skipped, and a `}` or `\` after it is read as itself.
/// - A date word (`\revdttm`, `\revdttmdel`, `\crdate`, `\prdate`) holds a 32-bit pattern that
///   some writers put unsigned: it is read as that pattern, not clamped.
#[derive(Clone, Debug)]
pub struct Tokens<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Tokens<'a> {
    pub fn new(bytes: &'a [u8]) -> Tokens<'a> {
        Tokens { bytes, at: 0 }
    }

    /// The offset of the next token.
    pub fn offset(&self) -> usize {
        self.at
    }

    fn word(&mut self) -> Token<'a> {
        let b = self.bytes;
        let start = self.at + 1;
        let mut j = start;
        while b.get(j).is_some_and(u8::is_ascii_alphabetic) && j - start < 32 {
            j += 1;
        }
        let name = b.get(start..j).and_then(|w| std::str::from_utf8(w).ok()).unwrap_or("");
        let neg = b.get(j) == Some(&b'-');
        let digits = j + usize::from(neg);
        let mut k = digits;
        while b.get(k).is_some_and(u8::is_ascii_digit) && k - digits < 10 {
            k += 1;
        }
        let param = if k > digits {
            // At most 10 digits, so it fits an i64.
            let v = b.get(digits..k).and_then(|d| std::str::from_utf8(d).ok()).and_then(|d| d.parse::<i64>().ok()).unwrap_or(0);
            let v = if neg { -v } else { v };
            let dttm = matches!(name, "revdttm" | "revdttmdel" | "crdate" | "prdate");
            let v = if dttm && v > i64::from(i32::MAX) && v <= i64::from(u32::MAX) { v - (1i64 << 32) } else { v };
            Some(v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
        } else {
            k = j;
            None
        };
        if b.get(k) == Some(&b' ') {
            k += 1;
        }
        self.at = k;
        if name == "bin" {
            let n = usize::try_from(param.unwrap_or(0)).unwrap_or(0);
            let end = k.saturating_add(n).min(b.len());
            self.at = end;
            return Token::Bin(b.get(k..end).unwrap_or_default());
        }
        Token::Word { name, param }
    }
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        let b = self.bytes;
        loop {
            let c = *b.get(self.at)?;
            match c {
                b'{' | b'}' => {
                    self.at += 1;
                    return Some(if c == b'{' { Token::Open } else { Token::Close });
                }
                b'\r' | b'\n' | 0 => self.at += 1,
                b'\\' => {
                    let n = *b.get(self.at + 1)?;
                    if n.is_ascii_alphabetic() {
                        return Some(self.word());
                    }
                    self.at += 2;
                    match n {
                        b'\'' => {
                            let hex = b.get(self.at..self.at + 2).filter(|h| h.iter().all(u8::is_ascii_hexdigit));
                            if let Some(v) = hex.and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                                self.at += 2;
                                return Some(Token::Hex(v));
                            }
                            // Malformed: skip the hex digits of a truncated pair, nothing else.
                            let mut n = 0;
                            while n < 2 && b.get(self.at).is_some_and(u8::is_ascii_hexdigit) {
                                self.at += 1;
                                n += 1;
                            }
                        }
                        b'*' => return Some(Token::Star),
                        b'\r' => return Some(Token::Symbol(b'\n')),
                        n => return Some(Token::Symbol(n)),
                    }
                }
                _ => {
                    let start = self.at;
                    while b.get(self.at).is_some_and(|c| !matches!(c, b'{' | b'}' | b'\\' | b'\r' | b'\n' | 0)) {
                        self.at += 1;
                    }
                    return Some(Token::Text(b.get(start..self.at).unwrap_or_default()));
                }
            }
        }
    }
}
