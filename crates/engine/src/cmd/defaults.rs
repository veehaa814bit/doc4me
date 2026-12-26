//! Defaults for new blank documents. These live in the user's saved preferences, leaving the
//! open document and existing templates untouched.

use doc4me_doc::Document;
use doc4me_doc::props::{CharProps, ParaProps};
use doc4me_doc::section::SectionProps;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::{CmdError, CmdResult, CommandSpec, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("format.setDefault", "Set as Default (Font)", "Home › Font › Font", set_character)
            .params(r#"{"props": CharProps, "scope"?: "document" (this document only) | "new" (this document and new blank documents)} — without scope only new blank documents change and the open one stays as it is"#),
        CommandSpec::new("para.setDefault", "Set as Default (Paragraph)", "Home › Paragraph › Paragraph", set_paragraph)
            .params(r#"{"props": ParaProps, "scope"?: "document" (this document only) | "new" (this document and new blank documents)} — without scope only new blank documents change and the open one stays as it is"#),
        CommandSpec::new("layout.setDefault", "Set as Default (Page Setup)", "Layout › Page Setup", set_page)
            .params(r#"{"section"?: SectionProps, "scope"?: "document" (saves nothing: Page Setup already changed this document) | "new" (the default)} — saves the current section, or the supplied section, for new blank documents"#)
            .pure(),
        CommandSpec::new("styles.setDefault", "New Documents Based on This Template", "Home › Styles › Modify Style", set_styles)
            .params(r#"{"style"?: string (id or name; this style with the styles it is based on, its next and linked styles and the lists it uses), "scope"?: "document" (saves nothing) | "new" (the default)} — without style the whole style sheet is saved for new blank documents"#)
            .pure(),
        CommandSpec::new("defaults.reset", "Reset Default Formatting", "File › Options › Advanced", reset)
            .params(r#"{} — clears Doc4Me's saved font, paragraph, page and style defaults for new blank documents"#)
            .pure(),
    ]
}

/// Where a default applies. Without `scope` Doc4Me saves it for new documents and leaves the open
/// one alone; an explicit "new" also changes the open document (WordCraft's Normal template).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Scope {
    Saved,
    Document,
    New,
}

impl Scope {
    pub(crate) fn of(v: &Value) -> Result<Scope, CmdError> {
        match v.get("scope") {
            None | Some(Value::Null) => Ok(Scope::Saved),
            Some(Value::String(x)) if x == "document" => Ok(Scope::Document),
            Some(Value::String(x)) if x == "new" => Ok(Scope::New),
            Some(_) => Err(CmdError::Params("`scope` must be \"document\" or \"new\"".into())),
        }
    }
    pub(crate) fn result(self) -> Value {
        json!({"saved": self != Scope::Document, "scope": if self == Scope::Document { "document" } else { "new" }})
    }
}

/// The formatting a default may carry: no style, link, list, frame or revision.
fn clean_char(c: &mut CharProps) {
    c.style = None;
    c.link = None;
    c.ins = None;
    c.del = None;
    c.fmt_change = None;
    let size = |x: f32| if x.is_finite() { x.clamp(1.0, 1638.0) } else { 11.0 };
    c.size = c.size.map(size);
}

fn clean_para(pp: &mut ParaProps) {
    pp.style = None;
    pp.numbering = None;
    pp.frame = None;
    pp.fmt_change = None;
    pp.num_change = None;
    pp.drop_cap = None;
}

fn set_character(s: &mut Session, v: &Value) -> CmdResult {
    let scope = Scope::of(v)?;
    let mut props: CharProps = serde_json::from_value(v.get("props").cloned().ok_or_else(|| CmdError::Params("`props` is required".into()))?)
        .map_err(|e| CmdError::Params(e.to_string()))?;
    if props.font.as_ref().is_some_and(|x| x.len() > 255 || x.chars().any(char::is_control)) {
        return Err(CmdError::Params("font must be at most 255 characters and contain no control characters".into()));
    }
    clean_char(&mut props);
    if scope == Scope::Saved {
        s.only_read();
    } else {
        // Text language is the document's own: Language › Set as Default changes that.
        let mut here = props.clone();
        here.lang = None;
        let styles = Arc::make_mut(&mut s.doc.styles);
        styles.default_chr.overlay(&here);
        if let Some(normal) = styles.styles.iter_mut().find(|st| st.id == "Normal") {
            normal.chr.overlay(&here);
        }
        super::para::touch_all(s);
    }
    if scope != Scope::Document {
        s.prefs.default_char = Some(props);
    }
    Ok(scope.result())
}

fn set_paragraph(s: &mut Session, v: &Value) -> CmdResult {
    let scope = Scope::of(v)?;
    let mut props: ParaProps = serde_json::from_value(v.get("props").cloned().ok_or_else(|| CmdError::Params("`props` is required".into()))?)
        .map_err(|e| CmdError::Params(e.to_string()))?;
    clean_para(&mut props);
    if scope == Scope::Saved {
        s.only_read();
    } else {
        let styles = Arc::make_mut(&mut s.doc.styles);
        styles.default_para.overlay(&props);
        if let Some(normal) = styles.styles.iter_mut().find(|st| st.id == "Normal") {
            normal.para.overlay(&props);
        }
        super::para::touch_all(s);
    }
    if scope != Scope::Document {
        s.prefs.default_para = Some(props);
    }
    Ok(scope.result())
}

fn set_page(s: &mut Session, v: &Value) -> CmdResult {
    let scope = Scope::of(v)?;
    if scope == Scope::Document {
        return Ok(scope.result());
    }
    let mut section = match v.get("section") {
        Some(section) => serde_json::from_value::<SectionProps>(section.clone()).map_err(|e| CmdError::Params(e.to_string()))?,
        None => super::page::sect(s),
    };
    // A new blank document must not inherit references to this document's header/footer parts
    // or tracked section revisions.
    section.headers = Default::default();
    section.footers = Default::default();
    section.fmt_change = None;
    s.prefs.default_section = Some(section);
    s.prefs.default_mirror_margins = Some(s.doc.settings.mirror_margins);
    s.prefs.default_even_odd_headers = Some(s.doc.settings.even_odd_headers);
    Ok(json!({"saved": true, "scope": "new"}))
}

fn set_styles(s: &mut Session, v: &Value) -> CmdResult {
    let scope = Scope::of(v)?;
    let one = match p::str(v, "style") {
        None => None,
        Some(name) => Some(
            s.doc
                .styles
                .styles
                .iter()
                .find(|st| st.id == name)
                .or_else(|| s.doc.styles.styles.iter().find(|st| st.name.eq_ignore_ascii_case(name)))
                .map(|st| st.id.clone())
                .ok_or_else(|| CmdError::Params(format!("no style `{name}`")))?,
        ),
    };
    if scope == Scope::Document {
        return Ok(scope.result());
    }
    if let Some(id) = one {
        // The saved style sheet so far (or the built-in one) with this style and what it needs.
        let mut target = s.blank_document();
        let copied = super::templates::copy_styles(&mut target, &s.doc, std::slice::from_ref(&id));
        s.prefs.default_styles = Some(target.styles.as_ref().clone());
        s.prefs.default_numbering = Some(target.numbering.as_ref().clone());
        return Ok(json!({"saved": true, "style": id, "styles": copied, "scope": "new"}));
    }
    s.prefs.default_styles = Some(s.doc.styles.without_changes());
    s.prefs.default_numbering = Some(s.doc.numbering.as_ref().clone());
    Ok(json!({"saved": true, "styles": s.doc.styles.styles.len(), "scope": "new"}))
}

fn reset(s: &mut Session, _: &Value) -> CmdResult {
    s.prefs.default_font = None;
    s.prefs.default_font_size = None;
    s.prefs.default_char = None;
    s.prefs.default_para = None;
    s.prefs.default_section = None;
    s.prefs.default_styles = None;
    s.prefs.default_numbering = None;
    s.prefs.default_mirror_margins = None;
    s.prefs.default_even_odd_headers = None;
    s.prefs.default_language = None;
    s.prefs.default_theme = None;
    Ok(json!({"reset": true}))
}

/// Applies saved defaults to a blank or plain-text document. Existing document contents and
/// styles remain untouched; this helper is used only at creation/import time.
pub(crate) fn apply(doc: &mut Document, prefs: &crate::Prefs) {
    if let Some(section) = &prefs.default_section {
        doc.last_section = section.clone();
    }
    if let Some(mirror) = prefs.default_mirror_margins {
        doc.settings.mirror_margins = mirror;
    }
    if let Some(even_odd) = prefs.default_even_odd_headers {
        doc.settings.even_odd_headers = even_odd;
    }
    if let Some(theme) = &prefs.default_theme {
        theme.apply(&mut doc.settings);
    }
    if let Some(styles) = &prefs.default_styles {
        doc.styles = Arc::new(styles.clone());
    }
    if let Some(numbering) = &prefs.default_numbering {
        doc.numbering = Arc::new(numbering.clone());
    }
    let (font, size) = prefs.user_default_font();
    doc.apply_user_default_font(font, size);
    let styles = Arc::make_mut(&mut doc.styles);
    if let Some(props) = &prefs.default_char {
        styles.default_chr.overlay(props);
    }
    if let Some(props) = &prefs.default_para {
        styles.default_para.overlay(props);
    }
    if let Some(lang) = &prefs.default_language {
        styles.default_chr.lang = Some(lang.clone());
        if let Some(normal) = styles.styles.iter_mut().find(|style| style.id == "Normal")
            && normal.chr.lang.is_some()
        {
            normal.chr.lang = Some(lang.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setting_defaults_does_not_modify_the_open_document() {
        let mut s = Session::new(Document::new());
        let styles = s.doc.styles.clone();
        s.run("format.setDefault", &json!({"props": {"size": 16}})).unwrap();
        s.run("para.setDefault", &json!({"props": {"spaceAfter": 5}})).unwrap();
        s.run("layout.setDefault", &json!({})).unwrap();
        assert_eq!(s.doc.styles, styles);
        assert!(!s.dirty);
        assert_eq!(s.undo_depth(), 0);
        let blank = s.blank_document();
        assert_eq!(blank.styles.default_chr.size, Some(16.0));
        assert_eq!(blank.styles.default_para.space_after, Some(5.0));
    }
}
