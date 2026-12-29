//! Defaults for new blank documents: the Normal template ([`crate::normal_template`]) where the
//! front end keeps one, else the session's preferences.

use doc4me_doc::Document;
use doc4me_doc::props::{CharProps, ParaProps};
use doc4me_doc::section::SectionProps;
use serde_json::{Value, json};
use std::sync::Arc;

use crate::normal_template::{self as nt, Part};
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
    c.set_link(None);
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
        if s.normal_store.is_some() {
            // The template keeps no language: that default has its own setting. What is set here
            // is set last, so it wins over the font and size File › Options keeps.
            if let Some(lang) = props.lang.take() {
                s.prefs.default_language = Some(lang);
            }
            if props.font.is_some() {
                s.prefs.default_font = None;
            }
            if props.size.is_some() {
                s.prefs.default_font_size = None;
            }
            s.pending_template.push(TemplateEdit::Char(Box::new(props)));
        } else {
            s.prefs.default_char = Some(props);
        }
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
        if s.normal_store.is_some() {
            s.pending_template.push(TemplateEdit::Para(Box::new(props)));
        } else {
            s.prefs.default_para = Some(props);
        }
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
    if s.normal_store.is_some() {
        let mut from = Document::new();
        from.last_section = section;
        from.settings.mirror_margins = s.doc.settings.mirror_margins;
        from.settings.even_odd_headers = s.doc.settings.even_odd_headers;
        s.pending_template.push(TemplateEdit::Page(Box::new(from)));
        return Ok(json!({"saved": true, "scope": "new"}));
    }
    s.prefs.default_section = Some(section);
    s.prefs.default_mirror_margins = Some(s.doc.settings.mirror_margins);
    s.prefs.default_even_odd_headers = Some(s.doc.settings.even_odd_headers);
    Ok(json!({"saved": true, "scope": "new"}))
}

pub(crate) fn set_styles(s: &mut Session, v: &Value) -> CmdResult {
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
        if s.normal_store.is_some() {
            if id == "Normal" {
                s.prefs.default_font = None;
                s.prefs.default_font_size = None;
            }
            s.pending_template.push(TemplateEdit::Style(Box::new(s.doc.clone()), id.clone()));
            return Ok(json!({"saved": true, "style": id, "styles": copied, "scope": "new"}));
        }
        s.prefs.default_styles = Some(target.styles.as_ref().clone());
        s.prefs.default_numbering = Some(target.numbering.as_ref().clone());
        return Ok(json!({"saved": true, "style": id, "styles": copied, "scope": "new"}));
    }
    if s.normal_store.is_some() {
        s.prefs.default_font = None;
        s.prefs.default_font_size = None;
        s.pending_template.push(TemplateEdit::Styles(Box::new(s.doc.clone())));
        return Ok(json!({"saved": true, "styles": s.doc.styles.styles.len(), "scope": "new"}));
    }
    s.prefs.default_styles = Some(s.doc.styles.without_changes());
    s.prefs.default_numbering = Some(s.doc.numbering.as_ref().clone());
    Ok(json!({"saved": true, "styles": s.doc.styles.styles.len(), "scope": "new"}))
}

fn reset(s: &mut Session, _: &Value) -> CmdResult {
    if s.normal_store.is_some() {
        s.pending_template.push(TemplateEdit::Reset);
    }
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

/// A change waiting for the Normal template. [`Session::run`] writes the queue once the command
/// has succeeded and passed Restrict Editing, so a refused one never leaves its change there.
pub(crate) enum TemplateEdit {
    Char(Box<CharProps>),
    Para(Box<ParaProps>),
    /// This document's last section and page settings.
    Page(Box<Document>),
    /// This document's style sheet and lists, whole.
    Styles(Box<Document>),
    /// This document's theme.
    Theme(Box<Document>),
    /// The style with this id, from this document.
    Style(Box<Document>, String),
    /// Back to the built-in formatting.
    Reset,
}

/// Write the queued `edits` into the template, in one read and one write; ending on a Reset
/// deletes it. A damaged template is replaced. One that can't be read at all (permissions, a
/// file in use) is an error and stays as it is.
pub(crate) fn commit_template(s: &mut Session, edits: Vec<TemplateEdit>) -> Result<(), CmdError> {
    let failed = |what: &str, e: String| CmdError::Failed(format!("the Normal template couldn't be {what}: {e}"));
    let Some(store) = s.normal_store.clone() else { return Ok(()) };
    if matches!(edits.last(), Some(TemplateEdit::Reset)) {
        return store.reset().map_err(|e| failed("deleted", e));
    }
    let mut t = match store.load().map_err(|e| failed("read, so it was left as it was", e))? {
        Some(bytes) => nt::parse(&bytes).unwrap_or_else(|e| {
            log::warn!("Normal template unreadable ({e}); replacing it");
            nt::empty()
        }),
        None => nt::empty(),
    };
    for edit in edits {
        let part = match edit {
            TemplateEdit::Char(c) => {
                let styles = Arc::make_mut(&mut t.styles);
                styles.default_chr.overlay(&c);
                if let Some(n) = styles.get_mut("Normal") {
                    n.chr.overlay(&c);
                }
                Part::Styles
            }
            TemplateEdit::Para(p) => {
                let styles = Arc::make_mut(&mut t.styles);
                styles.default_para.overlay(&p);
                if let Some(n) = styles.get_mut("Normal") {
                    n.para.overlay(&p);
                }
                Part::Styles
            }
            TemplateEdit::Page(from) => {
                nt::copy_page(&mut t, &from);
                Part::Page
            }
            TemplateEdit::Styles(from) => {
                t.styles = Arc::new(from.styles.without_changes());
                t.numbering = from.numbering.clone();
                Part::Styles
            }
            TemplateEdit::Theme(from) => {
                nt::copy_theme(&mut t.settings, &from.settings);
                Part::Theme
            }
            TemplateEdit::Style(from, id) => {
                super::templates::copy_styles(&mut t, &from, std::slice::from_ref(&id));
                Part::Styles
            }
            TemplateEdit::Reset => {
                t = nt::empty();
                continue;
            }
        };
        nt::mark(&mut t, part);
    }
    save_template(store.as_ref(), &mut t).map_err(|e| failed("saved", e))
}

fn save_template(store: &dyn nt::NormalStore, t: &mut Document) -> Result<(), String> {
    nt::drop_unused_lists(t);
    store.save(&nt::to_bytes(t)?)
}

/// The template; None when there is none. It is read outside [`Session::run`] too (start-up,
/// closing the last document), so a panic in the reader counts as a damaged template.
fn load_template(s: &Session) -> Result<Option<Document>, String> {
    let Some(store) = s.normal_store.clone() else { return Ok(None) };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let Some(bytes) = store.load()? else { return Ok(None) };
        // Another window may have saved a new one, so the bytes are read each time; reading the
        // document in them again only when they changed.
        if let Ok(read) = s.template_read.try_borrow()
            && let Some((of, t)) = read.as_ref()
            && *of == bytes
        {
            return Ok(Some(t.clone()));
        }
        let t = nt::parse(&bytes)?;
        if let Ok(mut read) = s.template_read.try_borrow_mut() {
            *read = Some((bytes, t.clone()));
        }
        Ok(Some(t))
    }))
    .unwrap_or_else(|_| Err("reading it panicked".into()))
}

/// Whether new documents have saved styles of their own.
pub(crate) fn has_styles(s: &Session) -> bool {
    s.prefs.default_styles.is_some()
        || s.prefs.default_char.is_some()
        || load_template(s).is_ok_and(|t| t.is_some_and(|t| nt::parts(&t).contains(&Part::Styles)))
}

/// The font chosen in Options is later than the one the template's Normal style names.
fn options_font_over_normal(s: &Session, doc: &mut Document) {
    if let (Some(font), _) = s.prefs.user_default_font()
        && let Some(n) = Arc::make_mut(&mut doc.styles).get_mut("Normal")
    {
        for own in [&mut n.chr.font, &mut n.chr.font_cs] {
            if own.is_some() {
                *own = Some(font.into());
            }
        }
    }
}

/// Give a new blank document the saved formatting: the Normal template's, then `prefs`'. An
/// error says why the template wasn't used; the rest is applied all the same.
pub(crate) fn apply_new(s: &Session, doc: &mut Document) -> Result<(), String> {
    let result = with_template(s, doc, nt::apply_to_blank);
    options_font_over_normal(s, doc);
    apply(doc, &s.prefs);
    result
}

/// Give a document read from plain text or Markdown the saved formatting; it has none of its own.
pub(crate) fn apply_import(s: &Session, doc: &mut Document) -> Result<(), String> {
    let result = with_template(s, doc, nt::apply_to_import);
    options_font_over_normal(s, doc);
    apply(doc, &s.prefs);
    result
}

fn with_template(s: &Session, doc: &mut Document, apply: fn(&mut Document, &Document)) -> Result<(), String> {
    let Some(t) = load_template(s)? else { return Ok(()) };
    let before = doc.clone();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| apply(doc, &t))).map_err(|_| {
        *doc = before;
        "applying it panicked".to_string()
    })
}

pub(crate) fn report_unreadable(s: &mut Session, e: &str) {
    log::warn!("Normal template unreadable: {e}");
    s.status = "The Normal template couldn't be read, so this document uses Doc4Me's built-in formatting.".into();
}

impl Session {
    /// A new blank document with the saved formatting, saying so when the Normal template
    /// couldn't be read.
    pub fn normal_document(&mut self) -> Document {
        super::file::new_blank(self)
    }

    /// Move the defaults an earlier Doc4Me kept in the settings file into the Normal template,
    /// once both are there. They stay in the settings if the template can't be written, and work
    /// from there.
    pub fn adopt_saved_defaults(&mut self) {
        let p = &self.prefs;
        let styles = p.default_styles.is_some() || p.default_numbering.is_some() || p.default_char.is_some() || p.default_para.is_some();
        let page = p.default_section.is_some() || p.default_mirror_margins.is_some() || p.default_even_odd_headers.is_some();
        let theme = p.default_theme.is_some();
        let Some(store) = self.normal_store.clone().filter(|_| styles || page || theme) else { return };
        let old = crate::Prefs { default_font: None, default_font_size: None, default_language: None, ..p.clone() };
        let mut t = match load_template(self) {
            Ok(t) => t.unwrap_or_else(nt::empty),
            Err(e) => return log::warn!("the saved defaults stay in the settings: {e}"),
        };
        // Saved page setup starts from this region's paper where it says nothing.
        if page && !nt::parts(&t).contains(&Part::Page) {
            t.last_section = crate::session::blank_document(&self.region()).last_section;
        }
        apply(&mut t, &old);
        for (part, there) in [(Part::Styles, styles), (Part::Theme, theme), (Part::Page, page)] {
            if there {
                nt::mark(&mut t, part);
            }
        }
        if let Err(e) = save_template(store.as_ref(), &mut t) {
            return log::warn!("the saved defaults stay in the settings: {e}");
        }
        let p = &mut self.prefs;
        // The saved character formatting was applied over the font and size chosen in Options.
        if let Some(c) = p.default_char.take() {
            if c.font.is_some() {
                p.default_font = None;
            }
            if c.size.is_some() {
                p.default_font_size = None;
            }
            if p.default_language.is_none() {
                p.default_language = c.lang;
            }
        }
        p.default_para = None;
        p.default_styles = None;
        p.default_numbering = None;
        p.default_section = None;
        p.default_mirror_margins = None;
        p.default_even_odd_headers = None;
        p.default_theme = None;
    }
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
