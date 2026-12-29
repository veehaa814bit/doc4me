//! Format crates registered with the I/O dispatcher.

use doc4me_doc::Document;

/// Open a format other than plain text / JSON.
pub fn open(ext: &str, bytes: &[u8], page: &doc4me_doc::section::SectionProps) -> Option<Result<Document, String>> {
    match ext {
        "docx" | "docm" | "dotx" | "dotm" => Some(crate::io::read_docx(bytes, None).map_err(|e| e.to_string())),
        "doc" | "dot" => Some(doc4me_docbin::read(bytes).map_err(|e| e.to_string())),
        // Word XML Document (Flat OPC) or Word 2003 XML, told apart by the root element.
        "xml" => Some(crate::io::read_docx_xml(bytes).map_err(|e| e.to_string())),
        // HTML, Markdown, RTF…: pictures fit the text width (see `io::fit_pictures`), in an
        // OpenDocument file those whose size it doesn't say.
        other => doc4me_formats::import_on(other, bytes, page).map(|r| {
            r.map(|mut doc| {
                if matches!(other, "odt" | "ott" | "fodt") {
                    crate::io::fit_unsized_pictures(&mut doc);
                } else {
                    crate::io::fit_pictures(&mut doc);
                }
                draw_charts(&mut doc);
                doc
            })
        }),
    }
}

/// Draw the charts a reader left undrawn (ODT charts come as their chart model alone): in the
/// document's theme colours, at their size.
pub(crate) fn draw_charts(doc: &mut Document) {
    use doc4me_doc::para::InlineObject;
    /// Groups nest at most this deep here (the readers flatten deeper ones).
    const DEPTH: usize = 16;
    fn undrawn(o: &InlineObject, depth: usize) -> bool {
        match o {
            InlineObject::Graphic { graphic, .. } => graphic.chart.is_some() && graphic.items.is_empty(),
            InlineObject::Group { children, .. } if depth < DEPTH => children.iter().any(|c| undrawn(&c.obj, depth + 1)),
            _ => false,
        }
    }
    fn draw(o: &mut InlineObject, theme: &[doc4me_doc::Rgb], depth: usize) {
        match o {
            InlineObject::Group { children, .. } if depth < DEPTH => children.iter_mut().for_each(|c| draw(&mut c.obj, theme, depth + 1)),
            o if undrawn(o, depth) => crate::cmd::chart::redraw(o, theme),
            _ => {}
        }
    }
    let theme = doc.settings.theme_colors.clone();
    doc.objects_mut(&|o| undrawn(o, 0), &mut |o| draw(o, &theme, 0));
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
                file_names: opts.file_names.clone(),
                ..Default::default()
            };
            let out = crate::cmd::references::output_fields(doc);
            Some(doc4me_pdf::export(out.as_ref().unwrap_or(doc), &pdf).map_err(|e| e.to_string()))
        }
        other => {
            let pictures = matches!(other, "htm" | "html" | "xhtml" | "rtf" | "odt" | "ott" | "fodt")
                .then(|| with_graphic_pictures(doc, matches!(other, "odt" | "ott" | "fodt")))
                .flatten();
            let doc = pictures.as_ref().unwrap_or(doc);
            doc4me_formats::export_with(other, doc, &doc4me_formats::ExportOptions { comments: opts.markup && opts.comments })
        }
    }
}

/// `doc` with its charts and SmartArt drawings as pictures of themselves, in place and at their
/// size, for the formats that write pictures but none of these. OpenDocument has charts of its
/// own, so with `odf` one with a model stays a chart. `None` when there is nothing to change.
fn with_graphic_pictures(doc: &Document, odf: bool) -> Option<Document> {
    use doc4me_doc::para::InlineObject;
    let drawn = |o: &InlineObject| {
        matches!(o, InlineObject::Graphic { graphic, w, h, float, .. }
            if !(odf && graphic.chart.is_some()) && !graphic.items.is_empty() && !float.hidden && w.is_finite() && h.is_finite() && *w > 0.0 && *h > 0.0)
    };
    let mut output = doc.clone();
    let mut media = Document::new();
    media.media = std::mem::take(&mut output.media);
    let mut any = false;
    output.objects_mut(&drawn, &mut |obj| {
        let InlineObject::Graphic { w, h, alt, float, graphic } = obj else { return };
        let area = doc4me_geom::Rect::new(0.0, 0.0, *w, *h);
        let items = doc4me_layout::display::graphic_draws(doc, graphic, area, 1.0);
        // Twice the points for common sizes; a large one's picture is capped.
        let scale = 2.0_f32.min(1024.0 / w.max(*h));
        let png = doc4me_render::render_items(doc, &items, area, scale, &Default::default()).to_png();
        if !png.is_empty() {
            any = true;
            let media = media.add_media(png, "png");
            *obj = InlineObject::Image { media, w: *w, h: *h, alt: alt.clone(), float: float.clone(), crop: [0.0; 4], ole: None, video: None };
        }
    });
    output.media = media.media;
    any.then_some(output)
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
        file_names: opts.file_names.clone(),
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
