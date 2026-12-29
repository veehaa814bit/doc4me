//! Review tab: comments, track changes, word count, spelling (via the proofing hook).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use doc4me_doc::para::InlineObject;
use doc4me_doc::props::{CharProps, LineSpacing, ParaProps};
use doc4me_doc::styles::{Style, StyleKind};
use doc4me_doc::{Comment, Document, Paragraph, PartKind, Pos, StoryRef, para_block};
use serde_json::{Value, json};

use super::{fmt_revisions, now_iso, now_word_date, pos_json, sel_result};
use crate::{CmdError, CmdResult, CommandSpec, Selection, Session, p};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("review.newComment", "New Comment", "Review › Comments", new_comment).key(super::mac_or("Mod+Alt+A / Mod+Alt+M", "Mod+Alt+M")).params(r#"{"text": string}"#),
        CommandSpec::new("review.reply", "Reply", "Review › Comments", reply).params(r#"{"id": n, "text": string}"#).when(comments_change),
        CommandSpec::new("review.editComment", "Edit Comment", "Review › Comments", edit_comment)
            .params(r#"{"id": n, "text": string (at most 10,000 paragraphs)}"#)
            .when(comments_change),
        CommandSpec::new("review.deleteComment", "Delete", "Review › Comments", delete_comment)
            .params(r#"{"id"?: n (omit to use the caret), "all"?: bool (every comment), "resolved"?: bool (every resolved comment, with its replies; wins over all)}"#),
        CommandSpec::new("review.resolveComment", "Resolve", "Review › Comments", resolve_comment)
            .params(r#"{"id"?: n (a comment or reply; omit to use the caret), "value"?: bool (omit to toggle the whole thread)}"#),
        CommandSpec::new("review.nextComment", "Next", "Review › Comments", |s, _| nav_comment(s, 1)).pure(),
        CommandSpec::new("review.previousComment", "Previous", "Review › Comments", |s, _| nav_comment(s, -1)).pure(),
        CommandSpec::new("review.comments", "Show Comments", "Review › Comments", list_comments).pure(),
        CommandSpec::new("review.trackChanges", "Track Changes", "Review › Tracking", |s, v| {
            s.doc.settings.track_changes = p::bool(v, "value").unwrap_or(!s.doc.settings.track_changes);
            Ok(json!({"value": s.doc.settings.track_changes}))
        })
        .params(r#"{"value"?: bool (omit to toggle)}"#)
        .key("Mod+Shift+E"),
        CommandSpec::new("review.viewOnly", "View only", "Review › Tracking", |s, v| {
            s.view_only = p::bool(v, "value").unwrap_or(!s.view_only);
            Ok(json!({"value": s.view_only}))
        })
        .pure()
        .params(r#"{"value"?: bool (omit to toggle)} → view only: document edits, comments and suggestions are refused"#),
        CommandSpec::new("review.acceptAll", "Accept All Changes", "Review › Changes", |s, v| resolve_all_with(s, v, true))
            .params(r#"{"stopTracking"?: bool (also turn Track Changes off)}"#),
        CommandSpec::new("review.rejectAll", "Reject All Changes", "Review › Changes", |s, v| resolve_all_with(s, v, false))
            .params(r#"{"stopTracking"?: bool (also turn Track Changes off)}"#),
        CommandSpec::new("review.accept", "Accept", "Review › Changes", |s, v| resolve_sel_with(s, v, true))
            .params(r#"{"change"?: n (its place in review.changes, from 0; else the change at the selection), "next"?: bool (then select the next change)}"#),
        CommandSpec::new("review.reject", "Reject", "Review › Changes", |s, v| resolve_sel_with(s, v, false))
            .params(r#"{"change"?: n (its place in review.changes, from 0; else the change at the selection), "next"?: bool (then select the next change)}"#),
        CommandSpec::new("review.acceptAndNext", "Accept and Move to Next", "Review › Changes", |s, _| {
            resolve_sel(s, true, true)
        }),
        CommandSpec::new("review.rejectAndNext", "Reject and Move to Next", "Review › Changes", |s, _| {
            resolve_sel(s, false, true)
        }),
        CommandSpec::new("review.nextChange", "Next Change", "Review › Changes", |s, v| {
            if select_numbered(s, v)? { sel_result(s) } else { nav_change(s, 1) }
        })
        .params(r#"{"change"?: n (go to this one of review.changes, from 0)}"#)
        .pure(),
        CommandSpec::new("review.previousChange", "Previous Change", "Review › Changes", |s, _| nav_change(s, -1)).pure(),
        // Word's Accept or Reject Changes dialog: find each change, then accept or reject it.
        CommandSpec::new("review.acceptReject", "Accept or Reject Changes", "Review › Changes", |s, _| {
            s.push_ui_request(json!({"open": "acceptRejectChanges"}));
            Ok(json!({"changes": changes(s).len()}))
        })
        .pure(),
        // Word's Highlight Changes dialog: track changes while editing, and show them on screen and
        // in printouts (file.printMarkup).
        CommandSpec::new("review.highlightChanges", "Highlight Changes", "Review › Tracking", |s, v| {
            if let Some(on) = p::bool(v, "track") {
                s.doc.settings.track_changes = on;
            }
            if let Some(on) = p::bool(v, "screen") {
                s.view.show_markup = on;
                s.relayout();
            }
            if let Some(on) = p::bool(v, "print") {
                s.prefs.print_markup = on;
            }
            Ok(json!({"track": s.doc.settings.track_changes, "screen": s.view.show_markup, "print": s.prefs.print_markup}))
        })
        .params(r#"{"track"?: bool (track changes while editing), "screen"?: bool (show markup on screen), "print"?: bool (print markup)} → the three settings"#),
        CommandSpec::new("review.markup", "Display for Review", "Review › Tracking", |s, v| {
            s.view.show_markup = p::str(v, "value").map(|m| m != "noMarkup" && m != "original").unwrap_or(!s.view.show_markup);
            // Without markup, deletions leave the layout.
            s.relayout();
            Ok(json!({"showMarkup": s.view.show_markup}))
        })
        .pure(),
        CommandSpec::new("review.trackingOptions", "Track Changes Options", "Review › Tracking", tracking_options)
            .params(
                r#"{"comments"?: bool, "ink"?: bool, "insertionsDeletions"?: bool, "formatting"?: bool, "balloons"?: "revisions|inline|commentsAndFormatting", "insertMark"?: "underline|doubleUnderline|bold|italic|strikethrough|colorOnly|none", "insertColor"?: "byAuthor" | "RRGGBB", "deleteMark"?: "strikethrough|doubleStrikethrough|hidden|caret|hash|underline|doubleUnderline|bold|italic|colorOnly|none", "deleteColor"?: "byAuthor" | "RRGGBB", "changedLines"?: "outside|left|right|none", "changedLinesColor"?: "auto" | "RRGGBB", "trackFormatting"?: bool, "commentDisplay"?: "margin|selected" (selected: only the comments at the caret or in the selection), "moveFromMark"?: (as deleteMark; none = plain text, no colour), "moveFromColor"?: "byAuthor" | "RRGGBB", "moveToMark"?: (as insertMark; none = plain text, no colour), "moveToColor"?: "byAuthor" | "RRGGBB", "trackMoves"?: bool (the document's setting; off = a cut and paste is a deletion and an insertion, not a move)} → the options (omit all to read them)"#,
            )
            .pure(),
        CommandSpec::new("review.wordCount", "Word Count", "Review › Proofing", word_count)
            .params(r#"{"includeTextBoxes"?: bool}"#)
            // ⌘⇧G is Find Previous on macOS.
            .key(super::non_mac("Mod+Shift+G"))
            .pure(),
        CommandSpec::new("review.changes", "Reviewing Pane", "Review › Tracking", list_changes).pure(),
        CommandSpec::new("review.spelling", "Spelling & Grammar", "Review › Proofing", next_issue)
            .key(super::mac_or("F7 / Alt+F7 / Mod+Alt+L", "F7 / Alt+F7"))
            .params(r#"{"wrap"?: bool (default true; false stops at the end of the current story)}"#)
            .pure(),
        CommandSpec::new("review.issues", "Proofing Issues", "Review › Proofing", all_issues).pure(),
        CommandSpec::new("review.suggestions", "Spelling Suggestions", "Review › Proofing", suggestions).params(r#"{"pos"?: Pos}"#).pure(),
        CommandSpec::new("review.addToDictionary", "Add to Dictionary", "Review › Proofing", |s, v| {
            let w = match p::str(v, "word") {
                Some(w) => w.to_string(),
                None => issue_here(s)
                    .map(|(a, b, _)| s.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off).map(str::to_string)).unwrap_or_default())
                    .unwrap_or_default(),
            };
            let w = w.trim().to_string();
            if w.is_empty() {
                return Err(CmdError::Params("no word".into()));
            }
            // Only what the dictionary file gives back when it is next read.
            if crate::custom_dict::word(&w).is_none() {
                return Err(CmdError::Params("a dictionary word is one word of at most 64 characters".into()));
            }
            if let Some(file) = &s.prefs.custom_dictionary {
                crate::custom_dict::save(std::path::Path::new(file), std::slice::from_ref(&w), &[])?;
            }
            doc4me_proof::add_word(&w);
            s.relayout();
            Ok(json!({"added": w}))
        })
        .params(r#"{"word"?: string}"#)
        .pure(),
        CommandSpec::new("review.ignoreAll", "Ignore All", "Review › Proofing", |s, v| {
            let w = match p::str(v, "word") {
                Some(w) => w.to_string(),
                None => issue_here(s)
                    .map(|(a, b, _)| s.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off).map(str::to_string)).unwrap_or_default())
                    .unwrap_or_default(),
            };
            // Until the app closes, as in Word: the dictionary, which is saved, doesn't get it.
            if !w.trim().is_empty() {
                doc4me_proof::ignore_word(w.trim());
            }
            s.relayout();
            Ok(json!({"ignored": w}))
        })
        .pure(),
        CommandSpec::new("review.applySuggestion", "Change", "Review › Proofing", |s, v| {
            let text = p::line_feeds(p::req_str(v, "text")?);
            if let Some((a, b, _)) = issue_here(s) {
                s.sel = Selection { anchor: a, focus: b };
            }
            super::type_text(s, &text)?;
            sel_result(s)
        })
        .params(r#"{"text": string}"#),
        CommandSpec::new("review.proofing", "Check Spelling as You Type", "File › Options › Proofing", |s, v| {
            s.view.proofing = p::bool(v, "value").unwrap_or(!s.view.proofing);
            Ok(json!({"value": s.view.proofing}))
        })
        .pure(),
        CommandSpec::new("review.hideErrors", "Proofing", "File › Options › Proofing", |s, v| {
            for (key, now) in [("spelling", &mut s.doc.settings.hide_spelling_errors), ("grammar", &mut s.doc.settings.hide_grammar_errors)] {
                if let Some(hide) = p::bool(v, key) {
                    *now = hide;
                }
            }
            Ok(json!({"spelling": s.doc.settings.hide_spelling_errors, "grammar": s.doc.settings.hide_grammar_errors}))
        })
        .params(r#"{"spelling"?: bool, "grammar"?: bool} (whether this document hides its spelling and grammar squiggles, saved with it)"#),
        CommandSpec::new("review.thesaurus", "Thesaurus", "Review › Proofing", thesaurus).key("Shift+F7").pure(),
    ]
}

fn new_comment(s: &mut Session, v: &Value) -> CmdResult {
    let text = p::line_feeds(p::str(v, "text").unwrap_or(""));
    let (a, b) = s.sel.ordered();
    let (a, b) = if a == b {
        // Comment on the word at the caret.
        match s.doc.para_at(&a) {
            Some(para) if !para.is_empty() => {
                let (x, y) = para.word_at(a.off);
                let y = para.text.get(x..y).map(|w| x + w.trim_end().len()).unwrap_or(y);
                (Pos { off: x, ..a.clone() }, Pos { off: y, ..a })
            }
            _ => (a.clone(), a),
        }
    } else {
        (a, b)
    };
    let style = comment_style(s);
    let part = s.doc.add_part(PartKind::Comment, vec![para_block(comment_para(&text, style.as_deref()))]);
    let id = doc4me_doc::free_id(s.doc.comments.keys().copied(), 0);
    let initials = s.user_initials();
    s.doc.comments.insert(
        id,
        Comment {
            author: s.author.clone(),
            initials,
            date: now_word_date(),
            date_utc: now_iso(),
            parent: None,
            resolved: false,
            part,
            ..Default::default()
        },
    );
    let props = Default::default();
    s.doc.insert_object(&b, InlineObject::CommentEnd { id }, &props)?;
    s.doc.insert_object(&a, InlineObject::CommentStart { id }, &props)?;
    if !s.balloons_shown() || !s.prefs.markup.comments {
        s.view.comments_pane = true;
    }
    Ok(json!({"id": id, "story": part}))
}

fn reply(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let parent = p::u64(v, "id").map(|x| x as u32).ok_or_else(|| CmdError::Params("`id` required".into()))?;
    if !s.doc.comments.contains_key(&parent) {
        return Err(CmdError::Params("no such comment".into()));
    }
    let text = p::line_feeds(p::req_str(v, "text")?);
    let style = comment_style(s);
    let part = s.doc.add_part(PartKind::Comment, vec![para_block(comment_para(&text, style.as_deref()))]);
    let id = doc4me_doc::free_id(s.doc.comments.keys().copied(), 0);
    let initials = s.user_initials();
    s.doc.comments.insert(
        id,
        Comment {
            author: s.author.clone(),
            initials,
            date: now_word_date(),
            date_utc: now_iso(),
            parent: Some(parent),
            resolved: false,
            part,
            ..Default::default()
        },
    );
    Ok(json!({"id": id}))
}

/// Replace a comment's (or reply's) text; each line becomes a paragraph.
fn edit_comment(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let id = p::u64(v, "id").and_then(|x| u32::try_from(x).ok()).ok_or_else(|| CmdError::Params("`id` required".into()))?;
    let text = p::line_feeds(p::req_str(v, "text")?);
    let part = s.doc.comments.get(&id).map(|c| c.part).ok_or_else(|| CmdError::Params("no such comment".into()))?;
    const MAX_PARAGRAPHS: usize = 10_000;
    if text.matches('\n').nth(MAX_PARAGRAPHS - 1).is_some() {
        return Err(CmdError::Params(format!("a comment can have at most {MAX_PARAGRAPHS} paragraphs")));
    }
    let style = comment_style(s);
    let blocks = text.split('\n').map(|l| para_block(comment_para(l.trim_end_matches('\r'), style.as_deref()))).collect();
    s.doc.set_story(StoryRef::Part(part), blocks)?;
    Ok(json!({"id": id}))
}

/// Whether a comment has a start marker in any story the reader sees.
fn has_start_marker(s: &Session, id: u32) -> bool {
    s.doc.shown_stories().into_iter().any(|story| {
        s.doc.para_paths(story).iter().any(|path| {
            s.doc.para(story, path).is_some_and(|p| {
                p.object_offsets().into_iter().any(|o| matches!(p.object_at(o), Some(InlineObject::CommentStart { id: x }) if *x == id))
            })
        })
    })
}

/// The comment whose end marker, with no start marker anywhere, sits at the caret: the spot
/// Next and Previous Comment land on for a comment attached to a single point.
fn lone_end_at_caret(s: &Session) -> Option<u32> {
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    p.object_offsets().into_iter().filter(|o| *o == f.off).find_map(|o| match p.object_at(o) {
        Some(InlineObject::CommentEnd { id }) if s.doc.comments.contains_key(id) && !has_start_marker(s, *id) => Some(*id),
        _ => None,
    })
}

/// The comment the caret is on: the lone reference mark at the caret, else the innermost
/// comment whose range holds the caret.
pub fn comment_range_at_caret(s: &Session) -> Option<u32> {
    if let Some(id) = lone_end_at_caret(s) {
        return Some(id);
    }
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    let mut open: Vec<u32> = Vec::new();
    for off in p.object_offsets() {
        if off > f.off {
            break;
        }
        match p.object_at(off) {
            Some(InlineObject::CommentStart { id }) => open.push(*id),
            Some(InlineObject::CommentEnd { id }) => open.retain(|x| x != id),
            _ => {}
        }
    }
    open.last().copied()
}

/// Comment anchored around the caret, else the first one in its paragraph.
fn comment_at_caret(s: &Session) -> Option<u32> {
    let f = &s.sel.focus;
    let p = s.doc.para_at(f)?;
    comment_range_at_caret(s).or_else(|| {
        p.object_offsets().into_iter().find_map(|o| match p.object_at(o) {
            Some(InlineObject::CommentStart { id }) | Some(InlineObject::CommentEnd { id }) => Some(*id),
            _ => None,
        })
    })
}

/// Removes the comments' anchors from every story: the body, headers, footers, notes and text
/// boxes.
fn remove_anchors(s: &mut Session, ids: &BTreeSet<u32>) -> Result<(), CmdError> {
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for story in stories {
        for path in s.doc.para_paths(story) {
            let offs: Vec<usize> = s
                .doc
                .para(story, &path)
                .map(|p| {
                    p.object_offsets()
                        .into_iter()
                        .filter(|o| matches!(p.object_at(*o), Some(InlineObject::CommentStart { id }) | Some(InlineObject::CommentEnd { id }) if ids.contains(id)))
                        .collect()
                })
                .unwrap_or_default();
            if offs.is_empty() {
                continue;
            }
            let para = s.doc.para_mut(story, &path)?;
            for o in offs.into_iter().rev() {
                para.delete(o, o + doc4me_doc::para::OBJ.len_utf8())?;
            }
        }
    }
    Ok(())
}

/// An omitted ID permits caret targeting; an explicit malformed value must not.
/// Unlike the general numeric parameter helper, comment IDs never coerce floats.
fn validate_comment_id(v: &Value) -> Result<(), CmdError> {
    if v.get("id").is_some_and(|id| id.as_u64().is_none_or(|n| u32::try_from(n).is_err())) {
        return Err(CmdError::Params("`id` must be a non-negative 32-bit JSON integer".into()));
    }
    Ok(())
}

/// Comments can't be written or edited in a document protected as read only or for filling in
/// forms (the comment fields are read-only there).
fn comments_change(s: &Session) -> Option<&'static str> {
    match s.doc.settings.protection.as_deref() {
        Some("readOnly" | "forms") => Some("the document is protected"),
        _ => None,
    }
}

/// The id of the document's comment text style ("annotation text"), adding the style if the
/// document has none, so comment text doesn't take the body text's look. `None` when
/// formatting is limited and that style is locked: a locked style isn't applied.
fn comment_style(s: &mut Session) -> Option<String> {
    let styles = &s.doc.styles;
    let found = styles
        .styles
        .iter()
        .find(|st| st.kind == StyleKind::Paragraph && st.name.eq_ignore_ascii_case("annotation text"))
        .or_else(|| styles.get("CommentText").filter(|st| st.kind == StyleKind::Paragraph));
    if let Some(st) = found {
        let locked = st.locked && s.doc.settings.protect_formatting && crate::cmd::protect::enforced(&s.doc);
        return (!locked).then(|| st.id.clone());
    }
    let id = unused_comment_style_id(&s.doc);
    let based_on = styles.get("Normal").map(|n| n.id.clone());
    Arc::make_mut(&mut s.doc.styles).upsert(Style {
        id: id.clone(),
        name: "annotation text".into(),
        based_on,
        para: ParaProps { space_after: Some(0.0), line_spacing: Some(LineSpacing::Multiple(1.0)), ..Default::default() },
        chr: CharProps { size: Some(10.0), ..Default::default() },
        priority: Some(99),
        builtin: true,
        ..Default::default()
    });
    Some(id)
}

/// `CommentText`, or the first numbered form of it, that no style has and that neither a style's
/// base nor any text outside the comments names. A file may name a style it doesn't define, and
/// defining it here would reformat that text, protected or not.
fn unused_comment_style_id(doc: &Document) -> String {
    let mut taken: BTreeSet<&str> = doc.styles.styles.iter().flat_map(|st| std::iter::once(st.id.as_str()).chain(st.based_on.as_deref())).collect();
    let parts = doc.parts.iter().filter(|(_, part)| part.kind != PartKind::Comment).map(|(k, _)| StoryRef::Part(*k));
    for story in std::iter::once(StoryRef::Body).chain(parts) {
        for path in doc.para_paths(story) {
            let Some(para) = doc.para(story, &path) else { continue };
            let named = [&para.props.style, &para.mark.style].into_iter().chain(para.runs.iter().map(|r| &r.props.style));
            taken.extend(named.filter_map(|style| style.as_deref()));
        }
    }
    let mut id = "CommentText".to_string();
    let mut n = 0usize;
    // Ends: `taken` is finite.
    while taken.contains(id.as_str()) {
        n += 1;
        id = format!("CommentText{n}");
    }
    id
}

/// A paragraph of comment text, in `style` if there is one to give it.
fn comment_para(text: &str, style: Option<&str>) -> Paragraph {
    let mut para = Paragraph::with_text(text, Default::default());
    para.props.style = style.map(str::to_string);
    para
}

/// Validates `review.resolveComment` parameters and resolves the target comment id.
pub fn resolve_comment_target(s: &Session, v: &Value) -> Result<u32, CmdError> {
    validate_comment_id(v)?;
    let id = p::u64(v, "id").map(|x| x as u32).or_else(|| comment_at_caret(s)).ok_or_else(|| CmdError::Params("`id` required".into()))?;
    if !s.doc.comments.contains_key(&id) {
        return Err(CmdError::Params("no such comment".into()));
    }
    Ok(id)
}

/// The root comment of `id`'s discussion, walking `parent` links until a top-level comment
/// (or a cycle / missing parent) is reached.
pub fn discussion_root(doc: &Document, id: u32) -> u32 {
    let mut root = id;
    let mut seen = BTreeSet::new();
    while seen.insert(root) {
        match doc.comments.get(&root).and_then(|c| c.parent).filter(|p| doc.comments.contains_key(p)) {
            Some(parent) => root = parent,
            None => break,
        }
    }
    root
}

/// Resolve or reopen the whole discussion, even when the target is a reply. A toggle uses
/// the target's state, matching its Resolve/Reopen button even in a mixed-state file.
fn resolve_comment(s: &mut Session, v: &Value) -> CmdResult {
    let id = resolve_comment_target(s, v)?;
    let c = &s.doc.comments[&id];
    let resolved = p::bool(v, "value").unwrap_or(!c.resolved);
    let root = discussion_root(&s.doc, id);
    for id in threads_of(s, [root]) {
        if let Some(c) = s.doc.comments.get_mut(&id) {
            c.resolved = resolved;
        }
    }
    sel_result(s)
}

/// The comments and every reply below them, replies to replies included, each once. A
/// parent cycle from a hostile file ends the walk instead of looping.
fn threads_of(s: &Session, roots: impl IntoIterator<Item = u32>) -> Vec<u32> {
    let mut children: BTreeMap<u32, Vec<u32>> = BTreeMap::new();
    for (k, c) in &s.doc.comments {
        if let Some(parent) = c.parent {
            children.entry(parent).or_default().push(*k);
        }
    }
    let mut seen = BTreeSet::new();
    let mut ids: Vec<u32> = roots.into_iter().filter(|id| seen.insert(*id)).collect();
    let mut i = 0;
    while let Some(&at) = ids.get(i) {
        for k in children.get(&at).into_iter().flatten() {
            if seen.insert(*k) {
                ids.push(*k);
            }
        }
        i += 1;
    }
    ids
}

fn delete_comment(s: &mut Session, v: &Value) -> CmdResult {
    validate_comment_id(v)?;
    let ids: Vec<u32> = if p::bool(v, "resolved").unwrap_or(false) {
        // Delete All Resolved Comments: each resolved comment goes with its replies.
        let resolved: Vec<u32> = s.doc.comments.iter().filter(|(_, c)| c.resolved).map(|(k, _)| *k).collect();
        threads_of(s, resolved)
    } else if p::bool(v, "all").unwrap_or(false) {
        s.doc.comments.keys().copied().collect()
    } else {
        let id = p::u64(v, "id").map(|x| x as u32).or_else(|| comment_at_caret(s)).ok_or_else(|| CmdError::Params("no comment here".into()))?;
        if !s.doc.comments.contains_key(&id) {
            return Err(CmdError::Params("no such comment".into()));
        }
        threads_of(s, [id])
    };
    remove_anchors(s, &ids.iter().copied().collect())?;
    for id in &ids {
        if let Some(c) = s.doc.comments.remove(id) {
            s.doc.parts.remove(&c.part);
        }
    }
    s.clamp_selection();
    Ok(json!({"deleted": ids}))
}

/// Comments in reading order with their anchors: every story the reader sees, in
/// `Document::shown_stories` order. A comment with no start marker hangs from its end
/// marker, the reference mark a file gives it alone (ISO/IEC 29500-1 §17.13.4.3, §17.13.4.5) or
/// an edit leaves behind, and takes that marker's place in the order. A comment anchored only in
/// a story nothing shows (a removed header) has no anchor and comes last.
pub fn comment_list(s: &Session) -> Vec<(u32, Option<Pos>)> {
    let mut found: Vec<(u32, Option<Pos>)> = Vec::new();
    // The balloons ask every frame; most documents have no comments.
    if s.doc.comments.is_empty() {
        return found;
    }
    // A linked text box shows the text of the box it continues, not its own.
    let continued: BTreeSet<StoryRef> = s.doc.text_box_chains().into_iter().flat_map(|c| c.into_iter().skip(1).map(StoryRef::Part)).collect();
    let shown: Vec<StoryRef> = s.doc.shown_stories().into_iter().filter(|story| !continued.contains(story)).collect();
    let mut ends: BTreeMap<u32, Pos> = BTreeMap::new();
    for story in shown.iter().copied() {
        for path in s.doc.para_paths(story) {
            let Some(p) = s.doc.para(story, &path) else { continue };
            for o in p.object_offsets() {
                let at = || Pos { story, path: path.clone(), off: o };
                match p.object_at(o) {
                    Some(InlineObject::CommentStart { id }) => found.push((*id, Some(at()))),
                    Some(InlineObject::CommentEnd { id }) => {
                        ends.entry(*id).or_insert_with(at);
                    }
                    _ => {}
                }
            }
        }
    }
    let mut by_end = false;
    for id in s.doc.comments.keys() {
        if !found.iter().any(|(x, _)| x == id) {
            let at = ends.get(id).cloned();
            by_end |= at.is_some();
            found.push((*id, at));
        }
    }
    if by_end {
        // The list stays in reading order, which Next and Previous Comment rely on.
        let rank: BTreeMap<StoryRef, usize> = shown.into_iter().enumerate().map(|(i, story)| (story, i)).collect();
        found.sort_by(|a, b| match (&a.1, &b.1) {
            (Some(x), Some(y)) => reading_order(&rank, x, y),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => std::cmp::Ordering::Equal,
        });
    }
    found
}

/// Where `x` comes against `y` in reading order: the story's place in `Document::shown_stories`,
/// then the place in the story.
fn reading_order(rank: &BTreeMap<StoryRef, usize>, x: &Pos, y: &Pos) -> std::cmp::Ordering {
    (rank.get(&x.story), &x.path, x.off).cmp(&(rank.get(&y.story), &y.path, y.off))
}

fn list_comments(s: &mut Session, _: &Value) -> CmdResult {
    let list = comment_list(s);
    Ok(Value::Array(
        list.iter()
            .filter_map(|(id, pos)| {
                let c = s.doc.comments.get(id)?;
                Some(json!({
                    "id": id, "author": c.author, "date": c.date, "dateUtc": c.date_utc, "localDate": super::comment_local_date(c),
                    "resolved": c.resolved, "parent": c.parent,
                    "text": s.doc.plain_text(StoryRef::Part(c.part)),
                    "anchor": pos.as_ref().map(pos_json),
                }))
            })
            .collect(),
    ))
}

fn nav_comment(s: &mut Session, dir: i32) -> CmdResult {
    let list: Vec<Pos> = comment_list(s).into_iter().filter_map(|(_, p)| p).collect();
    // Reading order: the story's place in `shown_stories`, then the place in the story. Part ids
    // follow creation, not reading, so `Pos` order won't do across stories.
    let rank: BTreeMap<StoryRef, usize> = s.doc.shown_stories().into_iter().enumerate().map(|(i, st)| (st, i)).collect();
    let key = |p: &Pos| rank.get(&p.story).map(|i| (*i, p.path.clone(), p.off));
    let caret = key(&s.sel.focus);
    let t = if dir > 0 {
        list.iter().find(|p| caret.is_some() && key(p) > caret).or(list.first())
    } else {
        list.iter().rev().find(|p| caret.is_some() && key(p) < caret).or(list.last())
    };
    if let Some(p) = t {
        s.sel = Selection::caret(p.clone());
    }
    sel_result(s)
}

#[derive(Clone, Copy)]
enum Resolution<'a> {
    AcceptSelection(&'a std::collections::BTreeSet<u32>),
    AcceptAll,
    Reject,
}

impl Resolution<'_> {
    fn accepts(self) -> bool {
        !matches!(self, Self::Reject)
    }

    fn removes(self, inserted: bool, deletion: Option<u32>) -> bool {
        match self {
            // The Reviewing Pane lists a doubly marked range as an insertion.
            // A move source must still go away when its destination is accepted.
            Self::AcceptSelection(moves) => deletion.is_some_and(|id| !inserted || moves.contains(&id)),
            Self::AcceptAll => deletion.is_some(),
            Self::Reject => inserted,
        }
    }
}

/// Accept or reject the tracked formatting and text of `from..to` in one paragraph (not its mark).
fn resolve_runs(para: &mut doc4me_doc::Paragraph, from: usize, to: usize, props: bool, resolution: Resolution<'_>) -> Result<(), CmdError> {
    let accept = resolution.accepts();
    if props && (para.props.fmt_change.is_some() || para.props.num_change.is_some()) {
        fmt_revisions::resolve_para(&mut para.props, accept);
        para.touch();
    }
    let ranges: Vec<(usize, usize, bool, Option<u32>, bool)> = para
        .run_ranges()
        .filter(|(r, _)| r.end > from && r.start < to)
        .map(|(r, c)| (r.start.max(from), r.end.min(to), c.ins.is_some(), c.del, c.fmt_change.is_some()))
        .collect();
    for (a, b, ins, del, fmt) in ranges.into_iter().rev() {
        if resolution.removes(ins, del) {
            para.delete(a, b)?;
        } else if ins || del.is_some() || fmt {
            para.format(a, b, &|c| {
                c.ins = None;
                c.del = None;
                fmt_revisions::resolve_char(c, accept);
            })?;
        }
    }
    Ok(())
}

/// Accept or reject a revision range in one paragraph; `mark` includes its paragraph mark (and
/// the section break on it), `props` the paragraph's own formatting change. If the next
/// paragraph moves into this path, return how many bytes of this paragraph precede it.
fn resolve_para(
    s: &mut Session,
    story: StoryRef,
    path: &doc4me_doc::Path,
    (from, to): (usize, usize),
    (mark, props): (bool, bool),
    resolution: Resolution<'_>,
) -> Result<Option<usize>, CmdError> {
    let accept = resolution.accepts();
    let para = s.doc.para_mut(story, path)?;
    resolve_runs(para, from, to, props, resolution)?;
    if !mark {
        return Ok(None);
    }
    if para.mark.fmt_change.is_some() || para.section.as_ref().is_some_and(|x| x.fmt_change.is_some()) {
        fmt_revisions::resolve_char(&mut para.mark, accept);
        if let Some(sec) = para.section.as_deref_mut() {
            fmt_revisions::resolve_section(sec, accept);
        }
        para.touch();
    }
    let (ins, del) = (para.mark.ins, para.mark.del);
    if ins.is_none() && del.is_none() {
        return Ok(None);
    }
    let prefix_len = para.len();
    // An inserted paragraph mark that is rejected, or a deleted one that is accepted, goes away:
    // the next paragraph joins this one (the split is undone). A paragraph left empty goes away
    // whole, so the next one keeps its own style and numbering, as in Word. The end mark of a
    // story or cell has no follower to join here; `resolve_all` removes the whole paragraph
    // instead when one is left over (see `remove_trailing_para`). An empty paragraph whose mark
    // carries a section break goes whole too: its section joins the following one, as when the
    // break is deleted. Joining instead gave the next paragraph its properties.
    if resolution.removes(ins.is_some(), del) {
        let sectioned = story == StoryRef::Body
            && path.0.len() == 1
            && s.doc.para(story, path).is_some_and(|p| p.is_empty() && p.section.is_some())
            && crate::cmd::has_next_para(s, story, path);
        if sectioned {
            s.doc.remove_section_break(path.last());
        }
        if crate::cmd::remove_empty_para(s, story, path)? {
            return Ok(Some(0));
        }
        if crate::cmd::join_next_para(s, story, path)? {
            return Ok(Some(prefix_len));
        }
    }
    let para = s.doc.para_mut(story, path)?;
    para.mark.ins = None;
    para.mark.del = None;
    para.touch();
    Ok(None)
}

/// Byte offset after resolving the runs in the endpoint's original paragraph.
fn resolved_offset(s: &Session, end: &Pos, resolution: Resolution<'_>) -> usize {
    let Some(para) = s.doc.para_at(end) else { return end.off };
    let removed: usize = para
        .run_ranges()
        .filter(|(_, c)| resolution.removes(c.ins.is_some(), c.del))
        .map(|(range, _)| end.off.min(range.end).saturating_sub(range.start))
        .sum();
    end.off - removed
}

/// The next paragraph has moved into `path` (empty removal) or been appended to its surviving
/// prefix (join). Later siblings, including a table containing an endpoint, shift one block back.
fn remap_after_middle_paragraph(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path, prefix_len: usize, offsets: &mut [usize; 2]) {
    let depth = path.parent().len();
    for (end, offset) in [&mut s.sel.anchor, &mut s.sel.focus].into_iter().zip(offsets) {
        if end.story != story || !end.path.0.starts_with(path.parent()) {
            continue;
        }
        let Some(&block) = end.path.0.get(depth) else { continue };
        if block as usize > path.last() {
            let mut dest = end.path.clone();
            dest.0[depth] -= 1;
            // An endpoint in a terminal paragraph removed earlier still uses terminal clamping.
            if s.doc.para(story, &dest).is_none() {
                continue;
            }
            if &dest == path {
                *offset = offset.saturating_add(prefix_len);
            }
            end.path = dest;
        } else if &end.path == path {
            *offset = (*offset).min(prefix_len);
        } else {
            continue;
        }
        end.off = *offset;
    }
}

/// Remove the whole paragraph at `path` when a whole-paragraph revision on its mark resolved to
/// removal and it is the last paragraph in its container and carries no section break: it goes
/// away, as long as the container keeps another paragraph (a story or cell must never end up
/// with none). `false`, changing nothing, otherwise.
fn remove_trailing_para(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path) -> Result<bool, CmdError> {
    let Some(p) = s.doc.para(story, path) else { return Ok(false) };
    if !p.is_empty() || p.section.is_some() {
        return Ok(false);
    }
    let Some(container) = s.doc.container(story, path) else { return Ok(false) };
    if container.iter().filter(|b| b.as_para().is_some()).count() <= 1 {
        return Ok(false);
    }
    s.doc.remove_block(story, path)?;
    Ok(true)
}

/// Accept or reject the tracked text and paragraph marks of the top-level paragraphs in a block
/// list that is not a story (a note separator).
fn resolve_loose_blocks(blocks: &mut doc4me_doc::Blocks, resolution: Resolution<'_>) -> Result<(), CmdError> {
    let accept = resolution.accepts();
    for b in blocks.iter_mut() {
        let doc4me_doc::Block::Para(p) = std::sync::Arc::make_mut(b) else { continue };
        let len = p.len();
        resolve_runs(p, 0, len, true, resolution)?;
        if p.mark.fmt_change.is_some() || p.section.as_ref().is_some_and(|x| x.fmt_change.is_some()) {
            fmt_revisions::resolve_char(&mut p.mark, accept);
            if let Some(sec) = p.section.as_deref_mut() {
                fmt_revisions::resolve_section(sec, accept);
            }
        }
        // A mark can't be removed here (no neighbour to join), so it just stops being a revision.
        p.mark.ins = None;
        p.mark.del = None;
        p.touch();
    }
    fmt_revisions::resolve_containers(blocks, accept, 0);
    Ok(())
}

/// Accept or reject the changes of the table cell `path` is in: the table's, its row's and the
/// cell's own. Returns whether there were any.
fn resolve_cell(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path, accept: bool) -> Result<bool, CmdError> {
    let Some((tp, r, c)) = path.cell() else { return Ok(false) };
    let has = s.doc.table(story, &tp).is_some_and(|t| {
        let row = t.rows.get(r);
        t.props.fmt_change.is_some()
            || row.is_some_and(row_changed)
            || row.and_then(|x| x.cells.get(c)).is_some_and(|x| x.props.fmt_change.is_some() || x.props.merge_change.is_some())
    });
    if !has {
        return Ok(false);
    }
    let t = s.doc.table_mut(story, &tp)?;
    fmt_revisions::resolve_table(t, accept);
    if let Some(row) = t.rows.get_mut(r) {
        fmt_revisions::resolve_row(row, accept);
        if let Some(cell) = row.cells.get_mut(c) {
            fmt_revisions::resolve_cell(cell, accept);
            cell.props.merge_change = None;
        }
    }
    Ok(true)
}

/// Whether a row's formatting, or its exceptions to the table's, changed.
fn row_changed(r: &doc4me_doc::Row) -> bool {
    r.props.fmt_change.is_some() || r.props.exceptions.as_ref().is_some_and(|x| x.fmt_change.is_some())
}

/// Accept or reject the tracked insertion or deletion of the rows and cells the paragraph at
/// `path` is the first of, once everything after it is resolved: those `prev`, the paragraph
/// resolved next (it comes before `path`), isn't in too. A table left without rows goes.
fn resolve_marks(
    s: &mut Session,
    story: StoryRef,
    path: &doc4me_doc::Path,
    prev: Option<&doc4me_doc::Path>,
    first: Option<&doc4me_doc::Path>,
    accept: bool,
) -> Result<bool, CmdError> {
    let mut found = false;
    let mut at = path.clone();
    // From the innermost table out.
    while let Some((tp, r, c)) = at.cell() {
        let depth = tp.0.len();
        let same = |n: usize| prev.is_some_and(|p| p.0.get(..n).is_some_and(|x| Some(x) == path.0.get(..n)));
        let marked = s.doc.table(story, &tp).and_then(|t| t.rows.get(r)).map(|row| {
            let cell = row.cells.get(c).is_some_and(|x| x.props.ins.is_some() || x.props.del.is_some());
            (row.props.ins.is_some() || row.props.del.is_some(), cell)
        });
        let (row, cell) = marked.unwrap_or_default();
        let (row, cell) = (row && !same(depth + 1), cell && !same(depth + 2));
        if row || cell {
            found = true;
            // A column goes as one, once the selection's part of it above is resolved too.
            let start = first.filter(|p| p.0.get(..depth) == Some(&tp.0)).and_then(|p| Some((*p.0.get(depth)?, *p.0.get(depth + 1)?)));
            let (r0, c0) = start.map_or((0, 0), |(r, c)| (r as usize, c as usize));
            let t = s.doc.table_mut(story, &tp)?;
            let more_above =
                !row && t.marked_column(r, c).is_some_and(|cells| cells.iter().any(|&(ri, ci)| ri < r && (ri > r0 || (ri == r0 && ci >= c0))));
            if more_above {
                at = tp;
                continue;
            }
            if !(row && t.resolve_row_mark(r, accept)) && cell {
                t.resolve_cell_mark(r, c, accept);
            }
            if t.rows.is_empty() {
                s.doc.remove_block(story, &tp)?;
            }
        }
        at = tp;
    }
    Ok(found)
}

/// Which of the changes at the start of a table cell a change is: the table's formatting, its
/// row's, the cell's, the cell's tracked merge or split, or the tracked insertion or deletion of
/// the row or the cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Table,
    Row,
    Cell,
    Merge,
    RowMark,
    CellMark,
}

/// The change Next / Previous Change selected when the selection alone can't say which one it is,
/// for the Accept or Reject that follows, while the selection stays where the navigation left it:
/// a style's (`style`; every one sits at the start of the document), or a table's, row's or
/// cell's (`scope`; they share the start of the cell, where tracked text may start too).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ReviewTarget {
    document: u64,
    sel: Selection,
    style: Option<String>,
    rev: u32,
    pub(crate) scope: Option<Scope>,
}

/// A tracked change, for navigation and the Reviewing Pane: its range, kind (`insert`,
/// `delete`, `format`), revision, for a formatting change the properties it set, and whether it
/// is a table's, row's or cell's (resolved with the cell, [`resolve_cell`]) or a style's (its id).
struct Change {
    a: Pos,
    b: Pos,
    kind: &'static str,
    rev: Option<u32>,
    props: Vec<Value>,
    scope: Option<Scope>,
    style: Option<String>,
}

impl Change {
    fn format(a: Pos, b: Pos, rev: u32, props: Vec<Value>) -> Change {
        Change { a, b, kind: "format", rev: Some(rev), props, scope: None, style: None }
    }
}

/// The tracked paragraph mark at the end of the paragraph at `path`, as a change range: from
/// the paragraph's end to the start of the next paragraph (or the end itself when none follows).
fn mark_change(s: &Session, story: StoryRef, path: &doc4me_doc::Path) -> Option<Change> {
    let p = s.doc.para(story, path)?;
    let kind = run_kind(&s.doc, p.mark.ins, p.mark.del);
    if kind.is_empty() {
        return None;
    }
    let a = Pos { story, path: path.clone(), off: p.len() };
    let b = if crate::cmd::has_next_para(s, story, path) {
        Pos { story, path: path.with_last(path.last().saturating_add(1)), off: 0 }
    } else {
        a.clone()
    };
    Some(Change { a, b, kind, rev: p.mark.ins.or(p.mark.del), props: Vec::new(), scope: None, style: None })
}

/// The kind of an insertion / deletion change: `insert`, `delete`, or for one end of a move
/// `moveTo` / `moveFrom`; empty when neither.
fn run_kind(doc: &doc4me_doc::Document, ins: Option<u32>, del: Option<u32>) -> &'static str {
    match (ins, del) {
        (Some(_), _) if doc.move_name(ins).is_some() => "moveTo",
        (Some(_), _) => "insert",
        (None, Some(_)) if doc.move_name(del).is_some() => "moveFrom",
        (None, Some(_)) => "delete",
        _ => "",
    }
}

/// The moves in the body, for balloons: where each end starts, its author, and whether it is
/// the source (`true`) or the destination.
pub fn move_changes(s: &Session) -> Vec<(Pos, String, bool)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for c in changes(s) {
        let from = match c.kind {
            "moveFrom" => true,
            "moveTo" => false,
            _ => continue,
        };
        let rev = c.rev.and_then(|r| s.doc.revisions.get(r as usize));
        let name = rev.and_then(|r| r.move_name.clone()).unwrap_or_default();
        // One balloon per end (an end runs on across paragraphs).
        if seen.insert((name, from)) {
            out.push((c.a, rev.map(|r| r.author.clone()).unwrap_or_default(), from));
        }
    }
    out
}

fn resolve_all_with(s: &mut Session, v: &Value, accept: bool) -> CmdResult {
    let r = resolve_all(s, accept)?;
    if p::bool(v, "stopTracking") == Some(true) {
        s.doc.settings.track_changes = false;
    }
    Ok(r)
}

/// Select the change `change` numbers in `review.changes`, when it is given.
fn select_numbered(s: &mut Session, v: &Value) -> Result<bool, CmdError> {
    let Some(n) = v.get("change").filter(|n| !n.is_null()) else { return Ok(false) };
    let list = changes(s);
    let c = n.as_u64().and_then(|n| list.get(usize::try_from(n).ok()?));
    let c = c.ok_or_else(|| CmdError::Params(format!("`change` is the place of a change in review.changes (it lists {})", list.len())))?;
    select_change(s, c);
    Ok(true)
}

/// Accept or Reject at the selection; with `next`, the next change is selected afterwards.
fn resolve_sel_with(s: &mut Session, v: &Value, accept: bool) -> CmdResult {
    select_numbered(s, v)?;
    resolve_sel(s, accept, p::bool(v, "next") == Some(true))
}

/// Inserting a note takes the caret into it. If resolving revisions removes its last
/// reference, put the caret at the anchor before remapping offsets and joining paragraphs.
/// When that anchor lies in another note that loses its last reference too (a note inserted
/// from inside a note), the caret goes on to that note's anchor, so it ends in a story that stays.
fn removed_note_anchor(s: &Session, resolution: Resolution<'_>) -> Option<Pos> {
    let mut note = s.sel.focus.story;
    let mut seen = Vec::new();
    let mut at = None;
    while let StoryRef::Part(id) = note {
        if seen.contains(&id) {
            break;
        }
        seen.push(id);
        let Some(anchor) = single_removed_note_anchor(s, id, resolution) else { break };
        note = anchor.story;
        at = Some(anchor);
    }
    at
}

/// The anchor of note `id` when resolving removes every reference to it from other shown stories.
/// The note's own number is not a reference from another story.
fn single_removed_note_anchor(s: &Session, id: u32, resolution: Resolution<'_>) -> Option<Pos> {
    let note = StoryRef::Part(id);
    if !matches!(s.doc.parts.get(&id)?.kind, PartKind::Footnote | PartKind::Endnote) {
        return None;
    }
    let mut anchor = None;
    for story in s.doc.shown_stories().into_iter().filter(|st| *st != note) {
        for path in s.doc.para_paths(story) {
            let para = s.doc.para(story, &path)?;
            let mut runs = para.run_ranges().peekable();
            for (off, obj) in para.objects_with_offsets() {
                if !matches!(obj, InlineObject::NoteRef { id: target, .. } if *target == id) {
                    continue;
                }
                while runs.next_if(|(range, _)| range.end <= off).is_some() {}
                let (_, props) = runs.peek()?;
                if !resolution.removes(props.ins.is_some(), props.del) {
                    return None;
                }
                anchor.get_or_insert_with(|| Pos::new(story, path.clone(), off));
            }
        }
    }
    anchor
}

fn resolve_all(s: &mut Session, accept: bool) -> CmdResult {
    let resolution = if accept { Resolution::AcceptAll } else { Resolution::Reject };
    if let Some(at) = removed_note_anchor(s, resolution) {
        s.sel = Selection::caret(at);
    }
    let mut offsets = [&s.sel.anchor, &s.sel.focus].map(|end| resolved_offset(s, end, resolution));
    s.sel.anchor.off = offsets[0];
    s.sel.focus.off = offsets[1];
    let stories: Vec<StoryRef> = std::iter::once(StoryRef::Body).chain(s.doc.parts.keys().map(|k| StoryRef::Part(*k))).collect();
    for st in stories {
        for path in s.doc.para_paths(st).into_iter().rev() {
            // A whole-paragraph mark that resolves to removal at the end of its container takes
            // the paragraph with it (there is no follower for `resolve_para` to join). A paragraph
            // followed by a table is not the end: removing it could make two tables adjacent.
            let is_last = s.doc.block(st, &path.with_last(path.last().saturating_add(1))).is_none();
            let trailing = is_last && s.doc.para(st, &path).is_some_and(|p| resolution.removes(p.mark.ins.is_some(), p.mark.del));
            let len = s.doc.para(st, &path).map(|p| p.len()).unwrap_or(0);
            let prefix_len = resolve_para(s, st, &path, (0, len), (true, true), resolution)?;
            if trailing && remove_trailing_para(s, st, &path)? {
                // Selection ends in the removed paragraph go to the end of the one before it;
                // keep that offset through any later remapping when earlier edits resolve.
                for (end, offset) in [&mut s.sel.anchor, &mut s.sel.focus].into_iter().zip(&mut offsets) {
                    if end.story == st && end.path == path {
                        *end = s.doc.clamp(&Pos { off: usize::MAX, ..end.clone() });
                        *offset = end.off;
                    }
                }
            }
            if let Some(prefix_len) = prefix_len {
                remap_after_middle_paragraph(s, st, &path, prefix_len, &mut offsets);
            }
        }
    }
    // Tables, rows, cells, sections.
    fmt_revisions::resolve_containers(&mut s.doc.body, accept, 0);
    for part in s.doc.parts.values_mut() {
        fmt_revisions::resolve_containers(&mut part.blocks, accept, 0);
    }
    fmt_revisions::resolve_section(&mut s.doc.last_section, accept);
    resolve_styles(s, accept);
    // The note separators are block lists of their own, not stories; they must not keep ids of
    // revisions that are about to be dropped.
    for sep in [&mut s.doc.footnote_separators, &mut s.doc.endnote_separators] {
        for blocks in [&mut sep.separator, &mut sep.continuation_separator, &mut sep.continuation_notice].into_iter().flatten() {
            resolve_loose_blocks(blocks, resolution)?;
        }
    }
    // A change that is still there (nested too deep, in a building block) keeps its author and date.
    super::kept_revisions::retain_referenced_revisions(&mut s.doc);
    s.clamp_selection();
    sel_result(s)
}

fn resolve_sel(s: &mut Session, accept: bool, next: bool) -> CmdResult {
    // The table's, row's or cell's change Next / Previous Change selected: that one, not the cell's
    // others nor tracked text that starts there too.
    let navigated = navigated_target(s);
    s.review_target = None;
    if let Some(t) = navigated
        && match (&t.style, t.scope) {
            (Some(style), _) => resolve_style_change(s, style, t.rev, accept),
            (None, Some(scope)) => resolve_scope(s, t.sel.anchor.story, &t.sel.anchor.path, scope, accept)?,
            (None, None) => false,
        }
    {
        return if next { select_next_unresolved(s) } else { sel_result(s) };
    }
    let (a, b) = s.sel.ordered();
    // Before the text's changes move the end: styles belong to the whole document, so only a
    // selection of all of it resolves theirs.
    let whole_body = a != b && a == s.doc.start_of(StoryRef::Body) && b == s.doc.end_of(StoryRef::Body);
    // A caret right before a tracked paragraph mark (and no tracked text around it): that mark.
    let mut caret_mark = None;
    // A caret in a paragraph whose own formatting changed (and no tracked text around it).
    let mut caret_props = None;
    let ranged = a != b;
    let (a, b) = if a == b {
        // The change at the caret: the run around it, else the paragraph mark right after it,
        // else the paragraph's formatting, else the table cell's.
        let found = s.doc.para_at(&a).and_then(|p| revision_span(p, a.off));
        let para_fmt = s.doc.para_at(&a).is_some_and(|p| p.props.fmt_change.is_some() || p.props.num_change.is_some());
        let mark_fmt = s.doc.para_at(&a).is_some_and(|p| a.off == p.len() && p.mark.fmt_change.is_some());
        match found {
            Some(r) => (Pos { off: r.start, ..a.clone() }, Pos { off: r.end, ..a }),
            None if mark_fmt || mark_change(s, a.story, &a.path).is_some_and(|m| m.a == a) => {
                caret_mark = Some(a.path.clone());
                (a.clone(), a)
            }
            None if para_fmt => {
                caret_props = Some(a.path.clone());
                (a.clone(), a)
            }
            None => {
                let formatted = resolve_cell(s, a.story, &a.path, accept)?;
                if resolve_marks(s, a.story, &a.path, None, Some(&a.path), accept)? || formatted {
                    s.clamp_selection();
                    return if next { select_next_unresolved(s) } else { sel_result(s) };
                }
                return nav_change(s, 1);
            }
        }
    } else {
        (a, b)
    };
    // Selected cells: what is in them alone, all of each cell, its last paragraph mark too.
    let cells = if ranged { crate::cmd::table::selected_cell_texts(s) } else { None };
    let paths = if cells.is_some() { s.selected_paragraph_paths() } else { s.doc.paths_between(&a, &b) };
    // Moves with an end in the range: their other ends go with them.
    let mut moves = std::collections::BTreeSet::new();
    let mut move_revisions = std::collections::BTreeSet::new();
    for (a, b) in cells.as_deref().unwrap_or(&[(a.clone(), b.clone())]) {
        let (names, revisions) = crate::cmd::moves::selected_moves(s, a, b, caret_mark.as_ref());
        moves.extend(names);
        move_revisions.extend(revisions);
    }
    let resolution = if accept { Resolution::AcceptSelection(&move_revisions) } else { Resolution::Reject };
    for (k, path) in paths.iter().enumerate().rev() {
        let path = path.clone();
        let len = s.doc.para(a.story, &path).map(|p| p.len()).unwrap_or(0);
        let from = if path == a.path { a.off } else { 0 };
        let to = if path == b.path { b.off } else { len };
        // A paragraph's mark is in the selection when the selection goes on past it.
        let mark = cells.is_some() || path != b.path || caret_mark.as_ref() == Some(&path);
        let props = (ranged && (cells.is_some() || path != b.path || to > from)) || caret_props.as_ref() == Some(&path);
        let _ = resolve_para(s, a.story, &path, (from, to), (mark, props), resolution)?;
        if ranged {
            resolve_cell(s, a.story, &path, accept)?;
            resolve_marks(s, a.story, &path, k.checked_sub(1).and_then(|k| paths.get(k)), paths.first(), accept)?;
        }
    }
    crate::cmd::moves::resolve(s, &moves, accept)?;
    if whole_body {
        resolve_styles(s, accept);
    }
    s.sel = Selection::caret(a);
    s.clamp_selection();
    if next { select_next_unresolved(s) } else { sel_result(s) }
}

/// The span of the tracked change around `off` in `p`: its run, joined across the comment anchors
/// that split one revision's text into several runs.
fn revision_span(p: &Paragraph, off: usize) -> Option<std::ops::Range<usize>> {
    let runs: Vec<_> = p.run_ranges().collect();
    let i = runs.iter().position(|(r, c)| r.start <= off && off <= r.end && (c.ins.is_some() || c.del.is_some() || c.fmt_change.is_some()))?;
    let (mut start, mut end) = (runs[i].0.start, runs[i].0.end);
    let key = (runs[i].1.ins, runs[i].1.del);
    if key == (None, None) {
        return Some(start..end);
    }
    // Comment anchors split a revision's text into several runs; the revision goes on past them.
    let is_anchor = |k: usize| matches!(p.object_at(runs[k].0.start), Some(InlineObject::CommentStart { .. } | InlineObject::CommentEnd { .. }));
    let same = |k: usize| (runs[k].1.ins, runs[k].1.del) == key;
    let mut k = i;
    while k > 0 {
        if same(k - 1) {
            k -= 1;
        } else if is_anchor(k - 1) && k > 1 && same(k - 2) {
            k -= 2;
        } else {
            break;
        }
        start = runs[k].0.start;
    }
    let mut k = i;
    while k + 1 < runs.len() {
        if same(k + 1) {
            k += 1;
        } else if is_anchor(k + 1) && k + 2 < runs.len() && same(k + 2) {
            k += 2;
        } else {
            break;
        }
        end = runs[k].0.end;
    }
    Some(start..end)
}

/// Accept or reject every style's tracked changes.
fn resolve_styles(s: &mut Session, accept: bool) {
    if s.doc.styles.has_changes() {
        let sheet = std::sync::Arc::make_mut(&mut s.doc.styles);
        for st in &mut sheet.styles {
            fmt_revisions::resolve_style(st, None, accept);
        }
        sheet.follow_base_lists();
    }
}

/// Accept or reject revision `rev` of the style `id` alone. Returns whether it was still there.
fn resolve_style_change(s: &mut Session, id: &str, rev: u32, accept: bool) -> bool {
    let has = |st: &doc4me_doc::styles::Style| {
        st.para_change.as_ref().is_some_and(|c| c.rev == rev) || st.chr_change.as_ref().is_some_and(|c| c.rev == rev)
    };
    if !s.doc.styles.get(id).is_some_and(has) {
        return false;
    }
    let sheet = std::sync::Arc::make_mut(&mut s.doc.styles);
    if let Some(st) = sheet.get_mut(id) {
        fmt_revisions::resolve_style(st, Some(rev), accept);
    }
    sheet.follow_base_lists();
    true
}

/// Accept or reject the one table, row or cell change `scope` of the table cell `path` is in.
/// Returns whether it was still there.
fn resolve_scope(s: &mut Session, story: StoryRef, path: &doc4me_doc::Path, scope: Scope, accept: bool) -> Result<bool, CmdError> {
    let Some((tp, r, c)) = path.cell() else { return Ok(false) };
    let Some(t) = s.doc.table(story, &tp) else { return Ok(false) };
    let cell = t.rows.get(r).and_then(|x| x.cells.get(c));
    let there = match scope {
        Scope::Table => t.props.fmt_change.is_some(),
        Scope::Row => t.rows.get(r).is_some_and(row_changed),
        Scope::Cell => cell.is_some_and(|x| x.props.fmt_change.is_some()),
        Scope::Merge => cell.is_some_and(|x| x.props.merge_change.is_some()),
        Scope::RowMark => t.rows.get(r).is_some_and(|x| x.props.ins.is_some() || x.props.del.is_some()),
        Scope::CellMark => cell.is_some_and(|x| x.props.ins.is_some() || x.props.del.is_some()),
    };
    if !there {
        return Ok(false);
    }
    let t = s.doc.table_mut(story, &tp)?;
    match scope {
        Scope::Table => fmt_revisions::resolve_table(t, accept),
        Scope::Row => {
            if let Some(row) = t.rows.get_mut(r) {
                fmt_revisions::resolve_row(row, accept);
            }
        }
        Scope::Cell => {
            if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                fmt_revisions::resolve_cell(cell, accept);
            }
        }
        Scope::Merge => {
            if let Some(cell) = t.rows.get_mut(r).and_then(|x| x.cells.get_mut(c)) {
                cell.props.merge_change = None;
            }
        }
        Scope::RowMark => {
            t.resolve_row_mark(r, accept);
        }
        Scope::CellMark => {
            t.resolve_cell_mark(r, c, accept);
        }
    }
    if t.rows.is_empty() {
        s.doc.remove_block(story, &tp)?;
    }
    s.clamp_selection();
    Ok(true)
}

/// The navigated table, row or cell change, when the selection is still the one navigation made.
fn navigated_target(s: &Session) -> Option<ReviewTarget> {
    s.review_target.clone().filter(|t| t.document == s.document_id() && t.sel == s.sel)
}

fn changes(s: &Session) -> Vec<Change> {
    let mut out: Vec<Change> = Vec::new();
    let mk = |path: &doc4me_doc::Path, off| Pos { story: StoryRef::Body, path: path.clone(), off };
    // The styles' changes sit at the start of the document.
    let start = s.doc.start_of(StoryRef::Body);
    for st in s.doc.styles.styles.iter().filter(|st| st.has_changes()) {
        for (rev, props) in fmt_revisions::style_diffs(st) {
            out.push(Change { style: Some(st.id.clone()), ..Change::format(start.clone(), start.clone(), rev, props) });
        }
    }
    for path in s.doc.para_paths(StoryRef::Body) {
        let Some(p) = s.doc.para(StoryRef::Body, &path) else { continue };
        // A table's, row's and cell's changes sit at the start of the cell's first paragraph.
        // At the cell's first paragraph of its own: after a nested table that starts the cell, say.
        if let Some((tp, r, c)) = path.cell()
            && let Some(t) = s.doc.table(StoryRef::Body, &tp)
            && let Some(cell) = t.rows.get(r).and_then(|x| x.cells.get(c))
            && cell.blocks.iter().position(|b| b.as_para().is_some()) == Some(path.last())
        {
            let row = t.rows.get(r);
            let cell = Some(cell);
            let found = [
                (r == 0 && c == 0)
                    .then(|| t.props.fmt_change.as_ref().map(|ch| (Scope::Table, ch.rev, fmt_revisions::table_diff(&t.props))))
                    .flatten(),
                (c == 0)
                    .then(|| row.and_then(|x| x.props.fmt_change.as_ref().map(|ch| (Scope::Row, ch.rev, fmt_revisions::row_diff(&x.props)))))
                    .flatten(),
                cell.and_then(|x| x.props.fmt_change.as_ref().map(|ch| (Scope::Cell, ch.rev, fmt_revisions::cell_diff(&x.props)))),
            ];
            // The tracked insertion or deletion of the row, at its first cell, and of the cell.
            let marks = [
                (c == 0).then(|| row.map(|x| (Scope::RowMark, x.props.ins, x.props.del))).flatten(),
                cell.map(|x| (Scope::CellMark, x.props.ins, x.props.del)),
            ];
            for (scope, ins, del) in marks.into_iter().flatten() {
                let kind = match (scope, ins, del) {
                    (Scope::RowMark, _, Some(_)) => "rowDelete",
                    (Scope::RowMark, Some(_), _) => "rowInsert",
                    (_, _, Some(_)) => "cellDelete",
                    (_, Some(_), _) => "cellInsert",
                    _ => continue,
                };
                let at = mk(&path, 0);
                out.push(Change { a: at.clone(), b: at, kind, rev: del.or(ins), props: Vec::new(), scope: Some(scope), style: None });
            }
            for (scope, rev, props) in found.into_iter().flatten() {
                out.push(Change { scope: Some(scope), ..Change::format(mk(&path, 0), mk(&path, 0), rev, props) });
            }
            // A cell that is in a merge after the change was merged, else it was split.
            if let Some(m) = cell.and_then(|x| x.props.merge_change) {
                let kind = if m.v_merge.is_some() { "cellMerge" } else { "cellSplit" };
                let at = mk(&path, 0);
                out.push(Change { a: at.clone(), b: at, kind, rev: Some(m.rev), props: Vec::new(), scope: Some(Scope::Merge), style: None });
            }
        }
        if let Some(ch) = &p.props.fmt_change {
            out.push(Change::format(mk(&path, 0), mk(&path, p.len()), ch.rev, fmt_revisions::para_diff(&p.props)));
        }
        for (r, c) in p.run_ranges() {
            let kind = run_kind(&s.doc, c.ins, c.del);
            if !kind.is_empty() {
                out.push(Change {
                    a: mk(&path, r.start),
                    b: mk(&path, r.end),
                    kind,
                    rev: c.ins.or(c.del),
                    props: Vec::new(),
                    scope: None,
                    style: None,
                });
            }
            let Some(ch) = &c.fmt_change else { continue };
            let props = fmt_revisions::char_diff(c);
            // Neighbouring runs changed the same way by the same revision are one change.
            if let Some(last) = out
                .last_mut()
                .filter(|l| l.kind == "format" && l.scope.is_none() && l.rev == Some(ch.rev) && l.b == mk(&path, r.start) && l.props == props)
            {
                last.b = mk(&path, r.end);
            } else {
                out.push(Change::format(mk(&path, r.start), mk(&path, r.end), ch.rev, props));
            }
        }
        if let Some(ch) = &p.mark.fmt_change {
            let end = mk(&path, p.len());
            out.push(Change::format(end.clone(), end, ch.rev, fmt_revisions::char_diff(&p.mark)));
        }
        out.extend(mark_change(s, StoryRef::Body, &path));
        if let Some(ch) = p.section.as_ref().and_then(|x| x.fmt_change.as_ref().map(|ch| (ch.rev, x))) {
            let end = mk(&path, p.len());
            out.push(Change::format(end.clone(), end, ch.0, fmt_revisions::section_diff(ch.1)));
        }
    }
    if let Some(ch) = &s.doc.last_section.fmt_change {
        let end = s.doc.end_of(StoryRef::Body);
        out.push(Change::format(end.clone(), end, ch.rev, fmt_revisions::section_diff(&s.doc.last_section)));
    }
    out
}

/// The formatting changes in the body, for balloons: (position, author, properties set).
pub fn format_changes(s: &Session) -> Vec<(Pos, String, Vec<Value>)> {
    changes(s)
        .into_iter()
        .filter(|c| c.kind == "format")
        .map(|c| {
            let author = c.rev.and_then(|r| s.doc.revisions.get(r as usize)).map(|r| r.author.clone()).unwrap_or_default();
            // A style's change says which style it is.
            let style = c.style.as_deref().and_then(|id| s.doc.styles.get(id)).map(|st| json!({"prop": "style", "value": st.name}));
            (c.a, author, style.into_iter().chain(c.props).collect())
        })
        .collect()
}

/// Whether the document has any tracked formatting change (cheap: stops at the first).
pub fn has_format_changes(doc: &doc4me_doc::Document) -> bool {
    if doc.last_section.fmt_change.is_some() || doc.styles.has_changes() {
        return true;
    }
    doc.para_paths(StoryRef::Body).iter().any(|path| {
        doc.para(StoryRef::Body, path).is_some_and(|p| {
            p.props.fmt_change.is_some()
                || p.mark.fmt_change.is_some()
                || p.runs.iter().any(|r| r.props.fmt_change.is_some())
                || p.section.as_ref().is_some_and(|x| x.fmt_change.is_some())
                || path.cell().and_then(|(tp, r, c)| doc.table(StoryRef::Body, &tp).map(|t| (t, r, c))).is_some_and(|(t, r, c)| {
                    t.props.fmt_change.is_some()
                        || t.rows.get(r).is_some_and(|x| x.props.fmt_change.is_some() || x.cells.get(c).is_some_and(|x| x.props.fmt_change.is_some()))
                })
        })
    })
}

/// A tracked deletion in the body shown in a balloon (Show revisions in balloons).
#[derive(Clone, Debug, PartialEq)]
pub struct DeletionBalloon {
    /// Where the deleted text was: the balloon's anchor.
    pub at: Pos,
    pub author: String,
    /// The deleted text, a deleted paragraph mark as ¶, shortened to [`DELETION_TEXT_CHARS`].
    pub text: String,
}

/// At most this many characters of deleted text show in a balloon (a deleted page shows its start).
pub const DELETION_TEXT_CHARS: usize = 200;
/// At most this many deletion balloons (a document of many small deletions can't flood the area).
const MAX_DELETION_BALLOONS: usize = 500;

/// The tracked deletions in the body, for balloons, in document order. Deleted text running on
/// across runs, revisions and paragraph marks by the same author is one balloon. The source of a
/// move is left out: it has its "Moved from" balloon ([`move_changes`]).
pub fn deletion_balloons(s: &Session) -> Vec<DeletionBalloon> {
    let doc = &s.doc;
    let author = |rev: u32| doc.revisions.get(rev as usize).map(|r| r.author.clone()).unwrap_or_default();
    let mk = |path: &doc4me_doc::Path, off| Pos { story: StoryRef::Body, path: path.clone(), off };
    let mut out = Vec::new();
    for path in doc.para_paths(StoryRef::Body) {
        let Some(p) = doc.para(StoryRef::Body, &path) else { continue };
        for (r, c) in p.run_ranges() {
            // Inserted and then deleted text is a deletion (it's drawn and left out as one).
            let Some(rev) = plain_deletion(doc, c.del) else { continue };
            push_deletion(&mut out, mk(&path, r.start), mk(&path, r.end), author(rev), p.text.get(r).unwrap_or(""));
        }
        if let Some(rev) = plain_deletion(doc, p.mark.del) {
            let at = mk(&path, p.len());
            let next = path.with_last(path.last().saturating_add(1));
            let end = if super::has_next_para(s, StoryRef::Body, &path) { mk(&next, 0) } else { at.clone() };
            push_deletion(&mut out, at, end, author(rev), "¶");
        }
    }
    out.into_iter().map(|(d, _, _)| d).collect()
}

/// Add `author`'s deleted `text` (from `at` to `end`) to `out`: to the last balloon when that
/// deletion ends at `at` and is theirs, else as a new one. Each balloon carries where its deletion
/// ends and how many characters its text has.
fn push_deletion(out: &mut Vec<(DeletionBalloon, Pos, usize)>, at: Pos, end: Pos, author: String, text: &str) {
    let joins = out.last().is_some_and(|(d, e, _)| *e == at && d.author == author);
    if !joins {
        if out.len() >= MAX_DELETION_BALLOONS {
            return;
        }
        out.push((DeletionBalloon { at, author, text: String::new() }, end.clone(), 0));
    }
    let Some((d, e, chars)) = out.last_mut() else { return };
    *e = end;
    for c in text.chars() {
        if *chars > DELETION_TEXT_CHARS {
            break;
        }
        let c = match c {
            // Pictures, fields and other objects show no text of their own.
            doc4me_doc::para::OBJ => continue,
            '\t' | doc4me_doc::para::LINE_BREAK | doc4me_doc::para::PAGE_BREAK | doc4me_doc::para::COLUMN_BREAK => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        *chars += 1;
        d.text.push(if *chars > DELETION_TEXT_CHARS { '…' } else { c });
    }
}

/// A deletion revision that is not the source of a move (`w:moveFrom` is a deletion revision
/// with a move name).
fn plain_deletion(doc: &doc4me_doc::Document, del: Option<u32>) -> Option<u32> {
    del.filter(|_| doc.move_name(del).is_none())
}

/// Whether the body has any tracked deletion other than a move's source (cheap: stops at the
/// first).
pub fn has_deletions(doc: &doc4me_doc::Document) -> bool {
    doc.para_paths(StoryRef::Body).iter().any(|path| {
        doc.para(StoryRef::Body, path)
            .is_some_and(|p| plain_deletion(doc, p.mark.del).is_some() || p.runs.iter().any(|r| plain_deletion(doc, r.props.del).is_some()))
    })
}

fn nav_change(s: &mut Session, dir: i32) -> CmdResult {
    let list = changes(s);
    let caret = s.sel.ordered();
    // From a navigated table change, the one next to it in the list (they share their anchor).
    let at = navigated_target(s).and_then(|t| list.iter().position(|c| is_target(c, &t)));
    let t = match at {
        Some(i) if dir > 0 && i + 1 < list.len() => list.get(i + 1),
        Some(i) if dir < 0 && i > 0 => list.get(i - 1),
        _ if dir > 0 => list.iter().find(|c| c.a >= caret.1 && (c.a > caret.0 || c.b > caret.1)).or(list.first()),
        _ => list.iter().rev().find(|c| c.b <= caret.0 && (c.b < caret.1 || c.a < caret.0)).or(list.last()),
    };
    if let Some(c) = t {
        select_change(s, c);
    }
    sel_result(s)
}

/// After a change at the caret is resolved: select the first change from the caret on, including
/// one that starts and ends there (an empty paragraph's, a paragraph mark's or a table's
/// formatting), else the first change in the document.
fn select_next_unresolved(s: &mut Session) -> CmdResult {
    let list = changes(s);
    let caret = s.sel.ordered().0;
    if let Some(c) = list.iter().find(|c| c.a >= caret).or(list.first()) {
        select_change(s, c);
    }
    sel_result(s)
}

/// Select change `c` and remember which style, table, row or cell change it is, if it is one.
fn select_change(s: &mut Session, c: &Change) {
    s.sel = Selection { anchor: c.a.clone(), focus: c.b.clone() };
    s.review_target = c.rev.filter(|_| c.style.is_some() || c.scope.is_some()).map(|rev| ReviewTarget {
        document: s.document_id(),
        sel: s.sel.clone(),
        style: c.style.clone(),
        rev,
        scope: c.scope,
    });
}

/// Whether `c` is the change target `t` names.
fn is_target(c: &Change, t: &ReviewTarget) -> bool {
    c.rev == Some(t.rev) && c.style == t.style && c.scope == t.scope && c.a == t.sel.anchor
}

fn list_changes(s: &mut Session, _: &Value) -> CmdResult {
    let list = changes(s);
    Ok(Value::Array(
        list.iter()
            .map(|c| {
                let rev = c.rev.and_then(|r| s.doc.revisions.get(r as usize));
                let mut v = json!({
                    "kind": c.kind, "start": pos_json(&c.a), "end": pos_json(&c.b),
                    "text": s.doc.copy_range(&c.a, &c.b).plain_text(),
                    "author": rev.map(|r| r.author.clone()), "date": rev.map(|r| r.date.clone()),
                });
                if c.kind == "format" {
                    v["description"] = json!(fmt_revisions::describe(&c.props));
                    v["props"] = json!(c.props);
                }
                if let Some(st) = c.style.as_deref().and_then(|id| s.doc.styles.get(id)) {
                    v["style"] = json!(st.id);
                    v["styleName"] = json!(st.name);
                }
                match c.kind {
                    "cellMerge" => v["description"] = json!("Merged cells"),
                    "cellSplit" => v["description"] = json!("Split cells"),
                    "rowInsert" => v["description"] = json!("Inserted row"),
                    "rowDelete" => v["description"] = json!("Deleted row"),
                    "cellInsert" => v["description"] = json!("Inserted cell"),
                    "cellDelete" => v["description"] = json!("Deleted cell"),
                    _ => {}
                }
                // One end of a move: its name links it with the other end.
                if let Some(name) = rev.and_then(|r| r.move_name.as_deref()).filter(|_| c.kind.starts_with("move")) {
                    v["move"] = json!(name);
                    v["description"] = json!(if c.kind == "moveFrom" { "Moved from" } else { "Moved to" });
                }
                v
            })
            .collect(),
    ))
}

fn word_count(s: &mut Session, v: &Value) -> CmdResult {
    if let Some(b) = p::bool(v, "includeTextBoxes") {
        s.prefs.count_notes = b;
    }
    let stories = if s.prefs.count_notes { s.doc.counted_stories() } else { vec![StoryRef::Body] };
    // A selected picture, shape or text box isn't a text selection: count the document.
    let whole = s.sel.is_collapsed() || super::objects::object_selection(s).is_some();
    let text = if whole { stories.iter().map(|st| s.doc.plain_text(*st)).collect::<Vec<_>>().join("\n") } else { s.selected_text() };
    let words = if whole { stories.iter().map(|st| s.doc.story_word_count(*st)).sum() } else { doc4me_doc::count_words(&text) };
    let chars = text.chars().filter(|c| *c != '\n').count();
    let chars_no_spaces = text.chars().filter(|c| !c.is_whitespace()).count();
    let paragraphs = text.split('\n').filter(|l| !l.trim().is_empty()).count();
    let lines: usize = {
        let l = s.layout();
        l.pages
            .iter()
            .flat_map(|p| p.items.iter())
            .map(|it| {
                if let doc4me_layout::Placed::Lines { l0, l1, story, .. } = it
                    && stories.contains(story)
                {
                    l1 - l0
                } else {
                    0
                }
            })
            .sum()
    };
    let pages = s.layout().pages.len();
    Ok(json!({
        "pages": pages, "words": words, "characters": chars_no_spaces, "charactersWithSpaces": chars, "paragraphs": paragraphs, "lines": lines,
        "includeTextBoxes": s.prefs.count_notes,
    }))
}

/// Issues (spelling + grammar) in one paragraph as positions, each in its run's language and
/// skipping text left unchecked — the same issues the layout underlines.
fn para_issues(s: &Session, story: StoryRef, path: &doc4me_doc::Path) -> Vec<(Pos, Pos, doc4me_proof::Issue)> {
    let Some(p) = s.doc.para(story, path) else { return Vec::new() };
    let runs = doc4me_layout::para::proof_runs(&s.doc, p, None);
    let list_item = p.props.numbering.or_else(|| s.doc.styles.resolve_para(&p.props).numbering).is_some_and(|n| n.num != 0);
    doc4me_layout::para::paragraph_issues(p, &runs, &s.prefs.spelling(), true, list_item)
        .into_iter()
        .map(|i| (Pos { story, path: path.clone(), off: i.start }, Pos { story, path: path.clone(), off: i.end }, i))
        .collect()
}

/// The issue under a position.
fn issue_at(s: &Session, at: &Pos) -> Option<(Pos, Pos, doc4me_proof::Issue)> {
    para_issues(s, at.story, &at.path).into_iter().find(|(a, b, _)| a.off <= at.off && at.off <= b.off)
}

/// Whether the caret is in a word that spelling or grammar marks.
pub fn on_issue(s: &Session) -> bool {
    issue_here(s).is_some()
}

/// The issue proofing acts on: the one the selection covers exactly (F7 selects it), which can
/// lie inside another ("sentense sentense": each word's spelling, and the repeated word), else the
/// one at the caret.
fn issue_here(s: &Session) -> Option<(Pos, Pos, doc4me_proof::Issue)> {
    let (a, b) = s.sel.ordered();
    if a != b
        && a.path == b.path
        && let Some(found) = para_issues(s, a.story, &a.path).into_iter().find(|(x, y, _)| *x == a && *y == b)
    {
        return Some(found);
    }
    issue_at(s, &s.sel.focus)
}

fn issue_json(s: &Session, a: &Pos, b: &Pos, i: &doc4me_proof::Issue) -> Value {
    let word = s.doc.para_at(a).and_then(|p| p.text.get(a.off..b.off)).unwrap_or("").to_string();
    let sugg = if i.kind == doc4me_proof::IssueKind::Spelling { doc4me_proof::suggest_in(&word, 6, i.lang) } else { i.suggestions.clone() };
    json!({
        "start": pos_json(a), "end": pos_json(b), "text": word,
        "kind": if i.kind == doc4me_proof::IssueKind::Spelling { "spelling" } else { "grammar" },
        "message": i.message, "suggestions": sugg, "lang": i.lang.code(),
    })
}

/// F7: select the next issue after the caret and return it with suggestions.
fn next_issue(s: &mut Session, v: &Value) -> CmdResult {
    let wrap = p::bool(v, "wrap").unwrap_or(true);
    let caret = s.sel.ordered().1;
    let story = caret.story;
    let paths = s.doc.para_paths(story);
    let start = paths.iter().position(|p| *p == caret.path).unwrap_or(0);
    // From the caret to the end of the story, then (wrapping) from its start back to the caret.
    // Without wrapping a check ends, so Ignore Once can finish a story.
    let ahead = paths.iter().skip(start).map(|p| (p, false));
    let back = paths.iter().take(if wrap { start.saturating_add(1) } else { 0 }).map(|p| (p, true));
    for (path, before) in ahead.chain(back) {
        for (a, b, i) in para_issues(s, story, path) {
            if *path == caret.path && (a.off < caret.off) != before {
                continue;
            }
            let r = issue_json(s, &a, &b, &i);
            s.sel = Selection { anchor: a, focus: b };
            return Ok(r);
        }
    }
    s.status = "The spelling and grammar check is complete.".into();
    Ok(json!({"done": true}))
}

fn all_issues(s: &mut Session, _: &Value) -> CmdResult {
    let mut out = Vec::new();
    for path in s.doc.para_paths(StoryRef::Body) {
        for (a, b, i) in para_issues(s, StoryRef::Body, &path) {
            out.push(issue_json(s, &a, &b, &i));
            if out.len() >= 500 {
                return Ok(Value::Array(out));
            }
        }
    }
    Ok(Value::Array(out))
}

fn suggestions(s: &mut Session, v: &Value) -> CmdResult {
    let found = match v.get("pos").and_then(super::parse_pos) {
        Some(at) => issue_at(s, &at),
        None => issue_here(s),
    };
    match found {
        Some((a, b, i)) => Ok(issue_json(s, &a, &b, &i)),
        None => Ok(Value::Null),
    }
}

/// The word at the caret that the thesaurus looks up and a chosen synonym replaces: the word unit
/// without the spaces after it or the quotes around it, so `‘good’` is `good`, and its quotes stay
/// when it is replaced; an apostrophe inside a word (`don’t`) is kept.
pub fn thesaurus_word(s: &Session, at: &Pos) -> Option<(Pos, Pos)> {
    let p = s.doc.para_at(at)?;
    let (a, b) = p.word_at(at.off);
    let w = p.text.get(a..b)?;
    let edge = |c: char| c.is_whitespace() || matches!(c, '’' | '‘' | '\'');
    let start = a + (w.len() - w.trim_start_matches(edge).len());
    let end = (a + w.trim_end_matches(edge).len()).max(start);
    Some((Pos { off: start, ..at.clone() }, Pos { off: end, ..at.clone() }))
}

/// A tiny built-in thesaurus of common words (our own list).
fn thesaurus(s: &mut Session, v: &Value) -> CmdResult {
    const T: &[(&str, &[&str])] = &[
        ("good", &["fine", "excellent", "decent", "solid", "worthy"]),
        ("bad", &["poor", "inferior", "faulty", "unpleasant"]),
        ("big", &["large", "huge", "sizable", "vast", "major"]),
        ("small", &["little", "tiny", "compact", "minor", "modest"]),
        ("fast", &["quick", "rapid", "swift", "speedy"]),
        ("slow", &["unhurried", "gradual", "leisurely", "sluggish"]),
        ("happy", &["glad", "cheerful", "content", "joyful", "pleased"]),
        ("sad", &["unhappy", "sorrowful", "downcast", "gloomy"]),
        ("important", &["significant", "key", "vital", "essential", "major"]),
        ("show", &["display", "reveal", "present", "demonstrate"]),
        ("make", &["create", "build", "produce", "craft", "form"]),
        ("use", &["employ", "apply", "utilize", "operate"]),
        ("help", &["assist", "aid", "support", "serve"]),
        ("start", &["begin", "launch", "open", "initiate"]),
        ("end", &["finish", "close", "conclude", "stop"]),
        ("say", &["state", "tell", "remark", "mention"]),
        ("think", &["believe", "consider", "reckon", "suppose"]),
        ("new", &["fresh", "novel", "recent", "modern"]),
        ("old", &["aged", "former", "ancient", "vintage"]),
        ("beautiful", &["lovely", "attractive", "gorgeous", "stunning"]),
        ("easy", &["simple", "effortless", "straightforward"]),
        ("hard", &["difficult", "tough", "demanding", "firm"]),
        ("work", &["labor", "effort", "job", "task", "operate"]),
        ("idea", &["concept", "notion", "thought", "plan"]),
        ("change", &["alter", "modify", "adjust", "shift"]),
        ("great", &["excellent", "superb", "terrific", "considerable"]),
        ("very", &["extremely", "highly", "truly", "really"]),
        ("shared", &["common", "joint", "communal", "mutual"]),
        ("community", &["group", "society", "collective", "circle"]),
    ];
    let word = match p::str(v, "word") {
        Some(w) => w.to_lowercase(),
        None => {
            let (a, b) = thesaurus_word(s, &s.sel.focus).ok_or_else(|| CmdError::Failed("no word".into()))?;
            s.doc.para_at(&a).and_then(|p| p.text.get(a.off..b.off)).unwrap_or("").to_lowercase()
        }
    };
    let syn = T.iter().find(|(w, _)| *w == word).map(|(_, l)| l.to_vec()).unwrap_or_default();
    Ok(json!({"word": word, "synonyms": syn}))
}

/// Track Changes Options: change the fields given, return them all. A per-user preference.
fn tracking_options(s: &mut Session, v: &Value) -> CmdResult {
    use doc4me_doc::Rgb;
    use doc4me_layout::display::{BalloonMode, ChangeBar, CommentDisplay, DeleteMark, InsertMark};
    let mut m = s.prefs.markup.clone();
    let color = |k: &str, auto: &str, cur: Option<Rgb>| -> Result<Option<Rgb>, CmdError> {
        match p::str(v, k) {
            None => Ok(cur),
            Some(c) if c == auto => Ok(None),
            Some(c) => Rgb::parse(c).map(Some).ok_or_else(|| CmdError::Params(format!("`{k}`: \"{auto}\" or RRGGBB"))),
        }
    };
    let pick = |k: &str| p::str(v, k);
    for (k, f) in [
        ("comments", &mut m.comments),
        ("ink", &mut m.ink),
        ("insertionsDeletions", &mut m.insertions_deletions),
        ("formatting", &mut m.formatting),
        ("trackFormatting", &mut m.track_formatting),
    ] {
        if let Some(b) = p::bool(v, k) {
            *f = b;
        }
    }
    if let Some(x) = pick("balloons") {
        m.balloons = BalloonMode::parse(x).ok_or_else(|| CmdError::Params("`balloons`: revisions|inline|commentsAndFormatting".into()))?;
    }
    if let Some(x) = pick("commentDisplay") {
        m.comment_display = CommentDisplay::parse(x).ok_or_else(|| CmdError::Params("`commentDisplay`: margin|selected".into()))?;
    }
    if let Some(x) = pick("moveFromMark") {
        m.move_from_mark = DeleteMark::parse(x).ok_or_else(|| CmdError::Params("unknown `moveFromMark`".into()))?;
    }
    if let Some(x) = pick("moveToMark") {
        m.move_to_mark = InsertMark::parse(x).ok_or_else(|| CmdError::Params("unknown `moveToMark`".into()))?;
    }
    if let Some(x) = pick("insertMark") {
        m.insert_mark = InsertMark::parse(x).ok_or_else(|| CmdError::Params("unknown `insertMark`".into()))?;
    }
    if let Some(x) = pick("deleteMark") {
        m.delete_mark = DeleteMark::parse(x).ok_or_else(|| CmdError::Params("unknown `deleteMark`".into()))?;
    }
    if let Some(x) = pick("changedLines") {
        m.changed_lines = ChangeBar::parse(x).ok_or_else(|| CmdError::Params("unknown `changedLines`".into()))?;
    }
    m.insert_color = color("insertColor", "byAuthor", m.insert_color)?;
    m.delete_color = color("deleteColor", "byAuthor", m.delete_color)?;
    m.changed_lines_color = color("changedLinesColor", "auto", m.changed_lines_color)?;
    m.move_from_color = color("moveFromColor", "byAuthor", m.move_from_color)?;
    m.move_to_color = color("moveToColor", "byAuthor", m.move_to_color)?;
    // Track moves is the document's (`w:doNotTrackMoves`), so changing it is an undo step; the
    // command is pure, so it records the step itself, once every parameter has been accepted.
    // The other options are the user's own, so the command stays available under Restrict
    // Editing; this one edits the document, so it passes the same check as an edit and isn't
    // limited to an exception.
    if let Some(b) = p::bool(v, "trackMoves")
        && b != s.doc.settings.track_moves
    {
        if super::protect::check_before(s, "review.trackingOptions", &json!({}))? {
            return Err(CmdError::Disabled(
                "review.trackingOptions: the document is protected; stop protection to change whether moves are tracked".into(),
            ));
        }
        s.checkpoint("Track Changes Options");
        s.doc.settings.track_moves = b;
        s.touch();
    }
    if m != s.prefs.markup {
        s.prefs.markup = m;
        // Hidden deletions leave the layout.
        s.relayout();
    }
    let mut out = tracking_json(&s.prefs.markup);
    out["trackMoves"] = json!(s.doc.settings.track_moves);
    Ok(out)
}

/// The Track Changes Options as `review.trackingOptions` takes them.
pub fn tracking_json(m: &doc4me_layout::display::MarkupOptions) -> Value {
    let hex = |c: Option<doc4me_doc::Rgb>, auto: &str| c.map(|c| c.hex()).unwrap_or_else(|| auto.to_string());
    json!({
        "comments": m.comments,
        "ink": m.ink,
        "insertionsDeletions": m.insertions_deletions,
        "formatting": m.formatting,
        "balloons": m.balloons.name(),
        "insertMark": m.insert_mark.name(),
        "insertColor": hex(m.insert_color, "byAuthor"),
        "deleteMark": m.delete_mark.name(),
        "deleteColor": hex(m.delete_color, "byAuthor"),
        "changedLines": m.changed_lines.name(),
        "changedLinesColor": hex(m.changed_lines_color, "auto"),
        "trackFormatting": m.track_formatting,
        "commentDisplay": m.comment_display.name(),
        "moveFromMark": m.move_from_mark.name(),
        "moveFromColor": hex(m.move_from_color, "byAuthor"),
        "moveToMark": m.move_to_mark.name(),
        "moveToColor": hex(m.move_to_color, "byAuthor"),
    })
}

#[cfg(test)]
mod tests {
    use doc4me_doc::Document;
    use doc4me_layout::display::{DisplayOptions, Draw, page_display};
    use serde_json::json;

    use crate::Session;

    /// What the first page draws with the session's Track Changes Options.
    fn draws(s: &mut Session) -> (Vec<Draw>, f32) {
        let l = s.layout();
        let page = &l.pages[0];
        let opts = DisplayOptions { revisions: s.prefs.markup.clone(), ..Default::default() };
        (page_display(&s.doc, page, &opts), page.body.x)
    }

    fn glyph_colors(d: &[Draw]) -> Vec<(doc4me_doc::Rgb, bool)> {
        d.iter().filter_map(|x| if let Draw::Glyphs { color, synth_bold, .. } = x { Some((*color, *synth_bold)) } else { None }).collect()
    }

    fn lines(d: &[Draw]) -> Vec<(f32, f32, f32, f32)> {
        d.iter().filter_map(|x| if let Draw::Line { x0, y0, x1, y1, .. } = x { Some((*x0, *y0, *x1, *y1)) } else { None }).collect()
    }

    /// #328: Track Changes Options change how an insertion and a deletion are drawn, the bar
    /// beside changed lines, and whether deletions take room.
    #[test]
    fn tracking_options_change_how_revisions_are_drawn() {
        let mut s = Session::new(Document::new());
        // No proofing squiggles among the lines.
        s.view.proofing = false;
        s.run("document.setText", &json!({"text": "keep gone"})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("caret.docStart", &json!({})).unwrap();
        s.run("text.insert", &json!({"text": "new "})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 9}, "focus": {"block": 0, "off": 13}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();

        // Defaults: underlined insertion and struck deletion in the author's colour, a bar left of
        // the text.
        let (d, body_x) = draws(&mut s);
        let bars: Vec<_> = lines(&d).into_iter().filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x).collect();
        assert_eq!(bars.len(), 1, "one changed line, one bar in the left margin");
        let horizontal = lines(&d).into_iter().filter(|(_, y0, _, y1)| y0 == y1).count();
        assert_eq!(horizontal, 2, "an underline and a strikethrough: {:?}", lines(&d));
        let author = glyph_colors(&d).iter().filter(|(c, _)| *c != doc4me_doc::Rgb::BLACK).count();
        assert!(author >= 2, "insertion and deletion in the author's colour");

        // Bold, fixed-colour insertions; hidden deletions; no bars.
        let r = s
            .run(
                "review.trackingOptions",
                &json!({"insertMark": "bold", "insertColor": "00AA00", "deleteMark": "hidden", "changedLines": "none", "balloons": "inline"}),
            )
            .unwrap();
        assert_eq!((r["insertMark"].as_str(), r["deleteColor"].as_str(), r["balloons"].as_str()), (Some("bold"), Some("byAuthor"), Some("inline")));
        let (d, _) = draws(&mut s);
        assert!(lines(&d).is_empty(), "no underline, no strikethrough, no bar: {:?}", lines(&d));
        assert!(glyph_colors(&d).contains(&(doc4me_doc::Rgb(0, 0xAA, 0), true)), "a bold green insertion");
        let text: String = d.iter().filter_map(|x| if let Draw::Glyphs { text, .. } = x { Some(text.as_str()) } else { None }).collect();
        assert!(!text.contains("gone"), "the deletion takes no room: {text:?}");

        // Unknown choices are refused; reading changes nothing.
        assert!(s.run("review.trackingOptions", &json!({"deleteMark": "sparkles"})).is_err());
        assert_eq!(s.run("review.trackingOptions", &json!({})).unwrap()["insertColor"], "00AA00");
    }

    fn glyph_text(d: &[Draw]) -> String {
        d.iter().filter_map(|x| if let Draw::Glyphs { text, .. } = x { Some(text.as_str()) } else { None }).collect()
    }

    /// Show revisions in balloons: a tracked deletion leaves the text for a balloon at its place
    /// and keeps its change bar; it comes back inline in the other modes and wherever no balloons
    /// are shown (here the Comments pane, which changes the view without a relayout call).
    #[test]
    fn revisions_in_balloons_take_deletions_out_of_the_text() {
        use super::{DeletionBalloon, deletion_balloons};
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.author = "Ana".into();
        s.run("document.setText", &json!({"text": "keep gone stay"})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 5}, "focus": {"block": 0, "off": 10}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();

        // The default (only comments and formatting in balloons): struck through inline.
        assert!(!s.revisions_in_balloons());
        let (d, _) = draws(&mut s);
        assert!(glyph_text(&d).contains("gone"), "{:?}", glyph_text(&d));

        s.run("review.trackingOptions", &json!({"balloons": "revisions"})).unwrap();
        assert!(s.revisions_in_balloons());
        let (d, body_x) = draws(&mut s);
        assert!(!glyph_text(&d).contains("gone"), "the deletion left the text: {:?}", glyph_text(&d));
        let horizontal = lines(&d).into_iter().filter(|(_, y0, _, y1)| y0 == y1).count();
        assert_eq!(horizontal, 0, "no strikethrough left behind: {:?}", lines(&d));
        assert_eq!(lines(&d).into_iter().filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x).count(), 1, "the changed line keeps its bar");
        let at = doc4me_doc::Pos::body(0, 5);
        assert_eq!(deletion_balloons(&s), vec![DeletionBalloon { at: at.clone(), author: "Ana".into(), text: "gone ".into() }]);
        // The balloon's anchor is where the deletion was: between "keep " and "stay".
        let l = s.layout();
        let (anchor, stay) = (l.caret(&at).unwrap().x, l.caret(&doc4me_doc::Pos::body(0, 10)).unwrap().x);
        assert!((anchor - stay).abs() < 0.01, "the deletion takes no room: {anchor} vs {stay}");

        // No balloons beside the page while the Comments pane lists comments: inline again.
        s.run("view.commentsPane", &json!({"value": true})).unwrap();
        assert!(!s.revisions_in_balloons());
        assert!(glyph_text(&draws(&mut s).0).contains("gone"));
        s.run("view.commentsPane", &json!({"value": false})).unwrap();
        assert!(!glyph_text(&draws(&mut s).0).contains("gone"));
        s.run("review.trackingOptions", &json!({"balloons": "inline"})).unwrap();
        assert!(!s.revisions_in_balloons());
        assert!(glyph_text(&draws(&mut s).0).contains("gone"));
    }

    /// Deleted text running on across runs, separate deletions and a paragraph mark is one balloon
    /// per author; a long deletion shows its start.
    #[test]
    fn deletion_balloons_join_runs_and_paragraph_marks_and_stay_short() {
        use super::{DELETION_TEXT_CHARS, deletion_balloons};
        let mut s = Session::new(Document::new());
        s.author = "Ana".into();
        s.run("document.setText", &json!({"text": "one two\nthree four"})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        // "two", then the paragraph mark and "three" in a second deletion: one balloon.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 4}, "focus": {"block": 0, "off": 7}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 7}, "focus": {"block": 1, "off": 5}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        // Bo's deletion right after Ana's is a balloon of its own.
        s.author = "Bo".into();
        s.run("select.range", &json!({"anchor": {"block": 1, "off": 5}, "focus": {"block": 1, "off": 10}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        let b = deletion_balloons(&s);
        let got: Vec<(&str, &str)> = b.iter().map(|d| (d.author.as_str(), d.text.as_str())).collect();
        assert_eq!(got, vec![("Ana", "two¶three"), ("Bo", " four")]);
        assert_eq!(b[0].at, doc4me_doc::Pos::body(0, 4));

        // A deletion far longer than a balloon shows: its first characters and an ellipsis.
        let mut s = Session::new(Document::new());
        let long = "word ".repeat(400);
        s.run("document.setText", &json!({"text": long})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("select.all", &json!({})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        let b = deletion_balloons(&s);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].text.chars().count(), DELETION_TEXT_CHARS + 1);
        assert!(b[0].text.starts_with("word word") && b[0].text.ends_with('…'));
    }

    /// #404: the source of a move is a deletion revision with a move name. With revisions in
    /// balloons it leaves the text like a deletion but has only its "Moved from" balloon, not a
    /// "Deleted: …" one as well; a plain deletion right after it is a balloon of its own.
    #[test]
    fn a_moves_source_gets_no_deletion_balloon() {
        use super::{DeletionBalloon, deletion_balloons, has_deletions, move_changes};
        use doc4me_doc::Pos;
        let mut s = Session::new(Document::new());
        s.run("document.setText", &json!({"text": "First one.\nSecond one.\nThird one."})).unwrap();
        s.run("file.setAuthor", &json!({"name": "Ana"})).unwrap();
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        // The second paragraph, with its mark, cut and pasted before the first: a move.
        s.run("select.range", &json!({"anchor": {"block": 1, "off": 0}, "focus": {"block": 2, "off": 0}})).unwrap();
        s.run("edit.cut", &json!({})).unwrap();
        s.run("caret.set", &json!({"pos": {"block": 0, "off": 0}})).unwrap();
        s.run("edit.paste", &json!({})).unwrap();
        s.run("review.trackingOptions", &json!({"balloons": "revisions"})).unwrap();
        assert!(s.revisions_in_balloons());

        let ends: Vec<(Pos, bool)> = move_changes(&s).into_iter().map(|(at, _, from)| (at, from)).collect();
        assert_eq!(ends, vec![(Pos::body(0, 0), false), (Pos::body(2, 0), true)]);
        assert!(deletion_balloons(&s).is_empty(), "the move's source has its \"Moved from\" balloon only: {:?}", deletion_balloons(&s));
        assert!(!has_deletions(&s.doc), "a move alone needs no deletion balloons");
        assert_eq!(glyph_text(&draws(&mut s).0), "Second one.First one.Third one.", "the moved-away text left the text");

        // "Third " deleted right where the moved-away paragraph ends: not joined to it.
        s.run("select.range", &json!({"anchor": {"block": 3, "off": 0}, "focus": {"block": 3, "off": 6}})).unwrap();
        s.run("text.delete", &json!({})).unwrap();
        assert!(has_deletions(&s.doc));
        assert_eq!(deletion_balloons(&s), vec![DeletionBalloon { at: Pos::body(3, 0), author: "Ana".into(), text: "Third ".into() }]);
        assert_eq!(move_changes(&s).len(), 2, "the move keeps both its balloons");
    }

    /// Revisions in balloons take deletions out of the body only, where their balloons are:
    /// headers, footers, footnotes, endnotes and text boxes get no balloons, so their deletions
    /// stay in the text, struck through, as in the other modes.
    #[test]
    fn deletions_outside_the_body_stay_inline_when_revisions_go_in_balloons() {
        use super::{DeletionBalloon, deletion_balloons};
        use doc4me_doc::{Path, Pos, StoryRef};
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.author = "Ana".into();
        s.run("document.setText", &json!({"text": "Body zeta keep"})).unwrap();
        let part = |v: serde_json::Value, key: &str| StoryRef::Part(v[key].as_u64().unwrap() as u32);
        let header = part(s.run("insert.header", &json!({"text": "Head alpha"})).unwrap(), "story");
        s.run("insert.closeHeader", &json!({})).unwrap();
        let footer = part(s.run("insert.footer", &json!({"text": "Foot beta"})).unwrap(), "story");
        s.run("insert.closeHeader", &json!({})).unwrap();
        let in_body = json!({"pos": {"block": 0, "off": 4}});
        s.run("caret.set", &in_body).unwrap();
        let footnote = part(s.run("references.footnote", &json!({"text": "Note gamma"})).unwrap(), "id");
        s.run("caret.set", &in_body).unwrap();
        let endnote = part(s.run("references.endnote", &json!({"text": "End delta"})).unwrap(), "id");
        s.run("caret.set", &in_body).unwrap();
        let text_box = part(s.run("insert.textBox", &json!({"text": "Box epsilon"})).unwrap(), "story");

        // With Track Changes on, a word deleted in each story.
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        let words = [(StoryRef::Body, "zeta"), (header, "alpha"), (footer, "beta"), (footnote, "gamma"), (endnote, "delta"), (text_box, "epsilon")];
        for (story, word) in words {
            let at = s.doc.para(story, &Path::top(0)).and_then(|p| p.text.find(word)).unwrap();
            let pos = |off: usize| json!({"story": story, "path": [0], "off": off});
            s.run("select.range", &json!({"anchor": pos(at), "focus": pos(at + word.len())})).unwrap();
            s.run("text.delete", &json!({})).unwrap();
            let p = s.doc.para(story, &Path::top(0)).unwrap();
            assert!(p.run_ranges().any(|(r, c)| c.del.is_some() && p.text.get(r) == Some(word)), "{word} is a tracked deletion");
        }
        let struck = |d: &[Draw]| lines(d).into_iter().filter(|(_, y0, _, y1)| y0 == y1).count();

        // Comments and formatting in balloons: every deletion struck through where it was.
        let (d, _) = draws(&mut s);
        let text = glyph_text(&d);
        for (_, word) in words {
            assert!(text.contains(word), "{word} in {text:?}");
        }
        let all_struck = struck(&d);

        // Revisions in balloons: only the body's deletion leaves the text, for its balloon.
        s.run("review.trackingOptions", &json!({"balloons": "revisions"})).unwrap();
        assert!(s.revisions_in_balloons());
        let (d, _) = draws(&mut s);
        let text = glyph_text(&d);
        assert!(!text.contains("zeta"), "the body's deletion left the text: {text:?}");
        for (_, word) in &words[1..] {
            assert!(text.contains(word), "{word} stays inline: {text:?}");
        }
        assert_eq!(struck(&d), all_struck - 1, "the other deletions stay struck through");
        // Its balloon is the only one: the notes' and text box's objects sit before "zeta".
        let at = s.doc.para(StoryRef::Body, &Path::top(0)).and_then(|p| p.text.find("zeta")).unwrap();
        assert_eq!(deletion_balloons(&s), vec![DeletionBalloon { at: Pos::body(0, at), author: "Ana".into(), text: "zeta".into() }]);
    }

    fn body_para(s: &Session) -> &doc4me_doc::Paragraph {
        s.doc.para(doc4me_doc::StoryRef::Body, &doc4me_doc::Path::top(0)).unwrap()
    }

    /// A comment inside a tracked insertion splits it into several runs; Accept and Reject at the
    /// caret resolve the whole insertion, not just the run around the caret.
    #[test]
    fn accept_and_reject_cover_a_change_split_by_a_comment() {
        for accept in [true, false] {
            let mut s = Session::new(Document::new());
            s.view.proofing = false;
            s.author = "Ana".into();
            s.run("review.trackChanges", &json!({"value": true})).unwrap();
            s.run("text.insert", &json!({"text": "hello world"})).unwrap();
            s.run("select.range", &json!({"anchor": {"block": 0, "off": 3}, "focus": {"block": 0, "off": 8}})).unwrap();
            s.run("review.newComment", &json!({"text": "note"})).unwrap();
            assert!(body_para(&s).runs.len() > 3, "the comment anchors split the insertion");
            s.run("select.range", &json!({"anchor": {"block": 0, "off": 1}, "focus": {"block": 0, "off": 1}})).unwrap();
            s.run(if accept { "review.accept" } else { "review.reject" }, &json!({})).unwrap();
            let p = body_para(&s);
            assert!(p.runs.iter().all(|r| r.props.ins.is_none()), "no tracked insertion is left");
            // The comment's anchors are objects in the text; read past them.
            let shown: String = p.text.chars().filter(|c| *c != doc4me_doc::para::OBJ).collect();
            assert_eq!(shown.contains("hello"), accept, "{:?}", p.text);
        }
    }

    /// "plain words here" with "words" made bold, then 14 pt, and the paragraph centred, under
    /// Track Changes by Ana.
    fn formatted_while_tracking() -> Session {
        let mut s = Session::new(Document::new());
        s.view.proofing = false;
        s.author = "Ana".into();
        s.run("document.setText", &json!({"text": "plain words here"})).unwrap();
        // Untracked formatting is no revision.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 12}, "focus": {"block": 0, "off": 16}})).unwrap();
        s.run("format.italic", &json!({})).unwrap();
        assert!(body_para(&s).runs.iter().all(|r| r.props.fmt_change.is_none()));
        s.run("review.trackChanges", &json!({"value": true})).unwrap();
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
        s.run("format.bold", &json!({})).unwrap();
        s.run("format.size", &json!({"size": 14})).unwrap();
        s.run("para.alignCenter", &json!({})).unwrap();
        s
    }

    /// #41: formatting with Track Changes on records the formatting before the author's first
    /// change; it's listed in the Reviewing Pane and marked by a bar beside the line.
    #[test]
    fn formatting_is_tracked_while_tracking_changes() {
        let mut s = formatted_while_tracking();
        let p = body_para(&s);
        let ch = p.props_of_char(6).fmt_change.as_deref().expect("a formatting change on \"words\"");
        assert_eq!((ch.old.bold, ch.old.size), (None, None), "the formatting before the first change is kept");
        let rev = &s.doc.revisions[ch.rev as usize];
        assert_eq!((rev.kind, rev.author.as_str()), (doc4me_doc::RevisionKind::Format, "Ana"));
        assert!(p.props_of_char(0).fmt_change.is_none() && p.props_of_char(13).fmt_change.is_none());
        assert_eq!(p.props.fmt_change.as_deref().map(|c| c.old.align), Some(None));

        let list = s.run("review.changes", &json!({})).unwrap();
        let desc: Vec<&str> = list.as_array().unwrap().iter().filter(|c| c["kind"] == "format").filter_map(|c| c["description"].as_str()).collect();
        assert_eq!(desc, ["Formatted: Align: center", "Formatted: Bold, Bold cs, Size: 14, Size cs: 14"], "{list:#}");

        let (d, body_x) = draws(&mut s);
        let bars = lines(&d).into_iter().filter(|(x0, _, x1, _)| x0 == x1 && *x0 < body_x).count();
        assert_eq!(bars, 1, "one changed line, one bar");

        // Formatting changed back is no change any more.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 6}, "focus": {"block": 0, "off": 11}})).unwrap();
        s.run("format.set", &json!({"props": {"bold": false}})).unwrap();
        s.run("format.size", &json!({"size": 11})).unwrap();
        assert!(body_para(&s).props_of_char(6).fmt_change.is_some(), "explicit Not Bold and 11 pt differ from inherited");
    }

    /// #41: rejecting restores the formatting before the change; accepting keeps the new
    /// formatting and drops the record. Both find formatting changes at the caret too.
    #[test]
    fn formatting_changes_are_accepted_and_rejected() {
        let mut s = formatted_while_tracking();
        s.run("review.rejectAll", &json!({})).unwrap();
        let p = body_para(&s);
        let c = p.props_of_char(6);
        assert_eq!((c.bold, c.size, c.fmt_change.is_none()), (None, None, true));
        assert_eq!((p.props.align, p.props.fmt_change.is_none()), (None, true));
        assert_eq!(p.props_of_char(13).italic, Some(true), "untracked formatting stays");

        s.run("edit.undo", &json!({})).unwrap();
        // Accept at the caret: just the run's change.
        s.run("select.range", &json!({"anchor": {"block": 0, "off": 8}, "focus": {"block": 0, "off": 8}})).unwrap();
        s.run("review.accept", &json!({})).unwrap();
        let p = body_para(&s);
        assert_eq!((p.props_of_char(6).bold, p.props_of_char(6).fmt_change.is_none()), (Some(true), true));
        assert!(p.props.fmt_change.is_some(), "the paragraph's change is still there");
        s.run("review.acceptAll", &json!({})).unwrap();
        let p = body_para(&s);
        assert_eq!((p.props.align, p.props.fmt_change.is_none()), (Some(doc4me_doc::props::Align::Center), true));
        assert!(s.run("review.changes", &json!({})).unwrap().as_array().unwrap().is_empty());
    }
}

#[cfg(test)]
#[path = "../parity/review.rs"]
mod parity;
