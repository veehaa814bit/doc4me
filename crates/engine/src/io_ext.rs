//! Format crates registered with the I/O dispatcher.

use doc4me_doc::Document;

/// Open a format other than plain text / JSON.
pub fn open(ext: &str, bytes: &[u8], page: &doc4me_doc::section::SectionProps) -> Option<Result<Document, String>> {
    match ext {
        "docx" | "docm" | "dotx" | "dotm" => Some(crate::io::read_docx(bytes, None).map_err(|e| e.to_string())),
        "doc" | "dot" => Some(doc4me_docbin::read(bytes).map_err(|e| e.to_string())),
        // Word XML Document (Flat OPC) or Word 2003 XML, told apart by the root element.
        "xml" => Some(crate::io::read_docx_xml(bytes).map_err(|e| e.to_string())),
        // HTML, Markdown, ODT, RTF…: pictures fit the text width (see `io::fit_pictures`).
        other => doc4me_formats::import_on(other, bytes, page).map(|r| {
            r.map(|mut doc| {
                crate::io::fit_pictures(&mut doc);
                doc
            })
        }),
    }
}

/// Save to a format other than plain text / JSON.
pub fn save(ext: &str, doc: &Document, opts: &crate::io::ExportOptions) -> Option<Result<Vec<u8>, String>> {
    // .docx/.docm/.dotx/.dotm: the extension picks the package flavour Word expects.
    if let Some(flavor) = doc4me_docx::Flavor::from_ext(ext) {
        return Some(crate::embed_fonts::write(doc, flavor));
    }
    match ext {
        "xml" if opts.word2003 => Some(doc4me_docx::write_wordml2003(doc).map_err(|e| e.to_string())),
        "xml" => Some(doc4me_docx::write_flat(doc).map_err(|e| e.to_string())),
        "png" => Some(render_png(doc, 0, 2.0, opts)),
        "jpg" | "jpeg" => Some(render_jpeg(doc, 0, 2.0, JPEG_QUALITY, opts)),
        "pdf" => {
            let pdf = doc4me_pdf::PdfOptions {
                include_markup: opts.markup,
                comments: opts.markup && opts.comments,
                revisions: opts.revisions.clone(),
                numeral: opts.numeral,
                ..Default::default()
            };
            let out = crate::cmd::references::output_fields(doc);
            Some(doc4me_pdf::export(out.as_ref().unwrap_or(doc), &pdf).map_err(|e| e.to_string()))
        }
        other => doc4me_formats::export_with(other, doc, &doc4me_formats::ExportOptions { comments: opts.markup && opts.comments }),
    }
}

/// The quality page images are saved at as JPEG (1–100): sharp text in a file several times
/// smaller than the PNG.
pub const JPEG_QUALITY: u8 = 90;

/// Render page `page` as PNG at `scale` px/pt. With Print Markup's comments the page has its
/// markup area with the comments in balloons (page images always show tracked changes).
pub fn render_png(doc: &Document, page: usize, scale: f32, opts: &crate::io::ExportOptions) -> Result<Vec<u8>, String> {
    encoded(render(doc, page, scale, opts)?.to_png(), "PNG")
}

/// [`render_png`] as JPEG at `quality` (1–100), on white.
pub fn render_jpeg(doc: &Document, page: usize, scale: f32, quality: u8, opts: &crate::io::ExportOptions) -> Result<Vec<u8>, String> {
    encoded(render(doc, page, scale, opts)?.to_jpeg(quality), "JPEG")
}

fn render(doc: &Document, page: usize, scale: f32, opts: &crate::io::ExportOptions) -> Result<doc4me_render::Rendered, String> {
    let out = crate::cmd::references::output_fields(doc);
    let doc = out.as_ref().unwrap_or(doc);
    let lo = doc4me_layout::LayoutOptions {
        comment_balloons: opts.markup && opts.comments,
        hide_marked: opts.revisions.hidden_deletions(),
        numeral: opts.numeral,
        ..Default::default()
    };
    let l = doc4me_layout::layout(doc, &mut doc4me_layout::LayoutCache::new(), &lo);
    let p = l.pages.get(page).ok_or_else(|| format!("no page {}", page + 1))?;
    Ok(doc4me_render::render_page(doc, p, scale, &page_image_options(opts)))
}

/// How a page image is drawn: as the printed page, with headers and footers at full strength
/// (dimming them is the on-screen cue while the body is edited) and tracked changes marked as
/// Track Changes Options mark them.
pub fn page_image_options(opts: &crate::io::ExportOptions) -> doc4me_render::RenderOptions {
    let mut ro = doc4me_render::RenderOptions::default();
    ro.display.dim_header = false;
    ro.display.revisions = opts.revisions.clone();
    ro
}

/// The encoders return nothing when they fail (logged).
fn encoded(bytes: Vec<u8>, format: &str) -> Result<Vec<u8>, String> {
    if bytes.is_empty() { Err(format!("the page image couldn't be encoded as {format}")) } else { Ok(bytes) }
}
