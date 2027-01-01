//! References tab: table of contents, footnotes/endnotes, captions; field updates.

use doc4me_doc::numbering::{Counters, LevelSuffix};
use doc4me_doc::para::{InlineObject, NoteKind, OBJ};
use doc4me_doc::props::{CharProps, TabAlign, TabLeader, TabStop};
use doc4me_doc::section::NumFormat;
use doc4me_doc::{Block, ParaProps, Paragraph, PartKind, Path, Pos, StoryRef, para_block};
use serde_json::{Value, json};

use super::{delete_selection, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

mod fields;
mod numbers;
mod properties;

pub(crate) use fields::refresh_template_fields;
pub use fields::{BOOKMARK_NOT_DEFINED, REFERENCE_NOT_FOUND, output_fields, refresh_date_fields, update_fields_in, update_seq};
pub(super) use numbers::in_merged_cell;
pub(crate) use properties::bookmark_holds_equation;
pub use properties::{bookmark_text, date_picture};

// Captions can split a picture paragraph and change its formatting. A revision on just
// the caption text could not restore that paragraph or remove the inserted block.
fn can_insert_caption(s: &Session) -> Option<&'static str> {
    let settings = &s.doc.settings;
    (settings.track_changes || settings.protection.as_deref() == Some("trackedChanges"))
        .then_some("Inserting a caption is unavailable while Track Changes is on")
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("references.toc", "Table of Contents", "References › Table of Contents", insert_toc).params(
            r#"{"levels"?: 1-9, "title"?: string, "pageNumbers"?: bool, "rightAlign"?: bool, "tabLeader"?: "dot|hyphen|underscore|none", "hyperlinks"?: bool, "headingStyles"?: bool, "outlineLevels"?: bool, "tcFields"?: bool, "styleLevels"?: {style name: 1-9}} (replaces an existing table; {} updates it)"#,
        ),
        CommandSpec::new("references.updateToc", "Update Table", "References › Table of Contents", |s, _| {
            update_toc(s)?;
            sel_result(s)
        }),
        // Custom Table of Contents… (Word's Table of Contents dialog, with its Options and Modify).
        CommandSpec::new("references.updateTocPages", "Update Page Numbers Only", "References › Table of Contents", |s, _| {
            if toc_range(s).is_none() && !caret_in_toc(s) {
                range_toc_to_field(s)?;
                if toc_range(s).is_none() {
                    return Err(CmdError::Failed("the document has no table of contents".into()));
                }
            }
            update_toc_pages(s)?;
            sel_result(s)
        })
        .params(r#"{}  (each entry keeps its text, with anything typed into it, and gets the page its heading is on now)"#),
        CommandSpec::new("references.updateCaptionNumbers", "Update Caption Numbers", "References › Captions", |s, _| {
            update_caption_numbers(s)?;
            sel_result(s)
        })
        .params(r#"{}  (numbers the captions again and refreshes the cross-references to them, leaving the tables of contents and figures)"#),
        CommandSpec::new("references.removeCaption", "Remove Caption", "References › Captions", |s, _| {
            let Some((i, _)) = caption_at_caret(s) else {
                return Err(CmdError::Failed("the caret is not in a caption".into()));
            };
            s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
            s.clamp_selection();
            sel_result(s)
        })
        .params(r#"{}  (the caption paragraph the caret is in)"#)
        .when(|s| if caption_at_caret(s).is_some() { None } else { Some("the caret is not in a caption") }),
        CommandSpec::new("references.customToc", "Custom Table of Contents", "References › Table of Contents", |s, _| {
            s.push_ui_request(json!({"open": "toc"}));
            sel_result(s)
        })
        .pure(),
        CommandSpec::new("references.removeToc", "Remove Table of Contents", "References › Table of Contents", |s, _| {
            if let Some((start, end)) = toc_range(s) {
                remove_toc(s, start, end)?;
                s.clamp_selection();
            }
            sel_result(s)
        }),
        CommandSpec::new("references.addText", "Add Text", "References › Table of Contents", |s, v| {
            let level = p::u64(v, "level").unwrap_or(0).min(9) as u8;
            super::para::fmt(s, &|pp| pp.outline_level = if level == 0 { Some(9) } else { Some(level - 1) })
        })
        .params(r#"{"level": 0 (do not show) | 1-9}"#),
        CommandSpec::new("references.footnote", "Insert Footnote", "References › Footnotes", |s, v| note(s, v, NoteKind::Footnote))
            .key("Mod+Alt+F")
            .params(r#"{"text"?: string, "mark"?: string (a custom mark instead of the number)}"#),
        CommandSpec::new("references.endnote", "Insert Endnote", "References › Footnotes", |s, v| note(s, v, NoteKind::Endnote))
            .key(super::mac_or("Mod+Alt+E", "Mod+Alt+D"))
            .params(r#"{"text"?: string, "mark"?: string (a custom mark instead of the number)}"#),
        CommandSpec::new("references.convertNotes", "Convert Notes", "References › Footnotes", |s, v| {
            let (foot, end) = match p::req_str(v, "to")? {
                "endnote" | "endnotes" => (true, false),
                "footnote" | "footnotes" => (false, true),
                "swap" => (true, true),
                t => return Err(CmdError::Params(format!("unknown `to` \"{t}\"; use endnote, footnote or swap"))),
            };
            let n = s.doc.convert_notes(foot, end);
            Ok(json!({"converted": n}))
        })
        .params(r#"{"to": "endnote" (footnotes become endnotes) | "footnote" (endnotes become footnotes) | "swap"}"#),
        CommandSpec::new("references.nextFootnote", "Next Footnote", "References › Footnotes", |s, _| {
            let caret = s.sel.focus.clone();
            let refs = note_refs(s, Some(NoteKind::Footnote));
            if let Some(p) = refs.iter().find(|p| **p > caret).or(refs.first()) {
                s.sel = Selection::caret(p.clone());
            }
            sel_result(s)
        })
        .key("Alt+Shift+. / Alt+Shift+>")
        .pure(),
        CommandSpec::new("references.previousFootnote", "Previous Footnote", "References › Footnotes", |s, _| {
            let caret = s.sel.focus.clone();
            let refs = note_refs(s, Some(NoteKind::Footnote));
            if let Some(p) = refs.iter().rev().find(|p| **p < caret).or(refs.last()) {
                s.sel = Selection::caret(p.clone());
            }
            sel_result(s)
        })
        .key("Alt+Shift+, / Alt+Shift+<")
        .pure(),
        CommandSpec::new("references.notes", "Show Notes", "References › Footnotes", |s, _| {
            let mut out = Vec::new();
            for (id, part) in &s.doc.parts {
                if matches!(part.kind, PartKind::Footnote | PartKind::Endnote) {
                    out.push(json!({"id": id, "kind": part.kind, "text": s.doc.plain_text(StoryRef::Part(*id))}));
                }
            }
            Ok(Value::Array(out))
        })
        .pure(),
        CommandSpec::new("references.caption", "Insert Caption", "References › Captions", caption)
            .when(can_insert_caption)
            .params(r#"{"label"?: "Figure|Table|Equation|any label", "text"?: string, "position"?: "below|above", "excludeLabel"?: bool, "format"?: "ARABIC|alphabetic|ALPHABETIC|roman|ROMAN", "chapter"?: heading level 1-9, "separator"?: "-|.|:|—|–"}"#),
        // Insert Caption › AutoCaption…: captions added as tables and pictures go in (per user).
        CommandSpec::new("references.autoCaption", "AutoCaption", "References › Captions", auto_caption_prefs)
            .params(r#"{"set"?: [{"object": "table|picture", "label"?: string (default Table or Figure), "position"?: "above|below"}] (replaces the list; [] turns AutoCaption off; without it returns the list)}"#)
            .pure(),
        // F9: update fields; the selected ones that showed their code show their result again.
        CommandSpec::new("references.updateFields", "Update Field", "References", |s, v| {
            let mut stories = vec![StoryRef::Body];
            if p::bool(v, "all") == Some(true) {
                stories.extend(s.doc.shown_stories().into_iter().filter(|st| *st != StoryRef::Body));
            }
            // The caret can be in a story no page shows: a comment, or a header its section left out.
            if !stories.contains(&s.sel.focus.story) {
                stories.push(s.sel.focus.story);
            }
            update_fields_in(s, &stories)?;
            super::fields::show_results(s)?;
            sel_result(s)
        })
        .params(r#"{"all"?: bool (every header, footer, note and text box too; default: the body and the story the caret is in)}"#)
        .key("F9"),
    ]
}

/// A field instruction split into its name, positional arguments and switches (ECMA-376
/// §17.16.1): `TOC \o "1-3" \h` → name `TOC`, switches `o` = `1-3` and `h`. Quoted text stays
/// whole (without the quotes; `\"` and `\\` inside it are a quote and a backslash). A switch
/// takes the word after it as its argument unless that word is another switch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FieldCode {
    pub name: String,
    pub args: Vec<String>,
    /// Switch letter (lower-cased; `*`, `@`, `#` for the general switches) and argument.
    pub switches: Vec<(char, Option<String>)>,
}

impl FieldCode {
    pub fn parse(instr: &str) -> FieldCode {
        let mut words = field_words(instr).into_iter().peekable();
        let mut f =
            FieldCode { name: words.next().map(|(w, _)| w.trim_start_matches('=').to_ascii_uppercase()).unwrap_or_default(), ..Default::default() };
        while let Some((w, quoted)) = words.next() {
            let sw = if quoted { None } else { w.strip_prefix('\\').and_then(|r| r.chars().next()) };
            match sw {
                Some(c) => {
                    let arg = match words.peek() {
                        Some((n, q)) if *q || !n.starts_with('\\') => words.next().map(|(n, _)| n),
                        _ => None,
                    };
                    f.switches.push((c.to_ascii_lowercase(), arg));
                }
                None => f.args.push(w),
            }
        }
        f
    }

    pub fn has(&self, c: char) -> bool {
        self.switches.iter().any(|(k, _)| *k == c)
    }

    /// A table of figures (`TOC \\c` or `TOC \\a`, ECMA-376 §17.16.5.68), not a table of contents.
    pub fn is_table_of_figures(&self) -> bool {
        self.name == "TOC" && (self.has('c') || self.has('a'))
    }

    /// The argument of switch `c`, if the switch is there with one.
    pub fn arg(&self, c: char) -> Option<&str> {
        self.switches.iter().find(|(k, _)| *k == c).and_then(|(_, a)| a.as_deref())
    }
}

/// A field instruction's words, each with whether it was quoted (see [`FieldCode`]).
pub fn field_words(instr: &str) -> Vec<(String, bool)> {
    field_words_with_offsets(instr).map(|word| (word.text, word.quoted)).collect()
}

pub(super) struct FieldWord {
    pub(super) text: String,
    pub(super) quoted: bool,
    /// Byte offset of the word in the instruction, including the opening quote, if any.
    pub(super) start: usize,
}

pub(super) fn field_words_with_offsets(instr: &str) -> impl Iterator<Item = FieldWord> + '_ {
    let mut chars = instr.char_indices().peekable();
    std::iter::from_fn(move || {
        let (start, first) = chars.find(|(_, c)| !c.is_whitespace())?;
        let quoted = first == '"';
        let mut text = String::new();
        if quoted {
            while let Some((_, c)) = chars.next() {
                match c {
                    '"' => break,
                    '\\' if chars.peek().is_some() => text.extend(chars.next().map(|(_, c)| c)),
                    c => text.push(c),
                }
            }
        } else {
            text.push(first);
            while let Some(&(_, c)) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    break;
                }
                text.push(c);
                chars.next();
            }
        }
        Some(FieldWord { text, quoted, start })
    })
}

/// `s` as a quoted field-code argument: `"` and `\` escaped, as [`FieldCode::parse`] reads them.
pub fn quoted(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        if matches!(c, '"' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o.push('"');
    o
}

/// `s` as one field-code argument: as it is when it's a single plain word, else [`quoted`].
pub fn field_arg(s: &str) -> String {
    if s.is_empty() || s.contains(|c: char| c.is_whitespace() || matches!(c, '"' | '\\')) { quoted(s) } else { s.to_string() }
}

/// A level range such as `1-3` (or one level, `2`), clamped to 1–9.
pub fn level_range(s: &str) -> Option<(u8, u8)> {
    let mut it = s.split('-').map(|x| x.trim().parse::<u8>().ok());
    let a = it.next().flatten()?.clamp(1, 9);
    let b = match it.next() {
        Some(b) => b?.clamp(1, 9),
        None => a,
    };
    Some((a.min(b), a.max(b)))
}

/// The tab leader named in a command parameter.
pub fn leader(name: &str) -> TabLeader {
    match name {
        "none" => TabLeader::None,
        "hyphen" => TabLeader::Hyphen,
        "underscore" => TabLeader::Underscore,
        "middleDot" => TabLeader::MiddleDot,
        _ => TabLeader::Dot,
    }
}

pub(crate) fn page_formats(s: &Session) -> Vec<NumFormat> {
    s.doc.sections().into_iter().map(|(_, sec)| sec.page_num_format).collect()
}

pub(crate) fn page_label_or_first(l: &doc4me_layout::DocLayout, formats: &[NumFormat], pos: &Pos) -> (usize, String) {
    l.caret(pos)
        .and_then(|c| {
            let page = l.pages.get(c.page)?;
            let label = formats.get(page.section).copied().unwrap_or_default().format(page.number);
            Some((c.page, if label.is_empty() { page.number.to_string() } else { label }))
        })
        .unwrap_or_else(|| (0, "1".into()))
}

/// The TOC field instruction for `references.toc`'s parameters (ECMA-376 §17.16.5.68): `\o`
/// heading styles, `\h` hyperlinks, `\z` hide tab and page numbers in Web view, `\u` outline
/// levels, `\f`/`\l` TC fields, `\n` without page numbers, `\p` separator, `\t` styles with levels.
pub fn toc_instr(v: &Value) -> String {
    let levels = p::u64(v, "levels").unwrap_or(3).clamp(1, 9);
    let on = |k: &str, d: bool| p::bool(v, k).unwrap_or(d);
    let mut s = String::from("TOC");
    if on("headingStyles", true) {
        s.push_str(&format!(" \\o \"1-{levels}\""));
    }
    if on("hyperlinks", true) {
        s.push_str(" \\h");
    }
    s.push_str(" \\z");
    if on("outlineLevels", true) {
        s.push_str(" \\u");
    }
    if on("tcFields", false) {
        s.push_str(&format!(" \\f \\l \"1-{levels}\""));
    }
    if !on("pageNumbers", true) {
        s.push_str(&format!(" \\n \"1-{levels}\""));
    } else if !on("rightAlign", true) {
        s.push_str(" \\p \" \"");
    }
    let clean = |n: &str| n.chars().filter(|c| !matches!(c, '"' | ',' | '\\')).take(64).collect::<String>().trim().to_string();
    let pairs: Vec<String> = match v.get("styleLevels") {
        Some(Value::Object(m)) => m
            .iter()
            .take(64)
            .filter_map(|(name, l)| Some((clean(name), l.as_u64()?.clamp(1, 9))))
            .filter(|(n, _)| !n.is_empty())
            .map(|(n, l)| format!("{n},{l}"))
            .collect(),
        _ => Vec::new(),
    };
    if !pairs.is_empty() {
        s.push_str(&format!(" \\t \"{}\"", pairs.join(",")));
    }
    s
}

/// A TOC entry: the paragraph it points at, its level (0-based), its text, and the leading page
/// breaks of that paragraph (its page is where the text after them lands).
struct TocEntry {
    path: Path,
    level: u8,
    text: String,
    lead: usize,
}

/// The heading level (1–9) of a built-in heading style.
fn heading_style_level(p: &Paragraph) -> Option<u8> {
    p.props.style.as_deref()?.strip_prefix("Heading")?.trim().parse::<u8>().ok().filter(|l| (1..=9).contains(l))
}

/// The entries a TOC field collects from the body, in document order: built-in heading styles
/// in the `\o` range, paragraphs with an outline level (`\u`), styles listed in `\t`, and TC
/// fields (`\f`, levels `\l`).
fn toc_entries(s: &Session, f: &FieldCode) -> Vec<TocEntry> {
    let o = f.has('o').then(|| f.arg('o').and_then(level_range).unwrap_or((1, 9)));
    let max = o.map(|r| r.1).unwrap_or(9);
    let styles: Vec<(String, u8)> = f
        .arg('t')
        .map(|t| {
            let parts: Vec<&str> = t.split([',', ';']).map(str::trim).collect();
            parts.chunks(2).filter_map(|c| Some((c.first()?.to_string(), c.get(1)?.parse::<u8>().ok()?.clamp(1, 9)))).collect()
        })
        .unwrap_or_default();
    let tc = f.has('f').then(|| f.arg('f').unwrap_or("").to_ascii_uppercase());
    let tc_levels = f.arg('l').and_then(level_range).unwrap_or((1, 9));
    let mut v: Vec<TocEntry> = Vec::new();
    // Every numbered paragraph advances the list counters, so an entry carries the number its
    // heading shows (`1.1`), followed by the level's separator, as Word writes it.
    let mut counters = Counters::default();
    // The paragraph before ended a section: the lists that start over there do.
    let mut section_ended = false;
    // Entries are taken as the body reads with its tracked changes accepted (#4535). Accepting a
    // deleted paragraph mark removes a paragraph left with nothing at all, so the next one keeps
    // its own properties; anything else left (text, a picture, a bookmark) takes the next paragraph
    // in, and the result keeps its properties. Before a table nothing can join.
    // The entry the paragraphs being joined add their text to: its index in `v`, number and text.
    let mut joined: Option<(usize, Option<String>, String)> = None;
    let mut joining = false;
    for path in s.doc.para_paths(StoryRef::Body) {
        if std::mem::take(&mut section_ended) {
            counters.section_break(&s.doc.numbering);
        }
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        // The TOC's own paragraphs are replaced on update, so they take nothing in.
        let toc_own = p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC")) || toc_field(p).is_some();
        let joins = p.mark.del.is_some() && !toc_own && crate::cmd::has_next_para(s, StoryRef::Body, &path);
        // The section of the last paragraph joined is the one the result keeps.
        section_ended = p.section.is_some() && !joins;
        if std::mem::replace(&mut joining, joins) {
            // Joined into the paragraph before: no number, style or entry of its own.
            if let Some((_, _, text)) = joined.as_mut() {
                text.push_str(&p.final_text());
            }
            if !joins && let Some((at, number, text)) = joined.take() {
                match entry_text(number, &text) {
                    Some(text) => {
                        if let Some(e) = v.get_mut(at) {
                            e.text = text;
                        }
                    }
                    None if at < v.len() => {
                        v.remove(at);
                    }
                    None => {}
                }
            }
            tc_entries(p, &path, tc.as_deref(), tc_levels, &mut v);
            continue;
        }
        // The last paragraph of its container, with no section break, in a container that keeps
        // another paragraph: accepting its deleted mark removes it whole (`remove_trailing_para`).
        let trailing = p.mark.del.is_some()
            && p.section.is_none()
            && s.doc.block(StoryRef::Body, &path.with_last(path.last().saturating_add(1))).is_none()
            && s.doc.container(StoryRef::Body, &path).is_some_and(|c| c.iter().filter(|b| b.as_para().is_some()).count() > 1);
        if (joins || trailing) && p.runs.iter().all(|r| r.props.del.is_some()) && !is_left_alone_in_its_container(s, &path) {
            // Removed whole once accepted: it takes no number, so the headings after it keep theirs.
            joining = false;
            continue;
        }
        let number = p
            .props
            .numbering
            .or_else(|| s.doc.styles.resolve_para(&p.props).numbering)
            .filter(|n| n.num != 0)
            .and_then(|n| counters.next_label(&s.doc.numbering, n.num, n.level))
            .filter(|(label, def)| !label.is_empty() && !matches!(def.format, NumFormat::Bullet | NumFormat::None))
            .map(|(label, def)| match def.suffix {
                LevelSuffix::Tab => format!("{label}\t"),
                LevelSuffix::Space => format!("{label} "),
                LevelSuffix::Nothing => label,
            });
        let style = p.props.style.as_deref().unwrap_or("Normal");
        if style.starts_with("TOC") {
            continue;
        }
        let by_style =
            styles.iter().find(|(n, _)| s.doc.styles.get(style).is_some_and(|st| st.name.eq_ignore_ascii_case(n)) || n == style).map(|(_, l)| *l);
        // `Some(9)` direct outline level is body text: "Do Not Show in Table of Contents".
        let by_outline = f.has('u').then_some(p.props.outline_level).flatten().filter(|l| *l < 9).map(|l| l + 1).filter(|l| *l <= max);
        let hidden = f.has('u') && p.props.outline_level == Some(9);
        let by_heading = o.and_then(|(a, b)| {
            let l = heading_style_level(p).or_else(|| {
                s.doc.styles.resolve_para(&doc4me_doc::ParaProps { style: p.props.style.clone(), ..Default::default() }).outline_level.map(|l| l + 1)
            })?;
            (a..=b).contains(&l).then_some(l)
        });
        if let Some(l) = by_style.or(by_outline).or(if hidden { None } else { by_heading }) {
            let lead = leading_breaks(&s.doc, &Pos::new(StoryRef::Body, path.clone(), 0));
            // The heading without its tracked-deleted text (#4535).
            if joins {
                // Its text is known once the paragraphs it takes in are; it keeps this place.
                joined = Some((v.len(), number, p.final_text()));
                v.push(TocEntry { path: path.clone(), level: l - 1, text: String::new(), lead });
            } else if let Some(text) = entry_text(number, &p.final_text()) {
                v.push(TocEntry { path: path.clone(), level: l - 1, text, lead });
            }
        }
        tc_entries(p, &path, tc.as_deref(), tc_levels, &mut v);
    }
    v
}

/// Whether the paragraph at `path`, whose text and mark are tracked-deleted, is the one paragraph
/// Accept All leaves in its container: it is the first paragraph there, and every block after it
/// is a paragraph deleted as a whole too, the last without a section break. Accept All goes from
/// the end, removing each of those but never the container's last paragraph, so the first one
/// stays, emptied, and keeps its number.
fn is_left_alone_in_its_container(s: &Session, path: &Path) -> bool {
    let Some(container) = s.doc.container(StoryRef::Body, path) else { return false };
    let at = path.last();
    if container.iter().take(at).any(|b| b.as_para().is_some()) {
        return false;
    }
    let mut after = container.iter().skip(at.saturating_add(1)).peekable();
    if after.peek().is_none() {
        return false;
    }
    while let Some(b) = after.next() {
        let Some(q) = b.as_para() else { return false };
        if q.mark.del.is_none() || !q.runs.iter().all(|r| r.props.del.is_some()) || (after.peek().is_none() && q.section.is_some()) {
            return false;
        }
    }
    true
}

/// An entry's text: the heading's text on one line after its number, or `None` when it has none.
fn entry_text(number: Option<String>, text: &str) -> Option<String> {
    let t = text.replace(['\u{000C}', '\n', '\t'], " ").trim().to_string();
    (!t.is_empty()).then(|| number.map_or_else(|| t.clone(), |n| format!("{n}{t}")))
}

/// The entries of the TC fields in `p` that the TOC's `\f` (`id`) and `\l` (`levels`) take.
fn tc_entries(p: &Paragraph, path: &Path, id: Option<&str>, levels: (u8, u8), v: &mut Vec<TocEntry>) {
    let Some(id) = id else { return };
    // A TC field in tracked-deleted text is gone once accepted, like the text (#4535).
    let deleted = p.deleted_ranges();
    for off in p.object_offsets() {
        if deleted.iter().any(|r| r.contains(&off)) {
            continue;
        }
        let Some(InlineObject::Field { instr, .. }) = p.object_at(off) else { continue };
        let c = FieldCode::parse(instr);
        if c.name != "TC" {
            continue;
        }
        let kind = c.arg('f').unwrap_or("C").to_ascii_uppercase();
        let l = c.arg('l').and_then(|l| l.trim().parse::<u8>().ok()).unwrap_or(1).clamp(1, 9);
        let text = c.args.first().map(|t| t.trim().to_string()).unwrap_or_default();
        if (id.is_empty() || id == kind) && (levels.0..=levels.1).contains(&l) && !text.is_empty() {
            v.push(TocEntry { path: path.clone(), level: l - 1, text, lead: off });
        }
    }
}

/// The headings of the body, in document order, as (body block, level 1–9, text, leading page
/// breaks): what Insert › Link › Place in This Document lists.
pub(crate) fn headings(s: &Session) -> Vec<(usize, u8, String, usize)> {
    let f = FieldCode::parse("TOC \\o \"1-9\" \\u");
    toc_entries(s, &f).into_iter().filter(|e| e.path.depth() == 0).map(|e| (e.path.last(), e.level.saturating_add(1), e.text, e.lead)).collect()
}

/// The TOC block range in the body: the paragraph holding the TOC field and the TOC entries after
/// it. A TOC with `\c` is a table of figures, kept by the generated lists.
pub(crate) fn toc_range(s: &Session) -> Option<(usize, usize)> {
    let start = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| toc_field(p).is_some()))?;
    let mut end = start;
    while let Some(Block::Para(p)) = s.doc.body.get(end + 1).map(|b| &**b) {
        if p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading") {
            end += 1;
        } else {
            break;
        }
    }
    Some((start, end))
}

/// A TOC imported as a range field (`FieldStart`…`FieldEnd`: one without a TOC heading, or with
/// content around it the engine's TOC can't reproduce) becomes the engine's TOC before an update,
/// so Update Table refreshes it rather than adding a second one: an empty `TOC` field where the
/// range started, its old result gone, and the regenerated entries after that paragraph (text
/// that followed the range moves below them). Only an unlocked, top-level TOC that isn't inside
/// another range field, and only when the body has no engine TOC already.
pub(crate) fn range_toc_to_field(s: &mut Session) -> Result<(), CmdError> {
    if toc_range(s).is_some() {
        return Ok(());
    }
    let Some(r) = s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| convertible_toc_range(s, r)) else {
        return Ok(());
    };
    let Some(after_end) = r.end.off.checked_add(OBJ.len_utf8()) else { return Ok(()) };
    let end = Pos { off: after_end, ..r.end.clone() };
    let props = s.doc.para_at(&r.start).map(|p| p.props_of_char(r.start.off).clone()).unwrap_or_default();
    let mut at = s.doc.delete_range(&r.start, &end)?;
    // A range that filled its own paragraphs right under a TOC heading (as Word and other writers
    // lay it out) leaves an empty paragraph behind, which would show as a blank line above the
    // entries. The field goes at the end of the heading instead, as `insert_toc` places it.
    let i = at.path.last();
    // Or one holding only the end of Word's TOC control, still styled as an entry: Update Table
    // would delete it with the old entries anyway.
    let leftover = |p: &Paragraph| {
        p.is_empty()
            || (p.objects.iter().all(|o| matches!(o, InlineObject::ControlEnd))
                && p.text.chars().all(|c| c == OBJ)
                && p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading"))
    };
    if at.path.depth() == 0
        && i > 0
        && s.doc.para_at(&at).is_some_and(leftover)
        // The paragraph before may also be the empty one the writer leaves where the engine's TOC
        // field was (the field is saved opening in the first entry), so the next save and update
        // doesn't add a blank line each time. A blank line the user typed right above a
        // range TOC is reused the same way, so deleting it later deletes the TOC field. So is one
        // ending the section before, as above entries in columns.
        && s.doc.body.get(i - 1).and_then(|b| b.as_para()).is_some_and(|p| {
            p.props.style.as_deref() == Some("TOCHeading") || (p.is_empty() && p.objects.is_empty())
        })
    {
        s.doc.remove_block(StoryRef::Body, &at.path)?;
        let heading = Path::top(i - 1);
        let len = s.doc.para(StoryRef::Body, &heading).map_or(0, |p| p.len());
        at = Pos { story: StoryRef::Body, path: heading, off: len };
    }
    let field =
        InlineObject::Field { instr: r.instr.trim().to_string(), result: String::new(), locked: false, dirty: false, code: false, form: None };
    let after = s.doc.insert_object(&at, field, &props)?;
    if s.doc.para_at(&after).is_some_and(|p| after.off < p.len()) {
        s.doc.split_paragraph(&after)?;
    }
    s.clamp_selection();
    Ok(())
}

/// The TOC field instruction in `p` (not a table of figures).
pub(crate) fn toc_field(p: &Paragraph) -> Option<String> {
    p.objects.iter().find_map(|o| match o {
        InlineObject::Field { instr, .. } => {
            let f = FieldCode::parse(instr);
            (f.name == "TOC" && !f.is_table_of_figures()).then(|| instr.clone())
        }
        _ => None,
    })
}

pub(crate) fn insert_toc(s: &mut Session, v: &Value) -> CmdResult {
    let report = report_label(v);
    let title = checked_title(v)?.unwrap_or(if report.is_some() { "สารบัญ" } else { "Contents" }).to_string();
    // Only a refresh can run with tracking. Insertion and replacement change whole
    // paragraphs and bookmarks that Reject All cannot restore. Refuse replacement
    // before converting any imported range field, and insertion before deleting text.
    let replace = v.as_object().is_some_and(|m| !m.is_empty());
    let untracked = || CmdError::Disabled("Inserting or replacing a table of contents is unavailable while Track Changes is on".into());
    if replace && s.doc.settings.track_changes {
        return Err(untracked());
    }
    let tabs = cached_toc_tabs(s);
    range_toc_to_field(s)?;
    // Replacing a table puts the new one where the old one was, in place of an empty paragraph.
    let mut placeholder = false;
    let at = match toc_range(s) {
        // `{}` updates the table there; settings replace it where it is.
        Some(_) if !replace => {
            regenerate_toc(s, None, None, &tabs)?;
            return sel_result(s);
        }
        // Word's table with its title above a section break (entries in columns): replacing it
        // keeps that layout. The title stays above the break (retitled when a title is given), the
        // field takes the new settings, and the new entries follow in their columns.
        Some((start, _)) if report.is_none() && title_above_break(s, start).is_some() => {
            replace_toc_above_break(s, v, start, &tabs)?;
            caret_after_toc(s)?;
            return sel_result(s);
        }
        Some((start, end)) => {
            let start = remove_toc(s, start, end)?;
            s.doc.insert_block(StoryRef::Body, &Path::top(start), Block::Para(Paragraph::new()))?;
            placeholder = true;
            s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(start), off: 0 });
            s.sel.focus.clone()
        }
        None if s.doc.settings.track_changes => return Err(untracked()),
        None => delete_selection(s)?,
    };
    if at.story != StoryRef::Body || at.path.depth() > 0 {
        return Err(CmdError::Failed("a table of contents goes in the main text".into()));
    }
    // Title paragraph carrying the TOC field marker.
    super::para::ensure_builtin_style(s, "TOCHeading");
    let mut head = if report.is_some() {
        let (para, chr) = super::continued::heading_look(s);
        let mut h = Paragraph::with_text(&title, chr.clone());
        h.mark = chr;
        h.props = ParaProps { style: Some("TOCHeading".into()), ..para };
        h
    } else {
        Paragraph::with_text(&title, CharProps::default()).styled("TOCHeading")
    };
    head.insert_object(
        head.len(),
        InlineObject::Field { instr: toc_instr(v), result: String::new(), locked: false, dirty: false, code: false, form: None },
        &CharProps::default(),
    )?;
    let i = if s.doc.para_at(&at).is_some_and(|p| p.is_empty()) {
        if placeholder {
            s.doc.remove_block(StoryRef::Body, &at.path)?;
        }
        at.path.last()
    } else if at.off == 0 {
        at.path.last()
    } else {
        s.doc.split_paragraph(&at)?.path.last()
    };
    s.doc.insert_block(StoryRef::Body, &Path::top(i), Block::Para(head))?;
    let leader = leader(p::str(v, "tabLeader").unwrap_or(if report.is_some() { "none" } else { "dot" }));
    if report.is_some() {
        report_toc_styles(s);
    }
    regenerate_toc(s, Some(leader), Some(report), &tabs)?;
    caret_after_toc(s)?;
    sel_result(s)
}

pub(crate) fn report_label(v: &Value) -> Option<String> {
    p::bool(v, "continued").unwrap_or(false).then(|| {
        let label = super::continued::clean_label(p::str(v, "pageLabel").unwrap_or(""));
        if label.is_empty() { super::continued::PAGE_LABEL.to_string() } else { label }
    })
}

fn report_toc_styles(s: &mut Session) {
    for n in 1..=9u32 {
        if let Some(st) = std::sync::Arc::make_mut(&mut s.doc.styles).get_mut(&format!("TOC{n}")) {
            st.para.indent_left = Some(36.0 * (n - 1) as f32);
            st.para.indent_first = Some(0.0);
            st.para.space_before = Some(0.0);
            st.para.space_after = Some(0.0);
        }
    }
    s.touch();
}

/// A hidden `_Toc` bookmark around the heading at body block `i` (after its leading page breaks),
/// reusing one already there; its name.
pub(crate) fn toc_bookmark(s: &mut Session, i: usize, lead: usize) -> Result<String, CmdError> {
    bookmark_heading(s, &Path::top(i), lead)
}

fn checked_title(v: &Value) -> Result<Option<&str>, CmdError> {
    let Some(title) = p::str(v, "title") else { return Ok(None) };
    if title.chars().count() > MAX_TOC_TITLE {
        return Err(CmdError::Params(format!("`title` is longer than {MAX_TOC_TITLE} characters")));
    }
    Ok(Some(title))
}

/// The TOC title Word's table keeps above a section break: the TOC field's paragraph at
/// `start` holds nothing but the field (Word's blank paragraph ending the title's one-column
/// section, which the field moves into), and a TOC Heading paragraph of its own sits just above
/// it. The title's block.
fn title_above_break(s: &Session, start: usize) -> Option<usize> {
    let field = s.doc.body.get(start)?.as_para()?;
    let blank = field.text.chars().all(|c| c == OBJ)
        && field.objects.iter().all(|o| match o {
            InlineObject::Field { instr, .. } => {
                let f = FieldCode::parse(instr);
                f.name == "TOC" && !f.is_table_of_figures()
            }
            InlineObject::BookmarkStart { .. } | InlineObject::BookmarkEnd { .. } | InlineObject::ControlEnd => true,
            _ => false,
        });
    if field.section.is_none() || !blank {
        return None;
    }
    let i = start.checked_sub(1)?;
    let title = s.doc.body.get(i)?.as_para()?;
    (title.props.style.as_deref() == Some("TOCHeading") && title.section.is_none() && toc_field(title).is_none()).then_some(i)
}

/// Removes the TOC blocks `start..=end` and returns where the TOC was. A field paragraph that ends
/// a section stays, emptied, so its section break isn't lost. A heading paragraph of its
/// own just above the field's paragraph (Word's tables start the field after their heading) goes
/// with the table. When that heading is above a section break that the field's otherwise blank
/// paragraph ends (Word's table over entries in columns), the blank paragraph and its break go
/// too, as Word's Remove Table of Contents takes everything in its control: the text
/// before then belongs to the section after.
fn remove_toc(s: &mut Session, start: usize, end: usize) -> Result<usize, CmdError> {
    for i in (start + 1..=end).rev() {
        s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
    }
    if let Some(title) = title_above_break(s, start) {
        s.doc.remove_block(StoryRef::Body, &Path::top(start))?;
        s.doc.remove_block(StoryRef::Body, &Path::top(title))?;
        return Ok(title);
    }
    let at = match s.doc.para_mut(StoryRef::Body, &Path::top(start)) {
        Ok(p) if p.section.is_some() => {
            *p = Paragraph { section: p.section.take(), ..Paragraph::new() };
            start + 1
        }
        _ => {
            s.doc.remove_block(StoryRef::Body, &Path::top(start))?;
            start
        }
    };
    let titled = start
        .checked_sub(1)
        .and_then(|i| s.doc.body.get(i))
        .and_then(|b| b.as_para())
        .is_some_and(|p| p.props.style.as_deref() == Some("TOCHeading") && p.section.is_none() && toc_field(p).is_none());
    if titled {
        s.doc.remove_block(StoryRef::Body, &Path::top(start - 1))?;
        return Ok(at - 1);
    }
    Ok(at)
}

/// The caret is in the table of contents (its heading or an entry), where Word's context menu
/// offers Update Field for the whole table.
pub fn caret_in_toc(s: &Session) -> bool {
    let at = &s.sel.focus;
    if at.story != StoryRef::Body || at.path.depth() != 0 {
        return false;
    }
    if toc_range(s).is_some_and(|(start, end)| (start..=end).contains(&at.path.last())) {
        return true;
    }
    // A saved or imported TOC is a range field spanning its entries until Update Table turns it
    // into the engine's TOC (#2182, a save and reopen; not the flow in the report). Only the
    // range Update Table would convert counts, so the menu never refreshes a different TOC.
    s.doc.field_ranges(StoryRef::Body).into_iter().find(|r| convertible_toc_range(s, r)).is_some_and(|r| {
        // The caret at the field's own marker (offset 0 of the first entry) and at the end of
        // the last entry belong to the range as well.
        (r.start.path.last()..=r.end.path.last()).contains(&at.path.last())
    })
}

/// The range field `range_toc_to_field` converts: an unlocked, top-level TOC (not a table of
/// figures) when the body has no engine TOC yet.
fn convertible_toc_range(s: &Session, r: &doc4me_doc::FieldRange) -> bool {
    let field = FieldCode::parse(&r.instr);
    toc_range(s).is_none()
        && field.name == "TOC"
        && !field.is_table_of_figures()
        && r.depth == 0
        && !r.locked
        && r.start.path.depth() == 0
        && r.end.path.depth() == 0
}

/// The first cached number-separator tab formatting at each TOC level.
fn cached_toc_tabs(s: &Session) -> Vec<(String, Vec<TabStop>)> {
    let span = toc_range(s).map(|(start, end)| (start.saturating_add(1), end)).or_else(|| {
        s.doc.field_ranges(StoryRef::Body).into_iter().find_map(|r| {
            let f = FieldCode::parse(&r.instr);
            (r.depth == 0 && !r.locked && r.start.path.depth() == 0 && r.end.path.depth() == 0 && f.name == "TOC" && !f.is_table_of_figures())
                .then_some((r.start.path.last(), r.end.path.last()))
        })
    });
    let Some(blocks) = span.and_then(|(start, end)| s.doc.body.get(start..=end)) else { return Vec::new() };
    let mut tabs: Vec<(String, Vec<TabStop>)> = Vec::new();
    for p in blocks.iter().filter_map(|b| b.as_para()) {
        let Some(style) = &p.props.style else { continue };
        let Some(direct) = &p.props.tabs else { continue };
        if !direct.iter().any(|t| matches!(t.align, TabAlign::Left | TabAlign::Center | TabAlign::Decimal)) {
            continue;
        }
        if !style.starts_with("TOC") || style == "TOCHeading" || tabs.iter().any(|(id, _)| id == style) {
            continue;
        }
        tabs.push((style.clone(), direct.clone()));
    }
    tabs
}

/// Like Word, the caret lands in the paragraph right after the table, ready to keep typing — not
/// inside the table's own title or entries, where typing (or Enter) would corrupt them. When a
/// table (or nothing) follows, or another generated list's title/field paragraph starts there, a
/// paragraph is added first, and the entries are rebuilt so their page numbers count it.
fn caret_after_toc(s: &mut Session) -> Result<(), CmdError> {
    if let Some((_, end)) = toc_range(s) {
        let after = end + 1;
        let next = s.doc.body.get(after);
        let starts_list = next.and_then(|b| b.as_para()).is_some_and(crate::cmd::citations::starts_generated_list)
            || crate::cmd::wrapped_lists::wrapped_list(s, after).is_some();
        if starts_list || !next.is_some_and(|b| b.as_para().is_some()) {
            s.doc.insert_block(StoryRef::Body, &Path::top(after), Block::Para(Paragraph::new()))?;
            // Rebuilt as they now are (their leader and tabs), only the page numbers can change.
            let tabs = cached_toc_tabs(s);
            regenerate_toc(s, None, None, &tabs)?;
        }
        if let Some((_, end)) = toc_range(s) {
            // Past the markers the paragraph starts with (a heading's `_Toc` bookmark, which its
            // entry links to): Delete there takes the first character, not the bookmark.
            let off = s.doc.body.get(end + 1).and_then(|b| b.as_para()).map_or(0, |p| {
                let mut off = 0;
                for (at, o) in p.objects_with_offsets() {
                    if at != off || !o.is_marker() {
                        break;
                    }
                    off += OBJ.len_utf8();
                }
                off
            });
            s.sel = Selection::caret(Pos { story: StoryRef::Body, path: Path::top(end + 1), off });
        }
    }
    s.clamp_selection();
    Ok(())
}

/// Replaces a TOC whose title sits above the section break its field's paragraph ends
/// (`title_above_break`): the field takes `v`'s settings, the title `v`'s `title` if one is given
/// (otherwise it is kept, as Word's Insert Table of Contents keeps it), and the entries are rebuilt.
fn replace_toc_above_break(s: &mut Session, v: &Value, start: usize, tabs: &[(String, Vec<TabStop>)]) -> Result<(), CmdError> {
    let new_title = checked_title(v)?;
    let instr = toc_instr(v);
    let field = s.doc.para_mut(StoryRef::Body, &Path::top(start))?;
    for o in &mut field.objects {
        if let InlineObject::Field { instr: old, result, dirty, .. } = o {
            let f = FieldCode::parse(old);
            if f.name == "TOC" && !f.is_table_of_figures() {
                old.clone_from(&instr);
                result.clear();
                *dirty = false;
            }
        }
    }
    field.touch();
    if let (Some(title), Some(i)) = (new_title, start.checked_sub(1)) {
        let old = s.doc.para_mut(StoryRef::Body, &Path::top(i))?;
        let mut head = Paragraph::with_text(title, old.props_of_char(0).clone());
        head.props = old.props.clone();
        head.mark = old.mark.clone();
        *old = head;
    }
    let leader = leader(p::str(v, "tabLeader").unwrap_or("dot"));
    regenerate_toc(s, Some(leader), None, tabs)?;
    s.clamp_selection();
    Ok(())
}

fn bookmark_heading(s: &mut Session, path: &Path, lead: usize) -> Result<String, CmdError> {
    const MARK: usize = doc4me_doc::para::OBJ.len_utf8();
    let para = s.doc.para(StoryRef::Body, path).ok_or_else(|| CmdError::Failed("heading is gone".into()))?;
    // Other marks (a cross-reference's `_Ref`, a comment) may come before the `_Toc` one.
    // A PAGEREF reads the page where the bookmark starts, so skip marks before the break.
    let old = crate::cmd::citations::start_marks(para).find_map(|(off, o)| match o {
        InlineObject::BookmarkStart { name } if off >= lead && name.starts_with("_Toc") => Some(name.clone()),
        _ => None,
    });
    if let Some(name) = old {
        return Ok(name);
    }
    let next =
        s.doc.bookmarks().iter().filter_map(|(n, _)| n.strip_prefix("_Toc").and_then(|d| d.parse::<u64>().ok())).max().unwrap_or(0).saturating_add(1);
    let name = format!("_Toc{next:09}");
    let end = para.len();
    let props = CharProps::default();
    let pos = |off| Pos { story: StoryRef::Body, path: path.clone(), off };
    s.doc.insert_object(&pos(end), InlineObject::BookmarkEnd { name: name.clone() }, &props)?;
    s.doc.insert_object(&pos(lead), InlineObject::BookmarkStart { name: name.clone() }, &props)?;
    // The caret in that paragraph stays on the same text.
    let shift = |p: &mut Pos| {
        if p.story == StoryRef::Body && &p.path == path {
            if p.off > end {
                p.off = p.off.saturating_add(2 * MARK);
            } else if p.off >= lead && p.off > 0 {
                p.off = p.off.saturating_add(MARK);
            }
        }
    };
    shift(&mut s.sel.anchor);
    shift(&mut s.sel.focus);
    Ok(name)
}

/// The tab stops of a numbered entry (`1.1<tab>Title`) whose number's tab has no stop to go to
/// before the page-number stop at `limit`, neither in `direct` (the cached entry's stops) nor in
/// its style, nor a hanging indent past the number: `direct` and a left stop 11 pt past the
/// number. Without one the title goes to the page-number stop and the page number wraps. The 11 pt is
/// measured from a Word-written TOC (a bench fixture): its 50 numbered level-2 entries have a
/// left stop at indent + number width + 220 twips, one per number width ("4.1" and "4.10" each
/// get their own), with the number in 10 pt Arial, so the gap is not an em of the number's font.
fn number_tab(s: &Session, props: &doc4me_doc::ParaProps, direct: &[TabStop], text: &str, limit: f32) -> Option<Vec<TabStop>> {
    // Resolved with `direct`, as layout resolves the entry: a direct stop (a Clear too) replaces
    // the style's stop at its place, and Clear stops are gone.
    let para = doc4me_doc::ParaProps { style: props.style.clone(), tabs: Some(direct.to_vec()), ..Default::default() };
    let style = s.doc.styles.resolve_para(&para);
    let number = text.split('\t').next()?;
    let c = s.doc.styles.resolve_char(props.style.as_deref(), &CharProps::default());
    let face = doc4me_fonts::word::resolve(&c.font, c.bold, c.italic).face;
    // As layout measures it: kerned only when the run's kerning covers its size, advances at the
    // character scale, plus the character spacing after every character.
    let kern_off = [doc4me_fonts::feature_value(b"kern", 0)];
    let features = if c.kerned() { &[][..] } else { &kern_off[..] };
    let k = c.size / face.upem.max(1.0) as f32 * c.scale / 100.0;
    let advances: f32 = doc4me_fonts::shape(&face, number, features, |c| c).iter().map(|g| g.x_advance as f32 * k).sum();
    let spacing = c.spacing * doc4me_doc::cluster::cluster_starts(number).len() as f32;
    let end = style.indent_left + style.indent_first + advances + spacing;
    let usable = |t: &TabStop| matches!(t.align, TabAlign::Left | TabAlign::Center | TabAlign::Decimal) && t.pos > end && t.pos < limit;
    // A hanging indent's implicit stop serves while the number ends before it.
    let hanging = (style.indent_first < 0.0).then_some(TabStop { pos: style.indent_left, align: TabAlign::Left, leader: TabLeader::None });
    if style.tabs.iter().chain(&hanging).any(usable) {
        return None;
    }
    let mut tabs = direct.to_vec();
    tabs.push(TabStop { pos: end + 11.0, align: TabAlign::Left, leader: TabLeader::None });
    Some(tabs)
}
use crate::cmd::citations::leading_breaks;

/// A table-of-contents title is a heading, not document body: longer titles are rejected
/// instead of laying out megabytes of text.
const MAX_TOC_TITLE: usize = 1024;

/// Regenerate the TOC entries with page numbers (two layout passes: entries change pagination).
pub fn update_toc(s: &mut Session) -> Result<(), CmdError> {
    let tabs = cached_toc_tabs(s);
    regenerate_toc(s, None, None, &tabs)
}

/// Rebuild the entries the TOC field's switches ask for. The tab leader is `leader`, or the one
/// the entries had (Word keeps it in the entries' tab stops, not in the field).
fn regenerate_toc(
    s: &mut Session,
    leader: Option<TabLeader>,
    report: Option<Option<String>>,
    tabs: &[(String, Vec<TabStop>)],
) -> Result<(), CmdError> {
    use super::continued;
    range_toc_to_field(s)?;
    let Some((start, end)) = toc_range(s) else { return Ok(()) };
    let Some(instr) = s.doc.body.get(start).and_then(|b| b.as_para()).and_then(toc_field) else { return Ok(()) };
    let report = report.unwrap_or_else(|| continued::label_in(s, start + 1, end, continued::TOC));
    if let Ok(p) = s.doc.para_mut(StoryRef::Body, &Path::top(start)) {
        for o in &mut p.objects {
            if let InlineObject::Field { instr, result, .. } = o {
                let f = FieldCode::parse(instr);
                if f.name == "TOC" && !f.is_table_of_figures() {
                    result.clear();
                }
            }
        }
        p.touch();
    }
    let f = FieldCode::parse(&instr);
    let leader = leader.unwrap_or_else(|| {
        s.doc
            .body
            .iter()
            .take(end + 1)
            .skip(start + 1)
            .filter_map(|b| b.as_para())
            .filter(|p| !continued::is_part(p, continued::TOC))
            .find_map(|p| p.props.tabs.as_ref()?.iter().rev().find(|t| matches!(t.align, TabAlign::Right)).map(|t| t.leader))
            .unwrap_or(TabLeader::Dot)
    });
    for i in (start + 1..=end).rev() {
        s.doc.remove_block(StoryRef::Body, &Path::top(i))?;
    }
    // The column width of the TOC's own section, not the caret's: in columns, the first column's;
    // after a field paragraph ending a section, the next section's.
    let after_break = s.doc.body.get(start).and_then(|b| b.as_para()).is_some_and(|p| p.section.is_some());
    let section = s.doc.section_index_of(start + usize::from(after_break));
    let column = |x: &doc4me_doc::SectionProps| x.column_boxes().first().map_or(x.text_width(), |(_, w)| *w);
    let width = s.doc.sections().get(section).map_or_else(|| column(&super::page::sect(s)), |(_, x)| column(x));
    let mut entries = toc_entries(s, &f);
    if report.is_some() {
        for e in &mut entries {
            e.text = e.text.replacen('\t', " ", 1);
        }
    }
    for level in entries.iter().map(|e| e.level + 1).collect::<std::collections::BTreeSet<_>>() {
        super::para::ensure_builtin_style(s, &format!("TOC{level}"));
    }
    let links: Vec<Option<String>> = if f.has('h') {
        let mut v = Vec::new();
        for e in &entries {
            // TC fields link to their paragraph's start.
            let lead = leading_breaks(&s.doc, &Pos::new(StoryRef::Body, e.path.clone(), 0));
            v.push(Some(format!("#{}", bookmark_heading(s, &e.path, lead)?)));
        }
        v
    } else {
        vec![None; entries.len()]
    };
    let no_pages = f.has('n').then(|| f.arg('n').and_then(level_range).unwrap_or((1, 9)));
    let sep = f.arg('p').map(str::to_string).unwrap_or_else(|| "\t".into());
    let formats = page_formats(s);
    let mut added = 0;
    if let Some(label) = &report {
        continued::add_styles(s, continued::TOC);
        added = continued::insert_label(s, start, label, continued::TOC)?;
    }
    let first_entry = start + 1 + added;
    for pass in 0..2 {
        s.touch();
        let l = s.page_layout();
        let slots: Vec<usize> = if pass == 0 {
            (0..entries.len()).map(|k| first_entry + k).collect()
        } else {
            (start + 1..=start + added)
                .filter(|i| s.doc.body.get(*i).and_then(|b| b.as_para()).is_some_and(|p| !continued::is_part(p, continued::TOC)))
                .collect()
        };
        for (k, e) in entries.iter().enumerate() {
            let mut target = e.path.clone();
            if let Some(top) = target.0.first_mut()
                && (*top as usize) > start
            {
                *top = top.saturating_add(u32::try_from(added).unwrap_or(u32::MAX));
            }
            let page = page_label_or_first(&l, &formats, &Pos { story: StoryRef::Body, path: target, off: e.lead }).1;
            let show_page = no_pages.is_none_or(|(a, b)| !(a..=b).contains(&(e.level + 1)));
            let link = links.get(k).cloned().flatten();
            let pageref = link.as_deref().and_then(|l| l.strip_prefix('#')).filter(|_| show_page).map(|b| format!("PAGEREF {b} \\h"));
            let text = match (show_page, &pageref) {
                (true, None) => format!("{}{sep}{page}", e.text),
                (true, Some(_)) => format!("{}{sep}", e.text),
                (false, _) => e.text.clone(),
            };
            let props = CharProps { link, ..Default::default() };
            let mut para = Paragraph::with_text(&text, props.clone()).styled(&format!("TOC{}", e.level + 1));
            if let Some(instr) = pageref {
                para.insert_object(
                    para.len(),
                    InlineObject::Field { instr, result: page.clone(), locked: false, dirty: false, code: false, form: None },
                    &props,
                )?;
            }
            para.mark = CharProps::default();
            if e.text.contains('\t') {
                let cached = tabs.iter().find(|(style, _)| Some(style) == para.props.style.as_ref()).map(|(_, tabs)| tabs.clone());
                para.props.tabs = number_tab(s, &para.props, cached.as_deref().unwrap_or_default(), &e.text, width - 0.5).or(cached);
            }
            if show_page && sep.contains('\t') {
                para.props.tabs = Some(entry_tabs(s, &para.props, &e.text, TabStop { pos: width - 0.5, align: TabAlign::Right, leader }));
            }
            match slots.get(k) {
                Some(i) if pass == 1 => {
                    s.doc.remove_block(StoryRef::Body, &Path::top(*i))?;
                    s.doc.insert_block(StoryRef::Body, &Path::top(*i), Block::Para(para))?;
                }
                Some(i) => s.doc.insert_block(StoryRef::Body, &Path::top(*i), Block::Para(para))?,
                None => {}
            }
        }
        if pass == 0 {
            added += entries.len();
            if let Some(label) = &report {
                added = continued::paginate(s, start, start + added, label, continued::TOC)? - start;
            }
        }
    }
    s.touch();
    Ok(())
}

/// The tab stops of a TOC entry: the right-aligned stop for its page number, and, when the
/// entry text itself has no tab, Clear stops for the left, centre and decimal stops its style
/// sets before that. Those stops are for a number set off by a tab (`1.1<tab>Title`); with the
/// number set off by a space, or no number, a short entry's page tab would stop at one of them
/// (without the leader), and so would the tab on the last line of an entry that wraps.
fn entry_tabs(s: &Session, props: &doc4me_doc::ParaProps, text: &str, right: TabStop) -> Vec<TabStop> {
    let mut tabs = props.tabs.clone().unwrap_or_default();
    tabs.retain(|t| t.pos < right.pos - 0.5 && !matches!(t.align, TabAlign::Right | TabAlign::Bar));
    if !text.contains('\t') {
        let style = s.doc.styles.resolve_para(&doc4me_doc::ParaProps { style: props.style.clone(), ..Default::default() });
        for t in style.tabs {
            if t.pos < right.pos - 0.5 && !matches!(t.align, TabAlign::Right | TabAlign::Bar) {
                tabs.push(TabStop { pos: t.pos, align: TabAlign::Clear, leader: TabLeader::None });
            }
        }
    }
    tabs.push(right);
    tabs
}

fn note(s: &mut Session, v: &Value, kind: NoteKind) -> CmdResult {
    let text = p::str(v, "text").unwrap_or("").to_string();
    // A custom mark: a few characters, as Word's dialog takes.
    let custom: String = p::str(v, "mark").unwrap_or("").trim().chars().filter(|c| !c.is_control()).take(10).collect();
    let (pk, style, refstyle) = match kind {
        NoteKind::Footnote => (PartKind::Footnote, "FootnoteText", "FootnoteReference"),
        NoteKind::Endnote => (PartKind::Endnote, "EndnoteText", "EndnoteReference"),
    };
    let mut para = Paragraph::new().styled(style);
    let id = s.doc.add_part(pk, Vec::new());
    para.insert_object(
        0,
        InlineObject::NoteRef { kind, id, custom: custom.clone() },
        &CharProps { style: Some(refstyle.into()), ..Default::default() },
    )?;
    let len = para.len();
    para.insert_text(len, &format!(" {text}"), &CharProps::default())?;
    s.doc.set_story(StoryRef::Part(id), vec![para_block(para)])?;
    let at = delete_selection(s)?;
    // The reference anchors the entire note. Its own number inside the note is not a second insertion.
    let mut props = CharProps { style: Some(refstyle.into()), ..Default::default() };
    crate::cmd::mark_inline_insertion(s, &mut props);
    s.doc.insert_object(&at, InlineObject::NoteRef { kind, id, custom }, &props)?;
    // Like Word, the caret moves into the new note.
    s.sel = Selection::caret(s.doc.end_of(StoryRef::Part(id)));
    Ok(json!({"id": id}))
}

/// `references.noteOptions`: footnote or endnote placement, number format, start and restart,
/// for the whole document (each section then follows it) or the selection's sections.
pub(super) fn note_options(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::section::{MAX_NOTE_START, NotePos, NoteProps, NoteRestart, NumFormat};
    let fmt = |k: &str| -> Result<Option<NumFormat>, CmdError> {
        match p::str(v, k) {
            None => Ok(None),
            Some(f) if NumFormat::from_ooxml(f).ooxml() == f => Ok(Some(NumFormat::from_ooxml(f))),
            Some(f) => Err(CmdError::Params(format!("unknown number format \"{f}\""))),
        }
    };
    // The earlier form: the document's number formats.
    let (old_foot, old_end) = (fmt("footnoteFormat")?, fmt("endnoteFormat")?);
    let endnote = match p::str(v, "kind") {
        None | Some("footnote") => false,
        Some("endnote") => true,
        Some(k) => return Err(CmdError::Params(format!("unknown `kind` \"{k}\"; use footnote or endnote"))),
    };
    let pos = match p::str(v, "pos") {
        None => None,
        Some(x) => match NotePos::from_ooxml(x) {
            Some(p @ (NotePos::PageBottom | NotePos::BeneathText)) if !endnote => Some(p),
            Some(p @ (NotePos::SectEnd | NotePos::DocEnd)) if endnote => Some(p),
            _ => {
                let ok = if endnote { "sectEnd or docEnd" } else { "pageBottom or beneathText" };
                return Err(CmdError::Params(format!("`pos` \"{x}\" doesn't apply here; use {ok}")));
            }
        },
    };
    let num_restart = match p::str(v, "numRestart") {
        None => None,
        Some(r) => match NoteRestart::from_ooxml(r) {
            Some(NoteRestart::EachPage) if endnote => return Err(CmdError::Params("endnotes can't start again on each page".into())),
            Some(r) => Some(r),
            None => return Err(CmdError::Params(format!("unknown `numRestart` \"{r}\"; use continuous, eachSect or eachPage"))),
        },
    };
    let change = NoteProps {
        pos,
        num_fmt: fmt("numFmt")?,
        num_start: p::f32(v, "numStart").map(|n| n.round().clamp(1.0, MAX_NOTE_START as f32) as u32),
        num_restart,
    };
    let whole = match p::str(v, "scope") {
        None | Some("document") => true,
        Some("section") => false,
        Some(x) => return Err(CmdError::Params(format!("unknown `scope` \"{x}\"; use document or section"))),
    };
    // Set `from`'s fields on `to`; `clear` instead unsets the fields `from` sets.
    let merge = |to: &mut NoteProps, from: &NoteProps, clear: bool| {
        if from.pos.is_some() {
            to.pos = if clear { None } else { from.pos };
        }
        if from.num_fmt.is_some() {
            to.num_fmt = if clear { None } else { from.num_fmt };
        }
        if from.num_start.is_some() {
            to.num_start = if clear { None } else { from.num_start };
        }
        if from.num_restart.is_some() {
            to.num_restart = if clear { None } else { from.num_restart };
        }
    };
    fn pick(sect: &mut doc4me_doc::SectionProps, endnote: bool) -> &mut NoteProps {
        if endnote { &mut sect.endnote_pr } else { &mut sect.footnote_pr }
    }
    if change.is_empty() {
        // Nothing to change: the options in effect.
    } else if whole {
        let st = &mut s.doc.settings;
        if let Some(f) = change.num_fmt {
            *(if endnote { &mut st.endnote_format } else { &mut st.footnote_format }) = f;
        }
        merge(if endnote { &mut st.endnote_pr } else { &mut st.footnote_pr }, &NoteProps { num_fmt: None, ..change }, false);
        // Every section follows the document now.
        let ends: Vec<usize> = s.doc.sections().iter().map(|(e, _)| *e).collect();
        for e in ends {
            merge(pick(s.doc.section_mut(e), endnote), &change, true);
        }
    } else {
        super::page::with_sect(s, |sect| merge(pick(sect, endnote), &change, false))?;
    }
    if let Some(f) = old_foot {
        s.doc.settings.footnote_format = f;
    }
    if let Some(f) = old_end {
        s.doc.settings.endnote_format = f;
    }
    let sect = super::page::sect(s);
    Ok(json!({
        "footnote": s.doc.note_options(&sect, false),
        "endnote": s.doc.note_options(&sect, true),
        "footnoteFormat": s.doc.settings.footnote_format,
        "endnoteFormat": s.doc.settings.endnote_format,
    }))
}

fn note_refs(s: &Session, kind: Option<NoteKind>) -> Vec<Pos> {
    let mut v = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        for o in p.object_offsets() {
            if let Some(InlineObject::NoteRef { kind: k, .. }) = p.object_at(o)
                && (kind.is_none() || kind == Some(*k))
            {
                v.push(Pos { story: StoryRef::Body, path: path.clone(), off: o });
            }
        }
    }
    v
}

/// The `\*` format switch value for a caption's number format (OOXML names work too).
pub fn seq_format(name: &str) -> &'static str {
    match name {
        "alphabetic" | "lowerLetter" => "alphabetic",
        "ALPHABETIC" | "upperLetter" => "ALPHABETIC",
        "roman" | "lowerRoman" => "roman",
        "ROMAN" | "upperRoman" => "ROMAN",
        _ => "ARABIC",
    }
}

/// Separators Word offers between a chapter number and a caption number.
pub const CHAPTER_SEPARATORS: [&str; 5] = ["-", ".", ":", "\u{2014}", "\u{2013}"];

/// Insert a caption paragraph below (or above) the caret's paragraph, table or object: the label,
/// a chapter number (`STYLEREF n \s` and a separator) and a `SEQ label \* format \s n` number
/// (ECMA-376 §17.16.5.56, §17.16.5.59).
/// One AutoCaption entry: what gets a caption, with which label, above or below it.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AutoCaption {
    /// `table` or `picture`.
    pub object: String,
    pub label: String,
    /// `above` or `below`.
    pub position: String,
}

impl Default for AutoCaption {
    fn default() -> Self {
        AutoCaption { object: "table".into(), label: "Table".into(), position: "above".into() }
    }
}

/// What AutoCaption can caption.
pub const AUTO_CAPTION_OBJECTS: [&str; 2] = ["table", "picture"];

/// Saved AutoCaption settings: the entries that read as one keep, a damaged one is dropped (a
/// damaged `ui.json` never loses the other preferences).
pub fn lenient_auto_caption<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<AutoCaption>, D::Error> {
    let v = <Value as serde::Deserialize>::deserialize(d)?;
    let mut out: Vec<AutoCaption> = Vec::new();
    for e in v.as_array().into_iter().flatten().filter_map(|e| serde_json::from_value::<AutoCaption>(e.clone()).ok()) {
        if AUTO_CAPTION_OBJECTS.contains(&e.object.as_str()) && !out.iter().any(|x| x.object == e.object) {
            out.push(e);
        }
    }
    Ok(out)
}

/// `references.autoCaption`.
fn auto_caption_prefs(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(set) = v.get("set") {
        let list = set.as_array().ok_or_else(|| CmdError::Params("`set` is a list".into()))?;
        let mut out: Vec<AutoCaption> = Vec::new();
        for e in list {
            let object = p::str(e, "object").unwrap_or("");
            if !AUTO_CAPTION_OBJECTS.contains(&object) {
                return Err(CmdError::Params(format!("AutoCaption can't caption `{object}`")));
            }
            let position = p::str(e, "position").unwrap_or("above");
            if !matches!(position, "above" | "below") {
                return Err(CmdError::Params(format!("unknown position `{position}`")));
            }
            let fallback = if object == "table" { "Table" } else { "Figure" };
            let label: String =
                p::str(e, "label").unwrap_or(fallback).chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).take(40).collect();
            let label = if label.trim().is_empty() { fallback.to_string() } else { label.trim().to_string() };
            out.retain(|x| x.object != object);
            out.push(AutoCaption { object: object.into(), label, position: position.into() });
        }
        s.prefs.auto_caption = out;
    }
    Ok(json!({"objects": s.prefs.auto_caption, "available": AUTO_CAPTION_OBJECTS}))
}

/// AutoCaption: a caption for the `object` just inserted at the caret, when the user asked for
/// one. Only for a table or picture in the main text's own paragraphs (not inside a table); the
/// caret stays where the insertion left it.
pub(crate) fn auto_caption(s: &mut Session, object: &str) -> Result<(), CmdError> {
    let Some(e) = s.prefs.auto_caption.iter().find(|e| e.object == object).cloned() else { return Ok(()) };
    let f = s.sel.focus.clone();
    let top_level = if object == "table" { f.path.cell().is_some_and(|(tp, _, _)| tp.depth() == 0) } else { f.path.depth() == 0 };
    if f.story != StoryRef::Body || !top_level {
        return Ok(());
    }
    let keep = s.sel.clone();
    caption(s, &json!({"label": e.label, "position": e.position}))?;
    // A caption above moves the object down a block.
    let shift = |mut p: Pos| {
        if e.position == "above"
            && let Some(first) = p.path.0.first_mut()
        {
            *first = first.saturating_add(1);
        }
        p
    };
    s.sel = Selection { anchor: shift(keep.anchor), focus: shift(keep.focus) };
    Ok(())
}

/// Insert a caption paragraph below (or above) the caret's paragraph, table or object: the label,
/// a chapter number (`STYLEREF n \s` and a separator) and a `SEQ label \* format \s n` number
/// (ECMA-376 §17.16.5.56, §17.16.5.59).
fn caption(s: &mut Session, v: &Value) -> CmdResult {
    let placement = caption_placement(s, v);
    let text = p::str(v, "text").unwrap_or("");
    crate::cmd::para::ensure_builtin_style(s, "Caption");
    let (story, at) = insert_caption(&mut s.doc, &placement, caption_paragraph(v, text)?)?;
    update_seq(s)?;
    let off = s.doc.para(story, &at).map_or(0, |p| p.len());
    s.sel = Selection::caret(Pos { story, path: at, off });
    sel_result(s)
}

/// Number a prospective caption at its insertion site without changing the document or selection.
pub fn caption_preview(s: &Session, v: &Value) -> Result<String, CmdError> {
    let placement = caption_placement(s, v);
    let mut doc = s.doc.clone();
    let (story, at) = insert_caption(&mut doc, &placement, caption_paragraph(v, "")?)?;
    fields::update_seq_in(&mut doc)?;
    Ok(doc.para(story, &at).map_or_else(String::new, Paragraph::plain_text))
}

fn insert_caption(doc: &mut doc4me_doc::Document, placement: &CaptionPlacement, mut caption: Paragraph) -> Result<(StoryRef, Path), CmdError> {
    match placement {
        CaptionPlacement::Block { story, at } => {
            doc.insert_block(*story, at, Block::Para(caption))?;
            Ok((*story, at.clone()))
        }
        CaptionPlacement::InlinePictureAtStart { story, paragraph, above: true, .. } => {
            caption.props.keep_next = Some(true);
            doc.insert_block(*story, paragraph, Block::Para(caption))?;
            Ok((*story, paragraph.clone()))
        }
        CaptionPlacement::InlinePictureAtStart { story, paragraph, split_after, above: false } => {
            let has_tail = doc.para(*story, paragraph).is_some_and(|p| p.len() > *split_after);
            // The tail continues this paragraph, so do not repeat its break before the picture.
            // Resolve first to cover a break inherited from the paragraph's style too.
            let tail_needs_page_break_override =
                has_tail && doc.para(*story, paragraph).is_some_and(|p| doc.styles.resolve_para(&p.props).page_break_before);
            // Likewise the tail is not a new list item: the split copies the numbering, which
            // would renumber every later item of the list.
            let tail_needs_numbering_override = has_tail
                && doc
                    .para(*story, paragraph)
                    .is_some_and(|p| p.props.numbering.or_else(|| doc.styles.resolve_para(&p.props).numbering).is_some_and(|n| n.num != 0));
            let at = if has_tail {
                doc.split_paragraph(&Pos { story: *story, path: paragraph.clone(), off: *split_after })?.path
            } else {
                paragraph.with_last(paragraph.last().saturating_add(1))
            };
            if tail_needs_page_break_override || tail_needs_numbering_override {
                let tail = doc.para_mut(*story, &at)?;
                if tail_needs_page_break_override {
                    tail.props.page_break_before = Some(false);
                }
                if tail_needs_numbering_override {
                    tail.props.numbering = Some(doc4me_doc::props::NumRef { num: 0, level: 0 });
                }
                tail.touch();
            }
            let picture = doc.para_mut(*story, paragraph)?;
            picture.props.keep_next = Some(true);
            picture.touch();
            doc.insert_block(*story, &at, Block::Para(caption))?;
            Ok((*story, at))
        }
    }
}

fn caption_placement(s: &Session, v: &Value) -> CaptionPlacement {
    let above = p::str(v, "position") == Some("above");
    // The verified inline case is a selected picture at the start of a body paragraph. Keep the
    // existing placement for other objects and leave mid-paragraph semantics to a separate check.
    if let Some((pos, InlineObject::Image { float, .. })) = crate::cmd::objects::object_selection(s)
        && pos.story == StoryRef::Body
        && pos.path.depth() == 0
        && pos.off == 0
        && float.wrap == doc4me_doc::para::Wrap::Inline
    {
        return CaptionPlacement::InlinePictureAtStart {
            story: pos.story,
            paragraph: pos.path,
            split_after: doc4me_doc::para::OBJ.len_utf8(),
            above,
        };
    }
    let (story, at) = caption_site(s, v);
    CaptionPlacement::Block { story, at }
}

#[derive(Clone)]
enum CaptionPlacement {
    Block { story: StoryRef, at: Path },
    InlinePictureAtStart { story: StoryRef, paragraph: Path, split_after: usize, above: bool },
}

fn caption_site(s: &Session, v: &Value) -> (StoryRef, Path) {
    // A selected picture, shape or chart: next to the paragraph holding it, in the same cell or
    // text box. Otherwise next to the caret's top-level block: a paragraph, or the whole
    // table it is in.
    let f = &s.sel.focus;
    let above = p::str(v, "position") == Some("above");
    let at = match crate::cmd::objects::object_selection(s) {
        Some((pos, _)) => {
            let k = pos.path.last();
            pos.path.with_last(if above { k } else { k.saturating_add(1) })
        }
        None => {
            let top = f.path.0.first().copied().unwrap_or(0) as usize;
            Path::top(if above { top } else { top.saturating_add(1) })
        }
    };
    (f.story, at)
}

fn caption_paragraph(v: &Value, text: &str) -> Result<Paragraph, CmdError> {
    let label: String = p::str(v, "label").unwrap_or("Figure").chars().filter(|c| !matches!(c, '"' | '\\') && !c.is_control()).take(40).collect();
    let label = if label.trim().is_empty() { "Figure".to_string() } else { label.trim().to_string() };
    // SEQ identifiers are one word: Word joins a multi-word label with underscores.
    let ident = label.split_whitespace().collect::<Vec<_>>().join("_");
    let format = seq_format(p::str(v, "format").unwrap_or("ARABIC"));
    let chapter = p::u64(v, "chapter").filter(|l| (1..=9).contains(l));
    let sep = p::str(v, "separator").and_then(|x| CHAPTER_SEPARATORS.iter().find(|s| **s == x)).copied().unwrap_or("-");
    let mut para = Paragraph::new().styled("Caption");
    let field = |instr: String| InlineObject::Field { instr, result: String::new(), locked: false, dirty: false, code: false, form: None };
    if !p::bool(v, "excludeLabel").unwrap_or(false) {
        para.insert_text(0, &format!("{label} "), &CharProps::default())?;
    }
    let mut seq = format!("SEQ {ident} \\* {format}");
    if let Some(l) = chapter {
        para.insert_object(para.len(), field(format!("STYLEREF {l} \\s")), &CharProps::default())?;
        para.insert_text(para.len(), sep, &CharProps::default())?;
        seq.push_str(&format!(" \\s {l}"));
    }
    para.insert_object(para.len(), field(seq), &CharProps::default())?;
    if !text.is_empty() {
        para.insert_text(para.len(), &format!(": {text}"), &CharProps::default())?;
    }
    Ok(para)
}

/// The page holding `pos` in `l`: its index in the layout, its number, and its section's page
/// number format (`formats` from [`page_formats`]). `None` when no page holds it.
pub(crate) fn page_at(l: &doc4me_layout::DocLayout, formats: &[NumFormat], pos: &Pos) -> Option<(usize, u32, NumFormat)> {
    let c = l.caret(pos)?;
    let page = l.pages.get(c.page)?;
    Some((c.page, page.number, formats.get(page.section).copied().unwrap_or_default()))
}

/// Where `PAGEREF` reads bookmark `name` (starting at `pos`): a hidden `_Ref` bookmark from the
/// start of a heading that starts with page breaks reads the page its text is on, as when its
/// cross-reference was inserted.
fn bookmark_page_pos(doc: &doc4me_doc::Document, name: &str, pos: Pos) -> Pos {
    if pos.off == 0 && name.starts_with("_Ref") {
        let off = crate::cmd::citations::leading_breaks(doc, &pos);
        return Pos { off, ..pos };
    }
    pos
}

/// Whether `instr` has the one-letter switch `\sw`, also run together with another (`\p\h`).
fn has_switch(instr: &str, sw: char) -> bool {
    instr.split('\\').skip(1).any(|s| {
        let mut chars = s.chars();
        chars.next().is_some_and(|c| c.eq_ignore_ascii_case(&sw)) && chars.next().is_none_or(|c| !c.is_alphanumeric())
    })
}

/// Update fields in the body: dates, SEQ numbering, cross-references, TOC.
pub fn update_fields(s: &mut Session) -> Result<(), CmdError> {
    // The story the caret is in too: a date just inserted in a header or a text box gets its value.
    match s.sel.focus.story {
        StoryRef::Body => update_fields_in(s, &[StoryRef::Body]),
        story => update_fields_in(s, &[StoryRef::Body, story]),
    }
}

/// The caption the caret is in: a top-level body paragraph in a Caption style that numbers
/// itself with a `SEQ` field. Its body block and the SEQ identifier (`Figure`, `ภาพที่`…).
pub fn caption_at_caret(s: &Session) -> Option<(usize, String)> {
    let at = &s.sel.focus;
    if at.story != StoryRef::Body || at.path.depth() != 0 {
        return None;
    }
    let i = at.path.last();
    let p = s.doc.body.get(i)?.as_para()?;
    let style = s.doc.styles.resolve_para(&p.props).style;
    if !style.starts_with("Caption") {
        return None;
    }
    p.objects.iter().find_map(|o| match o {
        InlineObject::Field { instr, .. } => {
            let f = FieldCode::parse(instr);
            (f.name == "SEQ").then(|| f.args.first().cloned()).flatten().map(|id| (i, id))
        }
        _ => None,
    })
}

/// Number the captions again (their `SEQ` fields) and refresh the cross-references to them
/// (`REF` fields), without rebuilding the tables of contents or figures.
pub fn update_caption_numbers(s: &mut Session) -> Result<(), CmdError> {
    update_seq(s)?;
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        let updates: Vec<(usize, String)> = p
            .objects
            .iter()
            .enumerate()
            .filter_map(|(k, o)| match o {
                InlineObject::Field { instr, locked: false, .. } if doc4me_layout::fields::field_name(instr) == "REF" => {
                    let target = instr.split_whitespace().nth(1).unwrap_or("");
                    bookmark_text(&s.doc, target).map(|t| (k, t))
                }
                _ => None,
            })
            .collect();
        if updates.is_empty() {
            continue;
        }
        let para = s.doc.para_mut(StoryRef::Body, &path)?;
        for (k, r) in updates {
            if let Some(InlineObject::Field { result, dirty, .. }) = para.objects.get_mut(k) {
                *result = r;
                *dirty = false;
            }
        }
        para.touch();
    }
    s.touch();
    Ok(())
}

/// The text of a TOC entry without its page number, for matching an entry to its heading:
/// what comes before the last page separator, with runs of white space as one space.
pub(crate) fn entry_key(text: &str, sep: &str) -> String {
    let head = if sep.is_empty() { text } else { text.rfind(sep).and_then(|i| text.get(..i)).unwrap_or(text) };
    head.replace(OBJ, "").split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Update page numbers only: each entry keeps its text (and anything typed into it) and gets the
/// page its heading is on now. An entry whose page is a `PAGEREF` field follows its bookmark; any
/// other entry is matched to its heading by its text, else by its place in the table when the
/// table has as many entries as there are headings. Entries with no heading left keep their page.
pub fn update_toc_pages(s: &mut Session) -> Result<(), CmdError> {
    range_toc_to_field(s)?;
    let Some((start, end)) = toc_range(s) else { return Ok(()) };
    let Some(instr) = s.doc.body.get(start).and_then(|b| b.as_para()).and_then(toc_field) else { return Ok(()) };
    let f = FieldCode::parse(&instr);
    let sep = f.arg('p').map(str::to_string).unwrap_or_else(|| "\t".into());
    let entries = toc_entries(s, &f);
    let formats = page_formats(s);
    let l = s.page_layout();
    let pages: Vec<String> =
        entries.iter().map(|e| page_label_or_first(&l, &formats, &Pos { story: StoryRef::Body, path: e.path.clone(), off: e.lead }).1).collect();
    let mut marks: std::collections::HashMap<String, String> = Default::default();
    for (name, mut pos) in s.doc.bookmarks() {
        // The page of the heading's text: past page breaks (and bookmark marks) at its start,
        // into the next paragraph when a page break split the heading off from its bookmark.
        for _ in 0..4 {
            let Some(p) = s.doc.para(StoryRef::Body, &pos.path) else { break };
            let rest = p.text.get(pos.off..).unwrap_or("");
            match rest.char_indices().find(|(_, c)| *c != '\u{000C}' && *c != OBJ) {
                Some((i, _)) => {
                    pos.off += i;
                    break;
                }
                None if pos.path.depth() == 0 && s.doc.body.get(pos.path.last() + 1).and_then(|b| b.as_para()).is_some() => {
                    pos = Pos { story: StoryRef::Body, path: Path::top(pos.path.last() + 1), off: 0 };
                }
                None => break,
            }
        }
        let page = page_label_or_first(&l, &formats, &pos).1;
        marks.entry(name).or_insert(page);
    }
    drop(l);
    let keys: Vec<String> = entries.iter().map(|e| entry_key(&e.text, &sep)).collect();
    let rows: Vec<usize> = (start + 1..=end)
        .filter(|i| s.doc.body.get(*i).and_then(|b| b.as_para()).is_some_and(|p| !super::continued::is_part(p, super::continued::TOC)))
        .collect();
    set_entry_pages(s, &rows, &keys, &pages, &sep, &marks)?;
    s.touch();
    Ok(())
}

/// Give the entry paragraphs `rows` of a generated list their new page numbers, keeping their
/// text: a `PAGEREF` page follows its bookmark (`marks`: bookmark → page); a plain page number
/// (after the last `sep`) is that of the fresh entry with the same text (`keys`, `pages`), else of
/// the fresh entry in the same place when the counts agree. Entries with no match keep theirs.
pub(crate) fn set_entry_pages(
    s: &mut Session,
    rows: &[usize],
    keys: &[String],
    pages: &[String],
    sep: &str,
    marks: &std::collections::HashMap<String, String>,
) -> Result<(), CmdError> {
    let by_place = rows.len() == keys.len();
    let mut used = vec![false; keys.len()];
    for (k, i) in rows.iter().enumerate() {
        let path = Path::top(*i);
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        // A PAGEREF page number: the page of its bookmark.
        let fields: Vec<(usize, String)> = p
            .objects
            .iter()
            .enumerate()
            .filter_map(|(n, o)| match o {
                InlineObject::Field { instr, locked: false, .. } if doc4me_layout::fields::field_name(instr) == "PAGEREF" => {
                    let target = instr.split_whitespace().nth(1).unwrap_or("");
                    marks.get(target).map(|page| (n, page.clone()))
                }
                _ => None,
            })
            .collect();
        if !fields.is_empty() {
            let para = s.doc.para_mut(StoryRef::Body, &path)?;
            for (n, page) in fields {
                if let Some(InlineObject::Field { result, dirty, .. }) = para.objects.get_mut(n) {
                    *result = page;
                    *dirty = false;
                }
            }
            para.touch();
            continue;
        }
        // Plain text: the number after the last separator.
        let text = p.text.clone();
        let Some(at) = (!sep.is_empty()).then(|| text.rfind(sep)).flatten() else { continue };
        let from = at + sep.len();
        let tail = text.get(from..).unwrap_or("");
        if tail.contains(OBJ) || tail.trim().is_empty() {
            continue;
        }
        let key = entry_key(&text, sep);
        let hit = keys.iter().enumerate().position(|(n, k)| !used.get(n).copied().unwrap_or(true) && *k == key).or_else(|| by_place.then_some(k));
        let Some(n) = hit else { continue };
        if let Some(u) = used.get_mut(n) {
            *u = true;
        }
        let Some(page) = pages.get(n) else { continue };
        if tail == page {
            continue;
        }
        let props = p.props_of_char(from).clone();
        let para = s.doc.para_mut(StoryRef::Body, &path)?;
        para.delete(from, text.len())?;
        para.insert_text(from, page, &props)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fields(s: &Session) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for path in s.doc.para_paths(StoryRef::Body) {
            for o in &s.doc.para(StoryRef::Body, &path).unwrap().objects {
                if let InlineObject::Field { instr, result, .. } = o {
                    out.push((instr.clone(), result.clone()));
                }
            }
        }
        out
    }

    /// Printed or exported, a PAGEREF to a bookmark that is nowhere in the document shows Word's
    /// error, in the body, a note, a text box and a header; one to a bookmark in a header keeps its
    /// stored result, and so do a locked one and one with `\p`. References in notes and text
    /// boxes, and to a bookmark in a note, show pages. The document itself doesn't change.
    /// (Semantics from WordCraft's layout tests, measured in Word for Windows.)
    #[test]
    fn output_page_references_to_missing_bookmarks_show_words_error() {
        use doc4me_doc::para::{Float, NoteKind, ShapeKind, Wrap};
        use doc4me_doc::{Block, Document, PartKind};
        let field = |instr: &str, locked: bool| InlineObject::Field {
            instr: instr.into(),
            result: "9".into(),
            locked,
            dirty: false,
            code: false,
            form: None,
        };
        let mark = |name: &str| InlineObject::BookmarkStart { name: name.into() };
        let para = |text: &str, objects: Vec<InlineObject>| {
            let mut p = Paragraph::with_text(text, Default::default());
            for o in objects {
                p.insert_object(p.len(), o, &Default::default()).unwrap();
            }
            vec![std::sync::Arc::new(Block::Para(p))]
        };
        let mut d = Document::from_text("Intro \nSecond\nTarget");
        for i in [1, 2] {
            d.para_mut(StoryRef::Body, &Path::top(i)).unwrap().props.page_break_before = Some(true);
        }
        d.insert_object(&Pos::body(2, 0), mark("Body"), &Default::default()).unwrap();
        let boxed = d.add_part(PartKind::TextBox, para("Box ", vec![field("PAGEREF Body \\h", false), field("PAGEREF Gone", false)]));
        let note = d.add_part(PartKind::Footnote, para("Note ", vec![mark("InNote"), field("PAGEREF Body", false), field("PAGEREF Gone", false)]));
        let head = d.add_part(PartKind::Header, para("Head ", vec![mark("InHeader"), field("PAGEREF Gone", false)]));
        d.last_section.headers.default = Some(head);
        let shape = InlineObject::Shape {
            kind: ShapeKind::TextBox,
            w: 100.0,
            h: 40.0,
            fill: None,
            stroke: None,
            stroke_width: 0.0,
            float: Float { wrap: Wrap::Inline, ..Default::default() },
            story: Some(boxed),
            freeform: None,
            effects: Default::default(),
            extra: Default::default(),
        };
        let p = d.para_mut(StoryRef::Body, &Path::top(0)).unwrap();
        for o in [
            shape,
            field("PAGEREF Gone \\h", false),
            field("PAGEREF Gone \\p", false),
            field("PAGEREF Gone", true),
            field("PAGEREF InNote", false),
            field("PAGEREF InHeader", false),
        ] {
            p.insert_object(p.len(), o, &Default::default()).unwrap();
        }
        d.insert_object(&Pos::body(1, 6), InlineObject::NoteRef { kind: NoteKind::Footnote, id: note, custom: String::new() }, &Default::default())
            .unwrap();
        let shown = |d: &Document, story: StoryRef| -> Vec<String> {
            let mut out = Vec::new();
            for path in d.para_paths(story) {
                for o in &d.para(story, &path).unwrap().objects {
                    if let InlineObject::Field { result, .. } = o {
                        out.push(result.clone());
                    }
                }
            }
            out
        };
        let error = "Fel! Bokmärket är inte definierat.";
        let out = fields::output_fields_with(&d, REFERENCE_NOT_FOUND, error).unwrap();
        assert_eq!(shown(&out, StoryRef::Body), [error, "9", "9", "2", "9"]);
        assert_eq!(shown(&out, StoryRef::Part(boxed)), ["3", error]);
        assert_eq!(shown(&out, StoryRef::Part(note)), ["3", error]);
        assert_eq!(shown(&out, StoryRef::Part(head)), [error]);
        assert_eq!(shown(&d, StoryRef::Body), ["9"; 5]);
        // The PDF's own pass over page references leaves the error alone.
        let (pdf, _) = doc4me_pdf::prepare_export(&out, &Default::default());
        assert_eq!(shown(&pdf, StoryRef::Body), [error, "9", "9", "2", "9"]);
        // English where the shell set nothing.
        let mut plain = Document::from_text("See ");
        plain.insert_object(&Pos::body(0, 4), field("PAGEREF Gone", false), &Default::default()).unwrap();
        assert_eq!(shown(&output_fields(&plain).unwrap(), StoryRef::Body), [BOOKMARK_NOT_DEFINED]);
    }

    /// #402: Custom Table of Contents settings become TOC switches, and updating honours them:
    /// levels (`\o`), a style with a level (`\t`), no hyperlinks, page numbers after a space
    /// (`\p`), or none at all (`\n`).
    #[test]
    fn toc_switches_shape_the_entries() {
        let mut s = Session::new(doc4me_doc::Document::from_text("Intro\nPart\nDeep\nNote"));
        for (text, style) in [("Intro", "Heading 1"), ("Part", "Heading 2"), ("Deep", "Heading 3"), ("Note", "Quote")] {
            s.run("select.text", &json!({"text": text})).unwrap();
            s.run("styles.apply", &json!({"style": style})).unwrap();
        }
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("references.toc", &json!({"levels": 2, "hyperlinks": false, "rightAlign": false, "styleLevels": {"Quote": 2}})).unwrap();
        assert_eq!(fields(&s)[0].0, "TOC \\o \"1-2\" \\z \\u \\p \" \" \\t \"Quote,2\"");
        let entries: Vec<(String, String)> = s
            .doc
            .body
            .iter()
            .filter_map(|b| b.as_para())
            .filter(|p| p.props.style.as_deref().is_some_and(|st| st.starts_with("TOC") && st != "TOCHeading"))
            .map(|p| (p.props.style.clone().unwrap(), p.plain_text()))
            .collect();
        assert_eq!(entries, [("TOC1", "Intro 1"), ("TOC2", "Part 1"), ("TOC2", "Note 1")].map(|(a, b)| (a.to_string(), b.to_string())));
        assert!(s.doc.bookmarks().is_empty(), "no hyperlinks, no _Toc bookmarks");
        // Settings again replace the table in place; hyperlinks bookmark the headings.
        s.run("references.toc", &json!({"levels": 3, "pageNumbers": false})).unwrap();
        assert_eq!(s.doc.plain_text(StoryRef::Body).matches("Contents").count(), 1);
        let toc: Vec<String> =
            s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.props.style.as_deref() == Some("TOC3")).map(|p| p.plain_text()).collect();
        assert_eq!(toc, ["Deep"]);
        let first = s.doc.body.iter().filter_map(|b| b.as_para()).find(|p| p.props.style.as_deref() == Some("TOC1")).unwrap();
        let link = first.runs[0].props.link.clone().unwrap();
        assert!(s.doc.bookmarks().iter().any(|(n, _)| format!("#{n}") == link), "{link}");
    }

    /// #402: Caption numbering — a custom label above the paragraph, letters, and chapter
    /// numbers that restart after each Heading 1 (`STYLEREF 1 \s`, `SEQ … \s 1`).
    #[test]
    fn caption_numbering_with_chapters() {
        let mut s = Session::new(doc4me_doc::Document::from_text("One\nPic\nPic two\nTwo\nPic three"));
        for t in ["One", "Two"] {
            s.run("select.text", &json!({"text": t})).unwrap();
            s.run("styles.apply", &json!({"style": "Heading 1"})).unwrap();
        }
        let opts = json!({"label": "Photo Plate", "format": "upperLetter", "chapter": 1, "separator": "."});
        for t in ["Pic three", "Pic two", "Pic"] {
            s.run("select.text", &json!({"text": t})).unwrap();
            let mut v = opts.clone();
            v["position"] = json!("above");
            v["text"] = json!(t);
            s.run("references.caption", &v).unwrap();
        }
        let caps: Vec<String> =
            s.doc.body.iter().filter_map(|b| b.as_para()).filter(|p| p.props.style.as_deref() == Some("Caption")).map(|p| p.plain_text()).collect();
        assert_eq!(caps, ["Photo Plate 1.A: Pic", "Photo Plate 1.B: Pic two", "Photo Plate 2.A: Pic three"]);
        assert!(fields(&s).contains(&("SEQ Photo_Plate \\* ALPHABETIC \\s 1".to_string(), "A".to_string())), "{:?}", fields(&s));
        // The caption sits above its paragraph; excluding the label leaves the number.
        let i = s.doc.body.iter().position(|b| b.as_para().is_some_and(|p| p.plain_text() == "Pic")).unwrap();
        assert_eq!(s.doc.body[i - 1].as_para().unwrap().plain_text(), "Photo Plate 1.A: Pic");
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("references.caption", &json!({"label": "Table", "excludeLabel": true, "format": "ROMAN"})).unwrap();
        assert_eq!(s.doc.body.last().unwrap().as_para().unwrap().plain_text(), "I");
    }

    #[test]
    fn update_fields_ref_and_pageref() {
        let mut s = Session::new(doc4me_doc::Document::from_text("Bookmark target text here.\nSecond paragraph."));
        s.run("select.text", &json!({"text": "Bookmark target text"})).unwrap();
        s.run("insert.bookmark", &json!({"name": "TargetMark"})).unwrap();
        s.run("caret.docEnd", &json!({})).unwrap();
        s.run("insert.field", &json!({"instr": "REF \"TargetMark\" \\h", "result": "old"})).unwrap();
        s.run("insert.field", &json!({"instr": "REF TargetMark\\h", "result": "old"})).unwrap();
        s.run("insert.field", &json!({"instr": "PAGEREF \"TargetMark\" \\* Roman", "result": "0"})).unwrap();
        s.run("insert.field", &json!({"instr": "PAGEREF TargetMark \\p", "result": "above"})).unwrap();
        s.run("insert.field", &json!({"instr": "REF TargetMark \\p", "result": "above"})).unwrap();

        update_fields(&mut s).unwrap();

        let res: Vec<(String, String)> = fields(&s);
        assert_eq!(res[0], ("REF \"TargetMark\" \\h".into(), "Bookmark target text".into()));
        assert_eq!(res[1], ("REF TargetMark\\h".into(), "Bookmark target text".into()));
        assert_eq!(res[2], ("PAGEREF \"TargetMark\" \\* Roman".into(), "I".into()));
        assert_eq!(res[3], ("PAGEREF TargetMark \\p".into(), "above".into()));
        assert_eq!(res[4], ("REF TargetMark \\p".into(), "above".into()));
    }
}

#[cfg(test)]
#[path = "../parity/references.rs"]
mod parity;
