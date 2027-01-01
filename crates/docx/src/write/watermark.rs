//! The document's watermark (Design › Watermark) as a VML text shape in the headers (ECMA-376
//! Part 4, VML: `shape`, `shapetype`, `path`, `textpath`, `fill`), which is how a WordprocessingML
//! consumer draws text behind every page. [`read`] maps our own shapes back; other programs'
//! watermarks stay the text boxes the reader makes of them.

use doc4me_doc::{Block, Document, MarkPlace, OfficialMarks, PartKind, SectionProps, Watermark, WatermarkPicture, para_block};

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

/// Does the watermark write anything?
fn present(wm: &Watermark) -> bool {
    wm.picture.as_ref().map_or_else(|| text(wm).is_some(), |p| !p.media.is_empty())
}

/// `doc` with a header on every page its watermark must reach, and the id of the blank header added
/// for that. The secrecy and urgency stamps need one too. `None` when the document has neither, or no page lacks a header.
pub(super) fn with_headers(doc: &Document) -> Option<(Document, u32)> {
    let marked = doc.settings.official_marks.as_ref().is_some_and(|m| !m.is_empty());
    if !marked && !doc.settings.watermark.as_ref().is_some_and(present) {
        return None;
    }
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
    let wm = Watermark { text, font, color, diagonal, semitransparent: shape.child("v:fill").is_some(), size, picture: None };
    Some((wm, only))
}

/// The start of a picture watermark's id, and what follows it (after [`ONLY`]) when the picture is
/// as large as fits the margins; else `S` and its scale in percent.
const PICTURE_ID: &str = "WordPictureWatermarkDoc4Me";
const AUTO: &str = "Auto";
const PICTURE_SHAPETYPE_ID: &str = "_x0000_t75";
/// The `v:imagedata` contrast and brightness a washed-out picture is written with, in 65536ths.
const WASHOUT: &str = r#" gain="19661f" blacklevel="22938f""#;

/// A `w:r` holding the picture watermark for header part number `n`: a VML picture whose
/// `v:imagedata` is relationship `rid`, as large as the renderers draw it, centred in the margins.
pub(super) fn picture_run(pic: &WatermarkPicture, rid: &str, n: usize, only: bool, page: &SectionProps) -> String {
    let body_w = page.page_w - page.margin_left - page.margin_right;
    let body_h = page.page_h - page.margin_top.abs() - page.margin_bottom.abs();
    let (w, h) = pic.size_in(body_w, body_h);
    let style = format!(
        "position:absolute;margin-left:0;margin-top:0;width:{w:.2}pt;height:{h:.2}pt;z-index:-251655168;\
         mso-position-horizontal:center;mso-position-horizontal-relative:margin;\
         mso-position-vertical:center;mso-position-vertical-relative:margin"
    );
    let scale = pic.scale.map_or_else(|| AUTO.to_string(), |s| format!("S{}", (s * 100.0).round().clamp(1.0, 5000.0)));
    format!(
        concat!(
            r#"<w:r><w:rPr><w:noProof/></w:rPr><w:pict>"#,
            r#"<v:shapetype id="{st}" coordsize="21600,21600" o:spt="75" o:preferrelative="t" filled="f" stroked="f">"#,
            r#"<o:lock v:ext="edit" aspectratio="t"/></v:shapetype>"#,
            r##"<v:shape id="{id}{only}{scale}_{n}" type="#{st}" style="{style}" o:allowincell="f">"##,
            r#"<v:imagedata r:id="{rid}" o:title=""{washout}/></v:shape></w:pict></w:r>"#
        ),
        st = PICTURE_SHAPETYPE_ID,
        id = PICTURE_ID,
        only = if only { ONLY } else { "" },
        scale = scale,
        n = n,
        style = esc(&style),
        rid = esc(rid),
        washout = if pic.washout { WASHOUT } else { "" },
    )
}

/// The picture watermark a header's VML shape holds, when we wrote it (its `media` still to be
/// filled in), the relationship of its picture, and whether its header was added only for it.
pub(crate) fn read_picture(shape: &El) -> Option<(WatermarkPicture, String, bool)> {
    let rest = shape.attr("id")?.strip_prefix(PICTURE_ID)?;
    let (only, rest) = rest.strip_prefix(ONLY).map_or((false, rest), |r| (true, r));
    let img = shape.child("v:imagedata")?;
    let rid = img.attr("r:id")?.to_string();
    let [w, h] = crate::read::vml_box(shape.attr("style").unwrap_or(""))?;
    let percent = rest.strip_prefix('S').and_then(|r| r.split('_').next()).and_then(|p| p.parse::<f32>().ok());
    let scale = percent.filter(|p| p.is_finite()).map(|p| (p / 100.0).clamp(0.01, WatermarkPicture::MAX_SCALE));
    let k = scale.unwrap_or(1.0);
    Some((WatermarkPicture { media: String::new(), w: w / k, h: h / k, scale, washout: img.attr("gain").is_some() }, rid, only))
}

/// The VML shape id prefix of a secrecy or urgency stamp; the reader knows its own stamps by it.
const OFFICIAL_MARK_ID: &str = "Doc4MeOfficialMark";
/// KhianKrub's, whose stamps are the same.
const KRUB_MARK_ID: &str = "KrubOfficialMark";

/// The secrecy and urgency stamps for header part number `n`: each a VML text shape (bold red
/// TH Sarabun New, 32 pt) placed as the renderers place it: the secrecy class centred in the top
/// and bottom margins, the urgency class at the left margin in the top margin.
pub(super) fn official_runs(m: &OfficialMarks, n: usize, only: bool) -> String {
    let mut out = String::new();
    for (i, (text, place)) in m.marks().into_iter().enumerate() {
        let text: String = text.chars().filter(|c| !c.is_control()).take(40).collect();
        let size = OfficialMarks::SIZE;
        let width = (size * doc4me_doc::text_ems(&text)).clamp(12.0, 2000.0);
        let (h_pos, v_pos, v_rel, kind) = match place {
            MarkPlace::TopLeft => ("left", "center", "top-margin-area", "Urgency"),
            MarkPlace::TopCentre => ("center", "center", "top-margin-area", "SecrecyTop"),
            MarkPlace::BottomCentre => ("center", "center", "bottom-margin-area", "SecrecyBottom"),
        };
        let style = format!(
            "position:absolute;margin-left:0;margin-top:0;width:{width:.1}pt;height:{size:.1}pt;z-index:251660288;\
             mso-position-horizontal:{h_pos};mso-position-horizontal-relative:margin;\
             mso-position-vertical:{v_pos};mso-position-vertical-relative:{v_rel}"
        );
        out.push_str(&format!(
            concat!(
                r#"<w:r><w:rPr><w:noProof/></w:rPr><w:pict>"#,
                r#"<v:shapetype id="{st}" coordsize="21600,21600" o:spt="136" path="{path}">"#,
                r#"<v:path textpathok="t"/><v:textpath on="t" fitshape="t"/></v:shapetype>"#,
                r##"<v:shape id="{prefix}{only}{kind}{n}_{i}" type="#{st}" style="{style}" o:allowincell="f" fillcolor="#{color}" stroked="f">"##,
                r#"<v:textpath style="{tstyle}" string="{text}"/></v:shape></w:pict></w:r>"#
            ),
            st = SHAPETYPE_ID,
            path = SHAPETYPE_PATH,
            prefix = OFFICIAL_MARK_ID,
            only = if only { ONLY } else { "" },
            kind = kind,
            n = n,
            i = i,
            style = esc(&style),
            color = OfficialMarks::COLOR.hex(),
            tstyle = esc(&format!("font-family:\"{}\";font-size:{size}pt;font-weight:bold", OfficialMarks::FONT)),
            text = esc(&text),
        ));
    }
    out
}

/// Take in the secrecy or urgency stamp `shape` is, when it is one of ours; whether its header was
/// added only for the stamps.
pub(crate) fn read_mark(shape: &El, marks: &mut Option<OfficialMarks>) -> Option<bool> {
    let id = shape.attr("id")?;
    let rest = id.strip_prefix(OFFICIAL_MARK_ID).or_else(|| id.strip_prefix(KRUB_MARK_ID))?;
    let (only, kind) = rest.strip_prefix(ONLY).map_or((false, rest), |r| (true, r));
    let text = shape.child("v:textpath")?.attr("string")?.trim();
    // Text another program has changed since stays a shape.
    let (classes, urgency) = if kind.starts_with("Urgency") { (&OfficialMarks::URGENCY, true) } else { (&OfficialMarks::SECRECY, false) };
    let class = classes.iter().find(|c| **c == text)?;
    let m = marks.get_or_insert_with(Default::default);
    *(if urgency { &mut m.urgency } else { &mut m.secrecy }) = (*class).to_string();
    Some(only)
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
