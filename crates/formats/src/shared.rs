//! Conversion between Doc4Me's document model and `craft-wordmodel`, the model the shared
//! OpenDocument, HTML and RTF readers and writers use.
//!
//! The two models have one ancestor and the same serde form for most of what they hold; [`fix`]
//! renames and reshapes the rest. What only one side has is left out of the copy, never an error.
//! Pictures and kept package parts are shared, not copied.

use std::sync::Arc;

use craft_wordmodel as cw;
use doc4me_doc::{Blocks, Document, NoteSeparators, SectionProps};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

/// Which way a value is going.
#[derive(Clone, Copy, PartialEq)]
enum To {
    /// Into the shared model.
    Shared,
    /// Into Doc4Me's.
    Own,
}

fn conv<T: Serialize + ?Sized, U: DeserializeOwned>(v: &T, to: To) -> Result<U, String> {
    let e = |e: serde_json::Error| format!("document conversion: {e}");
    let mut v = serde_json::to_value(v).map_err(e)?;
    fix(&mut v, to);
    serde_json::from_value(v).map_err(e)
}

/// Move `from`'s value to `to` (unless it is there already).
fn rename(m: &mut Map<String, Value>, from: &str, to: &str) {
    if let Some(v) = m.remove(from) {
        m.entry(to).or_insert(v);
    }
}

fn text<'a>(m: &'a Map<String, Value>, k: &str) -> Option<&'a str> {
    m.get(k).and_then(Value::as_str)
}

fn num(m: &Map<String, Value>, k: &str) -> f64 {
    m.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

fn truthy(m: &Map<String, Value>, k: &str) -> bool {
    m.get(k).and_then(Value::as_bool).unwrap_or(false)
}

/// Reshape the parts of `v` the two models write differently, innermost first.
fn fix(v: &mut Value, to: To) {
    match v {
        Value::Array(a) => a.iter_mut().for_each(|x| fix(x, to)),
        Value::Object(m) => {
            // An absent field reads as its default, whichever side makes it optional.
            m.retain(|_, x| !x.is_null());
            m.values_mut().for_each(|x| fix(x, to));
            match to {
                To::Shared => to_shared_object(m),
                To::Own => to_own_object(m),
            }
        }
        _ => {}
    }
}

fn to_shared_object(m: &mut Map<String, Value>) {
    for k in ["align", "alignment"] {
        if text(m, k) == Some("thaiDistribute") {
            m.insert(k.into(), json!("distribute"));
        }
    }
    if let Some(l) = text(m, "ligatures").and_then(cw::props::Ligatures::from_ooxml) {
        m.insert("ligatures".into(), serde_json::to_value(l).unwrap_or_default());
    } else if m.get("ligatures").is_some_and(Value::is_string) {
        m.remove("ligatures");
    }
    if let Some(Value::Object(ea)) = m.remove("eastAsian") {
        let mut out = Map::new();
        if let Some(id) = ea.get("id").and_then(Value::as_i64).and_then(|i| i32::try_from(i).ok()) {
            out.insert("id".into(), json!(id));
        }
        for k in ["combine", "vert", "vertCompress"] {
            if truthy(&ea, k) {
                out.insert(k.into(), json!(true));
            }
        }
        if let Some(b) = text(&ea, "brackets").filter(|b| *b != "none") {
            out.insert("combineBrackets".into(), json!(b));
        }
        m.insert("eastAsianLayout".into(), Value::Object(out));
    }
    rename(m, "addParaSpacing", "sumParagraphSpacing");
    rename(m, "template", "tmpl");
    rename(m, "zOrder", "z");
    rename(m, "insets", "inset");
    if text(m, "dateUtc") == Some("") || text(m, "date_utc") == Some("") {
        m.remove("dateUtc");
        m.remove("date_utc");
    }
    match text(m, "dash") {
        Some("wideDot") => drop(m.insert("dash".into(), json!("systemDot"))),
        Some("mediumDash") => drop(m.insert("dash".into(), json!("systemDash"))),
        _ => {}
    }
    if m.get("form").is_some_and(Value::is_object) {
        m.remove("form");
    }
    if let Some(Value::Object(f)) = m.get("frame") {
        let frame = frame_to_shared(f);
        m.insert("frame".into(), frame);
    }
    // A shape's fill and its transparency or gradient are one value there.
    if let Some(Value::Object(extra)) = m.get_mut("extra") {
        let (gradient, clear) = (extra.remove("gradient"), num(extra, "fillTransparency"));
        extra.remove("fillTransparency");
        let line = num(extra, "lineTransparency");
        extra.remove("lineTransparency");
        if let Some(Value::Object(mut g)) = gradient {
            g.insert("type".into(), json!("gradient"));
            m.insert("fill".into(), Value::Object(g));
        } else if clear > 0.0
            && let Some(color) = m.get("fill").cloned()
        {
            m.insert("fill".into(), json!({"type": "solid", "color": color, "transparency": clear}));
        }
        if line > 0.0
            && let Some(color) = m.get("stroke").cloned()
            && let Some(Value::Object(extra)) = m.get_mut("extra")
        {
            extra.insert("outlineFill".into(), json!({"type": "solid", "color": color, "transparency": line}));
        }
    }
}

fn frame_to_shared(f: &Map<String, Value>) -> Value {
    let anchor = |k: &str| match text(f, k) {
        Some(a @ ("page" | "margin")) => a.to_string(),
        _ => "text".to_string(),
    };
    let align = |k: &str, start: &str, end: &str| {
        text(f, k).map(|a| {
            match a {
                "start" => start,
                "end" => end,
                other => other,
            }
            .to_string()
        })
    };
    let mut out = json!({
        "hExact": text(f, "hRule") == Some("exact"),
        "x": num(f, "x"), "y": num(f, "y"),
        "hAnchor": anchor("hRel"), "vAnchor": anchor("vRel"),
        "wrap": text(f, "wrap").unwrap_or("around"),
        "hSpace": num(f, "hSpace"), "vSpace": num(f, "vSpace"),
    });
    if let Value::Object(o) = &mut out {
        for k in ["w", "h", "anchorLock"] {
            if let Some(v) = f.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
        if let Some(a) = align("hAlign", "left", "right") {
            o.insert("xAlign".into(), json!(a));
        }
        if let Some(a) = align("vAlign", "top", "bottom") {
            o.insert("yAlign".into(), json!(a));
        }
    }
    out
}

fn frame_to_own(f: &Map<String, Value>) -> Value {
    let anchor = |k: &str, near: &str| match text(f, k) {
        Some(a @ ("page" | "margin")) => a.to_string(),
        _ => near.to_string(),
    };
    let align = |k: &str| {
        text(f, k).and_then(|a| match a {
            "left" | "top" => Some("start"),
            "right" | "bottom" => Some("end"),
            "center" => Some("center"),
            "inside" => Some("inside"),
            "outside" => Some("outside"),
            _ => None,
        })
    };
    let wrap = text(f, "wrap").filter(|w| matches!(*w, "auto" | "tight" | "through" | "notBeside" | "none")).unwrap_or("around");
    let rule = match (f.contains_key("h"), truthy(f, "hExact")) {
        (false, _) => "auto",
        (true, true) => "exact",
        (true, false) => "atLeast",
    };
    let mut out = json!({
        "hRule": rule, "wrap": wrap,
        "hRel": anchor("hAnchor", "column"), "vRel": anchor("vAnchor", "paragraph"),
        "x": num(f, "x"), "y": num(f, "y"),
        "vInline": text(f, "yAlign") == Some("inline"),
        "hSpace": num(f, "hSpace"), "vSpace": num(f, "vSpace"),
        "anchorLock": truthy(f, "anchorLock"),
    });
    if let Value::Object(o) = &mut out {
        for k in ["w", "h"] {
            if let Some(v) = f.get(k) {
                o.insert(k.into(), v.clone());
            }
        }
        for (k, from) in [("hAlign", "xAlign"), ("vAlign", "yAlign")] {
            if let Some(a) = align(from) {
                o.insert(k.into(), json!(a));
            }
        }
    }
    out
}

fn to_own_object(m: &mut Map<String, Value>) {
    if let Some(l) = m.get("ligatures").filter(|l| l.is_object()) {
        let name = serde_json::from_value::<cw::props::Ligatures>(l.clone()).map(|l| l.ooxml()).unwrap_or_default();
        m.insert("ligatures".into(), json!(name));
    }
    if let Some(Value::Object(ea)) = m.remove("eastAsianLayout") {
        let mut out = Map::new();
        if let Some(id) = ea.get("id").and_then(Value::as_u64) {
            out.insert("id".into(), json!(id));
        }
        for k in ["combine", "vert", "vertCompress"] {
            out.insert(k.into(), json!(truthy(&ea, k)));
        }
        out.insert("brackets".into(), json!(text(&ea, "combineBrackets").unwrap_or("none")));
        m.insert("eastAsian".into(), Value::Object(out));
    }
    rename(m, "sumParagraphSpacing", "addParaSpacing");
    rename(m, "tmpl", "template");
    rename(m, "z", "zOrder");
    rename(m, "inset", "insets");
    match m.get("dash") {
        Some(Value::String(d)) if d == "systemDash" => drop(m.insert("dash".into(), json!("mediumDash"))),
        Some(Value::String(d)) if d == "systemDot" => drop(m.insert("dash".into(), json!("wideDot"))),
        Some(Value::Object(_)) => drop(m.insert("dash".into(), json!("dash"))),
        _ => {}
    }
    if text(m, "underline") == Some("dashHeavy") {
        m.insert("underline".into(), json!("dash"));
    }
    if text(m, "vert") == Some("vertLeftToRight") {
        m.insert("vert".into(), json!("vert"));
    }
    for k in ["textDirection", "text_direction"] {
        if text(m, k) == Some("downLeftToRight") {
            m.insert(k.into(), json!("down"));
        }
    }
    if m.get("form").is_some_and(Value::is_string) {
        m.remove("form");
    }
    if let Some(Value::Object(f)) = m.get("frame") {
        let frame = frame_to_own(f);
        m.insert("frame".into(), frame);
    }
    match text(m, "kind") {
        Some("flowchartOr") => drop(m.insert("kind".into(), json!("ellipse"))),
        Some("rightTriangle") => drop(m.insert("kind".into(), json!("triangle"))),
        Some("frame") => drop(m.insert("kind".into(), json!("rectangle"))),
        Some("ink") => drop(m.insert("kind".into(), json!("diagram"))),
        Some(d @ ("arrowLeft" | "arrowUp" | "arrowDown")) => {
            let turn = match d {
                "arrowLeft" => 180.0,
                "arrowUp" => 270.0,
                _ => 90.0,
            };
            // Doc4Me's one arrow points right; an upright one is it turned, its box on its side.
            if turn != 180.0 {
                let (w, h) = (m.remove("w"), m.remove("h"));
                m.extend(h.map(|h| ("w".to_string(), h)));
                m.extend(w.map(|w| ("h".to_string(), w)));
            }
            m.insert("kind".into(), json!("arrow"));
            if let Some(Value::Object(f)) = m.get_mut("float") {
                let rot = (num(f, "rot") + turn) % 360.0;
                f.insert("rot".into(), json!(rot));
            }
        }
        _ => {}
    }
    // A shape's fill: its colour, with the transparency or gradient beside it.
    if let Some(Value::Object(fill)) = m.get("fill") {
        let mut fill = fill.clone();
        let kind = fill.remove("type");
        let (color, extra) = if kind == Some(json!("gradient")) {
            let stops = fill.get("stops").and_then(Value::as_array);
            let color = stops.and_then(|s| s.get(s.len() / 2)).and_then(|s| s.get("color")).cloned();
            (color, Some(("gradient", Value::Object(fill))))
        } else {
            let clear = fill.remove("transparency").filter(|t| t.as_f64().is_some_and(|t| t > 0.0));
            (fill.remove("color"), clear.map(|c| ("fillTransparency", c)))
        };
        m.remove("fill");
        m.extend(color.map(|c| ("fill".to_string(), c)));
        if let Some((k, v)) = extra
            && let Value::Object(e) = m.entry("extra").or_insert_with(|| json!({}))
        {
            e.insert(k.into(), v);
        }
    }
    if let Some(Value::Object(extra)) = m.get_mut("extra")
        && let Some(line) = extra.remove("outlineFill")
        && let Some(t) = line.get("transparency").and_then(Value::as_f64).filter(|t| *t > 0.0)
    {
        extra.insert("lineTransparency".into(), json!(t));
    }
}

fn blocks_to_shared(b: &Blocks) -> Result<cw::Blocks, String> {
    b.iter().map(|b| conv(&**b, To::Shared).map(Arc::new)).collect()
}

fn blocks_to_own(b: &cw::Blocks) -> Result<Blocks, String> {
    b.iter().map(|b| conv(&**b, To::Own).map(Arc::new)).collect()
}

/// Doc4Me's document as the shared model.
pub(crate) fn to_shared(d: &Document) -> Result<cw::Document, String> {
    let mut o = cw::Document::new();
    o.body = blocks_to_shared(&d.body)?;
    o.last_section = section_to_shared(&d.last_section)?;
    for (id, p) in &d.parts {
        o.parts.insert(*id, conv(p, To::Shared)?);
    }
    let mut styles: cw::StyleSheet = conv(&*d.styles, To::Shared)?;
    // The shared writers have a default font of their own for a document that names none.
    if styles.default_chr.font.is_none() {
        styles.default_chr.font = Some(doc4me_doc::styles::UNNAMED_FONT.into());
    }
    o.styles = Arc::new(styles);
    o.numbering = Arc::new(conv(&*d.numbering, To::Shared)?);
    o.comments = conv(&d.comments, To::Shared)?;
    o.revisions = conv(&d.revisions, To::Shared)?;
    o.settings = conv(&d.settings, To::Shared)?;
    o.core = conv(&d.core, To::Shared)?;
    o.sources = conv(&d.sources, To::Shared)?;
    o.custom_props = conv(&d.custom_props, To::Shared)?;
    o.footnote_separators = separators(&d.footnote_separators, blocks_to_shared)?;
    o.endnote_separators = separators(&d.endnote_separators, blocks_to_shared)?;
    o.media = d.media.clone();
    o.passthrough = d.passthrough.clone();
    Ok(o)
}

fn separators(s: &NoteSeparators, f: fn(&Blocks) -> Result<cw::Blocks, String>) -> Result<cw::NoteSeparators, String> {
    let one = |b: &Option<Blocks>| b.as_ref().map(f).transpose();
    Ok(cw::NoteSeparators {
        separator: one(&s.separator)?,
        continuation_separator: one(&s.continuation_separator)?,
        continuation_notice: one(&s.continuation_notice)?,
    })
}

/// The shared copy's paragraphs take the change counters of `own`'s, by which kept markup tells
/// two paragraphs with the same content apart.
fn copy_revs(own: &Blocks, shared: &mut cw::Blocks, depth: usize) {
    for (a, b) in own.iter().zip(shared) {
        match (&**a, Arc::make_mut(b)) {
            (doc4me_doc::Block::Para(p), cw::Block::Para(q)) => q.rev = p.rev,
            (doc4me_doc::Block::Table(t), cw::Block::Table(u)) if depth < 16 => {
                for (c, d) in t.rows.iter().zip(&mut u.rows).flat_map(|(r, s)| r.cells.iter().zip(&mut s.cells)) {
                    copy_revs(&c.blocks, &mut d.blocks, depth + 1);
                }
            }
            _ => {}
        }
    }
}

/// [`to_shared`], with the markup kept by [`keep_markup`] for its writer.
pub(crate) fn to_shared_kept(d: &Document) -> Result<cw::Document, String> {
    let mut o = to_shared(d)?;
    if let Some(k) = d.kept.get::<cw::kept::Kept>() {
        revs(d, &mut o);
        o.kept = k.clone();
    }
    Ok(o)
}

fn revs(d: &Document, o: &mut cw::Document) {
    copy_revs(&d.body, &mut o.body, 0);
    for (id, p) in &d.parts {
        if let Some(q) = o.parts.get_mut(id) {
            copy_revs(&p.blocks, &mut q.blocks, 0);
        }
    }
}

/// The markup the OpenDocument reader kept in `s` goes along in `d`, what `s` was read into, so
/// what isn't edited is written back as it was.
pub(crate) fn keep_markup(s: &cw::Document, d: &mut Document) -> Result<(), String> {
    if s.kept.of("odt").is_some() {
        let mut back = to_shared(d)?;
        revs(d, &mut back);
        craft_odf::text::refile_kept(s, &mut back);
        d.kept = doc4me_doc::kept::Kept::new(back.kept);
    }
    Ok(())
}

/// The shared model as Doc4Me's document.
pub fn from_shared(s: cw::Document) -> Result<Document, String> {
    let mut d = Document::new();
    d.body = blocks_to_own(&s.body)?;
    d.last_section = conv(&s.last_section, To::Own)?;
    for (id, p) in &s.parts {
        d.parts.insert(*id, conv(p, To::Own)?);
    }
    d.styles = Arc::new(conv(&*s.styles, To::Own)?);
    d.numbering = Arc::new(conv(&*s.numbering, To::Own)?);
    d.comments = conv(&s.comments, To::Own)?;
    d.revisions = conv(&s.revisions, To::Own)?;
    d.settings = conv(&s.settings, To::Own)?;
    d.core = conv(&s.core, To::Own)?;
    d.sources = conv(&s.sources, To::Own)?;
    d.custom_props = conv(&s.custom_props, To::Own)?;
    let one = |b: &Option<cw::Blocks>| b.as_ref().map(blocks_to_own).transpose();
    let seps = |s: &cw::NoteSeparators| {
        Ok::<_, String>(NoteSeparators {
            separator: one(&s.separator)?,
            continuation_separator: one(&s.continuation_separator)?,
            continuation_notice: one(&s.continuation_notice)?,
        })
    };
    d.footnote_separators = seps(&s.footnote_separators)?;
    d.endnote_separators = seps(&s.endnote_separators)?;
    d.media = s.media;
    d.passthrough = s.passthrough;
    d.missing_pictures_total = usize::try_from(s.missing_pictures.total).unwrap_or(usize::MAX);
    d.missing_pictures_truncated = s.missing_pictures.truncated;
    Ok(d)
}

/// The page a file that gives no page size starts on, as the shared model.
pub(crate) fn section_to_shared(page: &SectionProps) -> Result<cw::SectionProps, String> {
    conv(page, To::Shared)
}
