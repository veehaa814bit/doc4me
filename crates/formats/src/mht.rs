//! Single-file web pages (`.mht`, `.mhtml`): a MIME message (RFC 2045, 2046, 2557) holding a page
//! and the pictures it names. Read only.

use doc4me_doc::Document;
use doc4me_doc::section::SectionProps;
use std::sync::Arc;

/// Most parts one message may hold, and how deep multiparts may nest.
const MAX_PARTS: usize = 4_096;
const MAX_DEPTH: usize = 8;
/// Picture bytes one page may load, counting every `img` that names a part.
const PICTURE_BUDGET: usize = 1 << 28;

/// Does `bytes` look like a MIME message (an `.mht` file)?
pub fn is_mht(bytes: &[u8]) -> bool {
    let head = String::from_utf8_lossy(bytes.get(..bytes.len().min(4096)).unwrap_or(bytes)).to_ascii_lowercase();
    head.starts_with("mime-version:") || head.starts_with("content-type: multipart/") || head.contains("\ncontent-type: multipart/related")
}

/// One leaf of the message, still encoded.
struct Part<'a> {
    media: String,
    charset: Option<String>,
    encoding: String,
    location: String,
    id: String,
    body: &'a [u8],
}

impl Part<'_> {
    fn is_page(&self) -> bool {
        matches!(self.media.as_str(), "text/html" | "application/xhtml+xml")
    }

    fn decoded(&self) -> Vec<u8> {
        match self.encoding.as_str() {
            "base64" => base64(self.body),
            "quoted-printable" => quoted_printable(self.body),
            _ => self.body.to_vec(),
        }
    }
}

/// The line starting at `at` without its line end, and where the next one starts.
fn line(b: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let rest = b.get(at..).filter(|r| !r.is_empty())?;
    let n = rest.iter().position(|c| *c == b'\n').unwrap_or(rest.len());
    let text = rest.get(..n).unwrap_or(rest);
    Some((text.strip_suffix(b"\r").unwrap_or(text), at + (n + 1).min(rest.len())))
}

/// The headers (names in lower case, folded lines joined) and the body after them.
fn headers(b: &[u8]) -> (Vec<(String, String)>, &[u8]) {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while let Some((l, next)) = line(b, at) {
        at = next;
        if l.is_empty() {
            break;
        }
        let l = String::from_utf8_lossy(l);
        if l.starts_with([' ', '\t']) {
            if let Some((_, v)) = out.last_mut() {
                v.push(' ');
                v.push_str(l.trim());
            }
        } else if let Some((k, v)) = l.split_once(':')
            && out.len() < 256
        {
            out.push((k.trim().to_ascii_lowercase(), v.trim().to_string()));
        }
    }
    (out, b.get(at..).unwrap_or_default())
}

/// A header parameter (`boundary`, `charset`), its quotes taken off.
fn param(value: &str, name: &str) -> Option<String> {
    let mut rest = value;
    while let Some(i) = rest.find(';') {
        rest = rest.get(i + 1..)?.trim_start();
        let (k, v) = rest.split_once('=')?;
        let v = v.trim_start();
        let (text, after) = match v.strip_prefix('"') {
            Some(q) => q.split_once('"')?,
            None => v.split_at(v.find(';').unwrap_or(v.len())),
        };
        if k.trim().eq_ignore_ascii_case(name) {
            return Some(text.trim().to_string());
        }
        rest = after;
    }
    None
}

fn collect<'a>(b: &'a [u8], depth: usize, out: &mut Vec<Part<'a>>) {
    if out.len() >= MAX_PARTS {
        return;
    }
    let (heads, body) = headers(b);
    let get = |k: &str| heads.iter().find(|(n, _)| n == k).map_or("", |(_, v)| v.as_str());
    let kind = get("content-type");
    let media = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    if media.starts_with("multipart/")
        && depth < MAX_DEPTH
        && let Some(boundary) = param(kind, "boundary").filter(|b| !b.is_empty())
    {
        let mark = format!("--{boundary}").into_bytes();
        let (mut at, mut start) = (0, None);
        while let Some((l, next)) = line(body, at) {
            if let Some(tail) = l.strip_prefix(mark.as_slice())
                && (tail.trim_ascii().is_empty() || tail.starts_with(b"--"))
            {
                if let Some(from) = start.take() {
                    collect(body.get(from..at).unwrap_or_default(), depth + 1, out);
                }
                if tail.starts_with(b"--") {
                    return;
                }
                start = Some(next);
            }
            at = next;
        }
        // A file cut short: its last part ends where the file does.
        if let Some(from) = start {
            collect(body.get(from..).unwrap_or_default(), depth + 1, out);
        }
        return;
    }
    out.push(Part {
        media,
        charset: param(kind, "charset"),
        encoding: get("content-transfer-encoding").to_ascii_lowercase(),
        location: get("content-location").to_string(),
        id: get("content-id").trim_matches(['<', '>']).to_string(),
        body,
    });
}

fn base64(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0u32);
    for &c in b {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        acc = (acc << 6 | u32::from(v)) & 0xFF_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits & 0xFF) as u8);
        }
    }
    out
}

fn quoted_printable(b: &[u8]) -> Vec<u8> {
    let hex = |c: Option<&u8>| c.and_then(|c| char::from(*c).to_digit(16));
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while let Some(&c) = b.get(i) {
        i += 1;
        if c != b'=' {
            out.push(c);
        } else if let (Some(h), Some(l)) = (hex(b.get(i)), hex(b.get(i + 1))) {
            out.push((h * 16 + l) as u8);
            i += 2;
        } else if b.get(i..).is_some_and(|r| r.starts_with(b"\r\n")) {
            i += 2;
        } else if b.get(i) == Some(&b'\n') {
            i += 1;
        } else {
            out.push(c);
        }
    }
    out
}

/// `src` as an absolute address, against the page's own when it is relative.
fn resolve(src: &str, base: &str) -> String {
    if src.split_once(':').is_some_and(|(scheme, _)| !scheme.is_empty() && !scheme.contains(['/', '?', '#'])) {
        return src.to_string();
    }
    let folder = base.rfind('/').and_then(|i| base.get(..=i)).unwrap_or("");
    let mut src = src;
    while let Some(rest) = src.strip_prefix("./") {
        src = rest;
    }
    format!("{folder}{src}")
}

/// Import a single-file web page onto `page`: the page itself, with the pictures it names from
/// the same file. Nothing is loaded from anywhere else.
pub fn import_on(bytes: &[u8], page: &SectionProps) -> Document {
    let mut parts = Vec::new();
    collect(bytes, 0, &mut parts);
    let Some(root) = parts.iter().find(|p| p.is_page()) else {
        let text = parts.iter().find(|p| p.media.is_empty() || p.media == "text/plain").map(Part::decoded).unwrap_or_default();
        return crate::txt::import_on(&text, page);
    };
    let body = root.decoded();
    let html = root
        .charset
        .as_deref()
        .and_then(|c| if body.is_ascii() { None } else { crate::txt::decode_as(&body, c) })
        .unwrap_or_else(|| crate::html::decode(&body));
    let left = std::cell::Cell::new(PICTURE_BUDGET);
    let loaded = std::cell::RefCell::new(std::collections::HashMap::<usize, Arc<Vec<u8>>>::new());
    let load = |src: &str| {
        let src = src.trim();
        let full = resolve(src, &root.location);
        let at = match src.get(..4).filter(|s| s.eq_ignore_ascii_case("cid:")).and_then(|_| src.get(4..)) {
            Some(id) => parts.iter().position(|p| !p.id.is_empty() && p.id == id),
            None => parts
                .iter()
                .position(|p| !p.location.is_empty() && (p.location == src || p.location == full || resolve(&p.location, &root.location) == full)),
        }?;
        let part = parts.get(at).filter(|p| !p.is_page())?;
        left.set(left.get().checked_sub(part.body.len())?);
        Some(loaded.borrow_mut().entry(at).or_insert_with(|| Arc::new(part.decoded())).clone())
    };
    crate::html::import_on(&html, &load, page)
}

#[cfg(test)]
mod tests {
    use super::*;
    use doc4me_doc::{InlineObject, StoryRef};

    const PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==";

    fn message(nl: &str) -> String {
        [
            "MIME-Version: 1.0",
            "Content-Type: multipart/related;",
            "\tboundary=\"--=_b; 1\"; type=\"text/html\"",
            "",
            "preamble",
            "----=_b; 1",
            "Content-Type: text/html; charset=\"windows-874\"",
            "Content-Transfer-Encoding: quoted-printable",
            "Content-Location: file:///C:/r/page.htm",
            "",
            "<p>=CA=C7=D1=CA=B4=D5 re=",
            "port <img src=3D\"files/a.png\"><img src=3D\"cid:two\"><img src=3D\"http://x.example/none.png\"></p>",
            "----=_b; 1",
            "Content-Type: image/png",
            "Content-Transfer-Encoding: base64",
            "Content-Location: file:///C:/r/files/a.png",
            "",
            PNG,
            "----=_b; 1",
            "Content-Type: image/png",
            "Content-ID: <two>",
            "Content-Transfer-Encoding: base64",
            "",
            PNG,
            "----=_b; 1--",
            "",
        ]
        .join(nl)
    }

    #[test]
    fn a_single_file_web_page_opens_with_its_text_and_its_own_pictures() {
        for nl in ["\r\n", "\n"] {
            let m = message(nl);
            assert!(is_mht(m.as_bytes()));
            let d = import_on(m.as_bytes(), &SectionProps::default());
            let text = d.plain_text(StoryRef::Body);
            assert!(text.contains("สวัสดี report"), "{text:?}");
            let pictures =
                d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| &p.objects).filter(|o| matches!(o, InlineObject::Image { .. })).count();
            assert_eq!(pictures, 2);
        }
    }

    #[test]
    fn damaged_messages_never_panic() {
        let m = message("\r\n");
        for n in (0..m.len()).step_by(3) {
            if let Some(cut) = m.as_bytes().get(..n) {
                let _ = import_on(cut, &SectionProps::default());
            }
        }
        let mut nested = String::new();
        for _ in 0..2_000 {
            nested.push_str("Content-Type: multipart/related; boundary=x\n\n--x\n");
        }
        let _ = import_on(nested.as_bytes(), &SectionProps::default());
        for junk in
            ["Content-Type: multipart/related; boundary=\n\n", "Content-Type: multipart/related; boundary=\"\n\n--\"", "=\n==\n=4", ":::\n\n", ""]
        {
            let _ = import_on(junk.as_bytes(), &SectionProps::default());
        }
    }
}
