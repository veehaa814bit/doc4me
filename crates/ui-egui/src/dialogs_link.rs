//! Insert and Edit Hyperlink: a web page or file, a place in this document, or an e-mail address.

use doc4me_doc::{Pos, StoryRef};
use doc4me_engine::Selection;
use egui::{Ui, vec2};
use serde::Serialize;
use serde_json::{Value, json};

use crate::WordApp;
use crate::theme::semibold;
use crate::widgets::{SteadyPick as _, name_field, text_line};

/// What the link goes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LinkTo {
    #[default]
    Address,
    Place,
    Email,
}

/// What a new link's address starts with.
const NEW_ADDRESS: &str = "https://";

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkForm {
    pub to: LinkTo,
    pub url: String,
    pub email: String,
    pub subject: String,
    /// Text to display.
    pub text: String,
    /// The ScreenTip.
    pub tip: String,
    /// The dialog opened in a link: OK changes that one.
    pub editing: bool,
    /// Why the link couldn't be made.
    pub message: String,
    /// The text the link is on can be retyped: one line without pictures or fields.
    #[serde(skip)]
    plain: bool,
    /// Text to display as the dialog opened.
    #[serde(skip)]
    was: String,
    /// The link's own text, when it is being edited.
    #[serde(skip)]
    over: Option<(Pos, Pos)>,
    /// The document's headings and bookmarks.
    #[serde(skip)]
    targets: Value,
    /// The place chosen, as `insert.link` takes it, and its name.
    #[serde(skip)]
    pick: Option<(Value, String)>,
    /// The field for the kind of link takes the keyboard, its text selected.
    #[serde(skip)]
    focus: bool,
}

impl LinkForm {
    pub fn read(app: &mut WordApp) -> LinkForm {
        let link = doc4me_engine::cmd::insert::link_here(&app.session);
        let mut form = LinkForm { url: NEW_ADDRESS.into(), focus: true, editing: link.is_some(), ..Default::default() };
        form.targets = app.session.run("link.targets", &json!({})).unwrap_or_default();
        // What the link will be on: the whole link the caret is in, else the selection.
        let before = app.session.sel.clone();
        if let Some(l) = link {
            app.session.sel = Selection { anchor: l.from.clone(), focus: l.to.clone() };
            form.over = Some((l.from, l.to));
            form.tip = l.tooltip.unwrap_or_default();
            form.show_target(app, l.url);
        }
        form.plain = app.session.sel.is_collapsed() || doc4me_engine::cmd::insert::selection_is_one_line(&app.session);
        form.text = if form.plain { app.session.selected_text() } else { tl!("<<Selection in document>>").into() };
        form.was = form.text.clone();
        app.session.sel = before;
        form
    }

    /// The fields that say where `url` goes.
    fn show_target(&mut self, app: &WordApp, url: String) {
        if let Some(name) = url.strip_prefix('#') {
            self.pick = place(app, &self.targets, name);
        }
        if self.pick.is_some() {
            self.to = LinkTo::Place;
        } else if let Some((address, subject)) = mail_parts(&url) {
            self.to = LinkTo::Email;
            (self.email, self.subject) = (address, subject);
        } else {
            self.url = url;
        }
    }

    /// The link as `insert.link` takes it; `None` while the fields name no target.
    fn params(&self) -> Option<Value> {
        let mut params = match self.to {
            LinkTo::Address => json!({"url": address(&self.url)?}),
            LinkTo::Email => {
                let to = self.email.trim().trim_start_matches("mailto:").trim();
                let subject = self.subject.trim();
                let query = if subject.is_empty() { String::new() } else { format!("?subject={}", percent_encode(subject)) };
                (!to.is_empty()).then(|| json!({"url": format!("mailto:{to}{query}")}))?
            }
            LinkTo::Place => self.pick.clone()?.0,
        };
        params["tooltip"] = json!(self.tip);
        // The text as it was is left as it is, with its formatting.
        if self.plain && self.text != self.was {
            params["text"] = json!(self.text);
        }
        Some(params)
    }

    /// Runs `id` on the link's text; the caret stays where it was when only the link changed.
    fn apply(&self, app: &mut WordApp, id: &str, params: Value) -> Result<(), String> {
        let before = app.session.sel.clone();
        if let Some((from, to)) = &self.over {
            app.run("select.range", json!({"anchor": from, "focus": to}))?;
        }
        let retyped = params.get("text").is_some();
        let done = app.run(id, params);
        if done.is_err() || (self.over.is_some() && !retyped) {
            app.session.sel = before;
        }
        done.map(|_| ())
    }
}

/// The address the user means: Word completes one that starts with `www.`, and one that is an
/// e-mail address. `None` for nothing typed.
fn address(typed: &str) -> Option<String> {
    let url = typed.trim();
    if url.is_empty() || url == NEW_ADDRESS {
        return None;
    }
    let is_mail = || url.split_once('@').is_some_and(|(name, host)| !name.is_empty() && host.contains('.')) && !url.contains([':', '/', ' ', '\\']);
    Some(match url.get(..4) {
        Some(www) if www.eq_ignore_ascii_case("www.") => format!("http://{url}"),
        _ if is_mail() => format!("mailto:{url}"),
        _ => url.to_string(),
    })
}

/// The place in the document the bookmark `name` marks: the top, a heading or a bookmark of the user's.
fn place(app: &WordApp, targets: &Value, name: &str) -> Option<(Value, String)> {
    if name == "_top" {
        return Some((json!({"top": true}), tl!("Top of the Document").into()));
    }
    let list = |key: &str| targets.get(key).and_then(Value::as_array).cloned().unwrap_or_default();
    if list("bookmarks").iter().any(|b| b.as_str() == Some(name)) {
        return Some((json!({"bookmark": name}), name.into()));
    }
    let (_, at) = app.session.doc.bookmarks().into_iter().find(|(n, at)| n == name && at.story == StoryRef::Body)?;
    let block = at.path.0.first().filter(|_| at.path.0.len() == 1).map(|b| u64::from(*b))?;
    let heading = list("headings").into_iter().find(|h| h.get("block").and_then(Value::as_u64) == Some(block))?;
    Some((json!({"heading": block}), heading.get("text").and_then(Value::as_str).unwrap_or_default().into()))
}

/// The address and the subject of a `mailto:` link with nothing else in it.
fn mail_parts(url: &str) -> Option<(String, String)> {
    let scheme = url.get(..7).filter(|s| s.eq_ignore_ascii_case("mailto:"))?;
    let rest = url.get(scheme.len()..)?;
    let (to, query) = rest.split_once('?').unwrap_or((rest, ""));
    let subject = match query {
        "" => String::new(),
        q => percent_decode(q.strip_prefix("subject=").filter(|s| !s.contains('&'))?)?,
    };
    Some((to.to_string(), subject))
}

fn percent_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> Option<String> {
    let mut out = Vec::with_capacity(s.len());
    let mut bytes = s.bytes();
    while let Some(b) = bytes.next() {
        if b == b'%' {
            let mut hex = || bytes.next().and_then(|h| char::from(h).to_digit(16));
            let (high, low) = (hex()?, hex()?);
            out.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            out.push(b);
        }
    }
    String::from_utf8(out).ok()
}

/// Draws the dialog; true closes it.
pub fn show(app: &mut WordApp, ui: &mut Ui, f: &mut LinkForm) -> bool {
    ui.horizontal(|ui| {
        ui.label(tl!("Link to:"));
        for (to, label) in
            [(LinkTo::Address, "Existing File or Web Page"), (LinkTo::Place, "Place in This Document"), (LinkTo::Email, "E-mail Address")]
        {
            if ui.pick_value(&mut f.to, to, tl!(label)).changed() {
                f.focus = true;
                f.message.clear();
            }
        }
    });
    ui.add_space(4.0);
    let mut changed = false;
    crate::rtl::Grid::new("lnk").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
        let mut field = |ui: &mut Ui, label: &str, text: &mut String, on: bool| {
            ui.label(tl!(label));
            let r = ui.add_enabled(on, text_line(text).desired_width(340.0));
            name_field(&r, tl!(label));
            ui.end_row();
            changed |= r.changed();
            r
        };
        field(ui, "Text to display:", &mut f.text, f.plain);
        let main = match f.to {
            LinkTo::Address => Some((field(ui, "Address:", &mut f.url, true), f.url.as_str())),
            LinkTo::Email => {
                let r = field(ui, "E-mail address:", &mut f.email, true);
                field(ui, "Subject:", &mut f.subject, true);
                Some((r, f.email.as_str()))
            }
            LinkTo::Place => None,
        };
        // The ScreenTip.
        field(ui, "Description:", &mut f.tip, true);
        if std::mem::take(&mut f.focus)
            && let Some((r, text)) = main
        {
            crate::dialogs::select_field(ui, &r, text);
        }
    });
    if changed {
        f.message.clear();
    }
    if f.to == LinkTo::Place {
        places(ui, f);
    }
    if !f.message.is_empty() {
        ui.colored_label(ui.visuals().error_fg_color, crate::i18n::refusal(f.message.as_str()));
    }
    let mut remove = false;
    if f.editing {
        ui.add_space(4.0);
        remove = ui.button(tl!("Remove Hyperlink")).clicked();
    }
    let params = f.params();
    let (ok, cancel) = crate::dialogs_insert::buttons(ui, "OK", "Cancel", params.is_some());
    let done = match params {
        _ if remove => f.apply(app, "insert.removeLink", json!({})),
        Some(params) if ok => f.apply(app, "insert.link", params),
        _ => return cancel,
    };
    match done {
        Ok(()) => true,
        Err(e) => {
            f.message = tl!(&e).to_string();
            cancel
        }
    }
}

/// Place in This Document: the top, the headings and the bookmarks.
fn places(ui: &mut Ui, f: &mut LinkForm) {
    ui.add_space(4.0);
    ui.label(tl!("Select a place in this document:"));
    let mut chosen: Option<(Value, String)> = None;
    let LinkForm { targets, pick, .. } = &*f;
    let list = |key: &str| targets.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let mut row = |ui: &mut Ui, indent: f32, place: Value, name: &str| {
        ui.horizontal(|ui| {
            ui.add_space(indent);
            if ui.pick_label(pick.as_ref().is_some_and(|(p, _)| *p == place), name).clicked() {
                chosen = Some((place, name.to_string()));
            }
        });
    };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        egui::ScrollArea::vertical().max_height(220.0).min_scrolled_height(160.0).auto_shrink([false, true]).show(ui, |ui| {
            row(ui, 0.0, json!({"top": true}), tl!("Top of the Document"));
            for (key, title) in [("headings", "Headings"), ("bookmarks", "Bookmarks")] {
                if !list(key).is_empty() {
                    ui.label(egui::RichText::new(tl!(title)).font(semibold(12.5)));
                }
                for item in list(key) {
                    match item.as_str() {
                        Some(name) => row(ui, 8.0, json!({"bookmark": name}), name),
                        None => {
                            let level = item.get("level").and_then(Value::as_u64).unwrap_or(1).saturating_sub(1).min(8);
                            let name = item.get("text").and_then(Value::as_str).unwrap_or_default();
                            row(ui, 14.0 * level as f32 + 8.0, json!({"heading": item.get("block")}), name);
                        }
                    }
                }
            }
        });
    });
    if let Some(choice) = chosen {
        // A link without text of its own takes the place's name, until the user types another.
        if f.plain && (f.text.is_empty() || f.pick.as_ref().is_some_and(|(_, previous)| *previous == f.text)) {
            f.text = choice.1.clone();
        }
        f.pick = Some(choice);
        f.message.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_completed_and_mail_links_read_back() {
        for (typed, meant) in [
            ("  https://example.org/a b ", Some("https://example.org/a b")),
            ("www.example.org", Some("http://www.example.org")),
            ("someone@example.org", Some("mailto:someone@example.org")),
            ("docs/file@2.txt", Some("docs/file@2.txt")),
            ("ftp://a@example.org", Some("ftp://a@example.org")),
            ("ก", Some("ก")),
            ("https://", None),
            ("  ", None),
        ] {
            assert_eq!(address(typed).as_deref(), meant, "{typed:?}");
        }
        let mut f = LinkForm { to: LinkTo::Email, email: " a@b.org ".into(), subject: "สวัสดี & bye".into(), ..Default::default() };
        let url = f.params().unwrap()["url"].as_str().unwrap().to_string();
        assert!(url.starts_with("mailto:a@b.org?subject=%E0"), "{url}");
        assert_eq!(mail_parts(&url), Some(("a@b.org".into(), "สวัสดี & bye".into())));
        assert_eq!(mail_parts("MAILTO:a@b.org"), Some(("a@b.org".into(), String::new())));
        for other in ["mailto:a@b.org?subject=x&cc=c@d.org", "mailto:a?body=x", "mailto:a?subject=%E0", "mailto:a?subject=%4", "https://a.org", "ก"]
        {
            assert_eq!(mail_parts(other), None, "{other}: stays an address");
        }
        f.email.clear();
        assert!(f.params().is_none());
    }
}
