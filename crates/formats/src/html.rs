//! HTML documents, read and written by `craft-html` (tag soup, style sheets, tables, ruby,
//! MathML), with Doc4Me's framesets and its fonts.

use craft_html::{Lexer, Token, unescape_attr};
use doc4me_doc::section::SectionProps;
use doc4me_doc::{Document, HtmlFrame, HtmlFrameScrolling, HtmlFrameset, Rgb};

use crate::model::{self, Flow};
use crate::shared::{from_shared, section_to_shared, to_shared};

mod picture_copy;
mod text_breaks;
pub use craft_html::doc::{ImageLoader, css_len_pt, decode_entity, esc, unescape};
pub use picture_copy::{has_text, is_named_picture};
pub use text_breaks::keep_text_breaks;

/// Decode HTML bytes: BOM, then UTF-8, then the `charset` named in the first 2 KB, else the legacy
/// encoding the bytes look like.
pub fn decode(b: &[u8]) -> String {
    if b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]) || b.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return crate::txt::decode(b);
    }
    let head = String::from_utf8_lossy(b.get(..b.len().min(2048)).unwrap_or(b)).to_ascii_lowercase();
    let latin = head.contains("charset=windows-1252") || head.contains("charset=iso-8859-1") || head.contains("charset=\"windows-1252\"");
    if !latin && let Ok(s) = std::str::from_utf8(b) {
        return s.to_string();
    }
    declared_charset(&head).and_then(|label| crate::txt::decode_as(b, label)).unwrap_or_else(|| crate::txt::decode(b))
}

/// The encoding a page's `<meta charset>` or `<meta http-equiv>` names, in its lower-case head
/// (the first bytes of a page saved in a legacy encoding are plain ASCII up to there).
fn declared_charset(head: &str) -> Option<&str> {
    let after = head.split_once("charset")?.1.trim_start().strip_prefix('=')?.trim_start().trim_start_matches(['"', '\'']);
    let end = after.find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))).unwrap_or(after.len());
    after.get(..end).filter(|l| !l.is_empty())
}

/// Read `html` (pasted text, a fragment): what it doesn't format takes the document's own look.
pub fn import(html: &str) -> Document {
    import_with(html, &|_| None)
}

/// [`import`], loading pictures that aren't `data:` URIs through `images`.
pub fn import_with(html: &str, images: ImageLoader<'_>) -> Document {
    finish(html, craft_html::doc::import_with(html, images))
}

/// A web page opened as a document on `page`.
pub fn import_on(html: &str, images: ImageLoader<'_>, page: &SectionProps) -> Document {
    match section_to_shared(page) {
        Ok(page) => finish(html, craft_html::doc::import_on(html, images, &page)),
        Err(_) => import_with(html, images),
    }
}

/// The page's text as a flow (tests and callers that need no layout).
pub fn parse(html: &str) -> Flow {
    model::from_doc(&import(html))
}

fn finish(html: &str, shared: craft_wordmodel::Document) -> Document {
    // The two models hold the same things a page can say, so this doesn't fail; its text is kept
    // even if it should.
    let text = shared.plain_text(craft_wordmodel::StoryRef::Body);
    let mut doc = from_shared(shared).unwrap_or_else(|e| {
        log::warn!("html: {e}");
        Document::from_text(&text)
    });
    doc.settings.html_frameset = frameset_of(html);
    doc
}

/// The properties and frame targets of a legacy frameset page. Its frames' pages aren't loaded;
/// the `noframes` text is the document.
fn frameset_of(html: &str) -> Option<HtmlFrameset> {
    // Most pages have none: look before reading every tag.
    if !html.as_bytes().windows(9).any(|w| w.eq_ignore_ascii_case(b"<frameset")) {
        return None;
    }
    let mut out: Option<HtmlFrameset> = None;
    let mut lx = Lexer::new(html);
    while let Some(t) = lx.next() {
        let Token::Start(tag) = t else { continue };
        let attr = |name: &str| tag.attrs.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| unescape_attr(v));
        let number = |name: &str, max: u16| attr(name).and_then(|v| v.trim().parse::<u16>().ok()).filter(|n| *n <= max);
        match tag.name.to_ascii_lowercase().as_str() {
            "frameset" if out.is_none() => {
                out = Some(HtmlFrameset {
                    rows: attr("rows").and_then(|v| HtmlFrameset::clean_tracks(&v)),
                    cols: attr("cols").and_then(|v| HtmlFrameset::clean_tracks(&v)),
                    border: number("border", 100),
                    frame_border: attr("frameborder").and_then(|v| match v.trim().to_ascii_lowercase().as_str() {
                        "0" | "no" | "false" => Some(false),
                        "1" | "yes" | "true" => Some(true),
                        _ => None,
                    }),
                    spacing: number("framespacing", 100),
                    border_color: attr("bordercolor").and_then(|v| Rgb::parse(&v)),
                    frames: Vec::new(),
                });
            }
            "frame" => {
                if let Some(frameset) = &mut out
                    && frameset.frames.len() < doc4me_doc::MAX_HTML_FRAMES
                {
                    frameset.frames.push(HtmlFrame {
                        src: attr("src").unwrap_or_default(),
                        name: attr("name"),
                        scrolling: attr("scrolling").and_then(|v| HtmlFrameScrolling::parse(&v)),
                        margin_width: number("marginwidth", 1000),
                        margin_height: number("marginheight", 1000),
                        no_resize: tag.attrs.iter().any(|(n, _)| n.eq_ignore_ascii_case("noresize")),
                    });
                }
            }
            // Raw text: markup in a script is no markup.
            n @ ("script" | "style" | "textarea") => {
                lx.raw_content(n);
            }
            _ => {}
        }
    }
    if let Some(f) = &mut out {
        f.sanitize();
    }
    out
}

/// The fonts a page opens in elsewhere, Thai ones first: `craft-html` names only Latin ones.
const PAGE_FONTS: &str = "body{font-family:Sarabun,'TH Sarabun New',Aptos,Calibri,'Segoe UI',Tahoma,Arial,sans-serif;";

/// `doc` as a web page.
pub fn export(doc: &Document) -> Result<String, String> {
    let page = craft_html::doc::export(&to_shared(doc)?);
    // The head is ours to name; the text after it is left alone.
    let (head, body) = page.split_once("</head>").unwrap_or(("", &page));
    let mut out = head
        .replace("content=\"WordCraft\"", "content=\"Doc4Me\"")
        .replace("body{font-family:Aptos,Calibri,'Segoe UI',Arial,sans-serif;", PAGE_FONTS)
        // A code line's own shading is written on it; one without any reads back without any.
        .replace("pre{background:#f5f5f5;", "pre{");
    out.push_str("</head>");
    match &doc.settings.html_frameset {
        Some(f) => {
            let text = body.trim_start().strip_prefix("<body>\n").unwrap_or(body);
            let text = text.trim_end().strip_suffix("</html>").unwrap_or(text).trim_end().strip_suffix("</body>").unwrap_or(text);
            out.push('\n');
            frameset_html(f, &mut out);
            out.push_str("<noframes><body>\n");
            out.push_str(text);
            out.push_str("</body></noframes>\n</html>\n");
        }
        None => out.push_str(body),
    }
    Ok(out)
}

fn frameset_html(frameset: &HtmlFrameset, out: &mut String) {
    let mut frameset = frameset.clone();
    frameset.sanitize();
    out.push_str("<frameset");
    if let Some(rows) = &frameset.rows {
        out.push_str(&format!(" rows=\"{}\"", esc(rows)));
    }
    if let Some(cols) = &frameset.cols {
        out.push_str(&format!(" cols=\"{}\"", esc(cols)));
    }
    if let Some(border) = frameset.border {
        out.push_str(&format!(" border=\"{border}\""));
    }
    if let Some(frame_border) = frameset.frame_border {
        out.push_str(&format!(" frameborder=\"{}\"", u8::from(frame_border)));
    }
    if let Some(spacing) = frameset.spacing {
        out.push_str(&format!(" framespacing=\"{spacing}\""));
    }
    if let Some(color) = frameset.border_color {
        out.push_str(&format!(" bordercolor=\"#{}\"", color.hex()));
    }
    out.push_str(">\n");
    for frame in &frameset.frames {
        out.push_str(&format!("<frame src=\"{}\"", esc(&frame.src)));
        if let Some(name) = &frame.name {
            out.push_str(&format!(" name=\"{}\"", esc(name)));
        }
        if let Some(scrolling) = frame.scrolling {
            out.push_str(&format!(" scrolling=\"{}\"", scrolling.as_str()));
        }
        if let Some(margin) = frame.margin_width {
            out.push_str(&format!(" marginwidth=\"{margin}\""));
        }
        if let Some(margin) = frame.margin_height {
            out.push_str(&format!(" marginheight=\"{margin}\""));
        }
        if frame.no_resize {
            out.push_str(" noresize");
        }
        out.push_str(">\n");
    }
    out.push_str("</frameset>\n");
}

#[cfg(test)]
#[path = "html_tests.rs"]
mod tests;
