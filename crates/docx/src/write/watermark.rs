//! The document's watermark (Design › Watermark) as a VML text shape in the headers (ECMA-376
//! Part 4, VML: `shape`, `shapetype`, `path`, `textpath`, `fill`), which is how a WordprocessingML
//! consumer draws text behind every page. [`read`] maps our own shapes back; other programs'
//! watermarks stay the text boxes the reader makes of them.

use doc4me_doc::{Block, Document, PartKind, SectionProps, Watermark, para_block};

use crate::xml::{El, esc};

/// The shape type the watermark shape uses: two straight subpaths, the box's top and bottom
/// edges, between which the `v:textpath` text is stretched to fit the shape (`fitshape`).
const SHAPETYPE_ID: &str = "_x0000_t136";
const SHAPETYPE_PATH: &str = "m0,0l21600,0m0,21600l21600,21600e";

/// The start of the shape's id. Word finds the watermarks it can remove by the first part.
const ID: &str = "PowerPlusWaterMarkObjectDoc4Me";
/// Follows [`ID`] in a header written only to hold the watermark; it is dropped when read.
const ONLY: &str = "Only";

/// Follows [`ID`] and [`ONLY`] when the box is the one a file gave the text, not the one the page
/// gives: it is read back, so a watermark opened from another program keeps its size.
const SIZED: &str = "Sized";

const MAX_CHARS: usize = 200;

/// The watermark's text as written, `None` when there is nothing to write.
fn text(wm: &Watermark) -> Option<String> {
    let t: String = wm.text.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect();
    (!t.trim().is_empty()).then_some(t)
}

/// `doc` with a header on every page its watermark must reach, and the id of the blank header added
/// for that. `None` when the document has no watermark, or no page lacks a header.
pub(super) fn with_headers(doc: &Document) -> Option<(Document, u32)> {
    text(doc.settings.watermark.as_ref()?)?;
    let even = doc.settings.even_odd_headers;
    // The slots (default, first, even) an earlier section fills carry on into the later ones.
    let mut have = [false; 3];
    let mut missing = Vec::new();
    for (_, sp) in doc.sections() {
        let h = &sp.headers;
        let own = [h.default.is_some(), h.first.is_some(), h.even.is_some()];
        let wanted = [true, sp.title_page, even];
        let mut add = [false; 3];
        for (((have, own), wanted), add) in have.iter_mut().zip(own).zip(wanted).zip(&mut add) {
            *have |= own;
            *add = wanted && !*have;
            *have |= *add;
        }
        missing.push(add);
    }
    if !missing.iter().flatten().any(|add| *add) {
        return None;
    }
    let mut d = doc.clone();
    let id = d.add_part(PartKind::Header, vec![para_block(doc4me_doc::Paragraph::new())]);
    let mut missing = missing.into_iter();
    let mut fill = |sp: &mut SectionProps| {
        for (slot, add) in [&mut sp.headers.default, &mut sp.headers.first, &mut sp.headers.even].into_iter().zip(missing.next().unwrap_or_default())
        {
            if add {
                *slot = Some(id);
            }
        }
    };
    for b in d.body.iter_mut().filter(|b| b.as_para().is_some_and(|p| p.section.is_some())) {
        if let Block::Para(p) = std::sync::Arc::make_mut(b)
            && let Some(sp) = p.section.as_deref_mut()
        {
            fill(sp);
        }
    }
    fill(&mut d.last_section);
    Some((d, id))
}

/// A `w:r` holding the watermark shape (and its shape type) for the first paragraph of header part
/// number `n`, as large as the renderers draw it ([`Watermark::frame`]).
pub(super) fn run(wm: &Watermark, n: usize, only: bool, page: &SectionProps) -> Option<String> {
    let text = text(wm)?;
    let [width, height] = wm.frame(page.page_w, page.page_h);
    let rotation = if wm.diagonal { "rotation:315;" } else { "" };
    let style = format!(
        "position:absolute;margin-left:0;margin-top:0;width:{width:.1}pt;height:{height:.1}pt;{rotation}z-index:-251654144;\
         mso-position-horizontal:center;mso-position-horizontal-relative:margin;\
         mso-position-vertical:center;mso-position-vertical-relative:margin"
    );
    Some(format!(
        concat!(
            r#"<w:r><w:rPr><w:noProof/></w:rPr><w:pict>"#,
            r#"<v:shapetype id="{st}" coordsize="21600,21600" o:spt="136" path="{path}">"#,
            r#"<v:path textpathok="t"/><v:textpath on="t" fitshape="t"/></v:shapetype>"#,
            r##"<v:shape id="{id}{only}{sized}{n}" type="#{st}" style="{style}" o:allowincell="f" fillcolor="#{color}" stroked="f">"##,
            r#"{fill}<v:textpath style="{tstyle}" string="{text}"/></v:shape></w:pict></w:r>"#
        ),
        st = SHAPETYPE_ID,
        path = SHAPETYPE_PATH,
        id = ID,
        only = if only { ONLY } else { "" },
        sized = if wm.size.is_some() { SIZED } else { "" },
        n = n,
        style = esc(&style),
        color = wm.color.hex(),
        fill = if wm.semitransparent { r#"<v:fill opacity=".5"/>"# } else { "" },
        tstyle = esc(&format!("font-family:\"{}\";font-size:1pt", css_escape(&wm.font))),
        text = esc(&text),
    ))
}

/// The watermark a header's VML shape holds, when we wrote it, and whether its header was added
/// only for it.
pub(crate) fn read(shape: &El) -> Option<(Watermark, bool)> {
    let rest = shape.attr("id")?.strip_prefix(ID)?;
    let tp = shape.child("v:textpath")?;
    let text: String = tp.attr("string")?.chars().filter(|c| !c.is_control()).take(MAX_CHARS).collect();
    if text.trim().is_empty() {
        return None;
    }
    let default = Watermark::default();
    let font = tp.attr("style").and_then(css_font).filter(|f| !f.trim().is_empty() && f.chars().count() <= 255).unwrap_or(default.font);
    let color = shape.attr("fillcolor").and_then(doc4me_doc::Rgb::parse).unwrap_or(default.color);
    let diagonal = shape.attr("style").is_some_and(|s| s.contains("rotation:"));
    let (only, rest) = rest.strip_prefix(ONLY).map_or((false, rest), |r| (true, r));
    let size = rest.starts_with(SIZED).then(|| crate::read::vml_box(shape.attr("style").unwrap_or(""))).flatten();
    let wm = Watermark { text, font, color, diagonal, semitransparent: shape.child("v:fill").is_some(), size };
    Some((wm, only))
}

/// `name` for a quoted CSS string: quotes and backslashes as hex escapes, control characters dropped.
fn css_escape(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().filter(|c| !c.is_control()).take(255) {
        match c {
            '"' => out.push_str("\\22 "),
            '\\' => out.push_str("\\5c "),
            c => out.push(c),
        }
    }
    out
}

/// The quoted `font-family` [`run`] writes, unescaped.
fn css_font(style: &str) -> Option<String> {
    let rest = style.split_once("font-family:\"")?.1;
    let quoted = rest.split_once('"')?.0;
    Some(quoted.replace("\\22 ", "\"").replace("\\5c ", "\\"))
}
