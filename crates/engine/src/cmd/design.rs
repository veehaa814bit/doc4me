//! Design tab: themes, style sets, colours, fonts, paragraph spacing, watermark, page colour, borders.

use doc4me_doc::props::{Border, BorderStyle, Borders, CharProps, LineSpacing, Rgb, TextColor};
use doc4me_doc::{StoryRef, WatermarkPicture, styles};
use serde_json::{Value, json};

use super::sel_result;
use crate::{CmdError, CmdResult, CommandSpec, Session, p};

/// Our own themes: (name, heading font, body font, accent colours).
pub const THEMES: &[(&str, &str, &str, [Rgb; 6])] = &[
    (
        "Craft",
        styles::HEADING_FONT,
        styles::BODY_FONT,
        [Rgb(0x15, 0x60, 0x82), Rgb(0xE9, 0x71, 0x32), Rgb(0x19, 0x6B, 0x24), Rgb(0x0F, 0x9E, 0xD5), Rgb(0xA0, 0x2B, 0x93), Rgb(0x4E, 0xA7, 0x2E)],
    ),
    (
        "Studio",
        "Georgia",
        "Georgia",
        [Rgb(0x8C, 0x2F, 0x39), Rgb(0xC9, 0x8B, 0x2E), Rgb(0x3E, 0x5C, 0x76), Rgb(0x6B, 0x8F, 0x71), Rgb(0x9A, 0x6F, 0xB0), Rgb(0x4A, 0x4A, 0x4A)],
    ),
    (
        "Gallery",
        "Helvetica Neue",
        "Helvetica Neue",
        [Rgb(0x22, 0x22, 0x22), Rgb(0xE6, 0x39, 0x46), Rgb(0x45, 0x7B, 0x9D), Rgb(0x1D, 0x35, 0x57), Rgb(0xA8, 0xDA, 0xDC), Rgb(0xF4, 0xA2, 0x61)],
    ),
    (
        "Atelier",
        "Palatino",
        "Palatino",
        [Rgb(0x6D, 0x59, 0x7A), Rgb(0xB5, 0x65, 0x76), Rgb(0xE5, 0x6B, 0x6F), Rgb(0xEA, 0xAC, 0x8B), Rgb(0x35, 0x50, 0x70), Rgb(0x8E, 0x9A, 0xAF)],
    ),
    (
        "Darkroom",
        "Futura",
        "Avenir Next",
        [Rgb(0x26, 0x46, 0x53), Rgb(0x2A, 0x9D, 0x8F), Rgb(0xE9, 0xC4, 0x6A), Rgb(0xF4, 0xA2, 0x61), Rgb(0xE7, 0x6F, 0x51), Rgb(0x5E, 0x54, 0x8E)],
    ),
    (
        "Sketchbook",
        "Gill Sans",
        "Gill Sans",
        [Rgb(0x58, 0x81, 0x57), Rgb(0x3A, 0x5A, 0x40), Rgb(0xA3, 0xB1, 0x8A), Rgb(0xDA, 0xD7, 0xCD), Rgb(0x34, 0x4E, 0x41), Rgb(0xBC, 0x6C, 0x25)],
    ),
];

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("design.theme", "Themes", "Design › Document Formatting", theme).params(r#"{"name": string}"#),
        CommandSpec::new("design.themeFonts", "Fonts", "Design › Document Formatting", |s, v| {
            let heading = p::req_str(v, "heading")?.to_string();
            let body = p::str(v, "body").unwrap_or(&heading).to_string();
            set_fonts(s, &heading, &body);
            sel_result(s)
        })
        .params(r#"{"heading": string, "body"?: string}"#),
        CommandSpec::new("design.themeColors", "Colors", "Design › Document Formatting", |s, v| {
            let name = p::req_str(v, "name")?;
            let t = THEMES.iter().find(|t| t.0.eq_ignore_ascii_case(name)).ok_or_else(|| CmdError::Params(format!("unknown colours `{name}`")))?;
            set_accent(s, t.3[0]);
            sel_result(s)
        })
        .params(r#"{"name": string (a theme's name; see design.themes)}"#),
        CommandSpec::new("design.styleSet", "Style Set", "Design › Document Formatting", style_set)
            .params(r#"{"name": "default|basic|lines|shaded|casual|centered|minimalist|title"}"#),
        CommandSpec::new("design.paragraphSpacing", "Paragraph Spacing", "Design › Document Formatting", para_spacing)
            .params(r#"{"value": "default|none|compact|tight|open|relaxed|double"}"#),
        CommandSpec::new("design.scaleFontSizes", "Scale Font Sizes", "Design › Document Formatting", scale_font_sizes)
            .params(r#"{"delta": pt (-1638..1638, not 0) | "percent": number (-99..1000, not 0)} (exactly one; scales explicit style sizes and the document default; direct run formatting stays as is)"#),
        CommandSpec::new("design.watermark", "Watermark", "Design › Page Background", watermark)
            .params(r#"{"text"?: string, "remove"?: bool, "diagonal"?: bool, "color"?: "RRGGBB", "font"?: string, "size"?: pt | "auto", "semitransparent"?: bool, "picture"?: {"path": string} | {"data": base64} (drawn instead of text), "scale"?: number (1 = 100%) | "auto", "washout"?: bool}"#),
        CommandSpec::new("design.officialMarks", "Secrecy and Urgency", "Design › Page Background", official_marks).params(
            r#"{"secrecy"?: "ลับ"|"ลับมาก"|"ลับที่สุด"|""|null, "urgency"?: "ด่วน"|"ด่วนมาก"|"ด่วนที่สุด"|""|null} (stamped in red on every page: the secrecy class centred at the top and bottom, the urgency class at the top left; "" or null clears one)"#,
        ),
        CommandSpec::new("design.pageColor", "Page Color", "Design › Page Background", |s, v| {
            s.doc.settings.page_color = p::str(v, "color").and_then(Rgb::parse);
            s.doc.settings.page_picture = None;
            sel_result(s)
        })
        .params(r#"{"color": "RRGGBB" | null} (replaces a page picture)"#),
        CommandSpec::new("design.pagePicture", "Page Background", "Design › Page Background › Page Color", page_picture)
            .params(r#"{"path"?: string, "data"?: base64, "fill"?: "tile|frame" (default tile), "remove"?: bool} (a picture behind every page, over the page color; `fill` alone changes the one there; without parameters the app asks for a file)"#),
        CommandSpec::new("design.pageBorders", "Page Borders", "Design › Page Background", page_borders).params(
            r#"{"kind"?: "box|none", "width"?: pt, "color"?: "RRGGBB", "style"?: "single|double|dotted|dashed|thick|triple|dotDash|wave", "sides"?: {"top"|"left"|"bottom"|"right": {"style"?, "width"?: pt, "color"?: "RRGGBB"} | null} (exactly these sides, instead of `kind`), "applyTo"?: "section|document"}"#,
        ),
        CommandSpec::new("design.setDefault", "Set as Default", "Design › Document Formatting", set_default)
            .params(r#"{"scope"?: "document" (changes nothing) | "new" (the whole design: styles, document defaults and paragraph spacing, theme fonts and colors)} — without scope only this document's body font and size become the defaults for new documents"#)
            .pure(),
        CommandSpec::new("design.themes", "Theme List", "Design › Document Formatting", |_, _| {
            Ok(json!(THEMES.iter().map(|t| t.0).collect::<Vec<_>>()))
        })
        .pure(),
    ]
}

fn set_default(s: &mut Session, v: &Value) -> CmdResult {
    let scope = super::defaults::Scope::of(v)?;
    if scope == super::defaults::Scope::Document {
        return Ok(scope.result());
    }
    if v.get("scope").is_some_and(|x| !x.is_null()) {
        // An explicit "new" takes the whole design: styles, document defaults, theme fonts and
        // colours, and paragraph spacing.
        s.run("styles.setDefault", &json!({}))?;
        s.prefs.default_char = None;
        s.prefs.default_para = None;
        if s.normal_store.is_some() {
            s.pending_template.push(super::defaults::TemplateEdit::Theme(Box::new(s.doc.clone())));
        } else {
            s.prefs.default_theme = Some(crate::session::DefaultTheme::of(&s.doc.settings));
        }
        // The style sheet has the font and size; Options' own would replace the heading font.
        s.prefs.default_font = None;
        s.prefs.default_font_size = None;
        s.status = "These settings will be used for new documents.".into();
        let d = s.doc.styles.resolve_char(Some("Normal"), &Default::default());
        return Ok(json!({"defaultFont": d.font, "defaultFontSize": d.size}));
    }
    let d = &s.doc.styles.default_chr;
    let font = d.font.as_deref().or(Some(s.doc.settings.minor_font.as_str())).and_then(crate::session::default_font_name).map(str::to_string);
    let normal = s.doc.styles.get("Normal").and_then(|style| style.chr.size);
    let size = normal.or(d.size).and_then(|value| crate::session::default_font_size(f64::from(value)));
    if let Some(font) = font {
        s.prefs.default_font = Some(font);
    }
    if size.is_some() {
        s.prefs.default_font_size = size;
    }
    s.status = "These settings will be used for new documents.".into();
    let (font, size) = super::options::new_document_font(s);
    Ok(json!({"defaultFont": font, "defaultFontSize": size}))
}

/// Grow or shrink every explicit style font size at once. Styles that inherit a size follow;
/// direct run formatting remains unchanged, matching the existing style-based design controls.
fn scale_font_sizes(s: &mut Session, v: &Value) -> CmdResult {
    let (delta, percent) = (p::f32(v, "delta"), p::f32(v, "percent"));
    if (v.get("delta").is_some() && delta.is_none()) || (v.get("percent").is_some() && percent.is_none()) {
        return Err(CmdError::Params("`delta` and `percent` must be numbers".into()));
    }
    if delta.is_some() == percent.is_some() {
        return Err(CmdError::Params("give exactly one of `delta` (points) or `percent`".into()));
    }
    if delta.is_some_and(|d| !(-1638.0..=1638.0).contains(&d) || d == 0.0) || percent.is_some_and(|x| !(-99.0..=1000.0).contains(&x) || x == 0.0) {
        return Err(CmdError::Params("`delta` must be non-zero within ±1638 pt and `percent` non-zero within -99..1000".into()));
    }
    let factor = 1.0 + percent.unwrap_or(0.0) / 100.0;
    let scale = |size: f32| ((size * factor + delta.unwrap_or(0.0)).clamp(1.0, 1638.0) * 2.0).round() / 2.0;
    scale_style_fonts(&mut s.doc, scale);
    sel_result(s)
}

pub(super) fn scale_style_fonts(doc: &mut doc4me_doc::Document, scale: impl Fn(f32) -> f32) {
    let scale_char = |c: &mut doc4me_doc::props::CharProps| {
        c.size = c.size.map(&scale);
        c.size_cs = c.size_cs.map(&scale);
    };
    let styles = std::sync::Arc::make_mut(&mut doc.styles);
    styles.default_chr.size = Some(scale(styles.default_chr.size.unwrap_or(doc4me_doc::props::DEFAULT_FONT_SIZE)));
    styles.default_chr.size_cs = styles.default_chr.size_cs.map(&scale);
    for style in &mut styles.styles {
        scale_char(&mut style.chr);
        if let Some(table) = style.table.as_mut() {
            for props in table.chrs_mut() {
                scale_char(props);
            }
        }
    }
}

fn set_fonts(s: &mut Session, heading: &str, body: &str) {
    // A style set in the current heading font follows the new heading font. When headings and
    // body text share one face (Sarabun for both by default), that face says nothing, so only
    // the headings and the title take the heading font.
    let settings = &s.doc.settings;
    let old_heading = (settings.major_font != settings.minor_font).then(|| settings.major_font.clone());
    let old = [settings.major_font.clone(), settings.minor_font.clone()];
    s.doc.settings.major_font = heading.into();
    s.doc.settings.minor_font = body.into();
    follow_theme_fonts(s, &old);
    std::sync::Arc::make_mut(&mut s.doc.styles).default_chr.font = Some(body.into());
    for st in &mut std::sync::Arc::make_mut(&mut s.doc.styles).styles {
        if let Some(f) = &st.chr.font
            && (old_heading.as_deref() == Some(f.as_str()) || st.id.starts_with("Heading") || st.id == "Title")
        {
            st.chr.font = Some(heading.into());
        } else if st.chr.font.is_some() && st.chr.font.as_deref() != Some(heading) {
            st.chr.font = Some(body.into());
        }
    }
}

/// After the theme's fonts changed from `old` (heading, body): text a file set in a theme font
/// slot takes the slot's new font, as in Word.
fn follow_theme_fonts(s: &mut Session, old: &[String; 2]) {
    let (heading, body) = (s.doc.settings.major_font.clone(), s.doc.settings.minor_font.clone());
    let follow = |c: &mut CharProps| -> bool {
        let Some(slot) = c.font_ascii_theme.or(c.font_hansi_theme) else { return false };
        let [was_heading, was_body] = old;
        let (was, now) = if slot.is_major() { (was_heading, &heading) } else { (was_body, &body) };
        let follows = was != now && c.font.as_deref() == Some(was.as_str());
        if follows {
            c.font = Some(now.clone());
        }
        follows
    };
    let sheet = std::sync::Arc::make_mut(&mut s.doc.styles);
    follow(&mut sheet.default_chr);
    for st in &mut sheet.styles {
        follow(&mut st.chr);
    }
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|id| StoryRef::Part(*id))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            // Only paragraphs with such text are touched.
            let at = doc4me_doc::Pos { story, path: path.clone(), off: 0 };
            let themed = |c: &CharProps| c.font_ascii_theme.is_some() || c.font_hansi_theme.is_some();
            if !s.doc.para_at(&at).is_some_and(|p| themed(&p.mark) || p.runs.iter().any(|r| themed(&r.props))) {
                continue;
            }
            let Ok(para) = s.doc.para_mut(story, &path) else { continue };
            let mut changed = follow(&mut para.mark);
            for run in &mut para.runs {
                changed |= follow(&mut run.props);
            }
            if changed {
                para.touch();
            }
        }
    }
}

fn set_accent(s: &mut Session, accent: Rgb) {
    for st in &mut std::sync::Arc::make_mut(&mut s.doc.styles).styles {
        if st.id.starts_with("Heading") && st.id.len() == 8 && st.id.as_bytes().get(7).is_some_and(|d| *d <= b'5')
            || st.id == "IntenseQuote"
            || st.id == "IntenseEmphasis"
            || st.id == "IntenseReference"
        {
            st.chr.color = Some(TextColor::Rgb(accent));
            if let Some(b) = st.para.borders.as_mut() {
                for e in [&mut b.top, &mut b.bottom].into_iter().flatten() {
                    e.color = Some(accent);
                }
            }
        }
    }
    if let Some(c) = s.doc.settings.theme_colors.get_mut(4) {
        *c = accent;
    }
}

fn theme(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    let t = THEMES.iter().find(|t| t.0.eq_ignore_ascii_case(name)).ok_or_else(|| CmdError::Params(format!("unknown theme `{name}`")))?;
    set_fonts(s, t.1, t.2);
    set_accent(s, t.3[0]);
    s.doc.settings.theme_name = t.0.into();
    let mut colors = s.doc.settings.theme_colors.clone();
    for (i, c) in t.3.iter().enumerate() {
        if let Some(x) = colors.get_mut(4 + i) {
            *x = *c;
        }
    }
    s.doc.settings.theme_colors = colors;
    sel_result(s)
}

fn style_set(s: &mut Session, v: &Value) -> CmdResult {
    let name = p::req_str(v, "name")?;
    let accent = s.doc.settings.theme_colors.get(4).copied().unwrap_or(styles::HEADING_BLUE);
    let mut fresh = doc4me_doc::StyleSheet::builtin();
    let line = Border { style: BorderStyle::Single, width: 0.75, color: Some(accent), space: 1.0 };
    for st in &mut fresh.styles {
        let heading = st.id.starts_with("Heading") || st.id == "Title";
        match name {
            "basic" if heading => {
                st.chr.color = Some(TextColor::Rgb(Rgb(0x26, 0x26, 0x26)));
                // Both scripts, as Word's own heading styles have `w:b` with `w:bCs`: a Thai heading
                // in a run marked `w:cs` is drawn bold too.
                (st.chr.bold, st.chr.bold_cs) = (Some(true), Some(true));
            }
            "lines" if st.id == "Heading1" || st.id == "Title" => st.para.borders = Some(Borders { bottom: Some(line), ..Default::default() }),
            "shaded" if st.id == "Heading1" => {
                st.para.shading = Some(accent);
                st.chr.color = Some(TextColor::Rgb(Rgb::WHITE));
            }
            "casual" if heading => (st.chr.italic, st.chr.italic_cs) = (Some(true), Some(true)),
            "centered" if heading => st.para.align = Some(doc4me_doc::Align::Center),
            "minimalist" if heading => {
                st.chr.caps = Some(true);
                st.chr.spacing = Some(1.0);
                st.chr.color = Some(TextColor::Rgb(Rgb(0x40, 0x40, 0x40)));
            }
            "title" if st.id == "Title" => st.chr.size = Some(36.0),
            _ => {}
        }
    }
    // Over the document's own sheet: every other style, imported ones included, and the document
    // defaults stay as they are (no set has defaults of its own).
    let sheet = std::sync::Arc::make_mut(&mut s.doc.styles);
    for mut st in fresh.styles {
        match sheet.styles.iter_mut().find(|x| x.id == st.id) {
            Some(old) => {
                (st.locked, st.builtin) = (old.locked, old.builtin);
                *old = st;
            }
            None => sheet.styles.push(st),
        }
    }
    let (h, b) = (s.doc.settings.major_font.clone(), s.doc.settings.minor_font.clone());
    set_fonts(s, &h, &b);
    set_accent(s, accent);
    sel_result(s)
}

/// Design › Paragraph Spacing: a named preset sets the space before, space after and line spacing
/// on the document defaults and built-in paragraph styles, clearing or cancelling any spacing in
/// lines so the preset's points win.
fn para_spacing(s: &mut Session, v: &Value) -> CmdResult {
    let (before, after, line) = match p::req_str(v, "value")? {
        "none" => (0.0, 0.0, 1.0),
        "compact" => (0.0, 4.0, 1.0),
        "tight" => (0.0, 6.0, 1.15),
        "open" => (0.0, 10.0, 1.15),
        "relaxed" => (0.0, 6.0, 1.5),
        "double" => (0.0, 8.0, 2.0),
        _ => (0.0, 8.0, 1.15),
    };
    let st = std::sync::Arc::make_mut(&mut s.doc.styles);
    let apply = |p: &mut doc4me_doc::props::ParaProps| {
        p.space_before = Some(before);
        p.space_after = Some(after);
        (p.space_before_lines, p.space_after_lines) = (None, None);
        p.line_spacing = Some(LineSpacing::Multiple(line));
    };
    apply(&mut st.default_para);
    for style in st.styles.iter_mut().filter(|style| style.builtin && style.kind == doc4me_doc::StyleKind::Paragraph) {
        apply(&mut style.para);
    }
    // A built-in style based on a custom style still inherits that custom style's spacing in lines
    // when cleared with `None`; cancel any remaining inherited lines with `Some(0.0)` so the
    // preset's points win.
    let has_lines = |l: Option<f32>| l.is_some_and(|l| l.is_finite() && l > 0.0);
    let cancel: Vec<(usize, bool, bool)> = st
        .styles
        .iter()
        .enumerate()
        .filter(|(_, style)| style.builtin && style.kind == doc4me_doc::StyleKind::Paragraph)
        .filter_map(|(i, style)| {
            let p = st.para_style_props(&style.id).0;
            let (b, a) = (has_lines(p.space_before_lines), has_lines(p.space_after_lines));
            (b || a).then_some((i, b, a))
        })
        .collect();
    for (i, cancel_before, cancel_after) in cancel {
        let p = &mut st.styles[i].para;
        if cancel_before {
            p.space_before_lines = Some(0.0);
        }
        if cancel_after {
            p.space_after_lines = Some(0.0);
        }
    }
    sel_result(s)
}

/// Largest picture taken as a page background, bytes.
const MAX_PAGE_PICTURE: usize = 200 << 20;

/// Design › Page Color › Fill Effects › Picture: a picture behind every page.
fn page_picture(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "remove") == Some(true) {
        s.doc.settings.page_picture = None;
        return sel_result(s);
    }
    let fill = match p::str(v, "fill") {
        Some(f @ ("tile" | "frame")) => Some(f),
        Some(f) => return Err(CmdError::Params(format!("`fill`: tile or frame, not `{f}`"))),
        None => None,
    };
    let bytes = if let Some(d) = p::str(v, "data") {
        super::insert::base64_decode(d).ok_or_else(|| CmdError::Params("bad base64 data".into()))?
    } else if let Some(path) = p::str(v, "path") {
        crate::io::read_file(path).map_err(CmdError::Failed)?
    } else if let Some(fill) = fill {
        let picture = s.doc.settings.page_picture.as_mut().ok_or_else(|| CmdError::Disabled("the page has no picture".into()))?;
        picture.fill_type = fill.to_string();
        return sel_result(s);
    } else {
        s.push_ui_request(json!({"open": "pagePicture"}));
        return sel_result(s);
    };
    if bytes.len() > MAX_PAGE_PICTURE {
        return Err(CmdError::Failed("image is larger than 200 MB".into()));
    }
    if doc4me_render::image_size(&bytes).is_none() || doc4me_render::decode_pixmap(&bytes).is_none() {
        return Err(CmdError::Failed("not a supported image (PNG, JPEG, GIF, WebP, BMP)".into()));
    }
    let ext = super::insert::image_ext(&bytes);
    let media = s.doc.add_media(bytes, ext);
    let title = p::str(v, "path")
        .and_then(|path| std::path::Path::new(path).file_stem())
        .map(|n| n.to_string_lossy().chars().take(255).collect())
        .unwrap_or_default();
    s.doc.settings.page_picture = Some(doc4me_doc::PagePicture { media, fill_type: fill.unwrap_or("tile").to_string(), title });
    sel_result(s)
}

/// The Thai watermark texts offered in Design › Watermark: the urgency classes and secrecy
/// classes of Thai official correspondence, and the usual copy and draft marks.
pub const THAI_WATERMARKS: [&str; 9] = ["ลับ", "ลับมาก", "ลับที่สุด", "ด่วน", "ด่วนมาก", "ด่วนที่สุด", "สำเนา", "ห้ามคัดลอก", "ร่าง"];

/// The English watermark texts offered in Design › Watermark.
pub const ENGLISH_WATERMARKS: [&str; 6] = ["DRAFT", "CONFIDENTIAL", "DO NOT COPY", "SAMPLE", "ASAP", "URGENT"];

/// Design › ชั้นความลับ/ความเร็ว: set or clear the secrecy and urgency classes; returns them.
fn official_marks(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::OfficialMarks;
    let mut m = s.doc.settings.official_marks.clone().unwrap_or_default();
    for (key, allowed, slot) in [("secrecy", &OfficialMarks::SECRECY, &mut m.secrecy), ("urgency", &OfficialMarks::URGENCY, &mut m.urgency)] {
        match v.get(key) {
            None => {}
            Some(Value::Null) => slot.clear(),
            Some(Value::String(t)) if t.trim().is_empty() => slot.clear(),
            Some(Value::String(t)) if allowed.contains(&t.trim()) => *slot = t.trim().to_string(),
            Some(_) => return Err(CmdError::Params(format!("`{key}` is one of {}, \"\" or null", allowed.join(", ")))),
        }
    }
    s.doc.settings.official_marks = (!m.is_empty()).then_some(m.clone());
    Ok(json!({"secrecy": m.secrecy, "urgency": m.urgency}))
}

/// Design › Watermark: text or a picture behind every page.
fn watermark(s: &mut Session, v: &Value) -> CmdResult {
    if p::bool(v, "remove").unwrap_or(false) {
        s.doc.settings.watermark = None;
        return sel_result(s);
    }
    let mut wm = s.doc.settings.watermark.clone().unwrap_or_default();
    if let Some(t) = p::str(v, "text") {
        let t: String = t.chars().take(200).collect();
        // The box a file gave the old text doesn't fit another one.
        if t != wm.text {
            wm.size = None;
        }
        wm.text = t;
        wm.picture = None;
    }
    if let Some(pic) = v.get("picture").filter(|p| !p.is_null()) {
        let bytes = match (p::str(pic, "data"), p::str(pic, "path")) {
            (Some(d), _) => super::insert::base64_decode(d).ok_or_else(|| CmdError::Params("bad base64 data".into()))?,
            (None, Some(path)) => crate::io::read_file(path).map_err(CmdError::Failed)?,
            (None, None) => return Err(CmdError::Params("`picture` needs `path` or `data`".into())),
        };
        let (bytes, ext, (w, h)) = super::insert::picture_file(bytes)?;
        let old = wm.picture.take();
        let media = s.doc.add_media(bytes, ext);
        wm.picture = Some(WatermarkPicture { media, w, h, scale: old.as_ref().and_then(|o| o.scale), washout: old.is_none_or(|o| o.washout) });
    }
    if let Some(pic) = wm.picture.as_mut() {
        if p::str(v, "scale").is_some_and(|a| a.eq_ignore_ascii_case("auto")) {
            pic.scale = None;
        } else if let Some(n) = p::f32(v, "scale").filter(|n| *n > 0.0) {
            pic.scale = Some(n.clamp(0.01, WatermarkPicture::MAX_SCALE));
        }
        if let Some(b) = p::bool(v, "washout") {
            pic.washout = b;
        }
    }
    if let Some(d) = p::bool(v, "diagonal") {
        wm.diagonal = d;
    }
    if let Some(c) = p::str(v, "color").and_then(Rgb::parse) {
        wm.color = c;
    }
    if let Some(t) = p::bool(v, "semitransparent") {
        wm.semitransparent = t;
    }
    if let Some(f) = p::str(v, "font").map(str::trim).filter(|f| !f.is_empty()) {
        wm.font = f.chars().take(100).collect();
    }
    if p::str(v, "size").is_some_and(|a| a.eq_ignore_ascii_case("auto")) {
        wm.size = None;
    } else if let Some(n) = p::f32(v, "size").filter(|n| *n > 0.0) {
        // The box the text fills: as high as its size, as wide as it runs at that size.
        let size = n.clamp(1.0, 500.0);
        let face = doc4me_fonts::word::resolve_for_text(&wm.font, &wm.text).face;
        let run: f64 = doc4me_fonts::shape(&face, &wm.text, &[], |c| c).iter().map(|g| f64::from(g.x_advance)).sum();
        let ems = (run / face.upem.max(1.0)) as f32;
        let ems = if ems.is_finite() && ems > 0.0 { ems } else { doc4me_doc::text_ems(&wm.text) };
        wm.size = Some([(size * ems).clamp(1.0, 4000.0), size]);
    }
    s.doc.settings.watermark = Some(wm);
    sel_result(s)
}

/// Page borders of the caret's section (or every section with `applyTo: "document"`).
fn page_borders(s: &mut Session, v: &Value) -> CmdResult {
    let borders = match v.get("sides") {
        Some(sides) => Some(super::para::border_sides(sides, 24.0, 24.0)?).filter(Borders::any_visible),
        None => {
            let kind = p::str(v, "kind").unwrap_or("box");
            let width = p::f32(v, "width").unwrap_or(1.0).clamp(0.25, 6.0);
            let color = p::str(v, "color").and_then(Rgb::parse);
            let style = p::str(v, "style").map(BorderStyle::from_ooxml).unwrap_or(BorderStyle::Single);
            (kind != "none").then(|| Borders::box_(Border { style, width, color, space: 24.0 }))
        }
    };
    let blocks: Vec<usize> = match p::str(v, "applyTo") {
        Some("document") => s.doc.sections().iter().map(|(end, _)| *end).collect(),
        Some("section") | None => vec![super::hf::section_end_of_focus(s)],
        Some(x) => return Err(CmdError::Params(format!("unknown `applyTo` `{x}`"))),
    };
    for block in blocks {
        s.doc.section_mut(block).page_borders = borders;
    }
    sel_result(s)
}
