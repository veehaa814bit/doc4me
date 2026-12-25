//! OpenDocument Text (`.odt`, ODF 1.3).
//!
//! Export writes `mimetype` (stored, first), `META-INF/manifest.xml`, `content.xml` (paragraphs,
//! `text:h` headings with outline levels, spans with automatic text styles, links, bookmarks,
//! line breaks / tabs / `text:s`, nested `text:list`s with generated list styles, tables with
//! header rows, column/row spans and cell shading, pictures as `draw:frame`/`draw:image` with the
//! bytes under `Pictures/`, page breaks), `styles.xml` (Standard, Heading 1–6, Title,
//! Quotations, Preformatted Text, page layout) and `meta.xml`.
//!
//! Import reads the same subset back from `content.xml` / `styles.xml` (style inheritance
//! resolved, both automatic and common styles), skipping notes, annotations, text boxes and
//! tracked-change records.

use std::collections::{BTreeMap, HashMap};
use std::io::{Cursor, Read, Write};

use doc4me_doc::control::{ContentControl, ControlKind, ControlLock, RadioState};
use doc4me_doc::para::{Anchor, Float, FloatAlign, InlineObject, ShapeKind, Wrap};
use doc4me_doc::section::{Columns, SectionProps, SectionStart};
use doc4me_doc::{Align, Document, Rgb};
use quick_xml::XmlVersion;
use quick_xml::events::{BytesStart, Event};

use crate::model::{self, Cell, FBlock, FTable, Flow, Fmt, Inline, Kind, ListInfo, Meta, Para, make_img, mime_of};

pub use crate::odt_crypt::{CryptError, decrypt, encrypt, is_encrypted};

/// What a text document's package says it is.
pub const TEXT_MIME: &str = "application/vnd.oasis.opendocument.text";
/// The same for a template (`.ott`).
pub const TEMPLATE_MIME: &str = "application/vnd.oasis.opendocument.text-template";

/// Largest zip entry we inflate.
const MAX_ENTRY: u64 = 256 << 20;
/// Deepest element nesting handled in content.xml.
const MAX_XML_DEPTH: usize = 512;

// ---------------------------------------------------------------------------------------------
// Export

fn x(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&apos;"),
            '\u{FFFE}' | '\u{FFFF}' => {}
            c if c.is_control() && !matches!(c, '\t' | '\n') => {}
            _ => o.push(c),
        }
    }
    o
}

const NS: &str = concat!(
    "xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" ",
    "xmlns:style=\"urn:oasis:names:tc:opendocument:xmlns:style:1.0\" ",
    "xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" ",
    "xmlns:table=\"urn:oasis:names:tc:opendocument:xmlns:table:1.0\" ",
    "xmlns:draw=\"urn:oasis:names:tc:opendocument:xmlns:drawing:1.0\" ",
    "xmlns:fo=\"urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0\" ",
    "xmlns:xlink=\"http://www.w3.org/1999/xlink\" ",
    "xmlns:dc=\"http://purl.org/dc/elements/1.1/\" ",
    "xmlns:meta=\"urn:oasis:names:tc:opendocument:xmlns:meta:1.0\" ",
    "xmlns:svg=\"urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0\" ",
    "xmlns:form=\"urn:oasis:names:tc:opendocument:xmlns:form:1.0\" ",
    "office:version=\"1.3\""
);

fn pt(v: f32) -> String {
    let s = format!("{:.2}", v);
    format!("{}pt", s.trim_end_matches('0').trim_end_matches('.'))
}

#[derive(Default)]
struct Writer {
    /// Automatic text styles: properties XML → name.
    text_styles: Vec<(String, String)>,
    /// Automatic paragraph styles: (parent, properties XML) → name.
    para_styles: Vec<((String, String), String)>,
    /// List styles: level kinds.
    list_styles: Vec<[bool; 9]>,
    /// Table styles: column widths, and whether they run from right to left.
    tables: Vec<(Vec<f32>, bool)>,
    /// Cell styles by shading.
    cell_styles: Vec<Option<Rgb>>,
    /// Form controls written so far, and the XML of each form's (0: check boxes in no group).
    controls: usize,
    forms: BTreeMap<u32, String>,
    pictures: Vec<(String, std::sync::Arc<Vec<u8>>, String)>,
    /// Text boxes' frame styles: properties XML → name.
    frame_styles: Vec<String>,
    frames: usize,
}

/// `style:graphic-properties` of a text box: its fill, outline, wrapping and what its place is
/// measured from.
fn frame_props(fill: Option<Rgb>, stroke: Option<Rgb>, stroke_width: f32, float: &Float) -> String {
    let mut p = match fill {
        Some(c) => format!(" draw:fill=\"solid\" draw:fill-color=\"#{0}\" fo:background-color=\"#{0}\"", c.hex().to_ascii_lowercase()),
        None => " draw:fill=\"none\" fo:background-color=\"transparent\"".to_string(),
    };
    match stroke {
        Some(c) => p.push_str(&format!(" fo:border=\"{} solid #{}\"", pt(stroke_width.clamp(0.05, 100.0)), c.hex().to_ascii_lowercase())),
        None => p.push_str(" fo:border=\"none\""),
    }
    p.push_str(" fo:padding=\"3.6pt\"");
    if float.wrap == Wrap::Inline {
        p.push_str(" style:vertical-pos=\"top\" style:vertical-rel=\"baseline\"");
        return p;
    }
    p.push_str(match float.wrap {
        Wrap::TopAndBottom => " style:wrap=\"none\"",
        Wrap::BehindText => " style:wrap=\"run-through\" style:run-through=\"background\"",
        Wrap::InFrontOfText => " style:wrap=\"run-through\" style:run-through=\"foreground\"",
        _ => " style:wrap=\"parallel\"",
    });
    let h_rel = match float.h_rel {
        Anchor::Page => "page",
        Anchor::Margin => "page-content",
        _ => "paragraph",
    };
    let v_rel = match float.v_rel {
        Anchor::Page => "page",
        Anchor::Margin => "page-content",
        _ => "paragraph",
    };
    let h_pos = match float.h_align {
        Some(FloatAlign::Start) => "left",
        Some(FloatAlign::Center) => "center",
        Some(FloatAlign::End) => "right",
        _ => "from-left",
    };
    let v_pos = match float.v_align {
        Some(FloatAlign::Start) => "top",
        Some(FloatAlign::Center) => "middle",
        Some(FloatAlign::End) => "bottom",
        _ => "from-top",
    };
    p.push_str(&format!(
        " style:horizontal-pos=\"{h_pos}\" style:horizontal-rel=\"{h_rel}\" style:vertical-pos=\"{v_pos}\" style:vertical-rel=\"{v_rel}\""
    ));
    let m = |v: f32| pt(if v.is_finite() { v.clamp(0.0, 1584.0) } else { 0.0 });
    p.push_str(&format!(
        " fo:margin-left=\"{0}\" fo:margin-right=\"{0}\" fo:margin-top=\"{1}\" fo:margin-bottom=\"{2}\"",
        m(float.dist),
        m(float.dist_top),
        m(float.dist_bottom)
    ));
    p
}

fn text_props(f: &Fmt) -> String {
    let mut p = String::new();
    if f.bold {
        p.push_str(" fo:font-weight=\"bold\" style:font-weight-asian=\"bold\" style:font-weight-complex=\"bold\"");
    }
    if f.italic {
        p.push_str(" fo:font-style=\"italic\" style:font-style-asian=\"italic\" style:font-style-complex=\"italic\"");
    }
    if f.underline {
        p.push_str(" style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\"");
    }
    if f.strike {
        p.push_str(" style:text-line-through-style=\"solid\"");
    }
    if f.sup {
        p.push_str(" style:text-position=\"super 58%\"");
    } else if f.sub {
        p.push_str(" style:text-position=\"sub 58%\"");
    }
    if let Some(c) = f.color {
        p.push_str(&format!(" fo:color=\"#{}\"", c.hex().to_ascii_lowercase()));
    }
    if let Some(c) = f.highlight.and_then(|highlight| highlight.rgb()).or(f.background) {
        p.push_str(&format!(" fo:background-color=\"#{}\"", c.hex().to_ascii_lowercase()));
    }
    if let Some(s) = f.size {
        p.push_str(&format!(" fo:font-size=\"{}\"", pt(s)));
    }
    if let Some(k) = f.kern.filter(|k| k.is_finite()) {
        p.push_str(if k > 0.0 { " style:letter-kerning=\"true\"" } else { " style:letter-kerning=\"false\"" });
    }
    if f.code {
        p.push_str(&format!(" fo:font-family=\"'{}'\" style:font-family-generic=\"modern\" style:font-pitch=\"fixed\"", model::MONO_FONT));
    } else if let Some(fam) = &f.font {
        p.push_str(&format!(" fo:font-family=\"'{}'\"", x(&fam.replace('\'', ""))));
    }
    p
}

fn parent_style(k: Kind) -> &'static str {
    match k {
        Kind::Heading(1) => "Heading_20_1",
        Kind::Heading(2) => "Heading_20_2",
        Kind::Heading(3) => "Heading_20_3",
        Kind::Heading(4) => "Heading_20_4",
        Kind::Heading(5) => "Heading_20_5",
        Kind::Heading(_) => "Heading_20_6",
        Kind::Title => "Title",
        Kind::Quote => "Quotations",
        Kind::Code => "Preformatted_20_Text",
        Kind::Normal | Kind::Rule => "Standard",
    }
}

impl Writer {
    fn text_style(&mut self, f: &Fmt) -> Option<String> {
        let props = text_props(f);
        if props.is_empty() {
            return None;
        }
        if let Some((_, n)) = self.text_styles.iter().find(|(p, _)| *p == props) {
            return Some(n.clone());
        }
        let n = format!("T{}", self.text_styles.len() + 1);
        self.text_styles.push((props, n.clone()));
        Some(n)
    }

    fn para_style(&mut self, p: &Para) -> String {
        let parent = parent_style(p.kind).to_string();
        let mut props = String::new();
        match p.align {
            Some(Align::Center) => props.push_str(" fo:text-align=\"center\""),
            Some(Align::Right) => props.push_str(" fo:text-align=\"end\""),
            Some(Align::Justify) | Some(Align::Distribute) | Some(Align::ThaiDistribute) => props.push_str(" fo:text-align=\"justify\""),
            Some(Align::Left) => props.push_str(" fo:text-align=\"start\""),
            None => {}
        }
        if p.page_break {
            props.push_str(" fo:break-before=\"page\"");
        }
        if p.kind == Kind::Rule {
            props.push_str(" fo:border-bottom=\"0.75pt solid #a0a0a0\" fo:padding-bottom=\"1pt\"");
        }
        if let Some(c) = p.shading {
            props.push_str(&format!(" fo:background-color=\"#{}\"", c.hex().to_ascii_lowercase()));
        }
        if let Some(rtl) = p.bidi {
            props.push_str(if rtl { " style:writing-mode=\"rl-tb\"" } else { " style:writing-mode=\"lr-tb\"" });
        }
        if props.is_empty() {
            return parent;
        }
        let key = (parent, props);
        if let Some((_, n)) = self.para_styles.iter().find(|(k, _)| *k == key) {
            return n.clone();
        }
        let n = format!("P{}", self.para_styles.len() + 1);
        self.para_styles.push((key, n.clone()));
        n
    }

    fn picture(&mut self, img: &model::Img) -> String {
        let ext = if img.ext == "jpeg" { "jpg".to_string() } else { img.ext.clone() };
        let name = format!("Pictures/image{}.{}", self.pictures.len() + 1, ext);
        self.pictures.push((name.clone(), img.data.clone(), mime_of(&img.ext).to_string()));
        name
    }

    /// A check box or radio choice; `label` is the text beside it that the control carries.
    fn control(&mut self, c: &model::FormControl, label: Option<&str>, out: &mut String) {
        let ControlKind::CheckBox { checked, .. } = &c.control.kind else { return };
        self.controls += 1;
        let (id, title) = (format!("control{}", self.controls), x(&c.control.title));
        let mut common = format!("form:id=\"{id}\" xml:id=\"{id}\" form:label=\"{}\"", x(label.unwrap_or("")));
        if !title.is_empty() {
            common.push_str(&format!(" form:title=\"{title}\""));
        }
        if !c.control.lock.can_edit() {
            common.push_str(" form:disabled=\"true\"");
        }
        let (form, xml) = match c.control.radio_state() {
            Some(r) => {
                let group = x(&r.group);
                let xml = format!(
                    "<form:radio {common} form:name=\"{group}\" form:selected=\"{}\" form:current-selected=\"{checked}\"/>",
                    r.default_selected
                );
                (r.form, xml)
            }
            None => {
                let name = if c.control.tag.is_empty() { id.clone() } else { x(&c.control.tag) };
                let state = if *checked { "checked" } else { "unchecked" };
                (0, format!("<form:checkbox {common} form:name=\"{name}\" form:state=\"unchecked\" form:current-state=\"{state}\"/>"))
            }
        };
        self.forms.entry(form).or_default().push_str(&xml);
        let width = (14.0 + 6.5 * label.unwrap_or("").chars().count() as f32).min(450.0);
        out.push_str(&format!(
            "<draw:control text:anchor-type=\"as-char\" draw:control=\"{id}\" svg:width=\"{}\" svg:height=\"{}\" draw:z-index=\"0\"/>",
            pt(width),
            pt(14.0)
        ));
    }

    /// `office:forms` with every control written.
    fn forms_xml(&self) -> String {
        if self.forms.is_empty() {
            return String::new();
        }
        let mut out = String::from("<office:forms form:automatic-focus=\"false\" form:apply-design-mode=\"false\">");
        for (form, controls) in &self.forms {
            out.push_str(&format!("<form:form form:name=\"Form{form}\">{controls}</form:form>"));
        }
        out.push_str("</office:forms>\n");
        out
    }

    /// A text box as a frame around its paragraphs.
    fn text_box(&mut self, b: &model::TextBox, out: &mut String) {
        let InlineObject::Shape { w, h, fill, stroke, stroke_width, float, .. } = &b.shape else { return };
        let props = frame_props(*fill, *stroke, *stroke_width, float);
        let style = match self.frame_styles.iter().position(|p| *p == props) {
            Some(k) => k,
            None => {
                self.frame_styles.push(props);
                self.frame_styles.len() - 1
            }
        } + 1;
        self.frames += 1;
        let size = |v: f32| pt(if v.is_finite() { v.clamp(1.0, 1584.0) } else { 72.0 });
        out.push_str(&format!(
            "<draw:frame draw:style-name=\"Frame{style}\" draw:name=\"TextBox{}\" svg:width=\"{}\" svg:height=\"{}\" draw:z-index=\"{}\"",
            self.frames,
            size(*w),
            size(*h),
            float.z_order
        ));
        if float.wrap == Wrap::Inline {
            out.push_str(" text:anchor-type=\"as-char\">");
        } else {
            let at = |v: f32| pt(if v.is_finite() { v.clamp(-1584.0, 1584.0) } else { 0.0 });
            out.push_str(&format!(" text:anchor-type=\"paragraph\" svg:x=\"{}\" svg:y=\"{}\">", at(float.x), at(float.y)));
        }
        out.push_str("<draw:text-box>");
        if b.blocks.is_empty() {
            out.push_str("<text:p text:style-name=\"Standard\"/>");
        }
        self.blocks(&b.blocks, out, 0);
        out.push_str("</draw:text-box>");
        if !float.alt.title.is_empty() {
            out.push_str(&format!("<svg:title>{}</svg:title>", x(&float.alt.title)));
        }
        if !float.alt.text.is_empty() {
            out.push_str(&format!("<svg:desc>{}</svg:desc>", x(&float.alt.text)));
        }
        out.push_str("</draw:frame>");
    }

    fn inlines(&mut self, inl: &[Inline], out: &mut String) {
        let mut prev_space = true;
        let inl = model::equations_as_text(inl);
        // Text a control carries as its own label.
        let mut taken = None;
        for (n, i) in inl.iter().enumerate() {
            if taken == Some(n) {
                continue;
            }
            match i {
                Inline::Control(c) => {
                    let label = match inl.get(n + 1) {
                        Some(Inline::Text(t, _)) => t.strip_prefix(' ').filter(|t| !t.is_empty() && *t == c.control.title),
                        _ => None,
                    };
                    taken = label.map(|_| n + 1);
                    self.control(c, label, out);
                    prev_space = false;
                }
                Inline::Text(t, f) => {
                    let mut body = String::new();
                    let mut spaces = 0usize;
                    let flush = |body: &mut String, spaces: &mut usize, prev_space: bool| {
                        if *spaces == 0 {
                            return;
                        }
                        let (lit, extra) = if prev_space { (0, *spaces) } else { (1, *spaces - 1) };
                        if lit == 1 {
                            body.push(' ');
                        }
                        if extra > 0 {
                            body.push_str(&format!("<text:s text:c=\"{extra}\"/>"));
                        }
                        *spaces = 0;
                    };
                    for c in t.chars() {
                        if c == ' ' {
                            spaces += 1;
                            continue;
                        }
                        flush(&mut body, &mut spaces, prev_space);
                        prev_space = false;
                        match c {
                            '\t' => body.push_str("<text:tab/>"),
                            '\n' => {
                                body.push_str("<text:line-break/>");
                                prev_space = true;
                            }
                            '\u{000C}' | '\u{000E}' => {}
                            c => body.push_str(&x(&c.to_string())),
                        }
                    }
                    if spaces > 0 {
                        flush(&mut body, &mut spaces, prev_space);
                        prev_space = true;
                    }
                    // A script, `file:`, UNC or other non-web target is written as plain text, as
                    // the HTML and Markdown exporters do (LibreOffice follows `file:`/UNC hrefs).
                    let link = f.link.as_deref().filter(|l| doc4me_doc::link::is_safe_href(l));
                    if let Some(l) = link {
                        out.push_str(&format!("<text:a xlink:type=\"simple\" xlink:href=\"{}\">", x(l)));
                    }
                    let fs = Fmt { link: None, ..f.clone() };
                    match self.text_style(&fs) {
                        Some(n) => out.push_str(&format!("<text:span text:style-name=\"{n}\">{body}</text:span>")),
                        None => out.push_str(&body),
                    }
                    if link.is_some() {
                        out.push_str("</text:a>");
                    }
                }
                Inline::Image(img) => {
                    let href = self.picture(img);
                    let n = self.pictures.len();
                    out.push_str(&format!(
                        "<draw:frame draw:name=\"Image{n}\" text:anchor-type=\"as-char\" svg:width=\"{}\" svg:height=\"{}\" draw:z-index=\"0\"><draw:image xlink:href=\"{href}\" xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"/>",
                        pt(img.w),
                        pt(img.h)
                    ));
                    if !img.alt.is_empty() {
                        out.push_str(&format!("<svg:desc>{}</svg:desc>", x(&img.alt)));
                    }
                    out.push_str("</draw:frame>");
                    prev_space = false;
                }
                Inline::TextBox(b) => {
                    self.text_box(b, out);
                    prev_space = false;
                }
                Inline::Anchor(a) => out.push_str(&format!("<text:bookmark text:name=\"{}\"/>", x(a))),
                Inline::Figure(_) | Inline::Equation { .. } => {}
            }
        }
    }

    fn para(&mut self, p: &Para, out: &mut String) {
        let style = self.para_style(p);
        match p.kind {
            Kind::Heading(n) => {
                out.push_str(&format!("<text:h text:style-name=\"{style}\" text:outline-level=\"{}\">", n.clamp(1, 6)));
                self.inlines(&p.inlines, out);
                out.push_str("</text:h>");
            }
            _ => {
                out.push_str(&format!("<text:p text:style-name=\"{style}\">"));
                self.inlines(&p.inlines, out);
                out.push_str("</text:p>");
            }
        }
    }

    fn blocks(&mut self, blocks: &[FBlock], out: &mut String, depth: usize) {
        let mut i = 0;
        while let Some(b) = blocks.get(i) {
            match b {
                FBlock::Table(t) => {
                    if depth < model::MAX_DEPTH {
                        self.table(t, out, depth);
                    }
                    i += 1;
                }
                FBlock::Para(p) if p.list.is_some() => {
                    let start = i;
                    let mut kinds = [p.list.map(|l| l.ordered).unwrap_or(false); 9];
                    let mut seen = [false; 9];
                    while let Some(FBlock::Para(q)) = blocks.get(i) {
                        let Some(li) = q.list else { break };
                        let l = li.level.min(8) as usize;
                        // A top-level item of the other kind starts a new list.
                        if l == 0 && seen[0] && kinds[0] != li.ordered {
                            break;
                        }
                        if let (Some(s), Some(k)) = (seen.get_mut(l), kinds.get_mut(l))
                            && !*s
                        {
                            *s = true;
                            *k = li.ordered;
                        }
                        i += 1;
                    }
                    self.list_styles.push(kinds);
                    let lname = format!("L{}", self.list_styles.len());
                    // Open lists: per level, whether a list-item is open.
                    let mut stack: Vec<bool> = Vec::new();
                    for q in blocks.get(start..i).unwrap_or(&[]) {
                        let FBlock::Para(q) = q else { continue };
                        let lv = q.list.map(|l| l.level.min(8) as usize).unwrap_or(0);
                        while stack.len() > lv + 1 {
                            if stack.pop() == Some(true) {
                                out.push_str("</text:list-item>");
                            }
                            out.push_str("</text:list>");
                        }
                        while stack.len() < lv + 1 {
                            if let Some(top) = stack.last_mut()
                                && !*top
                            {
                                out.push_str("<text:list-item>");
                                *top = true;
                            }
                            if stack.is_empty() {
                                out.push_str(&format!("<text:list text:style-name=\"{lname}\">"));
                            } else {
                                out.push_str("<text:list>");
                            }
                            stack.push(false);
                        }
                        if let Some(top) = stack.last_mut() {
                            if *top {
                                out.push_str("</text:list-item>");
                            }
                            *top = true;
                        }
                        out.push_str("<text:list-item>");
                        self.para(q, out);
                    }
                    while let Some(open) = stack.pop() {
                        if open {
                            out.push_str("</text:list-item>");
                        }
                        out.push_str("</text:list>");
                    }
                    out.push('\n');
                }
                FBlock::Para(p) => {
                    self.para(p, out);
                    out.push('\n');
                    i += 1;
                }
            }
        }
    }

    fn cell_style(&mut self, shading: Option<Rgb>) -> String {
        let k = match self.cell_styles.iter().position(|s| *s == shading) {
            Some(k) => k,
            None => {
                self.cell_styles.push(shading);
                self.cell_styles.len() - 1
            }
        };
        format!("Cell{}", k + 1)
    }

    fn table(&mut self, t: &FTable, out: &mut String, depth: usize) {
        let cols = t.cols().max(1);
        let widths: Vec<f32> = if t.widths.len() == cols && t.widths.iter().all(|w| w.is_finite() && *w > 0.0) {
            t.widths.clone()
        } else {
            vec![468.0 / cols as f32; cols]
        };
        self.tables.push((widths, t.bidi));
        let tn = self.tables.len();
        out.push_str(&format!("<table:table table:name=\"Table{tn}\" table:style-name=\"Table{tn}\">"));
        for c in 0..cols {
            out.push_str(&format!("<table:table-column table:style-name=\"Table{tn}.C{}\"/>", c + 1));
        }
        let header_rows = t.rows.iter().take_while(|r| !r.is_empty() && r.iter().all(|c| c.header)).count();
        for (ri, row) in t.rows.iter().enumerate() {
            if ri == 0 && header_rows > 0 {
                out.push_str("<table:table-header-rows>");
            }
            out.push_str("<table:table-row>");
            let mut g = 0usize;
            for c in row {
                let span = c.colspan.clamp(1, 63) as usize;
                g += span;
                if c.covered {
                    for _ in 0..span {
                        out.push_str("<table:covered-table-cell/>");
                    }
                    continue;
                }
                let st = self.cell_style(c.shading);
                let mut attrs = format!(" table:style-name=\"{st}\" office:value-type=\"string\"");
                if span > 1 {
                    attrs.push_str(&format!(" table:number-columns-spanned=\"{span}\""));
                }
                if c.rowspan > 1 {
                    attrs.push_str(&format!(" table:number-rows-spanned=\"{}\"", c.rowspan));
                }
                out.push_str(&format!("<table:table-cell{attrs}>"));
                if c.blocks.is_empty() {
                    out.push_str("<text:p text:style-name=\"Standard\"/>");
                }
                self.blocks(&c.blocks, out, depth + 1);
                out.push_str("</table:table-cell>");
                for _ in 1..span {
                    out.push_str("<table:covered-table-cell/>");
                }
            }
            for _ in g..cols {
                out.push_str("<table:table-cell office:value-type=\"string\"><text:p/></table:table-cell>");
            }
            out.push_str("</table:table-row>");
            if ri + 1 == header_rows {
                out.push_str("</table:table-header-rows>");
            }
        }
        out.push_str("</table:table>\n");
    }

    fn automatic_styles(&self) -> String {
        let mut s = String::from("<office:automatic-styles>");
        for (props, n) in &self.text_styles {
            s.push_str(&format!("<style:style style:name=\"{n}\" style:family=\"text\"><style:text-properties{props}/></style:style>"));
        }
        for ((parent, props), n) in &self.para_styles {
            s.push_str(&format!(
                "<style:style style:name=\"{n}\" style:family=\"paragraph\" style:parent-style-name=\"{parent}\"><style:paragraph-properties{props}/></style:style>"
            ));
        }
        for (i, kinds) in self.list_styles.iter().enumerate() {
            s.push_str(&format!("<text:list-style style:name=\"L{}\">", i + 1));
            for (l, ordered) in kinds.iter().enumerate() {
                let lv = l + 1;
                let props = format!(
                    "<style:list-level-properties text:list-level-position-and-space-mode=\"label-alignment\"><style:list-level-label-alignment text:label-followed-by=\"listtab\" text:list-tab-stop-position=\"{}\" fo:text-indent=\"-18pt\" fo:margin-left=\"{}\"/></style:list-level-properties>",
                    pt(36.0 * lv as f32),
                    pt(36.0 * lv as f32)
                );
                if *ordered {
                    let fmt = ["1", "a", "i"].get(l % 3).copied().unwrap_or("1");
                    s.push_str(&format!("<text:list-level-style-number text:level=\"{lv}\" style:num-suffix=\".\" style:num-format=\"{fmt}\">{props}</text:list-level-style-number>"));
                } else {
                    let ch = ["•", "◦", "▪"].get(l % 3).copied().unwrap_or("•");
                    s.push_str(&format!(
                        "<text:list-level-style-bullet text:level=\"{lv}\" text:bullet-char=\"{ch}\">{props}</text:list-level-style-bullet>"
                    ));
                }
            }
            s.push_str("</text:list-style>");
        }
        for (i, (widths, bidi)) in self.tables.iter().enumerate() {
            let tn = i + 1;
            let total: f32 = widths.iter().sum();
            s.push_str(&format!(
                "<style:style style:name=\"Table{tn}\" style:family=\"table\"><style:table-properties style:width=\"{}\" table:align=\"margins\"{}/></style:style>",
                pt(total),
                if *bidi { " style:writing-mode=\"rl-tb\"" } else { "" }
            ));
            for (c, w) in widths.iter().enumerate() {
                s.push_str(&format!(
                    "<style:style style:name=\"Table{tn}.C{}\" style:family=\"table-column\"><style:table-column-properties style:column-width=\"{}\"/></style:style>",
                    c + 1,
                    pt(*w)
                ));
            }
        }
        for (i, sh) in self.cell_styles.iter().enumerate() {
            let bg = sh.map(|c| format!(" fo:background-color=\"#{}\"", c.hex().to_ascii_lowercase())).unwrap_or_default();
            s.push_str(&format!(
                "<style:style style:name=\"Cell{}\" style:family=\"table-cell\"><style:table-cell-properties fo:padding=\"4pt\" fo:border=\"0.5pt solid #000000\"{bg}/></style:style>",
                i + 1
            ));
        }
        for (i, props) in self.frame_styles.iter().enumerate() {
            s.push_str(&format!(
                "<style:style style:name=\"Frame{}\" style:family=\"graphic\"><style:graphic-properties{props}/></style:style>",
                i + 1
            ));
        }
        s.push_str("</office:automatic-styles>");
        s
    }
}

fn styles_xml(sec: &doc4me_doc::SectionProps, body_font: &str) -> String {
    let mut s = format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-styles {NS}><office:styles>");
    s.push_str(&format!(
        "<style:default-style style:family=\"paragraph\"><style:paragraph-properties fo:margin-bottom=\"8pt\"/><style:text-properties fo:font-family=\"'{}'\" fo:font-size=\"12pt\"/></style:default-style>",
        x(body_font)
    ));
    s.push_str("<style:style style:name=\"Standard\" style:family=\"paragraph\" style:class=\"text\"/>");
    s.push_str("<style:style style:name=\"Heading\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:class=\"text\"><style:paragraph-properties fo:margin-top=\"12pt\" fo:margin-bottom=\"4pt\" fo:keep-with-next=\"always\"/><style:text-properties fo:color=\"#0f4761\"/></style:style>");
    let sizes = [20.0, 16.0, 14.0, 12.0, 12.0, 11.0];
    for (i, sz) in sizes.iter().enumerate() {
        let n = i + 1;
        s.push_str(&format!(
            "<style:style style:name=\"Heading_20_{n}\" style:display-name=\"Heading {n}\" style:family=\"paragraph\" style:parent-style-name=\"Heading\" style:next-style-name=\"Standard\" style:default-outline-level=\"{n}\" style:class=\"text\"><style:text-properties fo:font-size=\"{}\"/></style:style>",
            pt(*sz)
        ));
    }
    s.push_str("<style:style style:name=\"Title\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:class=\"chapter\"><style:text-properties fo:font-size=\"28pt\"/></style:style>");
    s.push_str("<style:style style:name=\"Quotations\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:class=\"html\"><style:paragraph-properties fo:margin-left=\"36pt\" fo:margin-right=\"36pt\"/><style:text-properties fo:font-style=\"italic\" fo:color=\"#404040\"/></style:style>");
    s.push_str(&format!("<style:style style:name=\"Preformatted_20_Text\" style:display-name=\"Preformatted Text\" style:family=\"paragraph\" style:parent-style-name=\"Standard\" style:class=\"html\"><style:paragraph-properties fo:margin-top=\"0pt\" fo:margin-bottom=\"0pt\"/><style:text-properties fo:font-family=\"'{}'\" style:font-family-generic=\"modern\" style:font-pitch=\"fixed\" fo:font-size=\"10pt\"/></style:style>", model::MONO_FONT));
    s.push_str("</office:styles><office:automatic-styles>");
    s.push_str(&format!(
        "<style:page-layout style:name=\"pm1\"><style:page-layout-properties fo:page-width=\"{}\" fo:page-height=\"{}\" fo:margin-top=\"{}\" fo:margin-bottom=\"{}\" fo:margin-left=\"{}\" fo:margin-right=\"{}\" style:print-orientation=\"{}\"/></style:page-layout>",
        pt(sec.page_w),
        pt(sec.page_h),
        pt(sec.margin_top),
        pt(sec.margin_bottom),
        pt(sec.margin_left),
        pt(sec.margin_right),
        if sec.page_w > sec.page_h { "landscape" } else { "portrait" }
    ));
    s.push_str("</office:automatic-styles><office:master-styles><style:master-page style:name=\"Standard\" style:page-layout-name=\"pm1\"/></office:master-styles></office:document-styles>\n");
    s
}

fn meta_xml(m: &Meta) -> String {
    let mut s =
        format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-meta {NS}><office:meta><meta:generator>Doc4Me</meta:generator>");
    if !m.title.is_empty() {
        s.push_str(&format!("<dc:title>{}</dc:title>", x(&m.title)));
    }
    if !m.subject.is_empty() {
        s.push_str(&format!("<dc:subject>{}</dc:subject>", x(&m.subject)));
    }
    if !m.description.is_empty() {
        s.push_str(&format!("<dc:description>{}</dc:description>", x(&m.description)));
    }
    if !m.author.is_empty() {
        s.push_str(&format!("<meta:initial-creator>{}</meta:initial-creator><dc:creator>{}</dc:creator>", x(&m.author), x(&m.author)));
    }
    for k in m.keywords.split([',', ';']).map(str::trim).filter(|k| !k.is_empty()) {
        s.push_str(&format!("<meta:keyword>{}</meta:keyword>", x(k)));
    }
    if !m.created.is_empty() {
        s.push_str(&format!("<meta:creation-date>{}</meta:creation-date>", x(m.created.trim_end_matches('Z'))));
    }
    s.push_str("</office:meta></office:document-meta>\n");
    s
}

/// The files of a document's package.
pub(crate) struct Parts {
    pub(crate) content: String,
    pub(crate) styles: String,
    pub(crate) meta: String,
    /// (path, bytes, media type)
    pub(crate) pictures: Vec<(String, std::sync::Arc<Vec<u8>>, String)>,
}

/// Write an `.odt` package.
pub fn export(doc: &Document) -> Result<Vec<u8>, String> {
    package(parts(doc), TEXT_MIME)
}

/// Write an `.ott` package: the same files, declared as a template.
pub fn export_template(doc: &Document) -> Result<Vec<u8>, String> {
    package(parts(doc), TEMPLATE_MIME)
}

/// Write one flat XML file (`.fodt`).
pub fn export_flat(doc: &Document) -> Result<Vec<u8>, String> {
    crate::odt_flat::write(parts(doc))
}

/// Read a flat XML file (`.fodt`).
pub fn import_flat(bytes: &[u8]) -> Result<Document, String> {
    import(&crate::odt_flat::package(bytes)?)
}

fn parts(doc: &Document) -> Parts {
    let flow = model::from_doc_rich(doc);
    let mut w = Writer::default();
    let mut body = String::new();
    w.blocks(&flow.blocks, &mut body, 0);
    let content = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<office:document-content {NS}>{}<office:body><office:text>\n{}{body}</office:text></office:body></office:document-content>\n",
        w.automatic_styles(),
        w.forms_xml()
    );
    let body_font = doc.styles.default_chr.font.clone().unwrap_or_else(|| doc4me_doc::styles::BODY_FONT.to_string());
    let styles = styles_xml(&doc.last_section, &body_font);
    let meta = meta_xml(&flow.meta);
    Parts { content, styles, meta, pictures: w.pictures }
}

fn package(p: Parts, mime: &str) -> Result<Vec<u8>, String> {
    let Parts { content, styles, meta, pictures } = p;
    let mut manifest = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<manifest:manifest xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" manifest:version=\"1.3\">\n<manifest:file-entry manifest:full-path=\"/\" manifest:version=\"1.3\" manifest:media-type=\"{mime}\"/>\n<manifest:file-entry manifest:full-path=\"content.xml\" manifest:media-type=\"text/xml\"/>\n<manifest:file-entry manifest:full-path=\"styles.xml\" manifest:media-type=\"text/xml\"/>\n<manifest:file-entry manifest:full-path=\"meta.xml\" manifest:media-type=\"text/xml\"/>\n",
    );
    for (name, _, mime) in &pictures {
        manifest.push_str(&format!("<manifest:file-entry manifest:full-path=\"{}\" manifest:media-type=\"{mime}\"/>\n", x(name)));
    }
    manifest.push_str("</manifest:manifest>\n");

    let err = |e: zip::result::ZipError| format!("ODT: {e}");
    let ioerr = |e: std::io::Error| format!("ODT: {e}");
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let stored = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    let deflated = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file("mimetype", stored).map_err(err)?;
    z.write_all(mime.as_bytes()).map_err(ioerr)?;
    for (name, data) in [
        ("META-INF/manifest.xml", manifest.as_bytes()),
        ("content.xml", content.as_bytes()),
        ("styles.xml", styles.as_bytes()),
        ("meta.xml", meta.as_bytes()),
    ] {
        z.start_file(name, deflated).map_err(err)?;
        z.write_all(data).map_err(ioerr)?;
    }
    for (name, data, _) in &pictures {
        z.start_file(name.as_str(), stored).map_err(err)?;
        z.write_all(data).map_err(ioerr)?;
    }
    let cur = z.finish().map_err(err)?;
    Ok(cur.into_inner())
}

// ---------------------------------------------------------------------------------------------
// Import

#[derive(Clone, Debug, Default)]
struct FmtDelta {
    bold: Option<bool>,
    italic: Option<bool>,
    underline: Option<bool>,
    strike: Option<bool>,
    sup: Option<bool>,
    sub: Option<bool>,
    color: Option<Rgb>,
    background: Option<Rgb>,
    size: Option<f32>,
    font: Option<String>,
    code: Option<bool>,
    kern: Option<f32>,
}

impl FmtDelta {
    fn apply(&self, f: &mut Fmt) {
        macro_rules! set {
            ($($k:ident),*) => { $( if let Some(v) = self.$k.clone() { f.$k = v; } )* };
        }
        set!(bold, italic, underline, strike, sup, sub, code);
        if self.color.is_some() {
            f.color = self.color;
        }
        if self.background.is_some() {
            f.background = self.background;
        }
        if self.size.is_some() {
            f.size = self.size;
        }
        if let Some(fam) = &self.font {
            f.font = model::kept_font(fam);
        }
        if self.kern.is_some() {
            f.kern = self.kern;
        }
    }
}

#[derive(Clone, Debug, Default)]
struct StyleInfo {
    parent: Option<String>,
    display: Option<String>,
    master_page: Option<String>,
    page_num_start: Option<u32>,
    section_columns: Option<Columns>,
    auto: bool,
    fmt: FmtDelta,
    align: Option<Align>,
    page_break: bool,
    outline: Option<u8>,
    border_bottom: bool,
    /// `fo:background-color` of a table-cell style's `style:table-cell-properties`.
    cell_background: Option<Rgb>,
    /// `fo:background-color` of a paragraph style.
    para_background: Option<Rgb>,
    /// `style:writing-mode` of a paragraph or table style: right to left?
    rtl: Option<bool>,
    /// A frame style's `style:graphic-properties`.
    graphic: Option<Attrs>,
}

/// Whether a `style:writing-mode` runs from right to left; `None` when it follows its surroundings.
fn writes_rtl(v: Option<&str>) -> Option<bool> {
    match v? {
        "rl-tb" | "rl" => Some(true),
        "lr-tb" | "lr" => Some(false),
        _ => None,
    }
}

/// Length → points.
fn length(v: &str) -> Option<f32> {
    let v = v.trim().to_ascii_lowercase();
    let num = |s: &str| s.trim().parse::<f32>().ok().filter(|x| x.is_finite());
    if let Some(n) = v.strip_suffix("pt") {
        num(n)
    } else if let Some(n) = v.strip_suffix("in") {
        num(n).map(|x| x * 72.0)
    } else if let Some(n) = v.strip_suffix("cm") {
        num(n).map(|x| x * 72.0 / 2.54)
    } else if let Some(n) = v.strip_suffix("mm") {
        num(n).map(|x| x * 72.0 / 25.4)
    } else if let Some(n) = v.strip_suffix("pc").or_else(|| v.strip_suffix("pi")) {
        num(n).map(|x| x * 12.0)
    } else if let Some(n) = v.strip_suffix("px") {
        num(n).map(|x| x * 0.75)
    } else {
        num(&v)
    }
}

fn read_page_layout(props: &mut SectionProps, a: &Attrs) {
    let width = get(a, "fo:page-width").and_then(length).filter(|v| *v >= 18.0 && *v <= 20_000.0);
    let height = get(a, "fo:page-height").and_then(length).filter(|v| *v >= 18.0 && *v <= 20_000.0);
    let landscape = match get(a, "style:print-orientation") {
        Some("landscape") => true,
        Some("portrait") => false,
        _ => width.zip(height).is_some_and(|(w, h)| w > h),
    };
    if let Some((mut w, mut h)) = width.zip(height) {
        if landscape && w < h || !landscape && w > h {
            std::mem::swap(&mut w, &mut h);
        }
        props.page_w = w;
        props.page_h = h;
    }
    props.landscape = landscape;
    for (name, slot) in [
        ("fo:margin-top", &mut props.margin_top),
        ("fo:margin-bottom", &mut props.margin_bottom),
        ("fo:margin-left", &mut props.margin_left),
        ("fo:margin-right", &mut props.margin_right),
    ] {
        if let Some(v) = get(a, name).and_then(length).filter(|v| *v >= 0.0 && *v <= 20_000.0) {
            *slot = v;
        }
    }
}

type Attrs = Vec<(String, String)>;

fn attrs_of(e: &BytesStart<'_>) -> Attrs {
    let mut v = Vec::new();
    for a in e.attributes().with_checks(false).flatten().take(128) {
        let k = String::from_utf8_lossy(a.key.as_ref()).into_owned();
        let val =
            a.normalized_value(XmlVersion::Explicit1_0).map(|c| c.into_owned()).unwrap_or_else(|_| String::from_utf8_lossy(&a.value).into_owned());
        v.push((k, val));
    }
    v
}

fn get<'a>(a: &'a Attrs, k: &str) -> Option<&'a str> {
    a.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str())
}

fn local(q: &str) -> &str {
    q.rsplit(':').next().unwrap_or(q)
}

enum Ev {
    Start(String, Attrs),
    End(String),
    Text(String),
}

/// Stream XML events (empty elements become start + end). Malformed XML ends the stream.
fn events(xml: &[u8], mut f: impl FnMut(Ev)) {
    let mut r = quick_xml::Reader::from_reader(xml);
    let cfg = r.config_mut();
    cfg.trim_text(false);
    cfg.check_end_names = false;
    cfg.allow_unmatched_ends = true;
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match r.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => f(Ev::Start(String::from_utf8_lossy(e.name().as_ref()).into_owned(), attrs_of(&e))),
            Ok(Event::Empty(e)) => {
                let n = String::from_utf8_lossy(e.name().as_ref()).into_owned();
                f(Ev::Start(n.clone(), attrs_of(&e)));
                f(Ev::End(n));
            }
            Ok(Event::End(e)) => f(Ev::End(String::from_utf8_lossy(e.name().as_ref()).into_owned())),
            Ok(Event::Text(t)) => f(Ev::Text(t.decode().map(|c| c.into_owned()).unwrap_or_default())),
            Ok(Event::CData(t)) => f(Ev::Text(String::from_utf8_lossy(&t).into_owned())),
            Ok(Event::GeneralRef(r)) => {
                let name = String::from_utf8_lossy(&r).into_owned();
                let s = match name.as_str() {
                    "amp" => "&".to_string(),
                    "lt" => "<".to_string(),
                    "gt" => ">".to_string(),
                    "quot" => "\"".to_string(),
                    "apos" => "'".to_string(),
                    _ => r.resolve_char_ref().ok().flatten().map(|c| c.to_string()).unwrap_or_default(),
                };
                f(Ev::Text(s));
            }
            Ok(Event::Eof) | Err(_) => break,
            Ok(_) => {}
        }
    }
}

#[derive(Default)]
struct Styles {
    map: HashMap<String, StyleInfo>,
    lists: HashMap<String, Vec<bool>>,
    page_layouts: HashMap<String, SectionProps>,
    master_pages: HashMap<String, SectionProps>,
    default_master: Option<String>,
    default_section: SectionProps,
}

impl Styles {
    fn read(&mut self, xml: &[u8], auto_section_is_auto: bool) {
        let mut in_auto = false;
        let mut cur: Option<(String, StyleInfo)> = None;
        let mut list: Option<(String, Vec<bool>)> = None;
        let mut page_layout: Option<(String, SectionProps)> = None;
        let mut master_page: Option<(String, String)> = None;
        let mut master_layouts = Vec::new();
        events(xml, |ev| match ev {
            Ev::Start(q, a) => match local(&q) {
                "automatic-styles" => in_auto = true,
                "page-layout" if q.starts_with("style:") => {
                    page_layout = get(&a, "style:name").map(|name| (name.to_string(), SectionProps::default()));
                }
                "page-layout-properties" if page_layout.is_some() => {
                    if let Some((_, props)) = &mut page_layout {
                        read_page_layout(props, &a);
                    }
                }
                "master-page" if q.starts_with("style:") => {
                    master_page =
                        Some((get(&a, "style:name").unwrap_or("").to_string(), get(&a, "style:page-layout-name").unwrap_or("").to_string()));
                }
                "style" if q.starts_with("style:") => {
                    if let Some(name) = get(&a, "style:name") {
                        let info = StyleInfo {
                            parent: get(&a, "style:parent-style-name").map(String::from),
                            display: get(&a, "style:display-name").map(String::from),
                            master_page: get(&a, "style:master-page-name").map(String::from),
                            auto: in_auto && auto_section_is_auto,
                            outline: get(&a, "style:default-outline-level").and_then(|v| v.parse::<u8>().ok()),
                            ..Default::default()
                        };
                        cur = Some((name.to_string(), info));
                    }
                }
                "section-properties" => {
                    if let Some((_, s)) = &mut cur {
                        s.section_columns = Some(Columns::default());
                    }
                }
                "columns" => {
                    if let Some((_, s)) = &mut cur
                        && let Some(columns) = &mut s.section_columns
                    {
                        if let Some(n) = get(&a, "fo:column-count").and_then(|v| v.parse::<u32>().ok()) {
                            columns.count = n.clamp(1, 45);
                        }
                        if let Some(gap) = get(&a, "fo:column-gap").and_then(length).filter(|v| *v >= 0.0 && *v <= 10_000.0) {
                            columns.space = gap;
                        }
                    }
                }
                "column-sep" => {
                    if let Some((_, s)) = &mut cur
                        && let Some(columns) = &mut s.section_columns
                    {
                        columns.separator = get(&a, "style:width").and_then(length).is_some_and(|w| w > 0.0);
                    }
                }
                "text-properties" => {
                    if let Some((_, s)) = &mut cur {
                        let d = &mut s.fmt;
                        if let Some(w) = get(&a, "fo:font-weight") {
                            d.bold = Some(w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600));
                        }
                        if let Some(v) = get(&a, "fo:font-style") {
                            d.italic = Some(v == "italic" || v == "oblique");
                        }
                        if let Some(v) = get(&a, "style:text-underline-style") {
                            d.underline = Some(v != "none");
                        }
                        if let Some(v) = get(&a, "style:text-line-through-style") {
                            d.strike = Some(v != "none");
                        }
                        if let Some(v) = get(&a, "style:text-position") {
                            let v = v.trim();
                            let first = v.split_whitespace().next().unwrap_or("");
                            let pct = first.trim_end_matches('%').parse::<f32>().unwrap_or(0.0);
                            d.sup = Some(first == "super" || pct > 0.0);
                            d.sub = Some(first == "sub" || pct < 0.0);
                        }
                        if let Some(c) = get(&a, "fo:color").and_then(model::parse_color) {
                            d.color = Some(c);
                        }
                        if let Some(c) = get(&a, "fo:background-color").and_then(model::parse_color) {
                            d.background = Some(c);
                        }
                        if let Some(sz) = get(&a, "fo:font-size").and_then(length).filter(|v| *v >= 1.0 && *v <= 1638.0) {
                            d.size = Some(sz);
                        }
                        // ODF has no size threshold: kerning on is kerning from the smallest size.
                        if let Some(v) = get(&a, "style:letter-kerning") {
                            d.kern = Some(if v == "true" { 1.0 } else { 0.0 });
                        }
                        if let Some(fam) = get(&a, "fo:font-family").or_else(|| get(&a, "style:font-name")) {
                            let fam = fam.split(',').next().unwrap_or("").trim().trim_matches(['\'', '"']).to_string();
                            if model::is_mono(&fam) || get(&a, "style:font-pitch") == Some("fixed") {
                                d.code = Some(true);
                            } else if !fam.is_empty() {
                                d.font = Some(fam);
                            }
                        }
                    }
                }
                "table-cell-properties" => {
                    if let Some((_, s)) = &mut cur
                        && let Some(c) = get(&a, "fo:background-color").and_then(model::parse_color)
                    {
                        s.cell_background = Some(c);
                    }
                }
                "table-properties" => {
                    if let Some((_, s)) = &mut cur {
                        s.rtl = writes_rtl(get(&a, "style:writing-mode"));
                    }
                }
                "graphic-properties" => {
                    if let Some((_, s)) = &mut cur {
                        s.graphic = Some(a);
                    }
                }
                "paragraph-properties" => {
                    if let Some((_, s)) = &mut cur {
                        s.rtl = writes_rtl(get(&a, "style:writing-mode")).or(s.rtl);
                        s.para_background = get(&a, "fo:background-color").and_then(model::parse_color).or(s.para_background);
                        s.align = match get(&a, "fo:text-align") {
                            Some("center") => Some(Align::Center),
                            Some("end") | Some("right") => Some(Align::Right),
                            Some("justify") => Some(Align::Justify),
                            Some("start") | Some("left") => Some(Align::Left),
                            _ => s.align,
                        };
                        if get(&a, "fo:break-before") == Some("page") {
                            s.page_break = true;
                        }
                        s.page_num_start = get(&a, "style:page-number").and_then(|v| v.parse::<u32>().ok()).filter(|n| (1..=32_767).contains(n));
                        if get(&a, "fo:border-bottom").is_some_and(|b| b != "none") {
                            s.border_bottom = true;
                        }
                    }
                }
                "list-style" => list = get(&a, "style:name").map(|n| (n.to_string(), vec![false; 10])),
                "list-level-style-number" | "list-level-style-bullet" | "list-level-style-image" => {
                    if let Some((_, v)) = &mut list {
                        let lv = get(&a, "text:level").and_then(|l| l.parse::<usize>().ok()).unwrap_or(1).clamp(1, 10);
                        let ordered = local(&q) == "list-level-style-number" && get(&a, "style:num-format").is_some_and(|f| !f.is_empty());
                        if let Some(slot) = v.get_mut(lv - 1) {
                            *slot = ordered;
                        }
                    }
                }
                _ => {}
            },
            Ev::End(q) => match local(&q) {
                "automatic-styles" => in_auto = false,
                "page-layout" if q.starts_with("style:") => {
                    if let Some((name, props)) = page_layout.take()
                        && self.page_layouts.len() < 10_000
                    {
                        self.page_layouts.insert(name, props);
                    }
                }
                "master-page" if q.starts_with("style:") => {
                    if let Some((name, layout)) = master_page.take()
                        && !name.is_empty()
                        && !layout.is_empty()
                    {
                        master_layouts.push((name, layout));
                    }
                }
                "style" if q.starts_with("style:") => {
                    if let Some((n, s)) = cur.take()
                        && self.map.len() < 100_000
                    {
                        self.map.insert(n, s);
                    }
                }
                "list-style" => {
                    if let Some((n, v)) = list.take() {
                        self.lists.insert(n, v);
                    }
                }
                _ => {}
            },
            Ev::Text(_) => {}
        });
        for (name, layout) in master_layouts {
            if let Some(props) = self.page_layouts.get(&layout).cloned()
                && self.master_pages.len() < 10_000
            {
                if self.default_master.is_none() {
                    self.default_master = Some(name.clone());
                    self.default_section = props.clone();
                }
                self.master_pages.insert(name, props);
            }
        }
    }

    fn page_section(&self, name: &str) -> Option<(String, SectionProps)> {
        let chain = self.chain(name);
        let master = chain.iter().find_map(|(_, s)| s.master_page.as_deref())?;
        let mut props = self.master_pages.get(master)?.clone();
        props.page_num_start = chain.iter().find_map(|(_, s)| s.page_num_start);
        props.page_num_type_present = props.page_num_start.is_some();
        Some((master.to_string(), props))
    }

    fn section_columns(&self, name: &str) -> Option<Columns> {
        self.chain(name).iter().find_map(|(_, s)| s.section_columns.clone())
    }

    fn chain<'a>(&'a self, name: &'a str) -> Vec<(&'a str, &'a StyleInfo)> {
        let mut out = Vec::new();
        let mut cur = Some(name);
        while let Some(n) = cur {
            if out.len() >= 16 {
                break;
            }
            let Some(s) = self.map.get(n) else { break };
            if out.iter().any(|(m, _): &(&str, &StyleInfo)| *m == n) {
                break;
            }
            out.push((n, s));
            cur = s.parent.as_deref();
        }
        out
    }

    /// Text formatting of a text style (whole chain).
    fn text_fmt(&self, name: &str, base: &Fmt) -> Fmt {
        let mut f = base.clone();
        for (_, s) in self.chain(name).iter().rev() {
            s.fmt.apply(&mut f);
        }
        f
    }

    /// The writing direction of a paragraph or table style (whole chain).
    fn rtl(&self, name: &str) -> Option<bool> {
        self.chain(name).iter().find_map(|(_, s)| s.rtl)
    }

    /// Property `key` of a frame style (whole chain).
    fn graphic<'a>(&'a self, name: &'a str, key: &str) -> Option<&'a str> {
        self.chain(name).iter().find_map(|(_, s)| s.graphic.as_ref().and_then(|a| get(a, key)))
    }

    /// Background colour of a table-cell style (whole chain).
    fn cell_background(&self, name: &str) -> Option<Rgb> {
        self.chain(name).iter().find_map(|(_, s)| s.cell_background)
    }

    /// Paragraph kind, alignment, page break, rule and base formatting. The text formatting of
    /// every style in the chain applies (automatic and common, ODF 1.3 §16.2 inheritance), except
    /// the style that gives the paragraph its kind and that style's ancestors: their formatting
    /// is the kind's own look (a heading's size and colour), not direct formatting. `Standard`,
    /// the default paragraph style, holds document defaults and is left out too.
    fn para(&self, name: &str) -> (Kind, Option<Align>, bool, bool, Fmt) {
        let chain = self.chain(name);
        let mut kind = Kind::Normal;
        let mut kind_at = chain.len();
        for (i, (n, s)) in chain.iter().enumerate() {
            kind_at = i;
            let dn = s.display.as_deref().unwrap_or(n).to_ascii_lowercase().replace("_20_", " ");
            let nn = n.to_ascii_lowercase().replace("_20_", " ");
            for cand in [dn.as_str(), nn.as_str()] {
                if let Some(d) = cand.strip_prefix("heading ").and_then(|r| r.trim().parse::<u8>().ok()) {
                    kind = Kind::Heading(d.clamp(1, 6));
                } else if cand == "title" {
                    kind = Kind::Title;
                } else if cand == "quotations" || cand == "quote" {
                    kind = Kind::Quote;
                } else if cand == "preformatted text" || cand == "source text" || cand == "code" {
                    kind = Kind::Code;
                }
            }
            if kind != Kind::Normal {
                break;
            }
            if let Some(o) = s.outline.filter(|o| (1..=10).contains(o)) {
                kind = Kind::Heading(o.min(6));
                break;
            }
            kind_at = chain.len();
        }
        let align = chain.iter().find_map(|(_, s)| s.align);
        let pb = chain.iter().take_while(|(_, s)| s.auto).any(|(_, s)| s.page_break);
        let rule = chain.iter().any(|(_, s)| s.border_bottom);
        let mut f = Fmt::default();
        for (_, s) in chain.iter().take(kind_at).rev().filter(|(n, s)| s.auto || *n != "Standard") {
            s.fmt.apply(&mut f);
        }
        (kind, align, pb, rule, f)
    }
}

struct TableB {
    bidi: bool,
    rows: Vec<Vec<Cell>>,
    row: Vec<Cell>,
    /// Covered cells still owed to the previous cell's column span.
    hcover: usize,
}

/// Most form controls read from a file, and the longest label or name kept.
const MAX_FORM_CONTROLS: usize = 20_000;
const MAX_FORM_TEXT: usize = 255;

/// The check boxes and radio choices of `office:forms`, by id: each control and its label.
fn read_forms(xml: &[u8]) -> HashMap<String, (ContentControl, String)> {
    let mut out = HashMap::new();
    // The numbers of the forms being read, innermost last. A form in another is one of its own.
    let (mut inside, mut open, mut forms) = (false, Vec::<u32>::new(), 0u32);
    events(xml, |ev| match ev {
        Ev::Start(q, _) if q == "office:forms" => inside = true,
        Ev::End(q) if q == "office:forms" => {
            inside = false;
            open.clear();
        }
        Ev::Start(q, _) if inside && q == "form:form" => {
            forms = forms.saturating_add(1);
            open.push(forms);
        }
        Ev::End(q) if q == "form:form" => {
            open.pop();
        }
        Ev::Start(q, a) if inside && out.len() < MAX_FORM_CONTROLS && matches!(q.as_str(), "form:radio" | "form:checkbox") => {
            let text =
                |k: &str| get(&a, k).map(|v| v.chars().filter(|c| !c.is_control()).take(MAX_FORM_TEXT).collect::<String>()).unwrap_or_default();
            let yes = |k: &str| get(&a, k).map(|v| v == "true");
            let mut c = if q == "form:radio" {
                let default_selected = yes("form:selected").unwrap_or(false);
                let state = RadioState { form: open.last().copied().unwrap_or(0).max(1), group: text("form:name"), default_selected };
                ContentControl::new_radio(state, yes("form:current-selected").unwrap_or(default_selected))
            } else {
                let on = get(&a, "form:current-state").or_else(|| get(&a, "form:state")) == Some("checked");
                let mut c = ContentControl::new(ControlKind::check_box());
                if let ControlKind::CheckBox { checked, .. } = &mut c.kind {
                    *checked = on;
                }
                c.tag = text("form:name");
                c
            };
            let label = text("form:label");
            c.title = if label.is_empty() { text("form:title") } else { label.clone() };
            if yes("form:disabled") == Some(true) {
                c.lock = ControlLock::ContentLocked;
            }
            for id in ["form:id", "xml:id"] {
                if let Some(id) = get(&a, id) {
                    out.entry(id.to_string()).or_insert_with(|| (c.clone(), label.clone()));
                }
            }
        }
        _ => {}
    });
    out
}

struct Body<'a> {
    styles: &'a Styles,
    forms: HashMap<String, (ContentControl, String)>,
    zip: &'a mut dyn FnMut(&str) -> Option<Vec<u8>>,
    current_master: Option<String>,
    current_section: SectionProps,
    section_stack: Vec<SectionProps>,
    section_starts: Vec<(usize, SectionProps)>,
    containers: Vec<Vec<FBlock>>,
    fmt: Vec<Fmt>,
    para: Option<Para>,
    para_cont: bool,
    /// Open lists: (style name, item open, item used).
    lists: Vec<(Option<String>, bool)>,
    item_used: Vec<bool>,
    /// Lists outside the table cells being read.
    lists_saved: Vec<(Vec<(Option<String>, bool)>, Vec<bool>)>,
    tables: Vec<TableB>,
    cells: Vec<Cell>,
    in_text: bool,
    skip: usize,
    depth: usize,
    frame: Option<Frame>,
    /// What was being read outside the text boxes that are open.
    outside: Vec<Outside>,
    in_desc: bool,
    /// What is left of [`MAX_EXTRA_SPACES`].
    spaces_left: usize,
    /// What is left of [`MAX_TEXT_BOXES`].
    boxes_left: usize,
}

fn new_frame(a: &Attrs) -> Frame {
    Frame { w: get(a, "svg:width").and_then(length), h: get(a, "svg:height").and_then(length), attrs: a.clone(), ..Default::default() }
}

/// A `draw:frame` being read, or a drawn shape with text.
#[derive(Default)]
struct Frame {
    w: Option<f32>,
    h: Option<f32>,
    picture: Option<Vec<u8>>,
    alt: String,
    title: String,
    in_title: bool,
    /// What its text box holds.
    text: Option<Vec<FBlock>>,
    attrs: Attrs,
}

struct Outside {
    frame: Option<Frame>,
    para: Option<Para>,
    para_cont: bool,
    fmt: Vec<Fmt>,
    lists: Vec<(Option<String>, bool)>,
    item_used: Vec<bool>,
}

/// Most text boxes read from one file.
const MAX_TEXT_BOXES: usize = 20_000;

/// Most spaces the document's `text:s` elements add beyond the one each stands for: each says
/// how many spaces it is, so many small elements would expand a small file into gigabytes.
const MAX_EXTRA_SPACES: usize = 4 << 20;

impl Body<'_> {
    /// The text box in a frame starts: what is around it waits.
    fn open_box(&mut self) -> bool {
        if self.outside.len() >= model::MAX_DEPTH || self.boxes_left == 0 || self.frame.is_none() {
            return false;
        }
        self.boxes_left -= 1;
        self.outside.push(Outside {
            frame: self.frame.take(),
            para: self.para.take(),
            para_cont: std::mem::take(&mut self.para_cont),
            fmt: std::mem::take(&mut self.fmt),
            lists: std::mem::take(&mut self.lists),
            item_used: std::mem::take(&mut self.item_used),
        });
        self.containers.push(Vec::new());
        true
    }

    fn close_box(&mut self) {
        let Some(outside) = self.outside.pop() else { return };
        self.end_para();
        let blocks = if self.containers.len() > 1 { self.containers.pop().unwrap_or_default() } else { Vec::new() };
        Outside { frame: self.frame, para: self.para, para_cont: self.para_cont, fmt: self.fmt, lists: self.lists, item_used: self.item_used } =
            outside;
        if let Some(fr) = &mut self.frame {
            fr.text = Some(blocks);
        }
    }

    /// The shape of a frame's text box, as its style draws and places it.
    fn box_shape(&self, fr: &Frame) -> InlineObject {
        let style = get(&fr.attrs, "draw:style-name").unwrap_or("");
        let prop = |k: &str| self.styles.graphic(style, k);
        let side = |v: Option<f32>, d: f32| v.filter(|v| v.is_finite()).unwrap_or(d).clamp(1.0, 1584.0);
        let fill = match prop("draw:fill") {
            Some("none") => None,
            _ => prop("draw:fill-color").or_else(|| prop("fo:background-color")).and_then(model::parse_color),
        };
        // `0.75pt solid #000000`, or the stroke of a drawn shape.
        let border = prop("fo:border").or_else(|| prop("fo:border-top")).filter(|b| *b != "none");
        let (stroke, stroke_width) = match border {
            Some(b) => (b.split_whitespace().find_map(model::parse_color), b.split_whitespace().find_map(length).unwrap_or(0.75)),
            None if prop("draw:stroke") == Some("solid") => {
                (prop("svg:stroke-color").and_then(model::parse_color), prop("svg:stroke-width").and_then(length).unwrap_or(0.75))
            }
            None => (None, 0.0),
        };
        let mut float = Float::default();
        if get(&fr.attrs, "text:anchor-type") != Some("as-char") {
            let at = |k: &str| get(&fr.attrs, k).and_then(length).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(-1584.0, 1584.0);
            let on_page = get(&fr.attrs, "text:anchor-type") == Some("page");
            let rel = |k: &str, own: Anchor| match prop(k) {
                Some("page") => Anchor::Page,
                Some("page-content") => Anchor::Margin,
                None if on_page => Anchor::Page,
                _ => own,
            };
            float.wrap = match (prop("style:wrap"), prop("style:run-through")) {
                (Some("none"), _) => Wrap::TopAndBottom,
                (Some("run-through"), Some("background")) => Wrap::BehindText,
                (Some("run-through"), _) => Wrap::InFrontOfText,
                _ => Wrap::Square,
            };
            (float.x, float.y) = (at("svg:x"), at("svg:y"));
            (float.h_rel, float.v_rel) = (rel("style:horizontal-rel", Anchor::Column), rel("style:vertical-rel", Anchor::Paragraph));
            float.h_align = match prop("style:horizontal-pos") {
                Some("left") => Some(FloatAlign::Start),
                Some("center") => Some(FloatAlign::Center),
                Some("right") => Some(FloatAlign::End),
                _ => None,
            };
            float.v_align = match prop("style:vertical-pos") {
                Some("top") => Some(FloatAlign::Start),
                Some("middle") => Some(FloatAlign::Center),
                Some("bottom") => Some(FloatAlign::End),
                _ => None,
            };
            let dist = |k: &str| prop(k).and_then(length).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1584.0);
            (float.dist, float.dist_top, float.dist_bottom) = (dist("fo:margin-left"), dist("fo:margin-top"), dist("fo:margin-bottom"));
        }
        float.z_order = get(&fr.attrs, "draw:z-index").and_then(|v| v.parse().ok()).unwrap_or(0);
        let alt = |s: &str| s.trim().chars().take(doc4me_doc::para::MAX_ALT_TEXT).collect::<String>();
        (float.alt.text, float.alt.title) = (alt(&fr.alt), alt(&fr.title));
        InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: side(fr.w, 144.0),
            h: side(fr.h, 36.0),
            fill,
            stroke,
            stroke_width: if stroke.is_some() { stroke_width.clamp(0.05, 100.0) } else { 0.0 },
            float,
            story: None,
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        }
    }

    /// The frame ends: its picture or text box goes into the paragraph.
    fn close_frame(&mut self) {
        let Some(mut fr) = self.frame.take() else { return };
        let inline = if let Some(blocks) = fr.text.take() {
            let shape = self.box_shape(&fr);
            Some(Inline::TextBox(Box::new(model::TextBox { shape, blocks })))
        } else {
            let alt = if fr.alt.trim().is_empty() { fr.title.trim() } else { fr.alt.trim() };
            fr.picture.take().and_then(|data| make_img(data, fr.w, fr.h, alt)).map(Inline::Image)
        };
        let Some(inline) = inline else { return };
        if self.para.is_none() {
            self.start_para(None, None);
        }
        if let Some(p) = &mut self.para {
            p.inlines.push(inline);
        }
    }

    fn container(&mut self) -> &mut Vec<FBlock> {
        if self.containers.is_empty() {
            self.containers.push(Vec::new());
        }
        let n = self.containers.len() - 1;
        &mut self.containers[n]
    }

    fn record_section(&mut self, props: SectionProps) {
        let block = self.container().len();
        if let Some((last_block, last_props)) = self.section_starts.last_mut()
            && *last_block == block
        {
            *last_props = props;
        } else {
            self.section_starts.push((block, props));
        }
    }

    fn cur_fmt(&self) -> Fmt {
        self.fmt.last().cloned().unwrap_or_default()
    }

    fn start_para(&mut self, style: Option<&str>, heading: Option<u8>) {
        self.end_para();
        if self.containers.len() == 1
            && self.tables.is_empty()
            && let Some(name) = style
            && let Some((master, mut section)) = self.styles.page_section(name)
            && (self.current_master.as_deref() != Some(master.as_str()) || section.page_num_start.is_some())
        {
            section.start = SectionStart::NextPage;
            self.current_master = Some(master);
            self.current_section = section.clone();
            self.record_section(section);
        }
        let (mut kind, align, pb, rule, base) = style.map(|s| self.styles.para(s)).unwrap_or((Kind::Normal, None, false, false, Fmt::default()));
        if let Some(h) = heading {
            kind = Kind::Heading(h.clamp(1, 6));
        }
        let mut p = Para { kind, align, page_break: pb, ..Default::default() };
        if let Some(name) = style {
            p.bidi = self.styles.rtl(name);
            p.shading = self.styles.chain(name).iter().find_map(|(_, s)| s.para_background);
        }
        if rule && kind == Kind::Normal {
            p.kind = Kind::Rule;
        }
        if let Some(lv) = self.lists.len().checked_sub(1)
            && self.lists.last().is_some_and(|l| l.1)
        {
            let style = self.lists.iter().rev().find_map(|l| l.0.clone());
            let ordered = style.and_then(|s| self.styles.lists.get(&s)).and_then(|v| v.get(lv.min(9)).copied()).unwrap_or(false);
            p.list = Some(ListInfo { ordered, level: lv.min(8) as u8 });
            self.para_cont = self.item_used.last().copied().unwrap_or(false);
            if let Some(u) = self.item_used.last_mut() {
                *u = true;
            }
        } else {
            self.para_cont = false;
        }
        self.fmt.push(base);
        self.para = Some(p);
    }

    fn end_para(&mut self) {
        let Some(mut p) = self.para.take() else { return };
        self.fmt.pop();
        if p.kind != Kind::Code {
            p.trim();
        }
        if p.kind == Kind::Rule && !p.is_empty() {
            p.kind = Kind::Normal;
        }
        if matches!(p.kind, Kind::Code | Kind::Heading(_) | Kind::Title) {
            for i in &mut p.inlines {
                if let Inline::Text(_, f) = i {
                    if p.kind == Kind::Code {
                        f.code = false;
                        f.font = None;
                    }
                    f.size = None;
                }
            }
        }
        let cont = std::mem::take(&mut self.para_cont);
        let level = p.list.map(|l| l.level);
        let c = self.container();
        if cont
            && let Some(FBlock::Para(prev)) = c.last_mut()
            && prev.list.is_some()
            && prev.list.map(|l| l.level) == level
        {
            prev.push_text("\n", &Fmt::default());
            prev.inlines.extend(p.inlines);
            return;
        }
        c.push(FBlock::Para(p));
    }

    fn push_text(&mut self, t: &str) {
        let f = self.cur_fmt();
        if self.para.is_none() {
            if t.trim().is_empty() {
                return;
            }
            self.start_para(None, None);
        }
        if let Some(p) = &mut self.para {
            p.push_text(t, &f);
        }
    }

    fn text(&mut self, t: &str) {
        if self.skip > 0 || !self.in_text {
            return;
        }
        if self.in_desc {
            if let Some(fr) = &mut self.frame {
                if fr.in_title { fr.title.push_str(t) } else { fr.alt.push_str(t) }
            }
            return;
        }
        let Some(p) = &self.para else {
            return;
        };
        // Collapse XML whitespace.
        let mut prev_space = match p.inlines.last() {
            Some(Inline::Text(x, _)) => x.ends_with([' ', '\n', '\t']),
            Some(_) => false,
            None => true,
        };
        let mut s = String::with_capacity(t.len());
        for c in t.chars() {
            if matches!(c, ' ' | '\t' | '\n' | '\r') {
                if !prev_space {
                    s.push(' ');
                    prev_space = true;
                }
            } else {
                s.push(c);
                prev_space = false;
            }
        }
        if !s.is_empty() {
            self.push_text(&s);
        }
    }

    fn start(&mut self, q: &str, a: &Attrs) {
        self.depth += 1;
        if q == "office:text" {
            self.in_text = true;
            return;
        }
        if self.skip > 0 {
            self.skip += 1;
            return;
        }
        if !self.in_text {
            return;
        }
        match local(q) {
            "note"
            | "annotation"
            | "tracked-changes"
            | "sequence-decls"
            | "forms"
            | "variable-decls"
            | "user-field-decls"
            | "index-title-template"
            | "table-of-content-source" => {
                self.skip = 1;
            }
            "p" | "h" if !self.in_desc => {
                let h = if local(q) == "h" { Some(get(a, "text:outline-level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1)) } else { None };
                self.start_para(get(a, "text:style-name"), h);
            }
            "section" if q.starts_with("text:") => {
                self.end_para();
                if self.containers.len() == 1 && self.tables.is_empty() {
                    self.section_stack.push(self.current_section.clone());
                    if let Some(columns) = get(a, "text:style-name").and_then(|name| self.styles.section_columns(name)) {
                        let mut section = self.current_section.clone();
                        // Page-number restarts belong to a page style, not to an ODF text section.
                        section.page_num_start = None;
                        section.page_num_type_present = false;
                        section.columns = columns;
                        section.start = SectionStart::Continuous;
                        self.current_section = section.clone();
                        self.record_section(section);
                    }
                }
            }
            "span" => {
                let base = self.cur_fmt();
                let f = match get(a, "text:style-name") {
                    Some(s) => self.styles.text_fmt(s, &base),
                    None => base,
                };
                self.fmt.push(f);
            }
            "a" => {
                let mut f = self.cur_fmt();
                if let Some(h) = get(a, "xlink:href").filter(|h| !h.is_empty()) {
                    f.link = model::kept_link(h);
                }
                if let Some(s) = get(a, "text:style-name") {
                    f = self.styles.text_fmt(s, &f);
                }
                self.fmt.push(f);
            }
            // Outside a paragraph `push_text` drops spaces, so they cost no budget.
            "s" if self.para.is_some() => {
                let n = get(a, "text:c").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 1000);
                let extra = (n - 1).min(self.spaces_left);
                self.spaces_left -= extra;
                self.push_text(&" ".repeat(1 + extra));
            }
            "s" => {}
            "tab" => self.push_text("\t"),
            "line-break" => self.push_text("\n"),
            "bookmark" | "bookmark-start" => {
                if let Some(n) = get(a, "text:name") {
                    if self.para.is_none() {
                        self.start_para(None, None);
                    }
                    if let Some(p) = &mut self.para {
                        p.inlines.push(Inline::Anchor(n.to_string()));
                    }
                }
            }
            "list" => {
                self.end_para();
                if self.lists.len() < 64 {
                    self.lists.push((get(a, "text:style-name").map(String::from), false));
                    self.item_used.push(false);
                } else {
                    self.skip = 1;
                }
            }
            "list-item" | "list-header" => {
                if let Some(l) = self.lists.last_mut() {
                    l.1 = true;
                }
                if let Some(u) = self.item_used.last_mut() {
                    *u = false;
                }
            }
            "table" if q.starts_with("table:") => {
                self.end_para();
                if self.tables.len() >= model::MAX_DEPTH {
                    self.skip = 1;
                    return;
                }
                self.tables.push(TableB {
                    rows: Vec::new(),
                    row: Vec::new(),
                    hcover: 0,
                    bidi: get(a, "table:style-name").and_then(|n| self.styles.rtl(n)).unwrap_or(false),
                });
            }
            "table-row" => {
                if let Some(t) = self.tables.last_mut() {
                    t.row.clear();
                    t.hcover = 0;
                }
            }
            "table-cell" => {
                self.end_para();
                let span = get(a, "table:number-columns-spanned").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).clamp(1, 63);
                let rows = get(a, "table:number-rows-spanned").and_then(|v| v.parse::<u32>().ok()).unwrap_or(1).clamp(1, 1000);
                let shading = get(a, "table:style-name").and_then(|s| self.styles.cell_background(s));
                if let Some(t) = self.tables.last_mut() {
                    t.hcover = span as usize - 1;
                }
                self.cells.push(Cell { colspan: span, rowspan: rows, shading, ..Default::default() });
                self.containers.push(Vec::new());
                self.lists_saved.push((std::mem::take(&mut self.lists), std::mem::take(&mut self.item_used)));
            }
            "covered-table-cell" => {
                if let Some(t) = self.tables.last_mut() {
                    if t.hcover > 0 {
                        t.hcover -= 1;
                    } else if t.row.len() < 63 {
                        t.row.push(Cell { covered: true, ..Default::default() });
                    }
                }
            }
            "frame" => {
                self.frame = Some(new_frame(a));
            }
            "text-box" => {
                if let Some(fr) = &mut self.frame
                    && fr.h.is_none()
                {
                    fr.h = get(a, "fo:min-height").and_then(length);
                }
                if !self.open_box() {
                    self.skip = 1;
                }
            }
            // A drawn shape's text is its own, not the paragraph's.
            "custom-shape" | "rect" | "ellipse" | "circle" if q.starts_with("draw:") => {
                self.frame = Some(new_frame(a));
                if !self.open_box() {
                    self.skip = 1;
                }
            }
            "image" => {
                if let Some(href) = get(a, "xlink:href")
                    && let Some(fr) = &mut self.frame
                    && fr.picture.is_none()
                {
                    let path = href.trim_start_matches("./");
                    fr.picture = (self.zip)(path);
                }
            }
            "control" if q == "draw:control" => {
                let Some((control, label)) = get(a, "draw:control").and_then(|id| self.forms.get(id)).cloned() else { return };
                let ControlKind::CheckBox { checked, checked_char, unchecked_char, .. } = &control.kind else { return };
                let text = if *checked { *checked_char } else { *unchecked_char }.to_string();
                if self.para.is_none() {
                    self.start_para(None, None);
                }
                let fmt = self.cur_fmt();
                if let Some(p) = &mut self.para {
                    p.inlines.push(Inline::Control(Box::new(model::FormControl { control, text, fmt })));
                    // The label shows beside the mark; saving puts it back in the control.
                    if !label.is_empty() {
                        p.inlines.push(Inline::Text(format!(" {label}"), Fmt::default()));
                    }
                }
            }
            "desc" | "title" if self.frame.is_some() => {
                self.in_desc = true;
                if let Some(fr) = &mut self.frame {
                    fr.in_title = local(q) == "title";
                }
            }
            _ => {}
        }
    }

    fn end(&mut self, q: &str) {
        self.depth = self.depth.saturating_sub(1);
        if q == "office:text" {
            self.end_para();
            self.in_text = false;
            return;
        }
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        if !self.in_text {
            return;
        }
        match local(q) {
            "p" | "h" if !self.in_desc => self.end_para(),
            "section" if q.starts_with("text:") => {
                self.end_para();
                if self.containers.len() == 1
                    && self.tables.is_empty()
                    && let Some(section) = self.section_stack.pop()
                {
                    self.current_section = section.clone();
                    self.record_section(section);
                }
            }
            "span" | "a" if self.fmt.len() > usize::from(self.para.is_some()) => {
                self.fmt.pop();
            }
            "list" => {
                self.end_para();
                self.lists.pop();
                self.item_used.pop();
            }
            "list-item" | "list-header" => {
                self.end_para();
                if let Some(l) = self.lists.last_mut() {
                    l.1 = false;
                }
            }
            "table-cell" => {
                self.end_para();
                let blocks = if self.containers.len() > 1 { self.containers.pop().unwrap_or_default() } else { Vec::new() };
                (self.lists, self.item_used) = self.lists_saved.pop().unwrap_or_default();
                let mut cell = self.cells.pop().unwrap_or_default();
                cell.blocks = blocks;
                if let Some(t) = self.tables.last_mut()
                    && t.row.len() < 63
                {
                    t.row.push(cell);
                }
            }
            "table-row" => {
                if let Some(t) = self.tables.last_mut() {
                    let r = std::mem::take(&mut t.row);
                    if !r.is_empty() && t.rows.len() < doc4me_doc::table::MAX_ROWS {
                        t.rows.push(r);
                    }
                }
            }
            "table-header-rows" => {
                if let Some(t) = self.tables.last_mut() {
                    for r in &mut t.rows {
                        for c in r {
                            c.header = true;
                        }
                    }
                }
            }
            "table" if q.starts_with("table:") => {
                self.end_para();
                if let Some(t) = self.tables.pop()
                    && !t.rows.is_empty()
                {
                    self.container().push(FBlock::Table(FTable { rows: t.rows, widths: Vec::new(), borderless: false, bidi: t.bidi }));
                }
            }
            "desc" | "title" => self.in_desc = false,
            "frame" => self.close_frame(),
            "text-box" => self.close_box(),
            "custom-shape" | "rect" | "ellipse" | "circle" if q.starts_with("draw:") => {
                self.close_box();
                let blank = |b: &FBlock| matches!(b, FBlock::Para(p) if p.is_empty());
                if self.frame.as_ref().and_then(|fr| fr.text.as_ref()).is_some_and(|t| t.iter().all(blank)) {
                    self.frame = None;
                }
                self.close_frame();
            }
            _ => {}
        }
    }
}

fn read_entry(z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
    let f = z.by_name(name).ok()?;
    if f.size() > MAX_ENTRY {
        return None;
    }
    let mut out = Vec::new();
    f.take(MAX_ENTRY).read_to_end(&mut out).ok()?;
    Some(out)
}

/// The pictures a package's frames point at, within one byte budget. Each entry is inflated
/// at most once, and only when the size it declares fits in what is left; the bytes inflated
/// (even from an entry bigger than it declares) and every later copy are charged, so repeated
/// references and lying entries can't go past the budget, and nothing is inflated after it.
struct Pictures {
    /// Entry name → its bytes (`None`: missing, unreadable or over the budget; not retried).
    seen: HashMap<String, Option<Vec<u8>>>,
    /// Bytes still allowed.
    room: u64,
}

impl Pictures {
    fn new(budget: u64) -> Self {
        Pictures { seen: HashMap::new(), room: budget }
    }

    /// The bytes of entry `name`, or `None` when it can't be read or doesn't fit.
    fn get(&mut self, z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
        if let Some(hit) = self.seen.get(name) {
            let d = hit.as_ref().filter(|d| d.len() as u64 <= self.room)?;
            self.room = self.room.saturating_sub(d.len() as u64);
            return Some(d.clone());
        }
        let d = self.inflate(z, name);
        self.seen.insert(name.to_string(), d.clone());
        d
    }

    /// Inflate entry `name`, charging the bytes inflated; `None` when it doesn't fit or fails.
    fn inflate(&mut self, z: &mut zip::ZipArchive<Cursor<&[u8]>>, name: &str) -> Option<Vec<u8>> {
        let room = self.room;
        if room == 0 {
            return None;
        }
        let f = z.by_name(name).ok()?;
        if f.size() > room {
            return None;
        }
        let mut out = Vec::new();
        let read = f.take(room.saturating_add(1)).read_to_end(&mut out);
        self.room = room.saturating_sub(out.len() as u64);
        (read.is_ok() && out.len() as u64 <= room).then_some(out)
    }
}

fn read_meta(xml: &[u8]) -> Meta {
    let mut m = Meta::default();
    let mut cur: Option<String> = None;
    let mut keywords: Vec<String> = Vec::new();
    events(xml, |ev| match ev {
        Ev::Start(q, _) => cur = Some(q),
        Ev::End(_) => cur = None,
        Ev::Text(t) => match cur.as_deref() {
            Some("dc:title") => m.title.push_str(&t),
            Some("dc:subject") => m.subject.push_str(&t),
            Some("dc:description") => m.description.push_str(&t),
            Some("meta:initial-creator") => m.author.push_str(&t),
            Some("dc:creator") if m.author.is_empty() => m.author.push_str(&t),
            Some("meta:keyword") => keywords.push(t),
            Some("meta:creation-date") => m.created.push_str(&t),
            _ => {}
        },
    });
    m.keywords = keywords.join(", ");
    if !m.created.is_empty() && !m.created.ends_with('Z') && !m.created.contains('+') {
        let base = m.created.split('.').next().unwrap_or("").to_string();
        m.created = format!("{base}Z");
    }
    m
}

/// Parse an `.odt` package into the flow model.
pub fn parse(bytes: &[u8]) -> Result<Flow, String> {
    // Before `zip` parses every entry the end record declares (WordCraft #3660).
    doc4me_doc::zip_guard::check(bytes, crate::MAX_ZIP_ENTRIES).map_err(|e| format!("ODT: {e}"))?;
    let mut z = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("ODT: not a valid package ({e})"))?;
    if let Some(mt) = read_entry(&mut z, "mimetype") {
        let mt = String::from_utf8_lossy(&mt);
        if !mt.trim().starts_with("application/vnd.oasis.opendocument.text") {
            return Err(format!("ODT: not a text document ({})", mt.trim()));
        }
    }
    let content = read_entry(&mut z, "content.xml").ok_or("ODT: content.xml is missing")?;
    let mut styles = Styles::default();
    if let Some(s) = read_entry(&mut z, "styles.xml") {
        styles.read(&s, false);
    }
    styles.read(&content, true);
    let meta = read_entry(&mut z, "meta.xml").map(|m| read_meta(&m)).unwrap_or_default();
    let mut pictures = Pictures::new(MAX_ENTRY);
    let mut fetch = |path: &str| -> Option<Vec<u8>> {
        // A frame may point at any entry, as often as it likes: `Pictures` keeps that bounded.
        pictures.get(&mut z, path)
    };
    let current_master = styles.default_master.clone();
    let current_section = styles.default_section.clone();
    let section_starts = if current_master.is_some() { vec![(0, current_section.clone())] } else { Vec::new() };
    let mut body = Body {
        styles: &styles,
        forms: read_forms(&content),
        zip: &mut fetch,
        current_master,
        current_section,
        section_stack: Vec::new(),
        section_starts,
        containers: vec![Vec::new()],
        fmt: Vec::new(),
        para: None,
        para_cont: false,
        lists: Vec::new(),
        lists_saved: Vec::new(),
        item_used: Vec::new(),
        tables: Vec::new(),
        cells: Vec::new(),
        in_text: false,
        skip: 0,
        depth: 0,
        frame: None,
        in_desc: false,
        spaces_left: MAX_EXTRA_SPACES,
        outside: Vec::new(),
        boxes_left: MAX_TEXT_BOXES,
    };
    events(&content, |ev| match ev {
        Ev::Start(q, a) => {
            if body.depth < MAX_XML_DEPTH {
                body.start(&q, &a);
            } else {
                body.depth += 1;
            }
        }
        Ev::End(q) => {
            if body.depth <= MAX_XML_DEPTH {
                body.end(&q);
            } else {
                body.depth -= 1;
            }
        }
        Ev::Text(t) => body.text(&t),
    });
    while !body.outside.is_empty() {
        body.close_box();
        body.close_frame();
    }
    body.end_para();
    while body.containers.len() > 1 {
        let c = body.containers.pop().unwrap_or_default();
        body.container().extend(c);
    }
    let mut blocks = body.containers.pop().unwrap_or_default();
    for t in body.tables.drain(..) {
        if !t.rows.is_empty() {
            blocks.push(FBlock::Table(FTable { rows: t.rows, widths: Vec::new(), borderless: false, bidi: t.bidi }));
        }
    }
    if blocks.is_empty() {
        blocks.push(FBlock::Para(Para::default()));
    }
    Ok(Flow {
        blocks,
        meta,
        frameset: None,
        section_starts: std::mem::take(&mut body.section_starts),
        section_stories: Vec::new(),
        revisions: Vec::new(),
    })
}

/// Parse an `.odt` package into a document.
pub fn import(bytes: &[u8]) -> Result<Document, String> {
    Ok(model::to_doc(&parse(bytes)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxes(d: &Document) -> Vec<(InlineObject, String)> {
        let shapes = d.body.iter().filter_map(|b| b.as_para()).flat_map(|p| p.objects.iter()).filter(|o| o.text_box().is_some());
        shapes.map(|o| (o.clone(), d.plain_text(doc4me_doc::StoryRef::Part(o.text_box().unwrap())))).collect()
    }

    fn add_box(d: &mut Document, off: usize, float: Float, text: &str) -> u32 {
        let blocks = text.lines().map(|t| doc4me_doc::para_block(doc4me_doc::Paragraph::with_text(t, Default::default()))).collect();
        let id = d.add_part(doc4me_doc::PartKind::TextBox, blocks);
        let shape = InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: 120.0,
            h: 48.0,
            fill: Some(Rgb(0xff, 0xee, 0xdd)),
            stroke: Some(Rgb(0, 0x40, 0x80)),
            stroke_width: 1.5,
            float,
            story: Some(id),
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        d.insert_object(&doc4me_doc::Pos::body(0, off), shape, &Default::default()).unwrap();
        id
    }

    /// Text boxes keep their text, size, colours, place and wrapping, and the paragraph around
    /// them stays one, through `.odt` and `.fodt`.
    #[test]
    fn text_boxes_keep_their_text_and_place() {
        let mut d = Document::from_text("Before after");
        let place = Float {
            wrap: Wrap::Square,
            h_rel: Anchor::Margin,
            v_rel: Anchor::Page,
            x: 20.0,
            y: 100.0,
            dist: 9.0,
            alt: doc4me_doc::para::AltText { text: "A note".into(), title: "Note".into(), decorative: false },
            ..Default::default()
        };
        add_box(&mut d, 7, place, "กล่องข้อความ\nสองย่อหน้า");
        add_box(&mut d, 0, Float::default(), "Inline");
        add_box(
            &mut d,
            0,
            Float { wrap: Wrap::TopAndBottom, v_rel: Anchor::Paragraph, h_align: Some(FloatAlign::Center), ..Default::default() },
            "Centred",
        );
        for back in [import(&export(&d).unwrap()).unwrap(), import_flat(&export_flat(&d).unwrap()).unwrap()] {
            assert_eq!(back.plain_text(doc4me_doc::StoryRef::Body).trim_end(), "Before after");
            let (now, was) = (boxes(&back), boxes(&d));
            assert_eq!(now.len(), 3);
            for ((a, at), (b, bt)) in now.iter().zip(&was) {
                assert_eq!(at, bt);
                let (InlineObject::Shape { .. }, mut b) = (a, b.clone()) else { panic!() };
                if let (InlineObject::Shape { story: s, .. }, InlineObject::Shape { story, .. }) = (&mut b, a) {
                    *s = *story;
                }
                assert_eq!(*a, b);
            }
        }
    }

    /// A drawn shape's text stays in the shape: the paragraph around it isn't cut in two. A shape
    /// without text, and a story that holds itself, do no harm.
    #[test]
    fn drawn_shapes_keep_their_text_apart_from_the_paragraph() {
        let xml = format!(
            r#"<office:document-content {NS_T}><office:body><office:text><text:p>One <draw:custom-shape text:anchor-type="as-char" svg:width="2in" svg:height="1in"><text:p>In the shape</text:p></draw:custom-shape><draw:custom-shape svg:width="1in"><text:p/></draw:custom-shape><draw:frame svg:width="1in"><draw:text-box fo:min-height="1in"><text:list><text:list-item><text:p>Item</text:p></text:list-item></text:list><table:table><table:table-row><table:table-cell><text:p>Cell</text:p></table:table-cell></table:table-row></table:table></draw:text-box></draw:frame> two</text:p></office:text></office:body></office:document-content>"#
        );
        let d = import(&package(&xml, None)).unwrap();
        assert_eq!(d.body.len(), 1);
        assert_eq!(d.plain_text(doc4me_doc::StoryRef::Body), "One  two");
        let b = boxes(&d);
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].1, "In the shape");
        assert!(b[1].1.contains("Item") && b[1].1.contains("Cell"), "{:?}", b[1].1);

        let mut own = Document::from_text("Loop");
        let id = add_box(&mut own, 0, Float::default(), "x");
        let shape = own.body[0].as_para().unwrap().objects[0].clone();
        let part = own.parts.get_mut(&id).unwrap();
        let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut part.blocks[0]) else { panic!() };
        p.insert_object(0, shape, &Default::default()).unwrap();
        assert_eq!(boxes(&import(&export(&own).unwrap()).unwrap()).len(), 1);

        // Boxes in boxes thousands deep are written as far as they are read.
        let mut deep = Document::from_text("Deep");
        let mut inner = add_box(&mut deep, 0, Float::default(), "0");
        let shape = deep.body[0].as_para().unwrap().objects[0].clone();
        for n in 1..5000 {
            let mut p = doc4me_doc::Paragraph::with_text(&n.to_string(), Default::default());
            let mut shape = shape.clone();
            if let InlineObject::Shape { story, .. } = &mut shape {
                *story = Some(inner);
            }
            p.insert_object(0, shape, &Default::default()).unwrap();
            inner = deep.add_part(doc4me_doc::PartKind::TextBox, vec![doc4me_doc::para_block(p)]);
        }
        let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(&mut deep.body[0]) else { panic!() };
        if let Some(InlineObject::Shape { story, .. }) = p.objects.first_mut() {
            *story = Some(inner);
        }
        assert_eq!(boxes(&import(&export(&deep).unwrap()).unwrap())[0].1, "4999");
    }

    /// Boxes in boxes without end, and boxes cut off by the end of the file.
    #[test]
    fn hostile_text_boxes_open_without_harm() {
        let nest = "<draw:frame><draw:text-box><text:p>a".repeat(3000);
        for inner in [nest.as_str(), "<draw:frame><draw:text-box><text:p>cut", "<draw:text-box><text:p>no frame</text:p></draw:text-box>"] {
            let xml = format!("<office:document-content {NS_T}><office:body><office:text><text:p>Kept {inner}");
            if let Ok(d) = import(&package(&xml, None)) {
                assert!(d.plain_text(doc4me_doc::StoryRef::Body).contains("Kept"), "{}", d.plain_text(doc4me_doc::StoryRef::Body));
                export(&d).unwrap();
            }
        }
    }

    /// Right-to-left tables and paragraphs, and a paragraph's background, survive.
    #[test]
    fn right_to_left_tables_and_paragraphs_round_trip() {
        let mut d = Document::from_text("שלום\nleft\nplain");
        let set = |d: &mut Document, i: usize, bidi, shading| {
            let p = d.para_mut(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(i)).unwrap();
            (p.props.bidi, p.props.shading) = (bidi, shading);
        };
        set(&mut d, 0, Some(true), Some(Rgb(1, 2, 3)));
        set(&mut d, 1, Some(false), None);
        for bidi in [true, false] {
            let mut t = doc4me_doc::Table::new(1, 2, 200.0);
            t.props.bidi_visual = bidi;
            d.body.push(std::sync::Arc::new(doc4me_doc::Block::Table(t)));
        }
        let back = import(&export(&d).unwrap()).unwrap();
        let paras: Vec<_> = back.body.iter().filter_map(|b| b.as_para()).map(|p| (p.props.bidi, p.props.shading)).take(3).collect();
        assert_eq!(paras, [(Some(true), Some(Rgb(1, 2, 3))), (Some(false), None), (None, None)]);
        let tables: Vec<_> = back.body.iter().filter_map(|b| b.as_table()).map(|t| t.props.bidi_visual).collect();
        assert_eq!(tables, [true, false]);
    }

    #[test]
    fn escaper_drops_noncharacters() {
        assert_eq!(x("a\u{FFFF}b\u{FFFE}c\u{1}d\te"), "abcd\te");
    }

    #[test]
    fn lengths() {
        assert_eq!(length("1in"), Some(72.0));
        assert_eq!(length("12pt"), Some(12.0));
        assert!((length("2.54cm").unwrap() - 72.0).abs() < 0.01);
        assert_eq!(length("1IN"), Some(72.0));
        assert_eq!(length("12PT"), Some(12.0));
        assert!((length("2.54CM").unwrap() - 72.0).abs() < 0.01);
        assert!((length("25.4MM").unwrap() - 72.0).abs() < 0.01);
        assert_eq!(length("1pc"), Some(12.0));
        assert_eq!(length("1PI"), Some(12.0));
        assert_eq!(length("10PX"), Some(7.5));
        assert_eq!(length("x"), None);
    }

    #[test]
    fn rejects_garbage() {
        assert!(parse(b"not a zip").is_err());
    }

    /// A package holding `entries`, deflated.
    fn zip_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            z.start_file(*name, o).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    /// `bytes` (a package) with the size its central directory declares for `name` set to `size`.
    fn declare_size(mut bytes: Vec<u8>, name: &str, size: u32) -> Vec<u8> {
        let at = (0..bytes.len())
            .find(|&i| bytes[i..].starts_with(b"PK\x01\x02") && bytes.get(i + 46..).is_some_and(|r| r.starts_with(name.as_bytes())))
            .unwrap();
        bytes[at + 24..at + 28].copy_from_slice(&size.to_le_bytes());
        bytes
    }

    fn archive(bytes: &[u8]) -> zip::ZipArchive<Cursor<&[u8]>> {
        zip::ZipArchive::new(Cursor::new(bytes)).unwrap()
    }

    #[test]
    fn pictures_are_inflated_once_and_every_use_is_charged() {
        // Every frame on a picture inflated it again, even once the budget was used up.
        let a = zip_of(&[("p.png", &[1u8; 300])]);
        let b = zip_of(&[("p.png", &[2u8; 300]), ("q.png", &[3u8; 10])]);
        let (mut za, mut zb) = (archive(&a), archive(&b));
        let mut pics = Pictures::new(1000);
        assert_eq!(pics.get(&mut za, "p.png"), Some(vec![1u8; 300]));
        // Kept from the first read: the entry isn't read again (another package's would differ).
        assert_eq!(pics.get(&mut zb, "p.png"), Some(vec![1u8; 300]));
        assert_eq!(pics.get(&mut zb, "p.png"), Some(vec![1u8; 300]));
        assert_eq!(pics.room, 100);
        // A fourth copy doesn't fit; an entry that couldn't be read isn't looked up again.
        assert_eq!(pics.get(&mut za, "p.png"), None);
        assert_eq!(pics.get(&mut za, "q.png"), None);
        assert_eq!(pics.get(&mut zb, "q.png"), None);
        assert_eq!(pics.room, 100);
    }

    #[test]
    fn pictures_over_the_budget_are_not_inflated() {
        // An entry declaring more than is left is refused before inflating, and costs nothing.
        let pkg = zip_of(&[("big.png", &[0u8; 1200]), ("ok.png", &[5u8; 300])]);
        let mut z = archive(&pkg);
        let mut pics = Pictures::new(1000);
        assert_eq!(pics.get(&mut z, "big.png"), None);
        assert_eq!(pics.room, 1000);
        assert_eq!(pics.get(&mut z, "ok.png").map(|d| d.len()), Some(300));
        // One inflating to more than it declares is refused. `zip` 9 (Doc4Me's) stops at the
        // declared size and fails the entry, so it costs at most what it declares (WordCraft's
        // `zip` 3 read on until the budget, which it then used up).
        let liar = declare_size(zip_of(&[("liar.png", &[0u8; 5000]), ("ok.png", &[5u8; 10])]), "liar.png", 10);
        let mut z = archive(&liar);
        let mut pics = Pictures::new(1000);
        assert_eq!(pics.get(&mut z, "liar.png"), None);
        assert!(pics.room >= 990, "{}", pics.room);
    }

    #[test]
    fn frames_sharing_a_picture_all_show_it() {
        let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7u8; 300]].concat();
        let frames = r#"<draw:frame svg:width="1in" svg:height="1in"><draw:image xlink:href="Pictures/a.png"/></draw:frame>"#.repeat(3);
        let content = format!(
            r#"<office:document-content {NS_T}><office:body><office:text><text:p>{frames}</text:p></office:text></office:body></office:document-content>"#
        );
        let pkg = zip_of(&[("content.xml", content.as_bytes()), ("Pictures/a.png", &png)]);
        let flow = parse(&pkg).unwrap();
        let imgs: Vec<&model::Img> =
            paras(&flow).into_iter().flat_map(|p| &p.inlines).filter_map(|i| if let Inline::Image(img) = i { Some(img) } else { None }).collect();
        assert_eq!(imgs.len(), 3);
        assert!(imgs.iter().all(|i| i.data.as_slice() == png.as_slice()));
        assert_eq!(import(&pkg).unwrap().media.len(), 1);
    }

    const NS_T: &str = r#"xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:style="urn:oasis:names:tc:opendocument:xmlns:style:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:fo="urn:oasis:names:tc:opendocument:xmlns:xsl-fo-compatible:1.0""#;

    /// A package with `content.xml` and, when given, `styles.xml`.
    fn package(content: &str, styles: Option<&str>) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, data) in
            [("mimetype", "application/vnd.oasis.opendocument.text"), ("content.xml", content)].into_iter().chain(styles.map(|s| ("styles.xml", s)))
        {
            z.start_file(name, o).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn paras(f: &Flow) -> Vec<&Para> {
        f.blocks.iter().filter_map(|b| if let FBlock::Para(p) = b { Some(p) } else { None }).collect()
    }

    #[test]
    fn common_paragraph_styles_give_text_formatting() {
        // #436: a common paragraph style's text properties reach its paragraphs, directly,
        // through a derived common style and through an automatic style's parent.
        let props = r##"<style:text-properties fo:font-weight="bold" fo:color="#ff0000" fo:font-size="24pt"/>"##;
        let styles = format!(
            r#"<office:document-styles {NS_T}><office:styles><style:style style:name="Standard" style:family="paragraph"/><style:style style:name="Emphasis" style:family="paragraph" style:parent-style-name="Standard">{props}</style:style><style:style style:name="Derived" style:family="paragraph" style:parent-style-name="Emphasis"/></office:styles></office:document-styles>"#
        );
        let content = format!(
            r#"<office:document-content {NS_T}><office:automatic-styles><style:style style:name="Bridge" style:family="paragraph" style:parent-style-name="Emphasis"/></office:automatic-styles><office:body><office:text><text:p>Plain</text:p><text:p text:style-name="Emphasis">Common</text:p><text:p text:style-name="Derived">Derived</text:p><text:p text:style-name="Bridge">Bridge</text:p></office:text></office:body></office:document-content>"#
        );
        let f = parse(&package(&content, Some(&styles))).unwrap();
        let ps = paras(&f);
        assert_eq!(ps.len(), 4);
        let fmt = |p: &Para| p.inlines.iter().find_map(|i| if let Inline::Text(_, f) = i { Some(f.clone()) } else { None }).unwrap();
        assert_eq!(fmt(ps[0]), Fmt::default());
        for p in &ps[1..] {
            let f = fmt(p);
            assert!(f.bold && f.color == Some(Rgb(255, 0, 0)) && f.size == Some(24.0), "{}: {f:?}", p.text());
        }
    }

    #[test]
    fn table_cell_style_background_is_shading() {
        // #437: `fo:background-color` on `style:table-cell-properties` is the cell's shading.
        let content = format!(
            r##"<office:document-content {NS_T}><office:automatic-styles><style:style style:name="RedCell" style:family="table-cell"><style:table-cell-properties fo:background-color="#ff0000"/></style:style></office:automatic-styles><office:body><office:text><table:table><table:table-column table:number-columns-repeated="2"/><table:table-row><table:table-cell table:style-name="RedCell"><text:p>Red</text:p></table:table-cell><table:table-cell><text:p>Plain</text:p></table:table-cell></table:table-row></table:table></office:text></office:body></office:document-content>"##
        );
        let f = parse(&package(&content, None)).unwrap();
        let Some(FBlock::Table(t)) = f.blocks.iter().find(|b| matches!(b, FBlock::Table(_))) else { panic!("no table") };
        let row: Vec<_> = t.rows[0].iter().map(|c| (c.text(), c.shading)).collect();
        assert_eq!(row, vec![("Red".to_string(), Some(Rgb(255, 0, 0))), ("Plain".to_string(), None)]);
    }
}
