//! The search box of File › Options: what each category holds, by name, so a setting is found
//! without knowing which category it is in. A result opens its category at its group.

use egui::{RichText, Ui, vec2};

use crate::WordApp;
use crate::theme::{Tokens, semibold};

/// Longest text the search box takes.
const MAX_QUERY_CHARS: usize = 100;
/// How long (seconds) the group a result led to stays marked.
const MARK_SHOWN: f64 = 2.0;

/// A category (`file.options`' pane), a group on it, and the settings in the group. Settings a build
/// or the browser doesn't have are left out. A test holds this to what the categories show.
type Group = (&'static str, &'static str, &'static [&'static str]);

const GROUPS: &[Group] = &[
    (
        "general",
        "Interface",
        &[
            "Interface theme:",
            "Top bar motif:",
            "Mouse pointer:",
            "Interface size:",
            "Screen paper color:",
            "Screen text smoothing:",
            "Show the mini toolbar when text is selected",
            "Tell me where to get a document's missing fonts",
            "Dark page (white text on black)",
            "Text boundaries around the page text",
            "Show File › Home when Doc4Me starts",
        ],
    ),
    ("general", "Personalize", &["User name:", "Initials:"]),
    ("general", "When creating new documents", &["Default font:", "Font size:"]),
    ("display", "Formatting marks", &["Tab characters", "Spaces", "Paragraph marks", "Hidden text", "Show all formatting marks"]),
    (
        "display",
        "Page display",
        &[
            "Show rulers",
            "Horizontal Ruler",
            "Vertical Ruler",
            "Show comments as markers when the page and the comments don't fit side by side",
            "Numerals:",
            "Default document zoom:",
            "Override zoom saved in documents",
        ],
    ),
    ("display", "Printing", &["Print the page color", "Update fields before printing"]),
    ("proofing", "Spelling", &["Ignore words in capitals", "Ignore words with numbers", "Ignore web and file addresses"]),
    ("proofing", "As you type", &["Check spelling as you type", "Mark grammar errors as you type", "Writing Style: Grammar"]),
    ("proofing", "Custom dictionary", &[]),
    ("proofing", "Dictionaries", &["Dictionaries folder:"]),
    ("save", "Save documents", &["AutoSave documents you have saved in Doc4Me"]),
    (
        "save",
        "Privacy for this document",
        &[
            "Remove my name from comments, changes and file properties when saving",
            "Leave out the date and time of comments and tracked changes when saving",
        ],
    ),
    (
        "save",
        "Preserve fidelity when sharing this document",
        &[
            "Embed fonts in the file",
            "Embed only the characters used in the document (best for reducing file size)",
            "Do not embed common system fonts",
        ],
    ),
    ("typography", "Character spacing control", &["Don't compress", "Compress punctuation only", "Compress punctuation and Japanese kana"]),
    ("typography", "First and last characters", &["Cannot start a line:", "Cannot end a line:"]),
    ("language", "Interface language", &[]),
    ("language", "Default proofing language for new documents", &[]),
    ("language", "Language Packs", &[]),
    ("accessibility", "Visual effects", &["Animation effects:"]),
    ("accessibility", "Read Aloud", &["Speed", "Skip citations & bibliography"]),
    (
        "advanced",
        "Editing",
        &[
            "Typing replaces selected text",
            "Use the Insert key to switch overtype on and off",
            "Overtype (typing replaces the characters after the caret)",
        ],
    ),
    (
        "advanced",
        "Cut, copy, and paste",
        &[
            "Adjust sentence and word spacing when pasting",
            "Pasting within the same document:",
            "Pasting between documents:",
            "Pasting from other programs:",
        ],
    ),
    ("advanced", "Bidirectional text", &["Default direction:", "Cursor movement:"]),
    (
        "advanced",
        "Display",
        &[
            "Remember recently opened documents",
            "Recent documents to show:",
            "Measurement units:",
            "Region:",
            "Snap objects to alignment guides",
            "Show KeyTips (Alt or F10)",
        ],
    ),
    ("advanced", "This document", &["Font Substitution…", "Compatibility Options…"]),
    ("advanced", "Animation", &["Animate the caret (it glides and fades)"]),
    ("advanced", "Customize", &["Keyboard shortcuts:", "Quick Access Toolbar", "Ribbon and Quick Access Toolbar:"]),
    (
        "advanced",
        "Web options",
        &[
            "Allow PNG as a graphics format",
            "Rely on CSS for font formatting",
            "Rely on VML for displaying graphics in browsers",
            "Organize supporting files in a folder",
            "Use long file names whenever possible",
            "Screen size:",
            "Pixels per inch:",
        ],
    ),
    ("advanced", "File locations", &["Documents:", "Pictures:", "User templates:"]),
    ("advanced", "Scrolling and status bar", &["Mouse wheel speed:", "Touchpad speed:", "The status bar counts:"]),
    ("trustCenter", "Trust Center", &["Allow Doc4Me to use online services"]),
    ("agents", "Agents", &[]),
];

/// A setting found: its category, its group and its name, or the group's own name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Hit {
    pub pane: &'static str,
    pub group: &'static str,
    pub label: &'static str,
}

/// The settings whose name, in the interface's language or in English, holds every word of `query`.
/// A group or category named so gives the group itself. Nothing to look for finds nothing.
pub(crate) fn find(query: &str) -> Vec<Hit> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return Vec::new();
    }
    let named = |english: &str| {
        let (shown, english) = (tl!(english).to_lowercase(), english.to_lowercase());
        words.iter().all(|w| shown.contains(w)) || words.iter().all(|w| english.contains(w))
    };
    let mut hits = Vec::new();
    for &(pane, group, labels) in GROUPS {
        if named(group) || named(crate::options::pane_label(pane)) {
            hits.push(Hit { pane, group, label: group });
        }
        hits.extend(labels.iter().filter(|l| named(l)).map(|&label| Hit { pane, group, label }));
    }
    hits
}

fn query_id() -> egui::Id {
    egui::Id::unique("options_search")
}

fn mark_id() -> egui::Id {
    egui::Id::unique("options_search_mark")
}

/// What is typed in the search box, kept while the page stays open on `pane`: the page opened
/// again, or at another category by a command, shows the category and not old results.
#[derive(Clone)]
struct Typed {
    text: String,
    pane: String,
    pass: u64,
}

/// Empty the search box: the category picked shows.
pub(crate) fn clear(ctx: &egui::Context) {
    ctx.data_mut(|d| d.remove::<Typed>(query_id()));
}

/// The search box, beside the page's title. Returns what to look for while the page is on `pane`.
pub(crate) fn field(ui: &mut Ui, pane: &str) -> String {
    let pass = ui.ctx().cumulative_pass_nr();
    let typed = ui.data(|d| d.get_temp::<Typed>(query_id())).filter(|q| q.pane == pane && pass.saturating_sub(q.pass) <= 2);
    let mut text = typed.map(|q| q.text).unwrap_or_default();
    let line =
        crate::widgets::text_line(&mut text).id(query_id().with("box")).hint_text(tl!("Search")).desired_width(240.0).char_limit(MAX_QUERY_CHARS);
    let r = ui.add(line);
    // The Language page has a search box of its own.
    crate::widgets::name_field(&r, &format!("{} › {}", tl!("Options"), tl!("Search")));
    ui.data_mut(|d| d.insert_temp(query_id(), Typed { text: text.clone(), pane: pane.to_string(), pass }));
    text
}

/// The settings found for `query`, each a line that opens its category at its group.
pub(crate) fn results(app: &mut WordApp, ui: &mut Ui, query: &str) {
    let hits = find(query);
    if hits.is_empty() {
        crate::options::note(ui, "No matches");
        return;
    }
    let mut at: Option<(&str, &str)> = None;
    for h in hits {
        if at != Some((h.pane, h.group)) {
            at = Some((h.pane, h.group));
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{} › {}", tl!(crate::options::pane_label(h.pane)), tl!(h.group))).font(semibold(13.0)));
        }
        if crate::widgets::say_link(ui.link(tl!(h.label))).clicked() {
            app.ui.options_pane = h.pane.to_string();
            let now = ui.input(|i| i.time);
            ui.data_mut(|d| {
                d.remove::<Typed>(query_id());
                d.insert_temp(mark_id(), (h.group.to_string(), now, false));
            });
            ui.ctx().request_repaint();
        }
    }
}

/// A group's title was just drawn as `title`: the one a result led to comes into view and is marked
/// for a moment.
pub(crate) fn drawn(ui: &Ui, english: &str, title: &egui::Response) {
    let Some((group, since, shown)) = ui.data(|d| d.get_temp::<(String, f64, bool)>(mark_id())).filter(|(g, ..)| g == english) else {
        return;
    };
    let now = ui.input(|i| i.time);
    if now - since > MARK_SHOWN {
        ui.data_mut(|d| d.remove::<(String, f64, bool)>(mark_id()));
        return;
    }
    if !shown {
        title.scroll_to_me(Some(egui::Align::TOP));
        ui.data_mut(|d| d.insert_temp(mark_id(), (group, since, true)));
    }
    ui.painter().rect_stroke(
        title.rect.expand2(vec2(5.0, 2.0)),
        4.0,
        egui::Stroke::new(1.5, Tokens::get(ui.ctx()).accent),
        egui::StrokeKind::Outside,
    );
    ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(MARK_SHOWN + 0.05));
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use egui_kittest::kittest::{NodeT, Queryable};
    use serde_json::json;

    fn window() -> egui_kittest::Harness<'static, WordApp> {
        let mut a = WordApp::new(doc4me_engine::Session::new(doc4me_doc::Document::new()), crate::Services::default());
        a.run("file.options", json!({"pane": "general"})).unwrap();
        egui_kittest::Harness::builder().with_size(egui::vec2(1440.0, 900.0)).build_ui_state(
            |ui, app: &mut WordApp| {
                let ctx = ui.ctx().clone();
                app.logic(&ctx);
                app.ui(ui);
            },
            a,
        )
    }

    /// Every setting listed is on the category it is listed under, and every check box of a
    /// category is listed, so a new one can't be missed by the search.
    #[test]
    fn the_list_matches_what_the_categories_show() {
        let mut h = window();
        for pane in doc4me_engine::cmd::options::PANES {
            h.state_mut().run("file.options", json!({"pane": pane})).unwrap();
            h.run_steps(3);
            let listed: Vec<&str> = GROUPS.iter().filter(|g| g.0 == pane).flat_map(|g| std::iter::once(g.1).chain(g.2.iter().copied())).collect();
            assert!(!listed.is_empty(), "{pane} is in the list");
            for label in &listed {
                assert!(h.query_all_by_label(label).next().is_some(), "{pane}: {label}");
            }
            let boxes: Vec<String> = h.query_all_by_role(egui::accesskit::Role::CheckBox).filter_map(|n| n.accesskit_node().label()).collect();
            for b in boxes {
                // Shown only where the system has them.
                let sometimes = ["Open each file in one window only", "Check for updates when Doc4Me starts"];
                assert!(listed.contains(&b.as_str()) || sometimes.contains(&b.as_str()) || pane == "agents", "{pane}: {b} is not in the list");
            }
        }
    }

    #[test]
    fn every_word_has_to_match_and_nothing_typed_finds_nothing() {
        assert!(find("").is_empty() && find("  ").is_empty() && find("zzqx").is_empty());
        assert_eq!(
            find("SPACING pasting"),
            [Hit { pane: "advanced", group: "Cut, copy, and paste", label: "Adjust sentence and word spacing when pasting" }]
        );
        assert!(find("proofing").iter().any(|h| h.label == "Custom dictionary"), "a category's name gives its groups");
    }

    /// Typing in the box lists the settings of every category; a result opens its category at
    /// its group, and clearing the box brings the category back.
    #[test]
    fn a_result_opens_its_category() {
        let mut h = window();
        h.run_steps(4);
        h.ctx.memory_mut(|m| m.request_focus(query_id().with("box")));
        h.run_steps(2);
        h.event(egui::Event::Text("wheel".into()));
        h.run_steps(3);
        assert!(h.query_by_label("User name:").is_none(), "the category makes way for the results");
        h.get_by_label("Mouse wheel speed:").click();
        h.run_steps(8);
        assert_eq!(h.state().ui.options_pane, "advanced");
        let screen = h.ctx.content_rect();
        assert!(screen.contains_rect(h.get_by_label("Scrolling and status bar").rect()), "the group is in view");
    }

    /// A search left in the box is gone when the page is opened at a category, or opened again.
    #[test]
    fn opening_a_category_by_command_ends_the_search() {
        let mut h = window();
        let type_it = |h: &mut egui_kittest::Harness<'static, WordApp>| {
            h.run_steps(4);
            h.ctx.memory_mut(|m| m.request_focus(query_id().with("box")));
            h.run_steps(2);
            h.event(egui::Event::Text("wheel".into()));
            h.run_steps(3);
            assert!(h.query_by_label("Mouse wheel speed:").is_some());
        };
        type_it(&mut h);
        h.state_mut().run("file.options", json!({"pane": "proofing"})).unwrap();
        h.run_steps(3);
        assert!(h.query_by_label("Ignore words in capitals").is_some(), "the category asked for");
        type_it(&mut h);
        h.state_mut().run("ui.backstage", json!({"value": false})).unwrap();
        h.run_steps(5);
        h.state_mut().run("file.options", json!({"pane": "proofing"})).unwrap();
        h.run_steps(3);
        assert!(h.query_by_label("Ignore words in capitals").is_some(), "no old results");
    }
}
